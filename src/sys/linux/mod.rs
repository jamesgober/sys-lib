//! Linux and Android: files under `/proc` and `/sys` first (through
//! `crate::linux`), and a short list of libc calls where no file carries the
//! value.

mod detect;
mod ffi;
mod live;
mod report;

use std::{
    ffi::{CStr, c_char},
    mem::MaybeUninit,
};
#[cfg(feature = "guard")]
use std::{fs::OpenOptions, path::Path};

pub(crate) use detect::*;
pub(crate) use live::*;
pub(crate) use report::*;

use crate::{
    Error, Result,
    linux::{self as tree, Root},
    process::User,
    sys::{CpuIdentity, OsFacts},
};
#[cfg(feature = "guard")]
use crate::{process::Limit, sys::FsKind};

const ROOT: Root = Root::system();

pub(crate) fn os() -> OsFacts {
    #[cfg_attr(not(target_os = "android"), allow(unused_mut))]
    let mut facts = tree::os::read_with_kernel(&ROOT, kernel_release());
    #[cfg(target_os = "android")]
    android(&mut facts);
    facts
}

/// The kernel release from `uname`: the same text as
/// `/proc/sys/kernel/osrelease` for a fraction of the cost.
fn kernel_release() -> Option<String> {
    uname_text(|u| &u.release)
}

/// One `uname` field as text.
fn uname_text(pick: fn(&ffi::Utsname) -> &[c_char; 65]) -> Option<String> {
    let mut u = std::mem::MaybeUninit::<ffi::Utsname>::zeroed();
    // SAFETY: `u` is a writable `struct utsname`.
    if unsafe { ffi::uname(u.as_mut_ptr()) } != 0 {
        return None;
    }
    // SAFETY: `uname` succeeded, so it filled the structure; zeroed memory is
    // a valid `Utsname` in any case (arrays of `c_char`).
    let u = unsafe { u.assume_init() };
    let bytes: Vec<u8> = pick(&u)
        .iter()
        .take_while(|&&c| c != 0)
        // `c_char` is `u8` on aarch64 and `i8` on x86_64.
        .map(|&c| u8::from_ne_bytes(c.to_ne_bytes()))
        .collect();
    Some(crate::parse::lossy(&bytes, 64)).filter(|k| !k.is_empty())
}

/// A system property, when it is set.
#[cfg(target_os = "android")]
pub(super) fn property(name: &CStr) -> Option<String> {
    let mut buf = [0 as c_char; ffi::PROP_VALUE_MAX];
    // SAFETY: the name is NUL-terminated and `buf` has the PROP_VALUE_MAX
    // bytes the call may write, NUL included.
    let len = unsafe { ffi::__system_property_get(name.as_ptr(), buf.as_mut_ptr()) };
    (len > 0)
        .then(|| {
            let bytes: Vec<u8> = buf
                .iter()
                .take_while(|&&c| c != 0)
                // `c_char` is `u8` on aarch64 Android and `i8` on x86_64.
                .map(|&c| u8::from_ne_bytes(c.to_ne_bytes()))
                .collect();
            crate::parse::lossy(&bytes, 64)
        })
        .filter(|v| !v.is_empty())
}

/// Android has no os-release: the release comes from a system property.
#[cfg(target_os = "android")]
fn android(facts: &mut OsFacts) {
    let version = property(c"ro.build.version.release");
    facts.name = match &version {
        Some(v) => format!("Android {v}"),
        None => "Android".to_owned(),
    };
    facts.version = version;
    facts.distro = "Android".to_owned();
    facts.distro_id = "android".to_owned();
    facts.release = None;
    facts.name_source = crate::os::Source::SystemProperty;
}

/// The present CPUs, read once: `cpu::logical()` and the first
/// `cpu::physical()` both start from them.
fn present_cpus() -> Option<&'static crate::parse::cpu_list::CpuSet> {
    static PRESENT: std::sync::OnceLock<Option<crate::parse::cpu_list::CpuSet>> =
        std::sync::OnceLock::new();
    PRESENT.get_or_init(|| tree::cpu::present(&ROOT)).as_ref()
}

pub(crate) fn cpu_logical() -> Option<usize> {
    present_cpus()
        .map(crate::parse::cpu_list::CpuSet::count)
        .or_else(|| {
            usize::try_from(ffi::sysconf(ffi::SC_NPROCESSORS_CONF))
                .ok()
                .filter(|&n| n > 0)
        })
}

