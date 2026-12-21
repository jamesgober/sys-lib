//! Live comparison: sys-lib's answers on this machine against the OS's own
//! tools (PLAN.md 19.1). Tests may start programs; the library never does.
//! Outside CI a missing tool skips its comparison; on CI it fails, so a runner
//! image change cannot quietly turn a test off.

use std::process::Command;

use sys_lib::{cpu, host, os, process};

/// A tool's trimmed standard output, or `None` when it is missing or fails.
fn tool(program: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(program)
        .args(args)
        // nproc honours these; the comparison is with the affinity mask itself.
        .env_remove("OMP_NUM_THREADS")
        .env_remove("OMP_THREAD_LIMIT")
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

/// The tool's output, required on CI.
fn need(program: &str, args: &[&str]) -> Option<String> {
    let value = tool(program, args);
    if value.is_none() {
        assert!(
            std::env::var_os("CI").is_none(),
            "{program} {args:?} is missing on CI"
        );
        eprintln!("skipped: {program} {args:?} is not available here");
    }
    value
}

#[cfg_attr(
    not(any(
        target_os = "linux",
        target_os = "macos",
        target_os = "freebsd",
        windows
    )),
    allow(dead_code)
)]
fn number(text: &str) -> usize {
    text.trim()
        .parse()
        .unwrap_or_else(|_| panic!("not a number: {text:?}"))
}

#[cfg(unix)]
#[test]
fn test_live_unix_kernel_host_and_user_match_the_tools() {
    if let Some(release) = need("uname", &["-r"]) {
        assert_eq!(os::kernel(), release);
    }
    if let Some(node) = need("uname", &["-n"]) {
        assert_eq!(host::name().unwrap(), node);
    }
    let user = process::user().unwrap();
    if let Some(name) = need("id", &["-un"]) {
        assert_eq!(user.name, name);
    }
    if let Some(uid) = need("id", &["-u"]) {
        assert_eq!(user.id, Some(uid.parse().unwrap()));
        assert_eq!(process::is_elevated().unwrap(), uid == "0");
        assert_eq!(user.is_admin, uid == "0");
    }
}

#[cfg(target_os = "linux")]
#[test]
fn test_live_linux_cpu_counts_match_getconf_and_nproc() {
    if let Some(conf) = need("getconf", &["_NPROCESSORS_CONF"]) {
        assert_eq!(cpu::logical(), number(&conf));
    }
    if let Some(nproc) = need("nproc", &[]) {
        // nproc is the affinity mask; available() also applies the cgroup
        // cpuset and CPU quota, so it can only be lower. CI runners set no quota.
        assert!(cpu::available() <= number(&nproc));
        if std::env::var_os("CI").is_some() {
            assert_eq!(cpu::available(), number(&nproc));
        }
    }
    if let Some(machine) = need("uname", &["-m"]) {
        let wide = matches!(
            machine.as_str(),
            "x86_64" | "aarch64" | "ppc64le" | "ppc64" | "s390x" | "riscv64"
        );
        assert_eq!(cpu::is_64bit(), wide, "uname -m says {machine}");
    }
}

#[cfg(target_os = "linux")]
#[test]
fn test_live_linux_distro_matches_a_shell_reading_os_release() {
    // The shell is the reference parser os-release(5) was written for.
    let path = ["/etc/os-release", "/usr/lib/os-release"]
        .into_iter()
        .find(|p| std::path::Path::new(p).exists());
    let Some(path) = path else {
        assert_eq!(os::distro(), "Linux");
        return;
    };
    let script = format!(
        ". {path} && printf '%s\\n' \"$ID\" \"$NAME\" \"$PRETTY_NAME\" \"$VERSION_ID\" \"$ID_LIKE\""
    );
    let Some(out) = need("sh", &["-c", &script]) else {
        return;
    };
    let mut fields = out.split('\n').chain(std::iter::repeat(""));
    let mut next = || fields.next().unwrap().to_owned();
    let (id, name, pretty, version_id, id_like) = (next(), next(), next(), next(), next());
    assert_eq!(os::distro_id(), if id.is_empty() { "linux" } else { &id });
    assert_eq!(os::distro(), if name.is_empty() { "Linux" } else { &name });
    let expected_name = [&pretty, &name]
        .into_iter()
        .find(|s| !s.is_empty())
        .map_or("Linux", |s| s.as_str());
    assert_eq!(os::name(), expected_name);
    assert_eq!(
        os::version().map(|v| v.text),
        (!version_id.is_empty()).then_some(version_id.as_str())
    );
    for like in id_like.split_whitespace() {
        assert!(
            os::is_like(like),
            "is_like({like:?}) with ID_LIKE={id_like:?}"
        );
    }
    assert!(os::is_like(os::distro_id()));
}

#[cfg(target_os = "macos")]
#[test]
fn test_live_macos_matches_sysctl_and_sw_vers() {
    let sysctl = |name: &str| need("sysctl", &["-n", name]);
    if let Some(n) = sysctl("hw.logicalcpu_max") {
        assert_eq!(cpu::logical(), number(&n));
    }
    if let Some(n) = sysctl("hw.physicalcpu_max") {
        assert_eq!(cpu::physical(), number(&n));
    }
    if let Some(n) = sysctl("hw.activecpu") {
        assert_eq!(cpu::available(), number(&n));
    }
    if let Some(brand) = sysctl("machdep.cpu.brand_string") {
        assert_eq!(cpu::raw_name(), Some(brand.as_str()));
    }
    if let Some(v) = need("sw_vers", &["-productVersion"]) {
        assert_eq!(os::version().map(|v| v.text), Some(v.as_str()));
        assert!(
            os::name().starts_with(&format!("macOS {v}")),
            "{}",
            os::name()
        );
    }
    assert_eq!(os::distro(), "macOS");
    assert_eq!(os::distro_id(), "macos");
}

