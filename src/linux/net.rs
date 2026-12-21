//! Network on Linux: `/proc/net/dev` for the counters, `/proc/net/snmp` and
//! `/proc/net/sockstat(6)` for connection counts, and `/sys/class/net` for each
//! interface's details. Interface names are validated before they build a
//! path (no `/`, no `..`, at most 15 bytes).

use core::ops::ControlFlow;

use super::{Root, join_name};
use crate::{
    Bytes, Error, Result,
    net::{Connections, Counters, Dns, InterfaceKind, MacKind, Totals},
    parse::{lossy, parse_u64, procfs, resolv, trim},
};

/// The longest interface name the kernel allows (`IFNAMSIZ` 16 with the NUL).
const IFNAMSIZ: usize = 15;

fn counters_of(l: &procfs::NetDevLine<'_>) -> Counters {
    Counters {
        interface: lossy(l.name, IFNAMSIZ),
        received: Bytes::new(l.rx_bytes),
        sent: Bytes::new(l.tx_bytes),
        packets_received: l.rx_packets,
        packets_sent: l.tx_packets,
        errors_in: l.rx_errors,
        errors_out: l.tx_errors,
        dropped_in: l.rx_dropped,
        dropped_out: l.tx_dropped,
    }
}

/// Every interface but loopback, summed, through the stack (no allocation).
pub(crate) fn totals(root: &Root) -> Result<Totals> {
    totals_at(root, "/proc/net/dev")
}

/// [`totals`] from another `net/dev` file (a host's process 1, for a probe).
pub(crate) fn totals_at(root: &Root, path: &str) -> Result<Totals> {
    let mut t = Totals::default();
    root.for_each_line(
        path,
        super::FILE_LIMIT,
        "network counters",
        "/proc/net/dev",
        |line| {
            if let Some(l) = procfs::net_dev_line(line)
                && l.name != b"lo"
            {
                t.received = t.received.saturating_add(Bytes::new(l.rx_bytes));
                t.sent = t.sent.saturating_add(Bytes::new(l.tx_bytes));
                t.packets_received = t.packets_received.saturating_add(l.rx_packets);
                t.packets_sent = t.packets_sent.saturating_add(l.tx_packets);
                t.errors = t
                    .errors
                    .saturating_add(l.rx_errors)
                    .saturating_add(l.tx_errors);
                t.dropped = t
                    .dropped
                    .saturating_add(l.rx_dropped)
                    .saturating_add(l.tx_dropped);
            }
            ControlFlow::Continue(())
        },
    )?;
    Ok(t)
}

/// Each interface's counters, loopback included, at most `max`.
pub(crate) fn counters(root: &Root, max: usize) -> Result<Vec<Counters>> {
    counters_at(root, "/proc/net/dev", max)
}

/// [`counters`] from another `net/dev` file.
pub(crate) fn counters_at(root: &Root, path: &str, max: usize) -> Result<Vec<Counters>> {
    let mut out = Vec::new();
    root.for_each_line(
        path,
        super::FILE_LIMIT,
        "network counters",
        "/proc/net/dev",
        |line| {
            if let Some(l) = procfs::net_dev_line(line) {
                if out.len() >= max {
                    return ControlFlow::Break(());
                }
                out.push(counters_of(&l));
            }
            ControlFlow::Continue(())
        },
    )?;
    Ok(out)
}

