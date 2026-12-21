//! Windows: kernel32, advapi32, iphlpapi, powrprof, wtsapi32, and ntdll, called
//! directly.

mod cpu;
mod detect;
mod disk;
mod ffi;
mod firmware;
mod host;
mod mem;
mod net;
mod power;
mod process;
mod report;
mod session;
mod topology;

use std::{
    ffi::c_void,
    mem::{MaybeUninit, size_of, size_of_val},
    time::{Duration, SystemTime},
};
#[cfg(feature = "guard")]
use std::{fs::OpenOptions, path::Path};

pub(crate) use cpu::*;
pub(crate) use detect::*;
pub(crate) use disk::*;
#[cfg(feature = "guard")]
pub(crate) use ffi::FILE_ATTRIBUTE_REPARSE_POINT;
pub(crate) use firmware::*;
pub(crate) use host::*;
pub(crate) use mem::*;
pub(crate) use net::*;
pub(crate) use power::*;
pub(crate) use process::*;
pub(crate) use report::*;
pub(crate) use session::*;
pub(crate) use topology::*;

use crate::{Error, Result, os::Source, process::User, sys::OsFacts};
#[cfg(feature = "guard")]
use crate::{process::Limit, sys::FsKind};

/// A UTF-16, NUL-terminated copy of `s`.
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// `buf` up to its first NUL, as a lossy string.
fn from_wide(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

fn last_error() -> i32 {
    std::io::Error::last_os_error().raw_os_error().unwrap_or(0)
}

/// `Os` for a failed call, with the thread's last error.
fn os_error(what: &'static str, call: &'static str) -> Error {
    Error::Os {
        what,
        call,
        code: last_error(),
    }
}

/// `Unsupported` on this platform.
fn unsupported(what: &'static str) -> Error {
    Error::Unsupported {
        what,
        platform: crate::os::kind().name(),
    }
}

/// A count of 100 ns intervals (`FILETIME`, `LARGE_INTEGER` times) as a
/// `Duration`, without overflow.
fn hundred_ns(n: u64) -> Duration {
    Duration::new(n / 10_000_000, (n % 10_000_000) as u32 * 100)
}

/// A signed OS counter that is never negative in practice; a negative one
/// reads as zero.
fn non_negative(n: i64) -> u64 {
    u64::try_from(n).unwrap_or(0)
}

/// 100 ns intervals from 1601-01-01 to 1970-01-01.
const UNIX_EPOCH_FILETIME: u64 = 116_444_736_000_000_000;

/// A `FILETIME` value (100 ns since 1601) as a `SystemTime`.
fn filetime_to_system(ft: u64) -> Option<SystemTime> {
    if ft >= UNIX_EPOCH_FILETIME {
        SystemTime::UNIX_EPOCH.checked_add(hundred_ns(ft - UNIX_EPOCH_FILETIME))
    } else {
        SystemTime::UNIX_EPOCH.checked_sub(hundred_ns(UNIX_EPOCH_FILETIME - ft))
    }
}

/// An open registry key, closed on drop. Opened and read through ntdll: the
/// advapi32 calls first map the predefined `HKEY_LOCAL_MACHINE` handle, which
/// on a process's first registry read costs more than the read itself. The
/// values are the same bytes either way.
struct Key(ffi::Handle);

/// The longest value a [`Key`] reads, in bytes: the 1 KiB strings.
const MAX_VALUE: usize = 1024;

impl Key {
    /// Opens a key named the kernel's way, `\Registry\Machine\<path>` (as
    /// `EnumDisplayDevicesW` gives an adapter's key), for reading. Only keys
    /// under `HKLM` are accepted.
    fn kernel_path(path: &str) -> Option<Key> {
        const MACHINE: &str = "\\registry\\machine\\";
        let head = path.get(..MACHINE.len())?;
        if !head.eq_ignore_ascii_case(MACHINE) {
            return None;
        }
        Key::local_machine(&path[MACHINE.len()..])
    }

    /// Opens `HKLM\<path>` for reading, in the 64-bit view (E-74).
    fn local_machine(path: &str) -> Option<Key> {
        let name: Vec<u16> = "\\Registry\\Machine\\"
            .encode_utf16()
            .chain(path.encode_utf16())
            .collect();
        let name = counted(&name)?;
        let attributes = ffi::ObjectAttributes {
            length: size_of::<ffi::ObjectAttributes>() as u32,
            root_directory: std::ptr::null_mut(),
            object_name: &raw const name,
            attributes: ffi::OBJ_CASE_INSENSITIVE,
            security_descriptor: std::ptr::null_mut(),
            security_quality_of_service: std::ptr::null_mut(),
        };
        let mut key: ffi::Handle = std::ptr::null_mut();
        // SAFETY: `attributes` names a counted string whose buffer outlives
        // the call; `key` is a writable handle slot.
        let status = unsafe {
            ffi::NtOpenKey(
                &raw mut key,
                ffi::KEY_QUERY_VALUE | ffi::KEY_WOW64_64KEY,
                &raw const attributes,
            )
        };
        // Only an opened key gets an owner, which closes it.
        (status >= 0 && !key.is_null()).then_some(Key(key))
    }

    /// A `REG_SZ` value, at most 1 KiB of UTF-16.
    fn string(&self, name: &str) -> Option<String> {
        let mut buf = [0u16; MAX_VALUE / 2];
        let units = self.wide(name, &mut buf)?;
        let text = String::from_utf16_lossy(&buf[..units]).trim().to_owned();
        (!text.is_empty()).then_some(text)
    }

    /// A `REG_SZ` value into `buf`, up to its first NUL: the units written.
    /// `None` when it is missing, another type, or longer than `buf`.
    fn wide(&self, name: &str, buf: &mut [u16]) -> Option<usize> {
        self.query(name, size_of_val(buf), |kind, data| {
            if kind != ffi::REG_SZ {
                return None;
            }
            let (pairs, _) = data.as_chunks::<2>();
            let units = pairs.len().min(buf.len());
            for (unit, &pair) in buf.iter_mut().zip(pairs) {
                *unit = u16::from_ne_bytes(pair);
            }
            Some(buf[..units].iter().position(|&c| c == 0).unwrap_or(units))
        })
    }

    /// A `REG_DWORD` value.
    fn dword(&self, name: &str) -> Option<u32> {
        let mut value = [0u8; 4];
        match self.raw(name, &mut value)? {
            (ffi::REG_DWORD, 4) => Some(u32::from_le_bytes(value)),
            _ => None,
        }
    }

    /// A 32-bit number stored as `REG_DWORD`, or as 4 bytes of `REG_BINARY`
    /// (older display drivers write `HardwareInformation.MemorySize` so).
    fn dword_or_binary(&self, name: &str) -> Option<u32> {
        let mut value = [0u8; 4];
        match self.raw(name, &mut value)? {
            (ffi::REG_DWORD | ffi::REG_BINARY, 4) => Some(u32::from_le_bytes(value)),
            _ => None,
        }
    }

    /// A `REG_QWORD` value.
    fn qword(&self, name: &str) -> Option<u64> {
        let mut value = [0u8; 8];
        match self.raw(name, &mut value)? {
            (ffi::REG_QWORD, 8) => Some(u64::from_le_bytes(value)),
            _ => None,
        }
    }

    /// A value of any type into `buf` (at most [`MAX_VALUE`] bytes): its type
    /// and length in bytes. `None` when it is missing or longer than `buf`.
    fn raw(&self, name: &str, buf: &mut [u8]) -> Option<(u32, usize)> {
        self.query(name, buf.len(), |kind, data| {
            buf[..data.len()].copy_from_slice(data);
            Some((kind, data.len()))
        })
    }

    /// Reads the value `name`, at most `room` bytes of it (and never past
    /// [`MAX_VALUE`]), and hands its type and bytes to `read`. `None` when it
    /// is missing, longer than `room`, or the name is past 64 units. The bytes
    /// are wiped afterwards: the value may be an identifier (`MachineGuid`).
    fn query<T>(
        &self,
        name: &str,
        room: usize,
        read: impl FnOnce(u32, &[u8]) -> Option<T>,
    ) -> Option<T> {
        const HEAD: usize = ffi::KEY_VALUE_PARTIAL_DATA;
        let room = room.min(MAX_VALUE);
        let mut units = [0u16; 64];
        let mut n = 0;
        for unit in name.encode_utf16() {
            *units.get_mut(n)? = unit;
            n += 1;
        }
        let name = counted(&units[..n])?;
        // The answer's head and the value, 4-byte aligned as the head needs.
        let mut info = [0u32; (HEAD + MAX_VALUE) / 4];
        let mut returned = 0u32;
        // SAFETY: `name` is a counted string whose buffer outlives the call;
        // `info` is writable for the length passed, which is at most its size;
        // `returned` is a writable local.
        let status = unsafe {
            ffi::NtQueryValueKey(
                self.0,
                &raw const name,
                ffi::KEY_VALUE_PARTIAL_INFORMATION,
                info.as_mut_ptr().cast::<c_void>(),
                (HEAD + room) as u32,
                &raw mut returned,
            )
        };
        let (kind, len) = (info[1], info[2] as usize);
        let written = (HEAD + len.min(room)).div_ceil(4);
        let answer = if status == 0 && len <= room {
            // SAFETY: `info` is `size_of_val(&info)` initialised bytes; a u8
            // view of it is valid.
            let bytes = unsafe {
                std::slice::from_raw_parts(info.as_ptr().cast::<u8>(), size_of_val(&info))
            };
            read(kind, &bytes[HEAD..HEAD + len])
        } else {
            None
        };
        firmware::wipe(&mut info[..written]);
        answer
    }
}

/// A `UNICODE_STRING` over `text`; `None` past its 32 KiB limit.
fn counted(text: &[u16]) -> Option<ffi::UnicodeString> {
    let length = u16::try_from(size_of_val(text)).ok()?;
    Some(ffi::UnicodeString {
        length,
        maximum_length: length,
        buffer: text.as_ptr(),
    })
}

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: the key was opened by NtOpenKey and is closed once.
        unsafe { ffi::NtClose(self.0) };
    }
}

