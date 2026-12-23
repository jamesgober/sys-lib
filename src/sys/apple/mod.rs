//! macOS and iOS: sysctl, Mach, libproc, CoreFoundation, and (macOS only) IOKit.
//!
//! The live readings (0.4) are split by area: `mem`, `cpu`, `disk`, `net`,
//! `process` (this process), and `host`; the detection and identity readings
//! (0.5) add `detect`, `topology`, `power`, and `device`. `iokit` holds the
//! CoreFoundation and IOKit wrappers they share. This file keeps the static
//! facts, the process guard's needs, and the helpers the areas share: sysctl
//! reads, errno mapping, byte readers, and the Mach send-right wrapper.

mod cpu;
mod detect;
#[cfg(feature = "device-id")]
mod device;
mod disk;
mod ffi;
mod host;
#[cfg(target_os = "macos")]
mod iokit;
mod mem;
mod net;
mod power;
mod process;
mod report;
mod topology;

use std::{
    ffi::{CStr, c_char, c_int, c_uint, c_void},
    mem::MaybeUninit,
    sync::{
        OnceLock,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};
#[cfg(feature = "guard")]
use std::{fs::OpenOptions, path::Path};

#[cfg(feature = "device-id")]
pub(crate) use self::device::*;
pub(crate) use self::{
    cpu::*, detect::*, disk::*, host::*, mem::*, net::*, power::*, process::*, report::*,
    topology::*,
};
use crate::{
    Error, Result,
    cpu::Vendor,
    os::Source,
    process::User,
    sys::{CpuIdentity, OsFacts},
};
#[cfg(feature = "guard")]
use crate::{process::Limit, sys::FsKind};

// ---------------------------------------------------------------------------
// Helpers shared by the readings
// ---------------------------------------------------------------------------

/// `Unsupported` on this platform (iOS lacks libproc, IOKit, and `getfsstat`;
/// Apple silicon has no SMBIOS table, so no memory modules).
fn unsupported(what: &'static str) -> Error {
    Error::Unsupported {
        what,
        platform: crate::os::kind().name(),
    }
}

/// The error for a failed BSD call: `NotFound` and `PermissionDenied` where
/// `errno` says so, else `Os` with the code.
fn os_error(what: &'static str, call: &'static str, code: i32) -> Error {
    match code {
        ffi::ENOENT => Error::NotFound { what, source: call },
        ffi::EPERM | ffi::EACCES => Error::PermissionDenied {
            what,
            hint: "run outside the sandbox that refuses it, or treat the value as unknown",
        },
        _ => Error::Os { what, call, code },
    }
}

/// The error for a failed Mach or IOKit call (`kern_return_t`).
fn kern_error(what: &'static str, call: &'static str, code: ffi::KernReturn) -> Error {
    Error::Os { what, call, code }
}

/// Why a sysctl gave no value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SysctlError {
    /// The call failed with this `errno`.
    Errno(i32),
    /// The call answered with this many bytes, not the size expected.
    Size(usize),
}

impl SysctlError {
    /// The public error, naming the sysctl.
    fn into_error(self, what: &'static str, name: &'static CStr) -> Error {
        let source = name.to_str().unwrap_or("sysctl");
        match self {
            SysctlError::Errno(code) => os_error(what, source, code),
            SysctlError::Size(_) => Error::Malformed {
                what,
                source,
                line: None,
            },
        }
    }
}

/// A plain C struct a sysctl may fill: integers and arrays of them only, so
/// every byte pattern is a valid value.
///
/// # Safety
///
/// Every bit pattern of `size_of::<Self>()` bytes must be a valid `Self`.
unsafe trait Plain: Default {}

// SAFETY: `timeval` is two integers (and tail padding).
unsafe impl Plain for ffi::Timeval {}
// SAFETY: `xsw_usage` is five integers.
unsafe impl Plain for ffi::XswUsage {}