#[cfg(windows)]
#[test]
fn test_live_windows_matches_cim_and_dotnet() {
    let script = "$p = @(Get-CimInstance Win32_Processor); $o = Get-CimInstance Win32_OperatingSystem; \
        $id = [Security.Principal.WindowsIdentity]::GetCurrent(); \
        ($p | Measure-Object NumberOfLogicalProcessors -Sum).Sum; \
        ($p | Measure-Object NumberOfCores -Sum).Sum; \
        $p[0].Name.Trim(); $o.Version; [System.Net.Dns]::GetHostName(); [Environment]::UserName; \
        ([Security.Principal.WindowsPrincipal]$id).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)";
    let Some(out) = need(
        "powershell",
        &["-NoProfile", "-NonInteractive", "-Command", script],
    ) else {
        return;
    };
    let lines: Vec<&str> = out.lines().map(str::trim).collect();
    assert_eq!(lines.len(), 7, "{out}");
    assert_eq!(cpu::logical(), number(lines[0]));
    assert_eq!(cpu::physical(), number(lines[1]));
    assert!(cpu::available() <= cpu::logical());
    if std::env::var_os("CI").is_some() {
        assert_eq!(cpu::available(), cpu::logical());
    }
    assert_eq!(cpu::raw_name(), Some(lines[2]));

    // "10.0.26200": major.minor.build; sys-lib's version text adds the update revision.
    let v = os::version().expect("Windows always has a version");
    assert_eq!(format!("{}.{}.{}", v.major, v.minor, v.patch), lines[3]);
    assert!(os::name().starts_with("Windows "), "{}", os::name());
    assert_eq!(os::distro(), "Windows");

    assert!(host::name().unwrap().eq_ignore_ascii_case(lines[4]));
    let user = process::user().unwrap();
    assert!(
        user.name.eq_ignore_ascii_case(lines[5]),
        "{} vs {}",
        user.name,
        lines[5]
    );
    // IsInRole sees the filtered token under UAC, as TokenElevation does.
    assert_eq!(
        process::is_elevated().unwrap(),
        lines[6].eq_ignore_ascii_case("true")
    );
}

#[cfg(target_os = "macos")]
#[test]
fn test_live_macos_identity_matches_sysctl_and_sw_vers() {
    use sys_lib::{cpu::Arch, virt};
    let sysctl = |name: &str| need("sysctl", &["-n", name]);
    if let Some(v) = need("sw_vers", &["-productVersion"]) {
        let major: u32 = v.split('.').next().unwrap().parse().unwrap();
        if (11..=15).contains(&major) || major == 26 {
            let codename = os::codename().expect("a released major has a codename");
            assert!(os::name().ends_with(codename), "{}", os::name());
        }
    }
    assert_eq!(os::edition(), None);
    assert_eq!(os::is_server_edition(), None);
    if let Some(n) = tool("sysctl", &["-n", "hw.optional.arm64"]) {
        let arch = if n == "1" { Arch::Aarch64 } else { cpu::arch() };
        assert_eq!(cpu::native_arch(), arch);
    }
    assert_eq!(
        cpu::is_translated(),
        tool("sysctl", &["-n", "sysctl.proc_translated"]).as_deref() == Some("1")
    );
    let model = sysctl("hw.model");
    if let Some(m) = &model {
        let found = host::model().expect("hw.model answers");
        assert_eq!(found.name, m);
        assert_eq!(found.vendor, Some("Apple Inc."));
        if m.starts_with("MacBook") && !virt::is_vm() {
            assert_eq!(os::form_factor(), os::FormFactor::Laptop);
        }
        if m.starts_with("VirtualMac") {
            assert_eq!(
                virt::hypervisor(),
                Some(virt::Hypervisor::AppleVirtualization)
            );
        }
    }
    if tool("sysctl", &["-n", "kern.hv_vmm_present"]).as_deref() == Some("1") {
        assert!(virt::is_vm());
        assert_eq!(os::form_factor(), os::FormFactor::Unknown);
    }
    assert_eq!(virt::cloud(), None);
    assert!(virt::detect().evidence.iter().all(|e| !e.check.is_empty()));
}

#[cfg(target_os = "macos")]
#[test]
fn test_live_macos_topology_matches_sysctl() {
    let sysctl = |name: &str| need("sysctl", &["-n", name]);
    let cores = &cpu::topology().cores;
    assert_eq!(cores.len(), cpu::physical());
    let logical: usize = cores.iter().map(|c| c.logical.len()).sum();
    assert_eq!(logical, cpu::logical());
    assert_eq!(cpu::numa_nodes().len(), 1);
    assert_eq!(cpu::numa_nodes()[0].cpus.len(), cpu::logical());
    if let Some(n) = sysctl("hw.memsize") {
        let memory = cpu::numa_nodes()[0].memory.map(|m| m.raw());
        assert_eq!(memory, Some(n.parse().unwrap()));
    }
    if let Some(n) = sysctl("hw.cachelinesize") {
        assert_eq!(cpu::cache_line(), number(&n));
    }
    if let Some(n) = sysctl("hw.nperflevels") {
        assert_eq!(cpu::is_hybrid(), number(&n) > 1);
    }
    for level in 0..2 {
        let Some(n) = tool(
            "sysctl",
            &["-n", &format!("hw.perflevel{level}.physicalcpu_max")],
        ) else {
            continue;
        };
        if cpu::is_hybrid() {
            let kind = if level == 0 {
                cpu::CoreKind::Performance
            } else {
                cpu::CoreKind::Efficiency
            };
            let found = cores.iter().filter(|c| c.kind == kind).count();
            assert_eq!(found, number(&n), "perflevel {level}");
        }
    }
}