/// Connection counts from `/proc/net/snmp` and `/proc/net/sockstat(6)`. Each
/// value is `None` when its file or field is missing.
pub(crate) fn connections(root: &Root) -> Result<Connections> {
    let read = |path: &'static str, f: &dyn Fn(&[u8]) -> Option<u64>| {
        root.with(path, "connection counts", path, |d| f(d))
            .ok()
            .flatten()
    };
    let established = read("/proc/net/snmp", &|d| procfs::snmp(d, b"Tcp", b"CurrEstab"));
    let tcp4 = read("/proc/net/sockstat", &|d| {
        procfs::sockstat(d, b"TCP", b"inuse")
    });
    let time_wait = read("/proc/net/sockstat", &|d| {
        procfs::sockstat(d, b"TCP", b"tw")
    });
    let udp4 = read("/proc/net/sockstat", &|d| {
        procfs::sockstat(d, b"UDP", b"inuse")
    });
    let tcp6 = read("/proc/net/sockstat6", &|d| {
        procfs::sockstat(d, b"TCP6", b"inuse")
    });
    let udp6 = read("/proc/net/sockstat6", &|d| {
        procfs::sockstat(d, b"UDP6", b"inuse")
    });
    let sum = |a: Option<u64>, b: Option<u64>| match (a, b) {
        (None, None) => None,
        (a, b) => Some(a.unwrap_or(0).saturating_add(b.unwrap_or(0))),
    };
    Ok(Connections {
        tcp_established: established,
        tcp_time_wait: time_wait,
        tcp_total: sum(tcp4, tcp6),
        udp: sum(udp4, udp6),
    })
}

/// What `/sys/class/net/<name>` says about one interface.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Details {
    pub(crate) mac_kind: Option<MacKind>,
    pub(crate) kind: Option<InterfaceKind>,
    pub(crate) running: Option<bool>,
    pub(crate) mtu: Option<u32>,
    pub(crate) speed_mbps: Option<u64>,
    pub(crate) is_physical: bool,
}

/// Whether `name` may build a `/sys` path (E-55: names come from the OS, but
/// are still validated).
/// The interface holding the default route: the IPv4 route with the lowest
/// metric, else the IPv6 one.
pub(crate) fn default_route(root: &Root) -> Option<String> {
    let v4 = root.read(
        "/proc/net/route",
        1 << 20,
        "default route",
        "/proc/net/route",
    );
    if let Some(name) = v4.ok().and_then(|d| procfs::default_route_v4(&d)) {
        return Some(name);
    }
    let v6 = root.read(
        "/proc/net/ipv6_route",
        1 << 20,
        "default route",
        "/proc/net/ipv6_route",
    );
    v6.ok().and_then(|d| procfs::default_route_v6(&d))
}

/// An interface's index.
pub(crate) fn index(root: &Root, name: &str) -> Option<u32> {
    if !valid_name(name.as_bytes()) {
        return None;
    }
    let text = root.text(&format!("/sys/class/net/{name}/ifindex"))?;
    text.parse().ok()
}

/// What `/etc/resolv.conf` says, and behind a local stub what the stub's own
/// configuration says.
pub(crate) fn dns(root: &Root) -> Result<Dns> {
    const FILE: &str = "/etc/resolv.conf";
    const UPSTREAM: &str = "/run/systemd/resolve/resolv.conf";
    let read = |path: &'static str| -> Result<resolv::Resolv> {
        let data = root.read(path, 1 << 16, "DNS configuration", path)?;
        let r = resolv::parse(&data);
        if r.too_large {
            return Err(Error::TooLarge {
                what: "DNS configuration",
                limit: resolv::MAX_ENTRIES as u64,
            });
        }
        Ok(r)
    };
    let local = read(FILE)?;
    let mut out = Dns {
        servers: local.servers,
        upstream: Vec::new(),
        search: local.search,
    };
    if !out.servers.is_empty()
        && out.servers.iter().all(resolv::is_stub)
        && let Ok(up) = read(UPSTREAM)
    {
        out.upstream = up.servers;
        if out.search.is_empty() {
            out.search = up.search;
        }
    }
    Ok(out)
}

pub(crate) fn valid_name(name: &[u8]) -> bool {
    !name.is_empty()
        && name.len() <= IFNAMSIZ
        && name != b"."
        && name != b".."
        && !name.iter().any(|&b| b == b'/' || b == 0)
}