pub(crate) fn cpu_counts() -> (Option<usize>, Option<usize>) {
    tree::cpu::counts_over(&ROOT, present_cpus())
}

/// The physical cores alone: the first `cpu::physical()` does not read the
/// package lists.
pub(crate) fn cpu_cores() -> Option<usize> {
    tree::cpu::cores_over(&ROOT, present_cpus())
}

pub(crate) fn cpu_identity() -> CpuIdentity {
    let i = tree::cpu::identity(&ROOT);
    // The kernel prints CPUID's brand string; where its file has no name
    // (gVisor) or cannot be read, CPUID still has it.
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    let raw_name = i.raw_name.or_else(crate::sys::x86::brand);
    #[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
    let raw_name = i.raw_name;
    CpuIdentity {
        raw_name,
        name: i.arm_name,
        vendor: i.vendor,
    }
}

pub(crate) fn cpu_available(logical: usize) -> usize {
    live::available(logical)
}

/// A 64-bit build runs only on a 64-bit processor. A 32-bit build asks
/// `/proc/cpuinfo` (the x86 `lm` flag, the ARM architecture), then the kernel:
/// a 64-bit kernel, or an ARMv8 one in 32-bit mode, means a 64-bit processor.
pub(crate) fn processor_is_64bit() -> bool {
    if cfg!(target_pointer_width = "64") {
        return true;
    }
    tree::cpu::identity(&ROOT).is_64bit.unwrap_or_else(|| {
        uname_text(|u| &u.machine).is_some_and(|m| m.contains("64") || m.starts_with("armv8"))
    })
}

pub(crate) fn host_name() -> Result<String> {
    tree::host::name(&ROOT)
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

/// The account name for `uid` through `getpwuid_r`, growing the buffer on
/// `ERANGE` up to 64 KiB; a uid without an entry gives its number.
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

// ---------------------------------------------------------------------------
// The process guard's needs
// ---------------------------------------------------------------------------

#[cfg(feature = "guard")]
pub(crate) fn effective_uid() -> Option<u32> {
    Some(ffi::geteuid())
}

#[cfg(feature = "guard")]
pub(crate) fn swap_umask(mask: u32) -> Option<u32> {
    Some(ffi::umask(mask & 0o777))
}

#[cfg(feature = "guard")]
fn get_nofile() -> Result<ffi::Rlimit> {
    let mut lim = ffi::Rlimit::default();
    // SAFETY: `lim` is a writable `rlimit`.
    let rc = unsafe { ffi::getrlimit(ffi::RLIMIT_NOFILE, &raw mut lim) };
    if rc != 0 {
        return Err(last_os_error("open-file limit", "getrlimit"));
    }
    Ok(lim)
}

#[cfg(feature = "guard")]
pub(crate) fn open_files_limit() -> Result<Limit> {
    let lim = get_nofile()?;
    let value = |v: u64| (v != ffi::RLIM_INFINITY).then_some(v);
    Ok(Limit {
        soft: value(lim.cur),
        hard: value(lim.max),
    })
}

#[cfg(feature = "guard")]
pub(crate) fn set_open_files_soft(n: u64) -> Result<()> {
    let mut lim = get_nofile()?;
    lim.cur = n.min(lim.max);
    // SAFETY: `lim` is a valid `rlimit`; raising the soft limit up to the hard
    // limit needs no privilege.
    let rc = unsafe { ffi::setrlimit(ffi::RLIMIT_NOFILE, &raw const lim) };
    if rc != 0 {
        return Err(last_os_error("open-file limit", "setrlimit"));
    }
    Ok(())
}

/// The kernel's per-process ceiling: `setrlimit` above `fs.nr_open` fails.
#[cfg(feature = "guard")]
pub(crate) fn open_files_ceiling() -> Option<u64> {
    ROOT.text("/proc/sys/fs/nr_open")
        .and_then(|t| t.parse().ok())
}

#[cfg(feature = "guard")]
pub(crate) fn thread_count() -> Option<usize> {
    let n = ROOT
        .with("/proc/self/status", "status", "/proc/self/status", |d| {
            crate::parse::proc_status::number(d, b"Threads")
        })
        .ok()??;
    usize::try_from(n).ok()
}

#[cfg(feature = "guard")]
pub(crate) fn lock_open_options(options: &mut OpenOptions) {
    use std::os::unix::fs::OpenOptionsExt;
    options.mode(0o600).custom_flags(ffi::O_NOFOLLOW);
}

/// The filesystem holding `path`, from its `statfs` magic number.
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
    // The magic is a 32-bit value stored in a signed word.
    let kind = fs_kind(st.ftype as u32);
    if kind.name != "other" {
        return Some(kind);
    }
    // A magic with no name: the mount's own type name may still say network
    // (WSL 1's drvfs, E-44).
    let resolved = std::fs::canonicalize(path).ok()?;
    match crate::linux::disk::network_holding(&crate::linux::Root::system(), &resolved) {
        Some(name) => Some(FsKind {
            name,
            network: true,
        }),
        None => Some(kind),
    }
}