/// A sysctl that answers with exactly one `T`.
fn sysctl_value<T: Plain>(name: &CStr) -> core::result::Result<T, SysctlError> {
    let mut value = T::default();
    let mut len = core::mem::size_of::<T>();
    // SAFETY: `name` is NUL-terminated; `value` is `len` writable bytes, the
    // call writes at most `len`, and `Plain` makes any bytes it writes a valid
    // `T`.
    let rc = unsafe {
        ffi::sysctlbyname(
            name.as_ptr(),
            (&raw mut value).cast::<c_void>(),
            &raw mut len,
            std::ptr::null_mut(),
            0,
        )
    };
    if rc != 0 {
        return Err(SysctlError::Errno(last_errno()));
    }
    if len != core::mem::size_of::<T>() {
        return Err(SysctlError::Size(len));
    }
    Ok(value)
}

/// A sysctl named by number that answers with exactly one `T`: the same
/// value as by name, without the kernel looking the name up first.
fn sysctl_mib_value<T: Plain, const N: usize>(
    mut mib: [c_int; N],
) -> core::result::Result<T, SysctlError> {
    let mut value = T::default();
    let mut len = core::mem::size_of::<T>();
    // SAFETY: `mib` is `N` integers the call only reads; `value` is `len`
    // writable bytes, the call writes at most `len`, and `Plain` makes any
    // bytes it writes a valid `T`.
    let rc = unsafe {
        ffi::sysctl(
            mib.as_mut_ptr(),
            N as c_uint,
            (&raw mut value).cast::<c_void>(),
            &raw mut len,
            std::ptr::null_mut(),
            0,
        )
    };
    if rc != 0 {
        return Err(SysctlError::Errno(last_errno()));
    }
    if len != core::mem::size_of::<T>() {
        return Err(SysctlError::Size(len));
    }
    Ok(value)
}

/// An integer sysctl of 4 or 8 bytes (`int`, `unsigned`, `quad`).
fn sysctl_int(name: &CStr) -> core::result::Result<u64, SysctlError> {
    let mut buf = [0u8; 8];
    let mut len = buf.len();
    // SAFETY: as in `sysctl_value`, with an 8-byte buffer.
    let rc = unsafe {
        ffi::sysctlbyname(
            name.as_ptr(),
            buf.as_mut_ptr().cast::<c_void>(),
            &raw mut len,
            std::ptr::null_mut(),
            0,
        )
    };
    if rc != 0 {
        return Err(SysctlError::Errno(last_errno()));
    }
    match len {
        4 => Ok(u64::from(u32::from_ne_bytes([
            buf[0], buf[1], buf[2], buf[3],
        ]))),
        8 => Ok(u64::from_ne_bytes(buf)),
        n => Err(SysctlError::Size(n)),
    }
}

/// `N` bytes of `data` at `at`, when they are all there.
fn bytes_at<const N: usize>(data: &[u8], at: usize) -> Option<[u8; N]> {
    data.get(at..at.checked_add(N)?)?.try_into().ok()
}

fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    bytes_at(data, at).map(u16::from_ne_bytes)
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    bytes_at(data, at).map(u32::from_ne_bytes)
}

fn i32_at(data: &[u8], at: usize) -> Option<i32> {
    bytes_at(data, at).map(i32::from_ne_bytes)
}

fn u64_at(data: &[u8], at: usize) -> Option<u64> {
    bytes_at(data, at).map(u64::from_ne_bytes)
}

/// The bytes of a fixed C character array up to its first NUL.
fn c_array_bytes(chars: &[c_char]) -> Vec<u8> {
    chars
        .iter()
        .take_while(|&&c| c != 0)
        .map(|&c| c.cast_unsigned())
        .collect()
}

/// A `timeval` as a duration; a negative or out-of-range field counts as zero.
fn timeval_duration(tv: ffi::Timeval) -> Duration {
    let usec = u32::try_from(tv.usec).unwrap_or(0).min(999_999);
    Duration::new(u64::try_from(tv.sec).unwrap_or(0), usec * 1_000)
}

/// This process's id as a `pid_t`.
#[cfg(target_os = "macos")]
fn own_pid() -> i32 {
    std::process::id().cast_signed()
}

/// A send right to a Mach port this code holds one user reference to,
/// returned on drop. Ports are never cached: a cached name would not survive
/// `fork`.
struct SendRight(ffi::MachPort);

impl SendRight {
    /// Takes a send right.
    ///
    /// # Safety
    ///
    /// This code holds one user reference to `port`, which nothing else
    /// returns.
    unsafe fn from_raw(port: ffi::MachPort) -> SendRight {
        SendRight(port)
    }