#[cfg(target_os = "macos")]
#[test]
fn test_live_macos_disk_of_matches_df_and_stat() {
    use sys_lib::{disk, virt};
    let found = disk::of("/").unwrap();
    assert_eq!(found.mount_point, std::path::Path::new("/"));
    if let Some(df) = need("df", &["/"]) {
        let device = df
            .lines()
            .nth(1)
            .unwrap()
            .split_whitespace()
            .next()
            .unwrap();
        assert_eq!(found.device, device);
    }
    if let Some(volume) = tool("diskutil", &["info", "/"]) {
        let field = |name: &str| {
            volume
                .lines()
                .find_map(|l| l.trim().strip_prefix(name))
                .map(|v| v.trim_start_matches(':').trim().to_owned())
        };
        if let Some(name) = field("Volume Name") {
            assert_eq!(found.label.as_deref(), Some(name.as_str()));
        }
        // A virtual disk may report no medium to the registry.
        match field("Solid State").as_deref() {
            Some("Yes") if !virt::is_vm() => assert_eq!(found.kind, disk::DiskKind::Ssd),
            Some("No") if !virt::is_vm() => assert_eq!(found.kind, disk::DiskKind::Hdd),
            _ => {}
        }
    }
}

#[cfg(target_os = "macos")]
#[test]
fn test_live_macos_network_matches_route_and_scutil() {
    use sys_lib::net;
    // `route get` follows the longest match, so a VPN's `0.0.0.0/1` answers for
    // it; the two are comparable when the default route itself matched.
    let route = tool("route", &["-n", "get", "default"]);
    if let Some(route) = route.filter(|r| r.contains("mask: default")) {
        let interface = route
            .lines()
            .find_map(|l| l.trim().strip_prefix("interface:"))
            .map(str::trim);
        let found = net::primary().unwrap();
        assert_eq!(found.as_ref().map(|i| i.name.as_str()), interface);
    }
    if let Some(scutil) = need("scutil", &["--dns"]) {
        // Every server the resolver is given is in scutil's report.
        match net::dns() {
            Ok(dns) => {
                for server in &dns.servers {
                    assert!(scutil.contains(&server.to_string()), "{server}");
                }
            }
            Err(e) => assert!(matches!(e, sys_lib::Error::NotFound { .. }), "{e}"),
        }
    }
}

#[cfg(target_os = "macos")]
#[test]
fn test_live_macos_power_matches_pmset() {
    use sys_lib::power;
    let Some(batt) = need("pmset", &["-g", "batt"]) else {
        return;
    };
    assert_eq!(power::has_battery(), batt.contains("InternalBattery"));
    if batt.contains("'AC Power'") {
        assert_eq!(power::on_ac().unwrap(), Some(true));
    } else if batt.contains("'Battery Power'") {
        assert_eq!(power::on_ac().unwrap(), Some(false));
    }
    if let Some(b) = power::battery().unwrap() {
        // "-InternalBattery-0 (id=...)  87%; discharging; 3:12 remaining"
        let shown: f32 = batt
            .split_whitespace()
            .find_map(|w| w.strip_suffix("%;"))
            .unwrap()
            .parse()
            .unwrap();
        assert!(
            (b.charge.value() - shown).abs() <= 2.0,
            "{} vs {shown}",
            b.charge
        );
    }
}

#[cfg(target_os = "macos")]
#[test]
fn test_live_macos_time_and_sessions_match_the_tools() {
    let tz = host::timezone().unwrap();
    if let Some(offset) = need("date", &["+%z"]) {
        // "+0100"
        let digits: i32 = offset[1..].parse().unwrap();
        let seconds = (digits / 100) * 3600 + (digits % 100) * 60;
        let sign = if offset.starts_with('-') { -1 } else { 1 };
        assert_eq!(tz.utc_offset_seconds, sign * seconds);
    }
    if let Some(name) = need("date", &["+%Z"]) {
        assert_eq!(tz.abbreviation.as_deref(), Some(name.as_str()));
    }
    let _ = host::clock_sync().unwrap();
    if let Some(who) = need("who", &[]) {
        for session in host::sessions().unwrap() {
            assert!(who.contains(&session.user), "{}", session.user);
        }
    }
}

/// `a` and `b` agree to within 2% of the larger plus `slack` bytes: memory
/// and free space move between the two readings (PLAN.md 19.1).
#[allow(dead_code)]
fn close(a: u64, b: u64, slack: u64) -> bool {
    a.abs_diff(b) <= a.max(b) / 50 + slack
}

#[allow(dead_code)]
const MIB: u64 = 1 << 20;

#[cfg(target_os = "linux")]
#[test]
fn test_live_linux_memory_disk_and_uptime_match_the_tools() {
    use sys_lib::{disk, mem};
    if let Some(free) = need("free", &["-b"]) {
        let row = |label: &str| -> Vec<u64> {
            free.lines()
                .find(|l| l.starts_with(label))
                .map(|l| {
                    l.split_whitespace()
                        .skip(1)
                        .filter_map(|v| v.parse().ok())
                        .collect()
                })
                .unwrap_or_default()
        };
        let m = mem::snapshot().unwrap();
        let memrow = row("Mem:");
        assert_eq!(m.host_total.raw(), memrow[0], "MemTotal");
        assert!(
            close(m.host_free.raw(), memrow[5], 16 * MIB),
            "available {} vs {}",
            m.host_free,
            memrow[5]
        );
        assert_eq!(m.swap.total.raw(), row("Swap:")[0], "SwapTotal");
    }
    if let Some(df) = need("df", &["-B1", "--output=size,avail", "/"]) {
        let values: Vec<u64> = df
            .lines()
            .nth(1)
            .unwrap()
            .split_whitespace()
            .filter_map(|v| v.parse().ok())
            .collect();
        let s = disk::space("/").unwrap();
        assert_eq!(s.total.raw(), values[0], "df size");
        assert!(close(s.available.raw(), values[1], 16 * MIB), "df avail");
    }
    if let Some(online) = need("getconf", &["_NPROCESSORS_ONLN"]) {
        assert_eq!(cpu::online(), number(&online));
    }
    let proc_uptime: f64 = std::fs::read_to_string("/proc/uptime")
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap();
    let up = host::uptime().unwrap().as_secs_f64();
    assert!(
        (up - proc_uptime).abs() < 2.0,
        "uptime {up} vs /proc/uptime {proc_uptime}"
    );
}