/// The interface kind from its ARPHRD type and the directories the kernel
/// creates for Wi-Fi and bridges.
pub(crate) fn kind_from(
    arphrd: u16,
    wireless: bool,
    bridge: bool,
    physical: bool,
) -> InterfaceKind {
    match arphrd {
        _ if wireless => InterfaceKind::Wifi,
        _ if bridge => InterfaceKind::Bridge,
        // ARPHRD_ETHER.
        1 if physical => InterfaceKind::Ethernet,
        1 => InterfaceKind::Virtual,
        // ARPHRD_LOOPBACK.
        772 => InterfaceKind::Loopback,
        // ARPHRD_NONE (tun, WireGuard), TUNNEL, TUNNEL6, IPGRE, SIT, IP6GRE.
        65534 | 768 | 769 | 776 | 778 | 823 => InterfaceKind::Tunnel,
        // ARPHRD_RAWIP (wwan modems).
        519 => InterfaceKind::Cellular,
        _ => InterfaceKind::Other,
    }
}

/// Which of an interface's sysfs files the caller still needs. The live
/// listing has the running flag from `getifaddrs` already (the kernel sets
/// `IFF_RUNNING` exactly when the operational state is up or unknown, which is
/// what `operstate` would say), and a MAC kind matters only for an interface
/// that has a MAC.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Need {
    pub(crate) mac_kind: bool,
    pub(crate) running: bool,
}

impl Need {
    /// Every file: a fixture, where nothing else is known.
    #[cfg(test)]
    pub(crate) const ALL: Self = Self {
        mac_kind: true,
        running: true,
    };
}

/// ARPHRD_LOOPBACK (if_arp.h): the loopback device has no link speed, and
/// its `speed` file is always an error.
const ARPHRD_LOOPBACK: u16 = 772;

/// One file under `/sys/class/net/<name>/`, trimmed and handed to `f` from a
/// stack buffer; `None` when it is missing, unreadable, or `f` says so.
fn attribute<T>(
    root: &Root,
    name: &[u8],
    file: &str,
    f: impl FnOnce(&[u8]) -> Option<T>,
) -> Option<T> {
    let mut buf = [0u8; 96];
    let path = join_name(&mut buf, "/sys/class/net/", name, file)?;
    root.with(path, "interface", "/sys/class/net", |d| f(trim(d)))
        .ok()
        .flatten()
}

/// One interface's details from `/sys/class/net/<name>/`: MAC assignment type
/// (E-54), Wi-Fi and bridge markers, whether a device backs it, the
/// operational state, MTU, and speed (E-58: `-1` or an error is unknown).
/// Files `need` leaves out are not read and come back `None`.
pub(crate) fn details(root: &Root, name: &[u8], arphrd: Option<u16>, need: Need) -> Details {
    if !valid_name(name) {
        return Details::default();
    }
    let mac_kind = if need.mac_kind {
        attribute(root, name, "/addr_assign_type", |t| match t {
            b"0" => Some(MacKind::Permanent),
            b"1" => Some(MacKind::Random),
            b"2" | b"3" => Some(MacKind::Unknown),
            _ => None,
        })
    } else {
        None
    };
    let running = if need.running {
        attribute(root, name, "/operstate", |s| {
            Some(s == b"up" || s == b"unknown")
        })
    } else {
        None
    };
    let mtu = attribute(root, name, "/mtu", |t| u32::try_from(parse_u64(t)?).ok());
    let arphrd =
        arphrd.or_else(|| attribute(root, name, "/type", |t| u16::try_from(parse_u64(t)?).ok()));
    let speed_mbps = if arphrd == Some(ARPHRD_LOOPBACK) {
        None
    } else {
        attribute(root, name, "/speed", parse_u64).filter(|&s| s > 0 && s < 4_000_000)
    };
    let mut buf = [0u8; 96];
    let mut exists = |file: &str| {
        join_name(&mut buf, "/sys/class/net/", name, file).is_some_and(|p| root.exists(p))
    };
    let wireless = exists("/wireless") || exists("/phy80211");
    let bridge = exists("/bridge");
    let is_physical = exists("/device");
    Details {
        mac_kind,
        kind: arphrd.map(|a| kind_from(a, wireless, bridge, is_physical)),
        running,
        mtu,
        speed_mbps,
        is_physical,
    }
}