    /// The host's name port, fetched once per process: each
    /// `mach_host_self` is a trap and adds a user reference that would have
    /// to be returned with another. The name is fetched again in a child
    /// after `fork`, whose port names are its own. Two threads racing here
    /// each add a reference to the same name, which this process keeps.
    fn host(what: &'static str) -> Result<HostPort> {
        static CACHED: AtomicU64 = AtomicU64::new(0);
        let pid = std::process::id();
        let cached = CACHED.load(Ordering::Relaxed);
        if cached != 0 && (cached >> 32) as u32 == pid {
            return Ok(HostPort(cached as u32));
        }
        match ffi::mach_host_self() {
            0 => Err(kern_error(what, "mach_host_self", 0)),
            port => {
                CACHED.store((u64::from(pid) << 32) | u64::from(port), Ordering::Relaxed);
                Ok(HostPort(port))
            }
        }
    }
}

/// The host's name port, held for the life of the process (never returned).
#[derive(Clone, Copy)]
struct HostPort(ffi::MachPort);

impl Drop for SendRight {
    fn drop(&mut self) {
        // SAFETY: this value owns one user reference to the right; returning
        // it once is correct.
        unsafe { ffi::mach_port_deallocate(ffi::mach_task_self_, self.0) };
    }
}

/// One resource limit.
fn rlimit(resource: core::ffi::c_int, what: &'static str) -> Result<ffi::Rlimit> {
    let mut lim = ffi::Rlimit::default();
    // SAFETY: `lim` is a writable `rlimit`.
    let rc = unsafe { ffi::getrlimit(resource, &raw mut lim) };
    if rc != 0 {
        return Err(os_error(what, "getrlimit", last_errno()));
    }
    Ok(lim)
}

// ---------------------------------------------------------------------------
// Static facts
// ---------------------------------------------------------------------------

/// A string sysctl, bounded to 1 KiB.
fn sysctl_string(name: &CStr) -> Option<String> {
    let mut buf = [0u8; 1024];
    let mut len = buf.len();
    // SAFETY: `name` is NUL-terminated; `buf` is `len` writable bytes and the
    // call writes at most `len`, updating it with the length used.
    let rc = unsafe {
        ffi::sysctlbyname(
            name.as_ptr(),
            buf.as_mut_ptr().cast::<c_void>(),
            &raw mut len,
            std::ptr::null_mut(),
            0,
        )
    };
    if rc != 0 {
        return None;
    }
    let bytes = &buf[..len.min(buf.len())];
    let bytes = bytes.split(|&b| b == 0).next().unwrap_or(bytes);
    let text = crate::parse::lossy(crate::parse::trim(bytes), 1024);
    (!text.is_empty()).then_some(text)
}

/// An integer sysctl of 4 or 8 bytes, or `None`.
fn sysctl_u64(name: &CStr) -> Option<u64> {
    sysctl_int(name).ok()
}

/// The marketing name of a macOS major version, for the ones released.
fn codename(major: u32) -> Option<&'static str> {
    Some(match major {
        11 => "Big Sur",
        12 => "Monterey",
        13 => "Ventura",
        14 => "Sonoma",
        15 => "Sequoia",
        26 => "Tahoe",
        _ => return None,
    })
}

/// "macOS 15.6 Sequoia": the family, the version, and the codename when one
/// is known. A major with no known codename is named without one (E-52).
fn os_name(family: &str, version: Option<&str>, codename: Option<&str>) -> String {
    match (version, codename) {
        (Some(v), Some(c)) => format!("{family} {v} {c}"),
        (Some(v), None) => format!("{family} {v}"),
        (None, _) => family.to_owned(),
    }
}

pub(crate) fn os() -> OsFacts {
    let version = sysctl_string(c"kern.osproductversion");
    let kernel = sysctl_string(c"kern.osrelease").unwrap_or_default();
    let (family, id) = if cfg!(target_os = "ios") {
        ("iOS", "ios")
    } else {
        ("macOS", "macos")
    };
    let release_name = version
        .as_deref()
        .and_then(crate::parse::version::parse)
        .and_then(|p| codename(p.0))
        .filter(|_| cfg!(target_os = "macos"));
    let name = os_name(family, version.as_deref(), release_name);
    OsFacts {
        name,
        version,
        kernel,
        distro: family.to_owned(),
        distro_id: id.to_owned(),
        release: None,
        edition: None,
        codename: release_name.map(str::to_owned),
        name_source: Source::Sysctl,
    }
}