#[cfg(target_os = "macos")]
#[test]
fn test_live_macos_memory_disk_load_and_uptime_match_the_tools() {
    use sys_lib::{disk, mem};
    if let Some(n) = need("sysctl", &["-n", "hw.memsize"]) {
        assert_eq!(mem::host_total().unwrap().raw(), n.parse::<u64>().unwrap());
    }
    if let Some(df) = need("df", &["-k", "/"]) {
        let blocks: u64 = df
            .lines()
            .nth(1)
            .unwrap()
            .split_whitespace()
            .nth(1)
            .unwrap()
            .parse()
            .unwrap();
        let s = disk::space("/").unwrap();
        assert!(
            close(s.total.raw(), blocks * 1024, 16 * MIB),
            "{} vs {}",
            s.total,
            blocks * 1024
        );
    }
    if let Some(n) = need("sysctl", &["-n", "hw.activecpu"]) {
        assert_eq!(cpu::online(), number(&n));
    }
    if let Some(l) = need("sysctl", &["-n", "vm.loadavg"]) {
        let one: f32 = l
            .trim_matches(|c| c == '{' || c == '}' || c == ' ')
            .split_whitespace()
            .next()
            .unwrap()
            .parse()
            .unwrap();
        let load = cpu::load().unwrap().unwrap();
        assert!((load.one - one).abs() < 1.0, "{} vs {one}", load.one);
    }
    if let Some(b) = need("sysctl", &["-n", "kern.boottime"]) {
        // "{ sec = 1700000000, usec = 123456 } Tue Nov 14 ..."
        let sec: u64 = b
            .split("sec = ")
            .nth(1)
            .unwrap()
            .split(',')
            .next()
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        let boot = host::boot_time()
            .unwrap()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        assert!(boot.abs_diff(sec) <= 2, "{boot} vs {sec}");
    }
}

/// Every value of `"key" : "value"` in `system_profiler -json` output, in order.
#[cfg(target_os = "macos")]
fn json_strings<'a>(json: &'a str, key: &str) -> Vec<&'a str> {
    let pattern = format!("\"{key}\" : \"");
    json.lines()
        .filter_map(|line| {
            let rest = line.trim().strip_prefix(&pattern)?;
            rest.strip_suffix("\",").or_else(|| rest.strip_suffix('"'))
        })
        .collect()
}

/// `system_profiler`'s "3 GB" or "512 MB" in bytes; `None` for an empty slot.
#[cfg(target_os = "macos")]
fn profiler_size(text: &str) -> Option<u64> {
    let (n, unit) = text.split_once(' ')?;
    let n: u64 = n.parse().ok()?;
    match unit {
        "GB" => Some(n << 30),
        "MB" => Some(n << 20),
        _ => None,
    }
}

/// An Intel Mac publishes its SMBIOS table in the IORegistry; the modules and
/// the Boot ROM version come from it and match `system_profiler`. Apple
/// silicon has no table, and the modules stay `Unsupported`.
#[cfg(target_os = "macos")]
#[test]
fn test_live_macos_modules_and_firmware_match_system_profiler() {
    use sys_lib::{Error, mem};
    let Some(ioreg) = need("ioreg", &["-c", "AppleSMBIOS", "-r", "-d1", "-w0"]) else {
        return;
    };
    let has_table = ioreg.contains("\"SMBIOS\" = <");
    let modules = mem::modules();
    if !has_table {
        assert!(
            matches!(modules, Err(Error::Unsupported { .. })),
            "{modules:?}"
        );
        return;
    }
    assert_eq!(cpu::native_arch(), cpu::Arch::X86_64);
    let modules = modules.expect("the SMBIOS table is published");
    if let Some(json) = need("system_profiler", &["SPMemoryDataType", "-json"]) {
        let sizes: Vec<u64> = json_strings(&json, "dimm_size")
            .into_iter()
            .filter_map(profiler_size)
            .collect();
        let found: Vec<u64> = modules.iter().map(|m| m.size.raw()).collect();
        assert_eq!(found, sizes, "{modules:?}");
        let speeds: Vec<u32> = json_strings(&json, "dimm_speed")
            .into_iter()
            .filter_map(|s| s.strip_suffix(" MHz")?.parse().ok())
            .collect();
        if speeds.len() == modules.len() {
            let found: Vec<u32> = modules.iter().filter_map(|m| m.speed_mts).collect();
            assert_eq!(found, speeds, "{modules:?}");
        }
        eprintln!("modules: {modules:?}");
    }
    let firmware = host::firmware().expect("an Intel Mac's firmware is UEFI");
    if let Some(json) = need("system_profiler", &["SPHardwareDataType", "-json"]) {
        let rom = json_strings(&json, "boot_rom_version");
        let rom = rom
            .first()
            .expect("system_profiler shows the Boot ROM version");
        let version = firmware.version.expect("SMBIOS type 0 has a version");
        // Before 2017 `system_profiler` shortens the version, leaving out
        // ".88Z" and the build date (MBP112.88Z.0138.B17.1602221600).
        assert!(
            version == *rom || version.replace(".88Z", "").starts_with(rom),
            "{version} vs {rom}"
        );
        eprintln!("firmware: {version}, date {:?}", firmware.date);
    }
    let node = tool(
        "ioreg",
        &["-p", "IODeviceTree", "-r", "-d1", "-n", "rom", "-w0"],
    );
    let date = node.as_deref().and_then(|text| {
        let rest = text.split("\"release-date\" = <\"").nth(1)?;
        let date = rest.split('"').next()?;
        let [m, d, y]: [&str; 3] = date.split('/').collect::<Vec<_>>().try_into().ok()?;
        Some(format!("{y}-{m:0>2}-{d:0>2}"))
    });
    if let Some(date) = date {
        assert_eq!(firmware.date, Some(date.as_str()));
    }
}