/// A system DLL, loaded from System32 only and kept for the life of the
/// process (D-055); `None` where this Windows has none (Nano Server lacks
/// several). Loading one already in the process only takes a reference.
fn system_library(name: &str) -> Option<ffi::Handle> {
    let name = wide(name);
    // SAFETY: `name` is NUL-terminated and outlives the call; no file handle
    // is passed, and the flag restricts the search to System32.
    let module = unsafe {
        ffi::LoadLibraryExW(
            name.as_ptr(),
            std::ptr::null_mut(),
            ffi::LOAD_LIBRARY_SEARCH_SYSTEM32,
        )
    };
    (!module.is_null()).then_some(module)
}

/// A named export of `module`.
fn export(module: ffi::Handle, name: &std::ffi::CStr) -> Option<*mut c_void> {
    // SAFETY: `module` is a loaded module and `name` is NUL-terminated.
    let address = unsafe { ffi::GetProcAddress(module, name.as_ptr()) };
    (!address.is_null()).then_some(address)
}

/// A handle closed on drop.
struct Owned(ffi::Handle);

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: the handle is valid and owned here; it is closed once.
        unsafe { ffi::CloseHandle(self.0) };
    }
}

/// Critical-error dialogs ("insert a disk in drive E:") are off for this
/// thread while a value lives, and the previous mode comes back on drop
/// (threat T8). Every volume call runs under one.
struct NoDialogs(Option<u32>);