fn cpu_count(name: &CStr) -> Option<usize> {
    sysctl_u64(name)
        .and_then(|n| usize::try_from(n).ok())
        .filter(|&n| n > 0)
}

/// `host_info(HOST_BASIC_INFO)`, read once: the call the kernel's
/// `hw.logicalcpu_max` and `hw.physicalcpu_max` sysctls answer from, so one
/// call gives both, without the kernel looking two names up.
fn host_basic_info() -> Option<ffi::HostBasicInfo> {
    static INFO: OnceLock<Option<ffi::HostBasicInfo>> = OnceLock::new();
    *INFO.get_or_init(|| {
        let host = SendRight::host("CPU counts").ok()?;
        let mut info = ffi::HostBasicInfo::default();
        let mut count = ffi::HOST_BASIC_INFO_COUNT;
        // SAFETY: `info` is `count` `integer_t` units of writable memory; the
        // kernel writes at most that many and updates `count`.
        let kr = unsafe {
            ffi::host_info(
                host.0,
                ffi::HOST_BASIC_INFO,
                (&raw mut info).cast::<c_int>(),
                &raw mut count,
            )
        };
        (kr == ffi::KERN_SUCCESS && count == ffi::HOST_BASIC_INFO_COUNT).then_some(info)
    })
}

/// A count from the basic host information, when it is positive.
fn basic_count(field: fn(&ffi::HostBasicInfo) -> c_int) -> Option<usize> {
    host_basic_info()
        .and_then(|info| usize::try_from(field(&info)).ok())
        .filter(|&n| n > 0)
}

pub(crate) fn cpu_logical() -> Option<usize> {
    basic_count(|info| info.logical_cpu_max)
        .or_else(|| cpu_count(c"hw.logicalcpu_max"))
        .or_else(|| cpu_count(c"hw.ncpu"))
}

pub(crate) fn cpu_counts() -> (Option<usize>, Option<usize>) {
    (cpu_cores(), packages())
}

/// The physical cores alone, for the first `cpu::physical()`.
pub(crate) fn cpu_cores() -> Option<usize> {
    basic_count(|info| info.physical_cpu_max).or_else(|| cpu_count(c"hw.physicalcpu_max"))
}

/// `hw.packages`. An arm64 kernel sets it to 1 at boot, whatever the chip
/// (XNU's `sysctl_mib_init`), so it is not read there.
fn packages() -> Option<usize> {
    if cfg!(target_arch = "aarch64") {
        Some(1)
    } else {
        cpu_count(c"hw.packages")
    }
}

pub(crate) fn cpu_identity() -> CpuIdentity {
    let vendor = match sysctl_string(c"machdep.cpu.vendor").as_deref() {
        Some("GenuineIntel") => Vendor::Intel,
        Some("AuthenticAMD") => Vendor::Amd,
        _ if cfg!(target_arch = "aarch64") => Vendor::Apple,
        _ => Vendor::Unknown,
    };
    CpuIdentity {
        raw_name: sysctl_string(c"machdep.cpu.brand_string"),
        name: None,
        vendor,
    }
}

pub(crate) fn cpu_available(logical: usize) -> usize {
    // macOS has no affinity API; `hw.activecpu` is what the scheduler uses.
    sysctl_u64(c"hw.activecpu")
        .and_then(|n| usize::try_from(n).ok())
        .filter(|&n| n > 0)
        .unwrap_or(logical)
}

/// Every supported Apple platform is 64-bit.
pub(crate) fn processor_is_64bit() -> bool {
    true
}

pub(crate) fn host_name() -> Result<String> {
    let mut buf = [0 as c_char; 256];
    // SAFETY: `buf` is 256 writable bytes; the call writes at most that many.
    let rc = unsafe { ffi::gethostname(buf.as_mut_ptr(), buf.len()) };
    if rc != 0 {
        return Err(Error::Os {
            what: "host name",
            call: "gethostname",
            code: last_errno(),
        });
    }
    // The name is NUL-terminated unless it was truncated; stop at the buffer either way.
    let bytes: Vec<u8> = buf
        .iter()
        .take_while(|&&c| c != 0)
        .map(|&c| c.cast_unsigned())
        .collect();
    Ok(crate::parse::lossy(&bytes, 255))
}