#[cfg(windows)]
#[test]
fn test_live_windows_memory_disk_and_uptime_match_cim_and_dotnet() {
    use sys_lib::{disk, mem};
    let script = "$cs = Get-CimInstance Win32_ComputerSystem; $os = Get-CimInstance Win32_OperatingSystem; \
        $d = [System.IO.DriveInfo]::new($env:SystemDrive); \
        $cs.TotalPhysicalMemory; $os.FreePhysicalMemory; $d.TotalSize; $d.AvailableFreeSpace; \
        [long]((Get-Date) - $os.LastBootUpTime).TotalMilliseconds";
    let Some(out) = need(
        "powershell",
        &["-NoProfile", "-NonInteractive", "-Command", script],
    ) else {
        return;
    };
    let v: Vec<u64> = out.lines().map(|l| l.trim().parse().unwrap()).collect();
    assert_eq!(v.len(), 5, "{out}");
    let m = mem::snapshot().unwrap();
    assert_eq!(m.host_total.raw(), v[0], "TotalPhysicalMemory");
    assert!(
        close(m.host_free.raw(), v[1] * 1024, 64 * MIB),
        "free {} vs {}",
        m.host_free,
        v[1] * 1024
    );
    let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".to_owned()) + "\\";
    let s = disk::space(&drive).unwrap();
    assert_eq!(s.total.raw(), v[2], "drive size");
    assert!(close(s.available.raw(), v[3], 64 * MIB), "drive available");
    // The boot time from CIM (Windows PowerShell 5.1 has no TickCount64).
    // Fast Startup and sleep can separate the two clocks on a desktop, so
    // the comparison is strict only on CI's virtual machines.
    let up = host::uptime().unwrap().as_millis() as u64;
    if std::env::var_os("CI").is_some() {
        assert!(
            up.abs_diff(v[4]) < 5_000,
            "uptime {up} vs LastBootUpTime {}",
            v[4]
        );
    }
}

/// A PowerShell script's output lines, each a value in order, ending at a fixed
/// last line so an empty value in the middle survives the trim.
#[cfg(windows)]
fn cim_lines(script: &str, want: usize) -> Option<Vec<String>> {
    let out = need(
        "powershell",
        &["-NoProfile", "-NonInteractive", "-Command", script],
    )?;
    let lines: Vec<String> = out.lines().map(|l| l.trim().to_owned()).collect();
    assert_eq!(lines.len(), want, "{out}");
    Some(lines)
}