#[cfg(feature = "guard")]
fn fs_kind(magic: u32) -> FsKind {
    let (name, network) = match magic {
        0xEF53 => ("ext4", false),
        0x5846_5342 => ("xfs", false),
        0x9123_683E => ("btrfs", false),
        0x0102_1994 => ("tmpfs", false),
        0x794C_7630 => ("overlay", false),
        0x2FC1_2FC1 => ("zfs", false),
        0xF2F5_2010 => ("f2fs", false),
        0x2011_BAB0 => ("exfat", false),
        0x7366_746E => ("ntfs", false),
        0x4D44 => ("vfat", false),
        0x6165_6673 => ("bcachefs", false),
        ffi::NFS_SUPER_MAGIC => ("nfs", true),
        ffi::SMB_SUPER_MAGIC => ("smb", true),
        ffi::CIFS_SUPER_MAGIC => ("cifs", true),
        ffi::SMB2_SUPER_MAGIC => ("smb2", true),
        // FUSE locks depend on the filesystem behind it (sshfs, rclone, ...).
        ffi::FUSE_SUPER_MAGIC => ("fuse", true),
        // WSL 2's /mnt/c (E-44).
        ffi::V9FS_MAGIC => ("9p", true),
        ffi::CEPH_SUPER_MAGIC => ("ceph", true),
        ffi::AFS_SUPER_MAGIC => ("afs", true),
        ffi::CODA_SUPER_MAGIC => ("coda", true),
        _ => ("other", false),
    };
    FsKind { name, network }
}

#[cfg(feature = "guard")]
fn last_os_error(what: &'static str, call: &'static str) -> Error {
    Error::Os {
        what,
        call,
        code: std::io::Error::last_os_error().raw_os_error().unwrap_or(0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_linux_root_fifo_does_not_block() {
        // T7: a FIFO with no writer at a file path returns at once.
        assert_eq!(tree::OPEN_NONBLOCK, libc::O_NONBLOCK | libc::O_NOCTTY);
        let dir = std::env::temp_dir().join(format!("sys-lib-fifo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("etc")).unwrap();
        let path = std::ffi::CString::new(
            dir.join("etc/os-release")
                .into_os_string()
                .into_encoded_bytes(),
        )
        .unwrap();
        // SAFETY: `path` is a NUL-terminated path.
        assert_eq!(unsafe { libc::mkfifo(path.as_ptr(), 0o600) }, 0);
        let start = std::time::Instant::now();
        assert!(Root::at(&dir).text("/etc/os-release").is_none());
        assert!(start.elapsed() < std::time::Duration::from_secs(10));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// CPUID's brand string is the kernel's `model name`, wherever the kernel
    /// has one.
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    #[test]
    fn test_sys_linux_cpuid_brand_is_the_kernels_model_name() {
        if let Some(name) = tree::cpu::identity(&ROOT).raw_name {
            assert_eq!(crate::sys::x86::brand(), Some(name));
        }
    }

    #[test]
    fn test_sys_linux_user_name_of_root_and_of_an_unknown_uid() {
        assert_eq!(user_name(0).unwrap(), "root");
        // A uid nobody has: its number.
        assert_eq!(user_name(4_000_000_123).unwrap(), "4000000123");
    }

    #[cfg(feature = "guard")]
    #[test]
    fn test_sys_linux_filesystem_and_limits() {
        let fs = filesystem(Path::new("/proc")).unwrap();
        assert!(!fs.network);
        let lim = open_files_limit().unwrap();
        assert!(lim.soft.unwrap_or(u64::MAX) <= lim.hard.unwrap_or(u64::MAX));
        assert!(thread_count().unwrap() >= 1);
        assert!(fs_kind(0x0102_1997).network);
        assert_eq!(fs_kind(0xEF53).name, "ext4");
    }
}