#[cfg(test)]
mod tests {
    use super::{super::fixtures, *};

    #[test]
    fn test_linux_net_totals_leave_out_loopback() {
        let root = fixtures::root("wsl2");
        let per = counters(&root, 4096).unwrap();
        assert!(
            per.iter().any(|c| c.interface == "lo") && per.iter().any(|c| c.interface == "eth0")
        );
        let t = totals(&root).unwrap();
        let eth0 = per.iter().find(|c| c.interface == "eth0").unwrap();
        let others: u64 = per
            .iter()
            .filter(|c| c.interface != "lo")
            .map(|c| c.received.raw())
            .sum();
        assert_eq!(t.received.raw(), others);
        assert!(t.received >= eth0.received);
        assert_eq!(counters(&root, 1).unwrap().len(), 1);
    }

    #[test]
    fn test_linux_net_connections_from_fixtures() {
        let c = connections(&fixtures::root("wsl2")).unwrap();
        assert!(c.tcp_established.is_some() && c.tcp_total.is_some() && c.udp.is_some());
        assert!(c.tcp_time_wait.is_some());
        let none = connections(&fixtures::root("no-such-fixture")).unwrap();
        assert_eq!(none, Connections::default());
    }

    #[test]
    fn test_linux_net_details_from_a_fixture() {
        let root = fixtures::root("wsl2");
        let d = details(&root, b"eth0", None, Need::ALL);
        assert_eq!(d.kind, Some(InterfaceKind::Ethernet));
        assert!(d.is_physical && d.mtu.is_some());
        let lo = details(&root, b"lo", None, Need::ALL);
        assert_eq!(lo.kind, Some(InterfaceKind::Loopback));
        assert_eq!(
            details(&root, b"../../etc", None, Need::ALL),
            Details::default()
        );
    }

    /// E-54: a MAC the kernel marks as randomly assigned (`addr_assign_type`
    /// 1, as NetworkManager and Android set it) is `Random`.
    /// E-58: a speed of `-1`, or no readable speed file, is unknown.
    #[test]
    fn test_linux_net_random_mac_and_unknown_speed() {
        let t = crate::linux::hostile::Tree::new("net-details");
        t.file("/sys/class/net/wlan0/addr_assign_type", "1\n");
        t.file("/sys/class/net/wlan0/speed", "-1\n");
        t.file("/sys/class/net/eth0/addr_assign_type", "0\n");
        t.file("/sys/class/net/eth0/speed", "1000\n");
        let root = t.root();
        let wlan = details(&root, b"wlan0", Some(1), Need::ALL);
        assert_eq!(
            (wlan.mac_kind, wlan.speed_mbps),
            (Some(MacKind::Random), None)
        );
        let eth = details(&root, b"eth0", Some(1), Need::ALL);
        assert_eq!(
            (eth.mac_kind, eth.speed_mbps),
            (Some(MacKind::Permanent), Some(1000))
        );
        assert_eq!(
            details(&root, b"tun0", Some(65534), Need::ALL).speed_mbps,
            None
        );
    }

    #[test]
    fn test_linux_net_names_and_kinds() {
        assert!(valid_name(b"eth0") && valid_name(b"wg-office"));
        assert!(!valid_name(b"a/b") && !valid_name(b"..") && !valid_name(b"0123456789abcdef"));
        assert_eq!(kind_from(1, true, false, true), InterfaceKind::Wifi);
        assert_eq!(kind_from(1, false, false, false), InterfaceKind::Virtual);
        assert_eq!(kind_from(65534, false, false, false), InterfaceKind::Tunnel);
    }
}