#[cfg(windows)]
#[test]
fn test_live_windows_identity_and_firmware_match_cim() {
    use sys_lib::{cpu::Arch, virt};
    let script = r#"$cs = Get-CimInstance Win32_ComputerSystem; $b = Get-CimInstance Win32_BIOS;
        $bb = Get-CimInstance Win32_BaseBoard; $o = Get-CimInstance Win32_OperatingSystem;
        $p = @(Get-CimInstance Win32_Processor)[0];
        $e = @(Get-CimInstance Win32_SystemEnclosure)[0];
        "$($cs.Manufacturer)"; "$($cs.Model)"; "$($b.Manufacturer)"; "$($b.SMBIOSBIOSVersion)";
        "$($bb.Manufacturer)"; "$($bb.Product)"; "$($o.ProductType)";
        (Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion').EditionID;
        "$($p.Architecture)"; "$($e.ChassisTypes[0])"; "$($cs.HypervisorPresent)"; "end""#;
    let Some(v) = cim_lines(script, 12) else {
        return;
    };
    // CIM reads the same SMBIOS strings, placeholders included: only a string
    // sys-lib kept is compared.
    if let Some(m) = host::model() {
        assert_eq!(m.name, v[1]);
        if let Some(vendor) = m.vendor {
            assert_eq!(vendor, v[0]);
        }
    }
    let firmware = host::firmware().expect("the firmware type is always known");
    if let Some(vendor) = firmware.vendor {
        assert_eq!(vendor, v[2]);
    }
    if let Some(version) = firmware.version {
        assert_eq!(version, v[3]);
    }
    if let Some(b) = host::board() {
        if let Some(vendor) = b.vendor {
            assert_eq!(vendor, v[4]);
        }
        if let Some(name) = b.name {
            assert_eq!(name, v[5]);
        }
    }
    assert_eq!(os::is_server_edition(), Some(v[6] != "1"));
    assert_eq!(os::edition(), Some(v[7].as_str()));
    let native = match v[8].as_str() {
        "9" => Arch::X86_64,
        "12" => Arch::Aarch64,
        "0" => Arch::X86,
        other => panic!("Win32_Processor.Architecture {other}"),
    };
    assert_eq!(cpu::native_arch(), native);

    // A host with Hyper-V, WSL 2, or VBS has a hypervisor underneath and is not
    // a VM (E-84); a machine without one cannot be a VM at all.
    let names_a_vm = ["Virtual Machine", "VMware", "VirtualBox", "QEMU", "KVM"]
        .iter()
        .any(|n| v[0].contains(n) || v[1].contains(n));
    if names_a_vm {
        assert!(virt::is_vm(), "{} {}", v[0], v[1]);
    }
    if v[10].eq_ignore_ascii_case("false") {
        assert!(!virt::is_vm());
    }
    if virt::is_vm() {
        assert_eq!(os::form_factor(), os::FormFactor::Unknown);
        assert!(!virt::detect().evidence.is_empty());
    } else if v[9] == "3" {
        assert!(os::is_desktop(), "{:?}", os::detect_form_factor());
    }
}

#[cfg(windows)]
#[test]
fn test_live_windows_topology_and_modules_match_cim() {
    use sys_lib::{cpu::CacheKind, mem};
    let script = r#"$p = @(Get-CimInstance Win32_Processor);
        $m = @(Get-CimInstance Win32_PhysicalMemory);
        $p.Count; ($p | Measure-Object NumberOfCores -Sum).Sum;
        ($p | Measure-Object L3CacheSize -Sum).Sum;
        $m.Count; [long]($m | Measure-Object Capacity -Sum).Sum; "end""#;
    let Some(v) = cim_lines(script, 6) else {
        return;
    };
    let t = cpu::topology();
    assert_eq!(t.packages.len(), number(&v[0]));
    assert_eq!(t.cores.len(), number(&v[1]));
    let logical: usize = t.cores.iter().map(|c| c.logical.len()).sum();
    assert_eq!(logical, cpu::logical());
    assert!(t.packages.iter().all(|p| !p.cores.is_empty()));
    let first = cpu::caches().first().expect("every CPU reports a cache");
    assert_eq!(first.level, 1);
    assert_ne!(cpu::cache_line(), 0);
    // Hypervisors under CI report what they like for this class.
    if std::env::var_os("CI").is_none() {
        let l3: u64 = cpu::caches()
            .iter()
            .filter(|c| c.level == 3 && c.kind == CacheKind::Unified)
            .map(|c| c.size.raw())
            .sum();
        let cim = v[2].parse::<u64>().unwrap() * 1024;
        if cim != 0 {
            assert_eq!(l3, cim, "level 3 cache");
        }
    }
    let modules = mem::modules().unwrap();
    assert_eq!(modules.len(), number(&v[3]));
    let total: u64 = modules.iter().map(|m| m.size.raw()).sum();
    assert_eq!(total, v[4].parse::<u64>().unwrap(), "installed memory");
}

#[cfg(windows)]
#[test]
fn test_live_windows_disks_match_cim() {
    use sys_lib::disk::{self, DiskKind};
    let script = r#"$d = $env:SystemDrive.TrimEnd(':');
        "$((Get-Partition -DriveLetter $d | Get-Disk | Get-PhysicalDisk).MediaType)"; "end""#;
    let Some(v) = cim_lines(script, 2) else {
        return;
    };
    let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".to_owned());
    let root = format!("{drive}\\");
    let windows = disk::of(format!("{root}Windows")).unwrap();
    assert_eq!(windows.mount_point.to_str(), Some(root.as_str()));
    assert!(windows.device.eq_ignore_ascii_case(&drive));
    // The same volume in the list; its free space can change between the two
    // reads while other work writes to the disk.
    assert!(disk::list().unwrap().iter().any(|d| {
        d.mount_point == windows.mount_point
            && d.device == windows.device
            && d.filesystem == windows.filesystem
            && d.kind == windows.kind
    }));
    match v[0].as_str() {
        "SSD" => assert_eq!(windows.kind, DiskKind::Ssd),
        "HDD" => assert_eq!(windows.kind, DiskKind::Hdd),
        _ => {}
    }
    // A junction: the disk of what it leads to, here the same volume.
    let link = std::env::temp_dir().join(format!("sys-lib-live-link-{}", std::process::id()));
    let target = std::env::temp_dir();
    let (link_text, target_text) = (link.display().to_string(), target.display().to_string());
    let made = tool("cmd", &["/c", "mklink", "/J", &link_text, &target_text]).is_some();
    if made {
        let through = disk::of(&link);
        let _ = std::fs::remove_dir(&link);
        assert_eq!(through.unwrap().device, disk::of(&target).unwrap().device);
    }
    assert!(disk::of(format!("{root}definitely-not-here")).is_err_and(|e| e.is_unavailable()));
}

#[cfg(windows)]
#[test]
fn test_live_windows_network_matches_cim() {
    use std::net::IpAddr;

    use sys_lib::net;
    let script = r#"$up = @(Get-NetIPInterface -ConnectionState Connected | ForEach-Object InterfaceIndex | Sort-Object -Unique);
        $s = @(Get-DnsClientServerAddress | Where-Object { $up -contains $_.InterfaceIndex } | ForEach-Object ServerAddresses | Sort-Object -Unique);
        $r = @(Get-NetRoute -DestinationPrefix 0.0.0.0/0 -ErrorAction SilentlyContinue | ForEach-Object ifIndex);
        $r6 = @(Get-NetRoute -DestinationPrefix ::/0 -ErrorAction SilentlyContinue | ForEach-Object ifIndex);
        "$($s -join ' ')"; "$($r -join ' ')"; "$($r6 -join ' ')"; "end""#;
    let Some(v) = cim_lines(script, 4) else {
        return;
    };
    let site_local = "fec0:0:0:ffff::";
    let mut cim: Vec<IpAddr> = v[0]
        .split_whitespace()
        .filter(|s| !s.starts_with(site_local))
        .map(|s| s.split('%').next().unwrap().parse().unwrap())
        .collect();
    cim.sort_unstable();
    cim.dedup();
    let mut ours = net::dns().unwrap().servers;
    ours.sort_unstable();
    assert_eq!(ours, cim, "DNS servers");

    // The IPv4 default routes, or the IPv6 ones on a machine with no IPv4
    // default route (D-058).
    let ids = |line: &str| -> Vec<u32> {
        line.split_whitespace()
            .map(|s| s.parse().unwrap())
            .collect()
    };
    let (v4, v6) = (ids(&v[1]), ids(&v[2]));
    let routes = if v4.is_empty() { v6 } else { v4 };
    match net::primary().unwrap() {
        Some(i) => assert!(routes.contains(&i.index), "{} not in {routes:?}", i.index),
        None => assert!(routes.is_empty(), "{routes:?}"),
    }
}

#[cfg(windows)]
#[test]
fn test_live_windows_zone_locale_power_and_sessions_match_dotnet_and_cim() {
    use sys_lib::power;
    let script = r#"$z = [TimeZoneInfo]::Local;
        $z.Id; [long]$z.GetUtcOffset([DateTime]::UtcNow).TotalSeconds; (Get-Culture).Name;
        @(Get-CimInstance Win32_Battery).Count; "end""#;
    let Some(v) = cim_lines(script, 5) else {
        return;
    };
    let tz = host::timezone().unwrap();
    assert_eq!(tz.windows.as_deref(), Some(v[0].as_str()));
    assert_eq!(
        i64::from(tz.utc_offset_seconds),
        v[1].parse::<i64>().unwrap()
    );
    assert!(tz.iana.is_some(), "{} is in the zone table", v[0]);
    if !v[2].is_empty() {
        assert_eq!(host::locale().map(|l| l.tag), Some(v[2].as_str()));
    }
    assert_eq!(power::has_battery(), number(&v[3]) > 0);
    assert_eq!(host::clock_sync().unwrap(), None);
    // `quser` exits non-zero with nobody logged in, and Home editions lack it.
    if let Some(out) = tool("quser", &[]) {
        let ours = host::sessions().unwrap();
        for line in out.lines().skip(1) {
            let user = line
                .trim_start_matches(['>', ' '])
                .split_whitespace()
                .next();
            let user = user.unwrap();
            assert!(
                ours.iter().any(|s| s.user.eq_ignore_ascii_case(user)),
                "{user} missing from {} sessions",
                ours.len()
            );
        }
    }
}

/// The paging counters a fresh `mem::Sampler` holds, read from its `Debug`
/// output (the cumulative values are not public): swap in and out in bytes,
/// and the major faults.
#[cfg(windows)]
fn sampler_counters(sampler: &sys_lib::mem::Sampler) -> [u64; 3] {
    let text = format!("{sampler:?}");
    let field = |name: &str| -> u64 {
        let start = text
            .find(name)
            .unwrap_or_else(|| panic!("{name} in {text}"))
            + name.len();
        let digits: String = text[start..]
            .trim_start_matches("Some(")
            .chars()
            .take_while(char::is_ascii_digit)
            .collect();
        digits
            .parse()
            .unwrap_or_else(|_| panic!("{name} in {text}"))
    };
    [
        field("swap_in: "),
        field("swap_out: "),
        field("major_faults: "),
    ]
}

/// Checks the layout of `SYSTEM_PERFORMANCE_INFORMATION`, which no header
/// declares (D-049): the cumulative counters behind `mem::Sampler` lie between
/// two readings of Windows' own Memory counters taken just before and just
/// after it. The counters are read through `PerformanceCounter.RawValue`, the
/// same raw values `Win32_PerfRawData_PerfOS_Memory` returns, without the WMI
/// performance adapter, which can stall for minutes on a busy machine. Each
/// value is a 32-bit count, so the comparison is modulo 2^32.
#[cfg(windows)]
#[test]
fn test_live_windows_paging_counters_match_the_memory_counters() {
    use std::{
        io::{BufRead as _, BufReader, Write as _},
        process::Stdio,
        sync::mpsc,
        time::Duration,
    };

    use sys_lib::mem;
    let script = "$c = 'Pages Input/sec', 'Pages Output/sec', 'Page Reads/sec' | \
        ForEach-Object { New-Object System.Diagnostics.PerformanceCounter('Memory', $_) }; \
        $r = { ($c | ForEach-Object { $_.RawValue }) -join ' ' }; \
        [Console]::Out.WriteLine((& $r)); [Console]::Out.Flush(); \
        [void][Console]::In.ReadLine(); \
        [Console]::Out.WriteLine((& $r)); [Console]::Out.Flush()";
    let on_ci = std::env::var_os("CI").is_some();
    let Ok(mut child) = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
    else {
        assert!(!on_ci, "powershell is missing on CI");
        eprintln!("skipped: powershell is not available here");
        return;
    };
    let stdout = child.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            if tx.send(line.unwrap_or_default()).is_err() {
                break;
            }
        }
    });
    let next = || -> Option<[u64; 3]> {
        let line = rx.recv_timeout(Duration::from_secs(120)).ok()?;
        let v: Vec<u64> = line
            .split_whitespace()
            .map(|s| s.parse().unwrap())
            .collect();
        Some(v.try_into().unwrap_or_else(|v| panic!("{v:?}")))
    };
    let Some(before) = next() else {
        let _ = child.kill();
        assert!(!on_ci, "the Memory counters did not answer");
        eprintln!("skipped: the Memory counters did not answer");
        return;
    };
    let sampler = mem::Sampler::new().unwrap();
    child.stdin.as_mut().unwrap().write_all(b"\n").unwrap();
    let after = next().expect("the second reading");
    let _ = child.wait();

    let page = mem::page_size() as u64;
    let [swap_in, swap_out, major] = sampler_counters(&sampler);
    assert_eq!(swap_in % page, 0);
    assert_eq!(swap_out % page, 0);
    let ours = [swap_in / page, swap_out / page, major];
    let names = ["Pages Input/sec", "Pages Output/sec", "Page Reads/sec"];
    for (i, name) in names.iter().enumerate() {
        let wrap = |n: u64| n & u64::from(u32::MAX);
        let since = wrap(ours[i].wrapping_sub(before[i]));
        let window = wrap(after[i].wrapping_sub(before[i]));
        assert!(
            since <= window,
            "{name}: ours {} outside {} to {}",
            ours[i],
            before[i],
            after[i]
        );
    }
}