impl NoDialogs {
    fn new() -> NoDialogs {
        let mut previous = 0u32;
        // SAFETY: `previous` is a writable local.
        let ok = unsafe { ffi::SetThreadErrorMode(ffi::SEM_FAILCRITICALERRORS, &raw mut previous) };
        NoDialogs((ok != 0).then_some(previous))
    }
}

impl Drop for NoDialogs {
    fn drop(&mut self) {
        if let Some(previous) = self.0 {
            // SAFETY: restores the mode saved by `new`; the old-mode output is
            // optional.
            unsafe { ffi::SetThreadErrorMode(previous, std::ptr::null_mut()) };
        }
    }
}

/// `GlobalMemoryStatusEx`.
fn memory_status() -> Result<ffi::MemoryStatusEx> {
    let mut status = ffi::MemoryStatusEx {
        length: size_of::<ffi::MemoryStatusEx>() as u32,
        ..ffi::MemoryStatusEx::default()
    };
    // SAFETY: `status` is a MEMORYSTATUSEX with its length set.
    let ok = unsafe { ffi::GlobalMemoryStatusEx(&raw mut status) };
    if ok == 0 {
        return Err(os_error("memory", "GlobalMemoryStatusEx"));
    }
    Ok(status)
}

/// `GetPerformanceInfo`: system-wide commit, cache, and object counts. It
/// counts handles across every process, so only the readings that need those
/// values call it.
fn performance_info(what: &'static str) -> Result<ffi::PerformanceInformation> {
    let mut info = ffi::PerformanceInformation::default();
    let size = size_of::<ffi::PerformanceInformation>() as u32;
    info.cb = size;
    // SAFETY: `info` is a PERFORMANCE_INFORMATION of the size passed.
    let ok = unsafe { ffi::K32GetPerformanceInfo(&raw mut info, size) };
    if ok == 0 {
        return Err(os_error(what, "GetPerformanceInfo"));
    }
    Ok(info)
}