pub(crate) fn user() -> Result<User> {
    let uid = ffi::geteuid();
    Ok(User {
        name: user_name(uid)?,
        id: Some(uid),
        is_admin: uid == 0,
    })
}

pub(crate) fn is_elevated() -> Result<bool> {
    Ok(ffi::geteuid() == 0)
}

fn user_name(uid: u32) -> Result<String> {
    let name = passwd_field(uid, "user name", |p| p.name)?
        .map(|b| crate::parse::lossy(&b, 256))
        .unwrap_or_default();
    Ok(if name.is_empty() {
        uid.to_string()
    } else {
        name
    })
}

/// The home directory in the account database for `uid`, not `$HOME`, so it
/// does not change with the environment; `None` without an entry.
#[cfg(feature = "guard")]
pub(crate) fn home_dir(uid: u32) -> Option<std::path::PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    let dir = passwd_field(uid, "home directory", |p| p.dir).ok()??;
    (!dir.is_empty()).then(|| std::ffi::OsString::from_vec(dir).into())
}

/// One field of `uid`'s account entry through `getpwuid_r`, growing the buffer
/// on `ERANGE` up to 64 KiB; `None` without an entry or with a null field.
fn passwd_field(
    uid: u32,
    what: &'static str,
    pick: fn(&ffi::Passwd) -> *mut c_char,
) -> Result<Option<Vec<u8>>> {
    let mut size = 1024;
    loop {
        let mut buf = vec![0 as c_char; size];
        let mut pwd = MaybeUninit::<ffi::Passwd>::zeroed();
        let mut result: *mut ffi::Passwd = std::ptr::null_mut();
        // SAFETY: every pointer is valid for the call: `pwd` and `result` are
        // writable locals and `buf` is `size` writable bytes.
        let rc = unsafe {
            ffi::getpwuid_r(
                uid,
                pwd.as_mut_ptr(),
                buf.as_mut_ptr(),
                buf.len(),
                &raw mut result,
            )
        };
        if rc == ffi::ERANGE && size < 64 << 10 {
            size *= 2;
            continue;
        }
        if rc != 0 {
            return Err(Error::Os {
                what,
                call: "getpwuid_r",
                code: rc,
            });
        }
        if result.is_null() {
            return Ok(None);
        }
        // SAFETY: on success with a non-null result, `result` points to `pwd`,
        // which the call initialised.
        let ptr = pick(unsafe { &*result });
        if ptr.is_null() {
            return Ok(None);
        }
        // SAFETY: the field points into `buf`, NUL-terminated, and `buf` is
        // alive for this statement.
        let bytes = unsafe { CStr::from_ptr(ptr) }.to_bytes().to_vec();
        return Ok(Some(bytes));
    }
}

fn last_errno() -> i32 {
    std::io::Error::last_os_error().raw_os_error().unwrap_or(0)
}

// ---------------------------------------------------------------------------
// The process guard's needs
// ---------------------------------------------------------------------------

#[cfg(feature = "guard")]
pub(crate) fn effective_uid() -> Option<u32> {
    Some(ffi::geteuid())
}

#[cfg(feature = "guard")]
pub(crate) fn swap_umask(mask: u32) -> Option<u32> {
    // `mode_t` is 16 bits here; the mask fits.
    Some(u32::from(ffi::umask((mask & 0o777) as ffi::Mode)))
}

#[cfg(feature = "guard")]
fn get_nofile() -> Result<ffi::Rlimit> {
    rlimit(ffi::RLIMIT_NOFILE, "open-file limit")
}

#[cfg(feature = "guard")]
pub(crate) fn open_files_limit() -> Result<Limit> {
    let lim = get_nofile()?;
    let value = |v: u64| (v < ffi::RLIM_INFINITY).then_some(v);
    Ok(Limit {
        soft: value(lim.cur),
        hard: value(lim.max),
    })
}

#[cfg(feature = "guard")]
pub(crate) fn set_open_files_soft(n: u64) -> Result<()> {
    let mut lim = get_nofile()?;
    lim.cur = n.min(lim.max);
    // SAFETY: `lim` is a valid `rlimit`; the soft value is at most the hard one.
    let rc = unsafe { ffi::setrlimit(ffi::RLIMIT_NOFILE, &raw const lim) };
    if rc != 0 {
        return Err(Error::Os {
            what: "open-file limit",
            call: "setrlimit",
            code: last_errno(),
        });
    }
    Ok(())
}