#[cfg(all(windows, feature = "device-id"))]
#[test]
fn test_live_windows_device_sources_are_read() {
    use sys_lib::device::{self, Anchor, SourceState};
    let r = device::report();
    let state = |anchor| {
        r.sources
            .iter()
            .find(|s| s.anchor == anchor)
            .map(|s| s.state)
    };
    // Windows always has a MachineGuid, and SMBIOS needs no privilege.
    assert_eq!(state(Anchor::InstallId), Some(SourceState::Present));
    assert!(r.default_basis_available);
    assert!(matches!(
        state(Anchor::PlatformUuid),
        Some(SourceState::Present | SourceState::Placeholder)
    ));
    assert!(device::id("com.example.sys-lib.live").is_ok());
}

#[test]
fn test_live_samplers_measure_real_activity() {
    use std::time::Duration;
    // This process burns 100 ms of CPU time: its sampler sees it. The loop
    // runs until the OS has counted the time, not for 100 ms of wall time: on
    // a loaded machine the thread waits for a core, and Windows counts CPU
    // time in 15.6 ms ticks, so a wall-clock loop can show one tick.
    let used = || process::cpu_time().unwrap().total();
    let mut cpu = process::CpuSampler::new().unwrap();
    let (start, base) = (std::time::Instant::now(), used());
    let mut x = 1u64;
    while used().saturating_sub(base) < Duration::from_millis(100)
        && start.elapsed() < Duration::from_secs(20)
    {
        for _ in 0..10_000 {
            x = x.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        }
    }
    std::hint::black_box(x);
    let u = cpu.sample().unwrap();
    let busy = u.of_one_core / 100.0 * u.interval.as_secs_f32();
    assert!(
        busy >= 0.08,
        "100 ms of CPU time sampled as {busy:.3} s ({:.1}% of a core over {:?})",
        u.of_one_core,
        u.interval
    );
    // Writing and syncing a file shows up as this process's storage writes
    // where the OS counts them per process.
    let before = process::io().ok();
    let path = std::env::temp_dir().join(format!("sys-lib-live-io-{}", std::process::id()));
    std::fs::write(&path, vec![7u8; 4 << 20]).unwrap();
    std::fs::OpenOptions::new()
        .write(true)
        .open(&path)
        .unwrap()
        .sync_all()
        .unwrap();
    let after = process::io().ok();
    let _ = std::fs::remove_file(&path);
    if let (Some(b), Some(a)) = (before, after) {
        assert!((a - b).written.raw() > 0 || !a.storage_only || cfg!(target_os = "macos"));
    }
}