/// The limits of the job object this process is in, or `None` outside a job.
/// A nested job reports its own limits: the query answers for the immediate
/// job, not the effective minimum over the enclosing ones.
fn job_limits() -> Option<ffi::JobObjectExtendedLimitInformation> {
    let mut info = ffi::JobObjectExtendedLimitInformation::default();
    // SAFETY: a null job means the job of this process; `info` is the buffer
    // for the extended-limit class, of the size passed.
    let ok = unsafe {
        ffi::QueryInformationJobObject(
            std::ptr::null_mut(),
            ffi::JOB_OBJECT_EXTENDED_LIMIT_INFORMATION,
            (&raw mut info).cast::<c_void>(),
            size_of::<ffi::JobObjectExtendedLimitInformation>() as u32,
            std::ptr::null_mut(),
        )
    };
    (ok != 0).then_some(info)
}

/// `RtlGetVersion`: the real version, whatever the executable's manifest says.
fn rtl_version() -> Option<ffi::OsVersionInfoExW> {
    let info = MaybeUninit::<ffi::OsVersionInfoExW>::zeroed();
    // SAFETY: `info` is zeroed, so every field is valid before the call.
    let mut info = unsafe { info.assume_init() };
    info.os_version_info_size = size_of::<ffi::OsVersionInfoExW>() as u32;
    // SAFETY: `info` is a valid OSVERSIONINFOEXW with its size set.
    let status = unsafe { ffi::RtlGetVersion(&raw mut info) };
    (status >= 0).then_some(info)
}