/// `setrlimit` above `kern.maxfilesperproc` fails with `EINVAL` (E-66).
#[cfg(feature = "guard")]
pub(crate) fn open_files_ceiling() -> Option<u64> {
    sysctl_u64(c"kern.maxfilesperproc")
}

/// The thread count for the guard's check: `threads`, or `None` where it is
/// unavailable (iOS).
#[cfg(feature = "guard")]
pub(crate) fn thread_count() -> Option<usize> {
    threads().ok()
}

#[cfg(feature = "guard")]
pub(crate) fn lock_open_options(options: &mut OpenOptions) {
    use std::os::unix::fs::OpenOptionsExt;
    options.mode(0o600).custom_flags(ffi::O_NOFOLLOW);
}

#[cfg(feature = "guard")]
pub(crate) fn filesystem(path: &Path) -> Option<FsKind> {
    use std::os::unix::ffi::OsStrExt;
    let c_path = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut buf = MaybeUninit::<ffi::Statfs>::zeroed();
    // SAFETY: `c_path` is NUL-terminated and `buf` is a writable `statfs`.
    let rc = unsafe { ffi::statfs(c_path.as_ptr(), buf.as_mut_ptr()) };
    if rc != 0 {
        return None;
    }
    // SAFETY: `statfs` succeeded, so it initialised `buf`.
    let st = unsafe { buf.assume_init() };
    let name_bytes: Vec<u8> = st
        .fstypename
        .iter()
        .take_while(|&&c| c != 0)
        .map(|&c| c.cast_unsigned())
        .collect();
    let name = match name_bytes.as_slice() {
        b"apfs" => "apfs",
        b"hfs" => "hfs",
        b"msdos" => "msdos",
        b"exfat" => "exfat",
        b"nfs" => "nfs",
        b"smbfs" => "smbfs",
        b"afpfs" => "afpfs",
        b"webdav" => "webdav",
        b"macfuse" | b"osxfuse" => "macfuse",
        b"devfs" => "devfs",
        _ => "other",
    };
    Some(FsKind {
        name,
        network: st.flags & ffi::MNT_LOCAL == 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sys_apple_sysctls_answer() {
        assert!(sysctl_string(c"kern.osrelease").is_some());
        assert!(sysctl_u64(c"hw.logicalcpu_max").is_some_and(|n| n > 0));
        assert_eq!(sysctl_string(c"no.such.sysctl"), None);
        assert_eq!(codename(15), Some("Sequoia"));
        assert_eq!(codename(99), None);
        assert_eq!(user_name(0).unwrap(), "root");
    }

    /// The basic host information gives what the sysctls give, and an arm64
    /// kernel's `hw.packages` is the 1 assumed.
    #[test]
    fn test_sys_apple_cpu_counts_match_the_sysctls() {
        assert!(host_basic_info().is_some());
        assert_eq!(cpu_logical(), cpu_count(c"hw.logicalcpu_max"));
        let (physical, packages) = cpu_counts();
        assert_eq!(physical, cpu_count(c"hw.physicalcpu_max"));
        assert_eq!(packages, cpu_count(c"hw.packages"));
    }

    /// E-52: a future major with no known codename, and the jump from 15 to
    /// 26: the version is parsed, and the name has no codename where none is
    /// known.
    #[test]
    fn test_sys_apple_future_major_named_without_codename() {
        let named = |v: &str| {
            let major = crate::parse::version::parse(v).map(|p| p.0);
            (major, os_name("macOS", Some(v), major.and_then(codename)))
        };
        assert_eq!(
            named("15.7.1"),
            (Some(15), "macOS 15.7.1 Sequoia".to_owned())
        );
        assert_eq!(named("26.1"), (Some(26), "macOS 26.1 Tahoe".to_owned()));
        assert_eq!(named("27.0"), (Some(27), "macOS 27.0".to_owned()));
        assert!((16..26).all(|major| codename(major).is_none()));
        assert_eq!(os_name("macOS", None, None), "macOS");
    }
}