#[test]
fn test_live_counts_are_consistent_everywhere() {
    assert!(cpu::logical() >= 1);
    assert!((1..=cpu::logical()).contains(&cpu::available()));
    assert!((1..=cpu::logical()).contains(&cpu::physical()));
    assert_ne!(cpu::is_64bit(), cpu::is_32bit());
    assert!(!os::name().is_empty() && !os::distro().is_empty() && !os::distro_id().is_empty());
    assert_eq!(process::id(), std::process::id());
}

#[cfg(target_os = "linux")]
#[test]
fn test_live_linux_detection_matches_the_tools() {
    use sys_lib::{cpu, disk, host, net, virt};
    if let Some(offset) = need("date", &["+%z"]) {
        // "+0100" is 3600 seconds east.
        let t = offset.trim();
        let sign = if t.starts_with('-') { -1 } else { 1 };
        let (hours, minutes): (i32, i32) = (t[1..3].parse().unwrap(), t[3..5].parse().unwrap());
        assert_eq!(
            host::timezone().unwrap().utc_offset_seconds,
            sign * (hours * 3600 + minutes * 60)
        );
    }
    if let Some(line) = need("getconf", &["LEVEL1_DCACHE_LINESIZE"])
        && let Ok(line) = line.trim().parse::<usize>()
        && line != 0
    {
        assert_eq!(cpu::cache_line(), line);
    }
    let root = disk::of("/").unwrap();
    assert_eq!(root.mount_point, std::path::Path::new("/"));
    assert!(root.space.is_some());
    // A 32-bit build on a 64-bit kernel (i686 on x86_64) runs on the wider
    // machine, and under qemu-user the machine is the host's (armv7 on
    // x86_64): both count as translated, as WOW64 and Rosetta do.
    let (native, built) = (cpu::native_arch(), cpu::arch());
    assert_ne!(native, cpu::Arch::Other, "built {built:?}");
    assert_eq!(cpu::is_translated(), native != built);
    if let Some(route) = need("ip", &["route", "show", "default"])
        && let Some(dev) = route.split_whitespace().skip_while(|w| *w != "dev").nth(1)
    {
        assert_eq!(
            net::primary().unwrap().map(|i| i.name).as_deref(),
            Some(dev)
        );
    }
    if let Ok(release) = std::fs::read_to_string("/proc/sys/kernel/osrelease") {
        assert_eq!(virt::is_wsl(), release.to_lowercase().contains("microsoft"));
    }
    assert_eq!(
        cpu::topology()
            .cores
            .iter()
            .map(|c| c.logical.len())
            .sum::<usize>(),
        cpu::logical()
    );
}

#[cfg(target_os = "freebsd")]
#[test]
fn test_live_freebsd_matches_sysctl_and_the_tools() {
    use sys_lib::{disk, mem, net};
    let sysctl = |name: &str| need("sysctl", &["-n", name]);
    if let Some(n) = sysctl("hw.ncpu") {
        assert_eq!(cpu::logical(), number(&n));
        assert_eq!(cpu::online(), number(&n));
    }
    if let Some(model) = sysctl("hw.model") {
        assert_eq!(cpu::raw_name(), Some(model.as_str()));
    }
    if let Some(release) = sysctl("kern.osrelease") {
        assert_eq!(os::kernel(), release);
    }
    if let Some(v) = need("freebsd-version", &["-u"]) {
        // The userland version names the release; os-release says the same.
        assert!(
            os::name().contains(v.split("-p").next().unwrap()),
            "{} vs {v}",
            os::name()
        );
    }
    assert_eq!(os::distro_id(), "freebsd");
    assert_eq!(os::kind(), os::Kind::FreeBsd);
    if let Some(n) = sysctl("hw.physmem") {
        assert_eq!(mem::host_total().unwrap().raw(), n.parse::<u64>().unwrap());
    }
    if let Some(df) = need("df", &["-k", "/"]) {
        let blocks: u64 = df
            .lines()
            .nth(1)
            .unwrap()
            .split_whitespace()
            .nth(1)
            .unwrap()
            .parse()
            .unwrap();
        let s = disk::space("/").unwrap();
        assert!(
            close(s.total.raw(), blocks * 1024, 16 * MIB),
            "{} vs {}",
            s.total,
            blocks * 1024
        );
    }
    if let Some(b) = sysctl("kern.boottime") {
        // "{ sec = 1700000000, usec = 123456 } Tue Nov 14 ..."
        let sec: u64 = b
            .split("sec = ")
            .nth(1)
            .unwrap()
            .split(',')
            .next()
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        let boot = host::boot_time()
            .unwrap()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        assert!(boot.abs_diff(sec) <= 2, "{boot} vs {sec}");
    }
    // `route -n get default` names the default route's interface.
    if let Some(route) = tool("route", &["-n", "get", "default"]) {
        let name = route
            .lines()
            .find_map(|l| l.trim().strip_prefix("interface:"))
            .map(str::trim);
        if let Some(name) = name {
            let primary = net::primary().unwrap();
            assert_eq!(primary.map(|i| i.name.clone()).as_deref(), Some(name));
        }
    }
}