pub(crate) fn os() -> OsFacts {
    let (major, minor, build, product) = rtl_version().map_or((0, 0, 0, 0), |info| {
        (
            info.major_version,
            info.minor_version,
            info.build_number,
            info.product_type,
        )
    });
    let key = Key::local_machine(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion");
    let ubr = key.as_ref().and_then(|k| k.dword("UBR"));
    let product_name = key.as_ref().and_then(|k| k.string("ProductName"));
    let edition = key.as_ref().and_then(|k| k.string("EditionID"));
    let version = (major > 0).then(|| match ubr {
        Some(u) => format!("{major}.{minor}.{build}.{u}"),
        None => format!("{major}.{minor}.{build}"),
    });
    OsFacts {
        name: windows_name(major, minor, build, product, product_name.as_deref()),
        kernel: version.clone().unwrap_or_default(),
        version,
        distro: "Windows".to_owned(),
        distro_id: "windows".to_owned(),
        release: None,
        edition,
        // Windows publishes no codename: `DisplayVersion` ("24H2") is a version.
        codename: None,
        name_source: Source::Registry,
    }
}

/// "Windows 11 Pro", "Windows Server 2022 Datacenter". The registry's
/// `ProductName` still says "Windows 10" on Windows 11 (E-49), so the build
/// number decides the product; the edition comes from `ProductName`.
fn windows_name(
    major: u32,
    minor: u32,
    build: u32,
    product: u8,
    product_name: Option<&str>,
) -> String {
    let workstation = product == ffi::VER_NT_WORKSTATION || product == 0;
    match product_name {
        Some(n) if workstation && major == 10 && build >= 22_000 => {
            n.replacen("Windows 10", "Windows 11", 1)
        }
        Some(n) => n.to_owned(),
        None if !workstation => match build {
            14_393 => "Windows Server 2016".to_owned(),
            17_763 => "Windows Server 2019".to_owned(),
            20_348 => "Windows Server 2022".to_owned(),
            26_100 => "Windows Server 2025".to_owned(),
            _ => "Windows Server".to_owned(),
        },
        None => match (major, minor) {
            (10, _) if build >= 22_000 => "Windows 11".to_owned(),
            (10, _) => "Windows 10".to_owned(),
            (6, 3) => "Windows 8.1".to_owned(),
            (6, 2) => "Windows 8".to_owned(),
            (6, 1) => "Windows 7".to_owned(),
            _ => "Windows".to_owned(),
        },
    }
}

/// The host name, read once: a new Windows computer name takes effect only at
/// restart, and each read is a registry read (about 100 µs on a busy host).
pub(crate) fn host_name() -> Result<String> {
    static NAME: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    if let Some(name) = NAME.get() {
        return Ok(name.clone());
    }
    let name = read_host_name()?;
    Ok(NAME.get_or_init(|| name).clone())
}

fn read_host_name() -> Result<String> {
    let mut len = 0u32;
    // SAFETY: a null buffer with size 0 asks for the size needed.
    unsafe {
        ffi::GetComputerNameExW(
            ffi::COMPUTER_NAME_DNS_HOSTNAME,
            std::ptr::null_mut(),
            &raw mut len,
        )
    };
    let mut buf = vec![0u16; (len as usize).clamp(1, 1024)];
    let mut size = buf.len() as u32;
    // SAFETY: `buf` has `size` writable UTF-16 units.
    let ok = unsafe {
        ffi::GetComputerNameExW(
            ffi::COMPUTER_NAME_DNS_HOSTNAME,
            buf.as_mut_ptr(),
            &raw mut size,
        )
    };
    if ok == 0 {
        return Err(os_error("host name", "GetComputerNameExW"));
    }
    let name = from_wide(&buf[..(size as usize).min(buf.len())]);
    Ok(crate::parse::lossy(name.as_bytes(), 255))
}

pub(crate) fn user() -> Result<User> {
    let mut buf = [0u16; 257];
    let mut size = buf.len() as u32;
    // SAFETY: `buf` has `size` writable UTF-16 units (UNLEN + 1).
    let ok = unsafe { ffi::GetUserNameW(buf.as_mut_ptr(), &raw mut size) };
    if ok == 0 {
        return Err(os_error("user name", "GetUserNameW"));
    }
    Ok(User {
        name: from_wide(&buf),
        id: None,
        is_admin: is_elevated()?,
    })
}

pub(crate) fn is_elevated() -> Result<bool> {
    let mut token: ffi::Handle = std::ptr::null_mut();
    // SAFETY: the pseudo-handle of this process is always valid; `token` is writable.
    let ok = unsafe {
        ffi::OpenProcessToken(ffi::GetCurrentProcess(), ffi::TOKEN_QUERY, &raw mut token)
    };
    if ok == 0 {
        return Err(os_error("elevation", "OpenProcessToken"));
    }
    let token = Owned(token);
    let mut elevation = ffi::TokenElevation {
        token_is_elevated: 0,
    };
    let mut returned = 0u32;
    // SAFETY: `elevation` is the TOKEN_ELEVATION buffer of the size passed.
    let ok = unsafe {
        ffi::GetTokenInformation(
            token.0,
            ffi::TOKEN_ELEVATION_CLASS,
            (&raw mut elevation).cast::<c_void>(),
            size_of::<ffi::TokenElevation>() as u32,
            &raw mut returned,
        )
    };
    if ok == 0 {
        return Err(os_error("elevation", "GetTokenInformation"));
    }
    Ok(elevation.token_is_elevated != 0)
}

// ---------------------------------------------------------------------------
// The process guard's needs
// ---------------------------------------------------------------------------

/// Windows has no umask.
#[cfg(feature = "guard")]
pub(crate) fn swap_umask(_mask: u32) -> Option<u32> {
    None
}

/// Not applicable: no per-process descriptor count limits sockets or files.
#[cfg(feature = "guard")]
pub(crate) fn open_files_limit() -> Result<Limit> {
    Ok(Limit::default())
}

#[cfg(feature = "guard")]
pub(crate) fn set_open_files_soft(_n: u64) -> Result<()> {
    Ok(())
}

#[cfg(feature = "guard")]
pub(crate) fn open_files_ceiling() -> Option<u64> {
    None
}

/// Creates `dir` with a protected access list for this account, `SYSTEM`,
/// and `Administrators` alone, set as it is created, the Windows counterpart
/// of mode 0700. Missing parents are created as usual. A directory that
/// appeared meanwhile is left for the caller's checks.
#[cfg(feature = "guard")]
pub(crate) fn create_private_dir(dir: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    if let Some(parent) = dir.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }
    let user = token_user_sid()?;
    let sddl = wide(&format!(
        "D:P(A;OICI;FA;;;{user})(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)"
    ));
    let mut descriptor = core::ptr::null_mut();
    // SAFETY: `sddl` is NUL-terminated; `descriptor` is a writable pointer
    // slot; a null length pointer is allowed.
    let ok = unsafe {
        ffi::ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            ffi::SDDL_REVISION_1,
            &raw mut descriptor,
            core::ptr::null_mut(),
        )
    };
    if ok == 0 {
        return Err(std::io::Error::last_os_error());
    }
    let descriptor = LocalMemory(descriptor);
    let attributes = ffi::SecurityAttributes {
        length: u32::try_from(core::mem::size_of::<ffi::SecurityAttributes>()).unwrap_or(u32::MAX),
        security_descriptor: descriptor.0,
        inherit_handle: 0,
    };
    let path: Vec<u16> = dir
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: `path` is NUL-terminated; `attributes` points to the descriptor,
    // which lives until `descriptor` drops after the call.
    let ok = unsafe { ffi::CreateDirectoryW(path.as_ptr(), &raw const attributes) };
    if ok == 0 {
        let e = std::io::Error::last_os_error();
        if e.raw_os_error() != Some(ffi::ERROR_ALREADY_EXISTS as i32) {
            return Err(e);
        }
    }
    Ok(())
}

/// This process's user, as a SID string (`S-1-5-21-...`).
#[cfg(feature = "guard")]
fn token_user_sid() -> std::io::Result<String> {
    let mut token = core::ptr::null_mut();
    // SAFETY: the pseudo-handle of this process is always valid; `token` is writable.
    let ok = unsafe {
        ffi::OpenProcessToken(ffi::GetCurrentProcess(), ffi::TOKEN_QUERY, &raw mut token)
    };
    if ok == 0 {
        return Err(std::io::Error::last_os_error());
    }
    let token = Owned(token);
    // TOKEN_USER plus the SID it points to: a SID is at most 68 bytes.
    let mut buf = [0usize; 16];
    let mut needed = 0u32;
    // SAFETY: `token` is open for query; `buf` is the size passed, aligned for
    // TOKEN_USER.
    let ok = unsafe {
        ffi::GetTokenInformation(
            token.0,
            ffi::TOKEN_USER_CLASS,
            buf.as_mut_ptr().cast::<c_void>(),
            u32::try_from(core::mem::size_of_val(&buf)).unwrap_or(u32::MAX),
            &raw mut needed,
        )
    };
    if ok == 0 {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: the call succeeded, so `buf` starts with a TOKEN_USER; `buf` is
    // aligned for it.
    let user = unsafe { buf.as_ptr().cast::<ffi::SidAndAttributes>().read() };
    let mut text = core::ptr::null_mut();
    // SAFETY: `user.sid` is the valid SID the token returned, inside `buf`;
    // `text` is a writable pointer slot.
    let ok = unsafe { ffi::ConvertSidToStringSidW(user.sid, &raw mut text) };
    if ok == 0 {
        return Err(std::io::Error::last_os_error());
    }
    let text = LocalMemory(text.cast::<c_void>());
    let units = text.0.cast::<u16>();
    let mut len = 0usize;
    // SAFETY: the string is NUL-terminated, and a SID string is under 200
    // units, so every unit read up to the NUL is inside it.
    while len < 256 {
        let unit = units.wrapping_add(len);
        // SAFETY: as above, `unit` is inside the string.
        if unsafe { *unit } == 0 {
            break;
        }
        len += 1;
    }
    // SAFETY: the `len` units before the NUL were just read.
    let units = unsafe { core::slice::from_raw_parts(units, len) };
    Ok(String::from_utf16_lossy(units))
}

/// Memory from `LocalAlloc`, freed on drop.
struct LocalMemory(*mut c_void);

impl Drop for LocalMemory {
    fn drop(&mut self) {
        // SAFETY: the OS allocated the memory with LocalAlloc; it is freed once.
        unsafe { ffi::LocalFree(self.0) };
    }
}

/// When process `pid` started, if it is still running and this account may
/// query it: the guard's check of a pid file (D-112).
#[cfg(feature = "guard")]
pub(crate) fn process_started(pid: u32) -> Option<std::time::SystemTime> {
    // SAFETY: plain values; a null handle is failure.
    let handle = unsafe {
        ffi::OpenProcess(
            ffi::PROCESS_QUERY_LIMITED_INFORMATION | ffi::PROCESS_SYNCHRONIZE,
            0,
            pid,
        )
    };
    if handle.is_null() {
        return None;
    }
    let handle = Owned(handle);
    // An exited process can still be opened while handles to it remain.
    // SAFETY: `handle` is open with SYNCHRONIZE.
    if unsafe { ffi::WaitForSingleObject(handle.0, 0) } != ffi::WAIT_TIMEOUT {
        return None;
    }
    let (mut creation, mut exit, mut kernel, mut user) = (
        ffi::FileTime::default(),
        ffi::FileTime::default(),
        ffi::FileTime::default(),
        ffi::FileTime::default(),
    );
    // SAFETY: `handle` is open with query access; the outputs are writable.
    let ok = unsafe {
        ffi::GetProcessTimes(
            handle.0,
            &raw mut creation,
            &raw mut exit,
            &raw mut kernel,
            &raw mut user,
        )
    };
    if ok == 0 {
        return None;
    }
    filetime_to_system(creation.get())
}

#[cfg(feature = "guard")]
pub(crate) fn lock_open_options(options: &mut OpenOptions) {
    use std::os::windows::fs::OpenOptionsExt;
    // No FILE_SHARE_DELETE: nobody can delete or rename the lock file while
    // the guard holds it, which would let a second copy create a new one.
    options
        .custom_flags(ffi::FILE_FLAG_OPEN_REPARSE_POINT)
        .share_mode(ffi::FILE_SHARE_READ | ffi::FILE_SHARE_WRITE);
}

#[cfg(feature = "guard")]
pub(crate) fn filesystem(path: &Path) -> Option<FsKind> {
    use std::os::windows::ffi::OsStrExt;
    let path: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let _quiet = NoDialogs::new();
    let mut root = [0u16; 1024];
    // SAFETY: `path` is NUL-terminated; `root` has its length in units.
    let ok =
        unsafe { ffi::GetVolumePathNameW(path.as_ptr(), root.as_mut_ptr(), root.len() as u32) };
    if ok == 0 {
        return None;
    }
    // SAFETY: `root` is the NUL-terminated volume path just written.
    let network = unsafe { ffi::GetDriveTypeW(root.as_ptr()) } == ffi::DRIVE_REMOTE;
    let mut fs_name = [0u16; 64];
    // SAFETY: `root` is NUL-terminated; only the file-system-name buffer is
    // requested, with its length in units.
    let ok = unsafe {
        ffi::GetVolumeInformationW(
            root.as_ptr(),
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            fs_name.as_mut_ptr(),
            fs_name.len() as u32,
        )
    };
    let name = if ok == 0 {
        "other"
    } else {
        match from_wide(&fs_name).as_str() {
            "NTFS" => "NTFS",
            "ReFS" => "ReFS",
            "FAT32" => "FAT32",
            "FAT" => "FAT",
            "exFAT" => "exFAT",
            "CSVFS" => "CSVFS",
            _ => "other",
        }
    };
    Some(FsKind { name, network })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// E-49: Windows 11 is named from the build number whatever `ProductName`
    /// says, and Windows Server from the product type and the build.
    #[test]
    fn test_sys_windows_names_from_build_and_registry() {
        assert_eq!(
            windows_name(10, 0, 26_200, 1, Some("Windows 10 Pro")),
            "Windows 11 Pro"
        );
        assert_eq!(
            windows_name(10, 0, 19_045, 1, Some("Windows 10 Pro")),
            "Windows 10 Pro"
        );
        assert_eq!(
            windows_name(10, 0, 20_348, 3, Some("Windows Server 2022 Datacenter")),
            "Windows Server 2022 Datacenter"
        );
        assert_eq!(windows_name(10, 0, 17_763, 3, None), "Windows Server 2019");
        assert_eq!(windows_name(10, 0, 20_348, 3, None), "Windows Server 2022");
        assert_eq!(windows_name(10, 0, 26_100, 2, None), "Windows Server 2025");
        assert_eq!(windows_name(10, 0, 22_631, 1, None), "Windows 11");
        assert_eq!(windows_name(6, 1, 7601, 1, None), "Windows 7");
        assert_eq!(windows_name(0, 0, 0, 0, None), "Windows");
    }

    #[test]
    fn test_sys_windows_time_conversions_exact() {
        assert_eq!(hundred_ns(0), Duration::ZERO);
        assert_eq!(hundred_ns(15), Duration::from_nanos(1_500));
        assert_eq!(hundred_ns(10_000_000), Duration::from_secs(1));
        assert_eq!(
            hundred_ns(u64::MAX),
            Duration::new(u64::MAX / 10_000_000, 955_161_500)
        );
        assert_eq!(non_negative(-1), 0);
        assert_eq!(non_negative(7), 7);
        assert_eq!(
            filetime_to_system(UNIX_EPOCH_FILETIME),
            Some(SystemTime::UNIX_EPOCH)
        );
        assert_eq!(
            filetime_to_system(UNIX_EPOCH_FILETIME + 10_000_000),
            Some(SystemTime::UNIX_EPOCH + Duration::from_secs(1))
        );
        assert!(filetime_to_system(0).is_some_and(|t| t < SystemTime::UNIX_EPOCH));
    }

    /// E-50: `GetVersionEx` answers 6.2 to an executable whose manifest does
    /// not declare Windows 10, as a test binary's does not; `RtlGetVersion`
    /// answers the real version.
    #[test]
    fn test_sys_windows_version_is_real_without_a_manifest() {
        let info = rtl_version().unwrap();
        assert_eq!((info.major_version, info.minor_version), (10, 0));
        assert!(info.build_number >= 10_240, "{}", info.build_number);
        let version = os().version.unwrap();
        assert!(version.starts_with("10.0."), "{version}");
    }

    #[test]
    fn test_sys_windows_live_identity() {
        assert!(os().version.is_some());
        assert!(!host_name().unwrap().is_empty());
        assert!(memory_status().unwrap().total_phys > 0);
    }
}
