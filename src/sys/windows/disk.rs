//! Disks: free space, the mounted volumes, the volume holding a path, and the
//! physical disks' counters.

use std::{
    ffi::{OsString, c_void},
    mem::{offset_of, size_of},
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

use super::{
    NoDialogs, Owned, ffi, from_wide, hundred_ns, last_error, non_negative, unsupported, wide,
};
use crate::{
    Error, Pressure, Result,
    disk::{Disk, DiskKind, DiskRaw, ListOptions, Space},
};

/// UTF-16 units a path may have and still be converted on the stack.
const STACK_PATH: usize = 512;

/// `\\?\Volume{GUID}\` is 49 units; the buffer leaves room.
const VOLUME_NAME: usize = 64;

/// The most UTF-16 units of mount paths one volume may report.
const MAX_MOUNT_PATHS: usize = 1 << 16;

/// Physical drive numbers probed past the last one that answered.
pub(super) const MISSES: u32 = 8;

/// The highest physical drive number probed.
pub(super) const MAX_DRIVES: u32 = 1024;

/// Calls `f` with `path` as NUL-terminated UTF-16, converted on the stack up
/// to 511 units and allocated only past that.
fn with_wide_path<T>(path: &Path, f: impl FnOnce(&[u16]) -> Result<T>) -> Result<T> {
    let nul = || Error::InvalidInput {
        what: "path",
        reason: "contains a NUL character",
    };
    let mut stack = [0u16; STACK_PATH];
    let mut len = 0usize;
    for unit in path.as_os_str().encode_wide() {
        if unit == 0 {
            return Err(nul());
        }
        if len + 1 == STACK_PATH {
            let heap: Vec<u16> = path
                .as_os_str()
                .encode_wide()
                .chain(std::iter::once(0))
                .collect();
            if heap[..heap.len() - 1].contains(&0) {
                return Err(nul());
            }
            return f(&heap);
        }
        stack[len] = unit;
        len += 1;
    }
    f(&stack[..=len])
}

/// `GetDiskFreeSpaceExW` takes a directory; for a file, the space is read at
/// the root of the volume holding it.
pub(crate) fn disk_space(path: &Path) -> Result<Space> {
    let _quiet = NoDialogs::new();
    with_wide_path(path, |p| match space_of(p) {
        Err(code) if code as u32 == ffi::ERROR_DIRECTORY => {
            let mut root = [0u16; STACK_PATH];
            // SAFETY: `p` is NUL-terminated; `root` is writable for its length
            // in units.
            let ok = unsafe {
                ffi::GetVolumePathNameW(p.as_ptr(), root.as_mut_ptr(), root.len() as u32)
            };
            if ok == 0 {
                return Err(space_error(code));
            }
            space_of(&root).map_err(space_error)
        }
        r => r.map_err(space_error),
    })
}

/// `GetDiskFreeSpaceExW` on a NUL-terminated path, or the error code.
fn space_of(path: &[u16]) -> core::result::Result<Space, i32> {
    let (mut available, mut total, mut free) = (0u64, 0u64, 0u64);
    // SAFETY: `path` is NUL-terminated; the three outputs are writable locals.
    let ok = unsafe {
        ffi::GetDiskFreeSpaceExW(
            path.as_ptr(),
            &raw mut available,
            &raw mut total,
            &raw mut free,
        )
    };
    if ok == 0 {
        return Err(last_error());
    }
    Ok(Space::new(total, free, available))
}

fn space_error(code: i32) -> Error {
    match code as u32 {
        ffi::ERROR_FILE_NOT_FOUND
        | ffi::ERROR_PATH_NOT_FOUND
        | ffi::ERROR_INVALID_DRIVE
        | ffi::ERROR_NOT_READY => Error::NotFound {
            what: "disk space",
            source: "GetDiskFreeSpaceExW",
        },
        ffi::ERROR_ACCESS_DENIED => Error::PermissionDenied {
            what: "disk space",
            hint: "run as a user that may read the directory, or treat the value as unknown",
        },
        _ => Error::Os {
            what: "disk space",
            call: "GetDiskFreeSpaceExW",
            code,
        },
    }
}

/// A mount point to describe.
struct Root {
    /// The mount point, NUL-terminated, with its trailing backslash.
    path: Vec<u16>,
    /// `C:` for a drive letter, the volume's `\\?\Volume{GUID}\` name for a
    /// mounted folder.
    device: String,
    /// Found through the volume list (otherwise a drive letter no volume
    /// claimed: a network drive, a `subst` drive).
    volume: bool,
}

/// A volume search, closed on drop.
struct FindVolume(ffi::Handle);

impl Drop for FindVolume {
    fn drop(&mut self) {
        // SAFETY: the search was opened by FindFirstVolumeW and is closed once.
        unsafe { ffi::FindVolumeClose(self.0) };
    }
}

/// The volumes and their mount points: drive letters, then mounted folders
/// (`FindFirstVolumeW`, `GetVolumePathNamesForVolumeNameW`), then the drive
/// letters no volume claimed (`GetLogicalDriveStringsW`). Each volume is
/// listed once unless `include_duplicates`; a volume with no mount point is
/// not listed. Every call runs with critical-error dialogs off (threat T8).
pub(crate) fn disks(options: &ListOptions) -> Result<Vec<Disk>> {
    let _quiet = NoDialogs::new();
    let mut roots = Vec::new();
    let mut letters = 0u32;
    let volumes = volume_roots(options, &mut roots, &mut letters)?;
    if let Err(code) = drive_roots(options, &mut roots, letters)?
        && !volumes
    {
        return Err(Error::Os {
            what: "disk list",
            call: "GetLogicalDriveStringsW",
            code,
        });
    }
    let mut serials: Vec<u32> = Vec::new();
    let mut disks = Vec::with_capacity(roots.len());
    for root in &roots {
        let Some((disk, serial)) = describe(root, options) else {
            continue;
        };
        if let (false, Some(serial)) = (options.include_duplicates, serial) {
            // A drive letter no volume claimed but showing a listed volume's
            // serial number is a `subst` alias of it.
            if root.volume {
                serials.push(serial);
            } else if disk.kind != DiskKind::Network && serials.contains(&serial) {
                continue;
            }
        }
        disks.push(disk);
    }
    Ok(disks)
}

fn too_many(options: &ListOptions) -> Error {
    Error::TooLarge {
        what: "disk list",
        limit: options.max_mounts as u64,
    }
}

fn push(roots: &mut Vec<Root>, root: Root, options: &ListOptions) -> Result<()> {
    if roots.len() >= options.max_mounts {
        return Err(too_many(options));
    }
    roots.push(root);
    Ok(())
}

/// Adds every volume's mount points; false when the volumes cannot be listed.
fn volume_roots(options: &ListOptions, roots: &mut Vec<Root>, letters: &mut u32) -> Result<bool> {
    let mut name = [0u16; VOLUME_NAME];
    // SAFETY: `name` is writable for its length in units.
    let find = unsafe { ffi::FindFirstVolumeW(name.as_mut_ptr(), name.len() as u32) };
    if find == ffi::INVALID_HANDLE_VALUE {
        return Ok(false);
    }
    let find = FindVolume(find);
    let mut paths = Vec::new();
    let mut volumes = 0usize;
    loop {
        volumes += 1;
        if volumes > options.max_mounts {
            return Err(too_many(options));
        }
        if mount_paths(&name, &mut paths) {
            add_volume(&name, &paths, options, roots, letters)?;
        }
        // SAFETY: `find` is the open search; `name` is writable for its length.
        let more = unsafe { ffi::FindNextVolumeW(find.0, name.as_mut_ptr(), name.len() as u32) };
        if more == 0 {
            return Ok(true);
        }
    }
}

/// Fills `buf` with a volume's mount points (a list of NUL-terminated paths
/// ending in an empty one); false when it has none or they cannot be read.
fn mount_paths(volume: &[u16], buf: &mut Vec<u16>) -> bool {
    buf.clear();
    buf.resize(512, 0);
    for _ in 0..3 {
        let mut needed = 0u32;
        // SAFETY: `volume` is NUL-terminated; `buf` is writable for its length
        // in units; `needed` is a writable local.
        let ok = unsafe {
            ffi::GetVolumePathNamesForVolumeNameW(
                volume.as_ptr(),
                buf.as_mut_ptr(),
                buf.len() as u32,
                &raw mut needed,
            )
        };
        if ok != 0 {
            return buf.first().is_some_and(|&c| c != 0);
        }
        let needed = needed as usize;
        if last_error() as u32 != ffi::ERROR_MORE_DATA
            || needed <= buf.len()
            || needed > MAX_MOUNT_PATHS
        {
            return false;
        }
        buf.resize(needed, 0);
    }
    false
}

/// The strings of a `REG_MULTI_SZ`-style list, up to the empty one.
fn multi_sz(buf: &[u16]) -> impl Iterator<Item = &[u16]> {
    buf.split(|&c| c == 0).take_while(|s| !s.is_empty())
}

/// The drive letter (0 for `A`) of a `X:\` root.
fn drive_letter(path: &[u16]) -> Option<u32> {
    match *path {
        [letter, colon, slash]
            if colon == u16::from(b':')
                && slash == u16::from(b'\\')
                && u8::try_from(letter).is_ok_and(|l| l.is_ascii_alphabetic()) =>
        {
            Some(u32::from(letter | 0x20) - u32::from(b'a'))
        }
        _ => None,
    }
}

fn letter_device(letter: u32) -> String {
    let c = char::from_u32(u32::from(b'A') + letter).unwrap_or('?');
    format!("{c}:")
}

fn nul_terminated(path: &[u16]) -> Vec<u16> {
    path.iter().copied().chain(std::iter::once(0)).collect()
}

/// Adds one volume's mount points, drive letters first: the first is the
/// volume's own entry, the others are duplicates.
fn add_volume(
    volume: &[u16],
    paths: &[u16],
    options: &ListOptions,
    roots: &mut Vec<Root>,
    letters: &mut u32,
) -> Result<()> {
    let mut list: Vec<&[u16]> = multi_sz(paths).collect();
    list.sort_by_key(|p| drive_letter(p).is_none());
    for letter in list.iter().filter_map(|p| drive_letter(p)) {
        *letters |= 1 << letter;
    }
    let take = if options.include_duplicates {
        list.len()
    } else {
        1
    };
    for path in list.into_iter().take(take) {
        let device = drive_letter(path).map_or_else(|| from_wide(volume), letter_device);
        let root = Root {
            path: nul_terminated(path),
            device,
            volume: true,
        };
        push(roots, root, options)?;
    }
    Ok(())
}

/// Adds the drive letters no volume claimed; the error code when they cannot
/// be listed.
fn drive_roots(
    options: &ListOptions,
    roots: &mut Vec<Root>,
    letters: u32,
) -> Result<core::result::Result<(), i32>> {
    // 26 roots of 4 units ("C:\" and its NUL) and the final NUL.
    let mut buf = [0u16; 128];
    // SAFETY: `buf` is writable for its length in units.
    let n = unsafe { ffi::GetLogicalDriveStringsW(buf.len() as u32, buf.as_mut_ptr()) } as usize;
    if n == 0 {
        return Ok(Err(last_error()));
    }
    if n >= buf.len() {
        return Ok(Err(ffi::ERROR_INSUFFICIENT_BUFFER as i32));
    }
    for path in multi_sz(&buf[..n]) {
        let Some(letter) = drive_letter(path) else {
            continue;
        };
        if letters & (1 << letter) != 0 {
            continue;
        }
        let root = Root {
            path: nul_terminated(path),
            device: letter_device(letter),
            volume: false,
        };
        push(roots, root, options)?;
    }
    Ok(Ok(()))
}

/// What `GetDriveTypeW` says the storage is: a fixed drive is one [`fixed_kind`]
/// looks at.
fn drive_kind(drive: u32) -> DiskKind {
    match drive {
        ffi::DRIVE_REMOVABLE => DiskKind::Removable,
        ffi::DRIVE_REMOTE => DiskKind::Network,
        ffi::DRIVE_CDROM => DiskKind::Optical,
        ffi::DRIVE_RAMDISK => DiskKind::Ram,
        _ => DiskKind::Unknown,
    }
}

/// The volume's own device: `\\.\C:`, or `\\?\Volume{GUID}` without the
/// trailing backslash, which would name its root directory.
fn volume_device(device: &str) -> Vec<u16> {
    match device.strip_suffix('\\') {
        Some(volume) => wide(volume),
        None => wide(&format!(r"\\.\{device}")),
    }
}

/// `IOCTL_STORAGE_QUERY_PROPERTY` for the seek penalty, on the volume opened
/// with no access rights (the control is `FILE_ANY_ACCESS`). `Unknown` for what
/// does not answer: a spanned volume, a virtual disk driver.
/// The most volumes whose kind is remembered.
const KIND_CACHE: usize = 64;

/// [`fixed_kind`], remembered per volume: whether a volume rotates does not
/// change, and asking opens the volume, the costliest step of a listing
/// (D-104). Keyed by the device and the volume serial, so a drive letter
/// given to another volume is asked again; an unknown answer is not kept.
fn cached_fixed_kind(device: &str, serial: Option<u32>) -> DiskKind {
    static KINDS: std::sync::Mutex<Vec<(String, u32, DiskKind)>> =
        std::sync::Mutex::new(Vec::new());
    let Some(serial) = serial else {
        return fixed_kind(device);
    };
    if let Ok(kinds) = KINDS.lock()
        && let Some(&(_, _, kind)) = kinds.iter().find(|(d, s, _)| *s == serial && d == device)
    {
        return kind;
    }
    let kind = fixed_kind(device);
    if kind != DiskKind::Unknown
        && let Ok(mut kinds) = KINDS.lock()
        && kinds.len() < KIND_CACHE
    {
        kinds.push((device.to_owned(), serial, kind));
    }
    kind
}

fn fixed_kind(device: &str) -> DiskKind {
    let path = volume_device(device);
    // SAFETY: `path` is NUL-terminated; no security attributes or template.
    let handle = unsafe {
        ffi::CreateFileW(
            path.as_ptr(),
            0,
            ffi::FILE_SHARE_READ | ffi::FILE_SHARE_WRITE,
            std::ptr::null_mut(),
            ffi::OPEN_EXISTING,
            0,
            std::ptr::null_mut(),
        )
    };
    if handle == ffi::INVALID_HANDLE_VALUE {
        return DiskKind::Unknown;
    }
    let handle = Owned(handle);
    let query = ffi::StoragePropertyQuery {
        property_id: ffi::STORAGE_DEVICE_SEEK_PENALTY_PROPERTY,
        query_type: ffi::PROPERTY_STANDARD_QUERY,
        additional_parameters: [0],
    };
    let mut answer = ffi::DeviceSeekPenaltyDescriptor {
        version: 0,
        size: 0,
        incurs_seek_penalty: 0,
    };
    let mut returned = 0u32;
    // SAFETY: `handle` is open; `query` and `answer` are the buffers of the sizes
    // passed; the call is synchronous (no OVERLAPPED).
    let ok = unsafe {
        ffi::DeviceIoControl(
            handle.0,
            ffi::IOCTL_STORAGE_QUERY_PROPERTY,
            (&raw const query).cast::<c_void>(),
            size_of::<ffi::StoragePropertyQuery>() as u32,
            (&raw mut answer).cast::<c_void>(),
            size_of::<ffi::DeviceSeekPenaltyDescriptor>() as u32,
            &raw mut returned,
            std::ptr::null_mut(),
        )
    };
    if ok == 0
        || (returned as usize) <= offset_of!(ffi::DeviceSeekPenaltyDescriptor, incurs_seek_penalty)
    {
        return DiskKind::Unknown;
    }
    if answer.incurs_seek_penalty != 0 {
        DiskKind::Hdd
    } else {
        DiskKind::Ssd
    }
}

/// One mount point as a `Disk`, with its volume serial number when the volume
/// answered; `None` for a network drive left out, or a root that is gone.
/// Media not present (an empty card reader, a BitLocker-locked volume) is
/// listed with filesystem `unknown` and no space (E-38).
fn describe(root: &Root, options: &ListOptions) -> Option<(Disk, Option<u32>)> {
    // SAFETY: `root.path` is NUL-terminated.
    let drive = unsafe { ffi::GetDriveTypeW(root.path.as_ptr()) };
    if drive == ffi::DRIVE_NO_ROOT_DIR || (drive == ffi::DRIVE_REMOTE && !options.include_network) {
        return None;
    }
    let mut label = [0u16; 261];
    let mut fs = [0u16; 261];
    let (mut serial, mut flags) = (0u32, 0u32);
    // SAFETY: `root.path` is NUL-terminated; both name buffers are writable for
    // their lengths in units; serial and flags are writable locals.
    let ok = unsafe {
        ffi::GetVolumeInformationW(
            root.path.as_ptr(),
            label.as_mut_ptr(),
            label.len() as u32,
            &raw mut serial,
            std::ptr::null_mut(),
            &raw mut flags,
            fs.as_mut_ptr(),
            fs.len() as u32,
        )
    } != 0;
    let filesystem = Some(from_wide(&fs))
        .filter(|f| ok && !f.is_empty())
        .unwrap_or_else(|| "unknown".to_owned());
    let disk = Disk {
        mount_point: PathBuf::from(OsString::from_wide(
            &root.path[..root.path.len().saturating_sub(1)],
        )),
        device: root.device.clone(),
        label: Some(from_wide(&label)).filter(|l| ok && !l.is_empty()),
        filesystem,
        kind: if drive == ffi::DRIVE_FIXED {
            cached_fixed_kind(&root.device, ok.then_some(serial))
        } else {
            drive_kind(drive)
        },
        space: if ok { space_of(&root.path).ok() } else { None },
        read_only: ok && flags & ffi::FILE_READ_ONLY_VOLUME != 0,
        removable: drive == ffi::DRIVE_REMOVABLE,
    };
    Some((disk, ok.then_some(serial)))
}

/// A mount point in the spelling the list uses: without the verbatim prefix
/// `\\?\` of a drive or a share, which a canonical path carries. A volume name
/// keeps it.
fn plain_root(root: &[u16]) -> Vec<u16> {
    let verbatim: Vec<u16> = r"\\?\".encode_utf16().collect();
    let unc: Vec<u16> = r"UNC\".encode_utf16().collect();
    let Some(rest) = root.strip_prefix(&verbatim[..]) else {
        return root.to_vec();
    };
    if let Some(share) = rest.strip_prefix(&unc[..]) {
        let mut out = vec![u16::from(b'\\'), u16::from(b'\\')];
        out.extend_from_slice(share);
        return out;
    }
    if rest.get(1) == Some(&u16::from(b':')) {
        rest.to_vec()
    } else {
        root.to_vec()
    }
}

/// The device name of a mount point that is not a drive letter: the volume's
/// `\\?\Volume{GUID}\` name as the list gives it, or for a share, its name.
fn mount_device(root: &[u16], path: &[u16]) -> String {
    let mut name = [0u16; VOLUME_NAME];
    // SAFETY: `path` is NUL-terminated; `name` is writable for its length in units.
    let ok = unsafe {
        ffi::GetVolumeNameForVolumeMountPointW(path.as_ptr(), name.as_mut_ptr(), name.len() as u32)
    };
    if ok != 0 {
        from_wide(&name)
    } else {
        let text = String::from_utf16_lossy(root);
        text.strip_suffix('\\').map(str::to_owned).unwrap_or(text)
    }
}

fn of_error(e: &std::io::Error) -> Option<Error> {
    match e.kind() {
        std::io::ErrorKind::NotFound => Some(Error::NotFound {
            what: "disk of a path",
            source: "GetFinalPathNameByHandleW",
        }),
        std::io::ErrorKind::PermissionDenied => Some(Error::PermissionDenied {
            what: "disk of a path",
            hint: "run as a user that may read the path, or treat the value as unknown",
        }),
        _ => None,
    }
}

/// The volume holding `path`, as the list describes it. The path is resolved
/// first: `GetVolumePathNameW` answers for a path that does not exist, and
/// stops at the volume a link is on, not the one it leads to. A file system
/// that cannot give a final path is asked with the path as written.
pub(crate) fn disk_of(path: &Path) -> Result<Disk> {
    let _quiet = NoDialogs::new();
    let real = match std::fs::canonicalize(path) {
        Ok(real) => real,
        Err(e) => match of_error(&e) {
            Some(error) => return Err(error),
            None => path.to_path_buf(),
        },
    };
    // The device namespace (`\\.\NUL`, `\\.\pipe\`) holds no disk, though
    // GetVolumePathNameW answers for it.
    if real.as_os_str().as_encoded_bytes().starts_with(br"\\.\") {
        return Err(Error::NotFound {
            what: "disk of a path",
            source: "the device namespace",
        });
    }
    with_wide_path(&real, |p| {
        let mut root = vec![0u16; p.len() + 1];
        // SAFETY: `p` is NUL-terminated; `root` is writable for its length in
        // units.
        let ok =
            unsafe { ffi::GetVolumePathNameW(p.as_ptr(), root.as_mut_ptr(), root.len() as u32) };
        if ok == 0 {
            return Err(Error::Os {
                what: "disk of a path",
                call: "GetVolumePathNameW",
                code: last_error(),
            });
        }
        let end = root.iter().position(|&c| c == 0).unwrap_or(root.len());
        let plain = plain_root(&root[..end]);
        let path = nul_terminated(&plain);
        let device = match drive_letter(&plain) {
            Some(letter) => letter_device(letter),
            None => mount_device(&plain, &path),
        };
        let root = Root {
            path,
            device,
            volume: true,
        };
        let options = ListOptions {
            include_network: true,
            ..ListOptions::default()
        };
        describe(&root, &options)
            .map(|(disk, _)| disk)
            .ok_or(Error::NotFound {
                what: "disk of a path",
                source: "GetDriveTypeW",
            })
    })
}

/// What opening and querying one physical drive gave.
enum Probe {
    Found(ffi::DiskPerformance),
    Missing,
    Denied,
    NoCounters,
}

/// `\\.\PhysicalDrive<n>`, NUL-terminated, built on the stack.
pub(super) fn drive_path(n: u32, buf: &mut [u16; 32]) {
    let mut at = 0;
    for b in r"\\.\PhysicalDrive".bytes() {
        buf[at] = u16::from(b);
        at += 1;
    }
    let mut digits = [0u8; 10];
    let (mut len, mut rest) = (0, n);
    loop {
        digits[len] = b'0' + (rest % 10) as u8;
        len += 1;
        rest /= 10;
        if rest == 0 {
            break;
        }
    }
    for &d in digits[..len].iter().rev() {
        buf[at] = u16::from(d);
        at += 1;
    }
    buf[at] = 0;
}

/// Opens physical drive `n` with no access rights (the counters query is
/// `FILE_ANY_ACCESS`, so this works unprivileged and disturbs no other user
/// of the disk) and reads its counters.
fn probe(n: u32) -> Probe {
    let mut path = [0u16; 32];
    drive_path(n, &mut path);
    // SAFETY: `path` is NUL-terminated; no security attributes or template.
    let handle = unsafe {
        ffi::CreateFileW(
            path.as_ptr(),
            0,
            ffi::FILE_SHARE_READ | ffi::FILE_SHARE_WRITE,
            std::ptr::null_mut(),
            ffi::OPEN_EXISTING,
            0,
            std::ptr::null_mut(),
        )
    };
    if handle == ffi::INVALID_HANDLE_VALUE {
        return if last_error() as u32 == ffi::ERROR_ACCESS_DENIED {
            Probe::Denied
        } else {
            Probe::Missing
        };
    }
    let handle = Owned(handle);
    let mut perf = ffi::DiskPerformance::default();
    let mut returned = 0u32;
    // SAFETY: `handle` is open; no input; `perf` is a writable DISK_PERFORMANCE
    // of the size passed; the call is synchronous (no OVERLAPPED).
    let ok = unsafe {
        ffi::DeviceIoControl(
            handle.0,
            ffi::IOCTL_DISK_PERFORMANCE,
            std::ptr::null(),
            0,
            (&raw mut perf).cast::<c_void>(),
            size_of::<ffi::DiskPerformance>() as u32,
            &raw mut returned,
            std::ptr::null_mut(),
        )
    };
    if ok == 0 || (returned as usize) < offset_of!(ffi::DiskPerformance, storage_device_number) {
        return Probe::NoCounters;
    }
    Probe::Found(perf)
}

/// Calls `f` with each physical drive's counters, from drive 0 up to a run of
/// numbers that do not exist. `Unsupported` when drives exist but none gives
/// counters to this process.
fn each_drive(mut f: impl FnMut(u32, &ffi::DiskPerformance)) -> Result<()> {
    let (mut found, mut refused, mut misses) = (false, false, 0);
    for n in 0..MAX_DRIVES {
        match probe(n) {
            Probe::Found(perf) => {
                found = true;
                misses = 0;
                f(n, &perf);
            }
            Probe::Missing => {
                misses += 1;
                if misses == MISSES {
                    break;
                }
            }
            Probe::Denied | Probe::NoCounters => {
                refused = true;
                misses = 0;
            }
        }
    }
    if found {
        Ok(())
    } else if refused {
        Err(unsupported("disk I/O"))
    } else {
        Err(Error::NotFound {
            what: "disk I/O",
            source: r"\\.\PhysicalDrive0",
        })
    }
}

/// The clock reading busy time is measured from: the query's clock minus the
/// uptime (both 100 ns units), kept while the wall clock runs with the uptime.
fn clock_origin(query_time: u64) -> u64 {
    static ORIGIN: AtomicU64 = AtomicU64::new(0);
    let uptime = ffi::GetTickCount64().saturating_mul(10_000);
    let kept = ORIGIN.load(Ordering::Relaxed);
    let origin = anchored(kept, query_time, uptime);
    if origin != kept {
        ORIGIN.store(origin, Ordering::Relaxed);
    }
    origin
}

/// The origin for a query at `query_time` with the system up `uptime`: `kept`
/// unless there is none or the wall clock has stepped (NTP, a manual change)
/// more than [`CLOCK_STEP`] away from the uptime since, when it is re-anchored.
/// Without this a step back of S would read 0% busy until S of real busy time
/// had passed, and a step forward would read one spike.
fn anchored(kept: u64, query_time: u64, uptime: u64) -> u64 {
    let fresh = query_time.saturating_sub(uptime);
    if kept == 0 || kept.abs_diff(fresh) > CLOCK_STEP {
        fresh
    } else {
        kept
    }
}

/// One second in 100 ns units: well above the tick count's 16 ms resolution.
const CLOCK_STEP: u64 = 10_000_000;

/// Busy time: the time the counters cover minus idle time. `QueryTime` is the
/// system time of the query (wall clock, 100 ns since 1601), not a span, so it
/// is taken from `origin`: with a fixed origin the difference between two
/// readings is exact, and the total is about the busy time since boot.
fn busy_time(query_time: u64, idle_time: u64, origin: u64) -> Duration {
    hundred_ns(query_time.saturating_sub(origin).saturating_sub(idle_time))
}

fn disk_raw(p: &ffi::DiskPerformance) -> DiskRaw {
    let query_time = non_negative(p.query_time);
    DiskRaw {
        read: non_negative(p.bytes_read),
        written: non_negative(p.bytes_written),
        reads: u64::from(p.read_count),
        writes: u64::from(p.write_count),
        busy: Some(busy_time(
            query_time,
            non_negative(p.idle_time),
            clock_origin(query_time),
        )),
        op_time: Some(hundred_ns(
            non_negative(p.read_time).saturating_add(non_negative(p.write_time)),
        )),
        disks: 1,
    }
}

/// Every physical drive's counters added up: nothing allocated.
pub(crate) fn disk_io_totals() -> Result<DiskRaw> {
    let mut total = DiskRaw::default();
    each_drive(|_, p| total.add(&disk_raw(p)))?;
    Ok(total)
}

pub(crate) fn disk_io_counters() -> Result<Vec<(String, DiskRaw)>> {
    let mut out = Vec::new();
    each_drive(|n, p| out.push((format!("PhysicalDrive{n}"), disk_raw(p))))?;
    Ok(out)
}

/// Windows has no I/O stall measure.
pub(crate) fn disk_pressure() -> Result<Option<Pressure>> {
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_windows_disk_of_device_namespace_is_not_found() {
        for path in [r"\\.\NUL", r"\\.\pipe\", r"\\.\PhysicalDrive0"] {
            let e = disk_of(Path::new(path)).unwrap_err();
            assert!(matches!(e, Error::NotFound { .. }), "{path}: {e:?}");
        }
    }

    fn units(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    #[test]
    fn test_disk_windows_drive_letters_and_lists() {
        assert_eq!(drive_letter(&units(r"C:\")), Some(2));
        assert_eq!(drive_letter(&units(r"z:\")), Some(25));
        assert_eq!(drive_letter(&units(r"C:\mnt\")), None);
        assert_eq!(drive_letter(&units("C:")), None);
        assert_eq!(drive_letter(&units(r"1:\")), None);
        assert_eq!(letter_device(2), "C:");
        let list = units("C:\\\0D:\\data\\\0\0junk");
        let paths: Vec<String> = multi_sz(&list).map(String::from_utf16_lossy).collect();
        assert_eq!(paths, [r"C:\", r"D:\data\"]);
        assert_eq!(multi_sz(&[0, 0]).count(), 0);
        assert_eq!(multi_sz(&[]).count(), 0);
        assert_eq!(drive_kind(ffi::DRIVE_FIXED), DiskKind::Unknown);
        assert_eq!(drive_kind(ffi::DRIVE_CDROM), DiskKind::Optical);
        assert_eq!(drive_kind(ffi::DRIVE_REMOVABLE), DiskKind::Removable);
    }

    /// E-38: volume calls run with critical-error dialogs off ("insert a disk
    /// in drive E:"), and the previous mode comes back after. Card readers and
    /// optical drives are listed with their own kind; a volume that did not
    /// answer (no media, BitLocker-locked) has filesystem `unknown` and no
    /// space.
    #[test]
    fn test_disk_windows_no_dialogs_and_absent_media() {
        let mode = || {
            let mut now = 0u32;
            // SAFETY: sets a mode and gives back the one it replaced; `now` is
            // a writable local.
            unsafe { ffi::SetThreadErrorMode(0, &raw mut now) };
            // SAFETY: restores the mode just replaced; the old-mode output is
            // optional.
            unsafe { ffi::SetThreadErrorMode(now, std::ptr::null_mut()) };
            now
        };
        let before = mode();
        {
            let _quiet = NoDialogs::new();
            assert_ne!(mode() & ffi::SEM_FAILCRITICALERRORS, 0);
        }
        assert_eq!(mode(), before);
        assert_eq!(drive_kind(ffi::DRIVE_CDROM), DiskKind::Optical);
        assert_eq!(drive_kind(ffi::DRIVE_REMOVABLE), DiskKind::Removable);
        let all = disks(&ListOptions {
            include_duplicates: true,
            ..ListOptions::default()
        })
        .unwrap();
        for d in all.iter().filter(|d| d.filesystem == "unknown") {
            assert!(d.space.is_none() && d.label.is_none(), "{d:?}");
        }
    }

    /// E-38 on a real volume that does not answer: `SYS_LIB_SILENT_VOLUME`
    /// names the drive of a partition with no filesystem (CI attaches a
    /// virtual disk for it), which refuses the volume calls the way a locked
    /// or empty one does.
    #[test]
    fn test_disk_windows_silent_volume_is_listed_without_space() {
        let Some(drive) = std::env::var_os("SYS_LIB_SILENT_VOLUME") else {
            return;
        };
        let all = disks(&ListOptions::default()).unwrap();
        let d = all
            .iter()
            .find(|d| d.mount_point.as_os_str() == drive)
            .unwrap_or_else(|| panic!("{} not in {all:?}", drive.display()));
        assert_eq!(d.filesystem, "unknown");
        assert!(d.space.is_none() && d.label.is_none(), "{d:?}");
    }

    #[test]
    fn test_disk_windows_volume_devices_and_plain_roots() {
        assert_eq!(volume_device("C:"), units("\\\\.\\C:\0"));
        assert_eq!(
            volume_device("\\\\?\\Volume{1}\\"),
            units("\\\\?\\Volume{1}\0")
        );
        let plain = |s: &str| String::from_utf16_lossy(&plain_root(&units(s)));
        assert_eq!(plain(r"C:\"), r"C:\");
        assert_eq!(plain(r"\\?\C:\"), r"C:\");
        assert_eq!(plain(r"\\?\C:\mnt\d\"), r"C:\mnt\d\");
        assert_eq!(plain(r"\\?\UNC\server\share\"), r"\\server\share\");
        assert_eq!(plain(r"\\server\share\"), r"\\server\share\");
        assert_eq!(plain(r"\\?\Volume{1}\"), r"\\?\Volume{1}\");
    }

    #[test]
    fn test_disk_windows_live_of_a_path_is_the_listed_disk() {
        let here = std::env::current_dir().unwrap();
        let d = disk_of(&here).unwrap();
        let again = disk_of(Path::new("Cargo.toml")).unwrap();
        // Free space moves between the two calls.
        assert_eq!(
            (&d.mount_point, &d.device, d.kind),
            (&again.mount_point, &again.device, again.kind)
        );
        let listed = disks(&ListOptions::default()).unwrap();
        let same = listed.iter().find(|l| l.device == d.device).unwrap();
        assert_eq!(same.mount_point, d.mount_point);
        assert_eq!((same.kind, &same.filesystem), (d.kind, &d.filesystem));
        assert!(
            disk_of(Path::new(r"C:\definitely\not\here\sys-lib"))
                .is_err_and(|e| e.is_unavailable())
        );
        let root = disk_of(Path::new(r"C:\")).unwrap();
        assert_eq!(
            (root.mount_point.to_str(), root.device.as_str()),
            (Some(r"C:\"), "C:")
        );
    }

    #[test]
    fn test_disk_windows_drive_path_on_the_stack() {
        let mut buf = [0xFFFFu16; 32];
        drive_path(0, &mut buf);
        assert_eq!(from_wide(&buf), r"\\.\PhysicalDrive0");
        drive_path(u32::MAX, &mut buf);
        assert_eq!(from_wide(&buf), r"\\.\PhysicalDrive4294967295");
        drive_path(17, &mut buf);
        assert_eq!(from_wide(&buf), r"\\.\PhysicalDrive17");
    }

    #[test]
    fn test_disk_windows_busy_time_from_a_fixed_origin() {
        // 100 ns units: 10 s on the clock since the origin, 4 s idle.
        let origin = 1_000_000_000;
        let busy = busy_time(origin + 100_000_000, 40_000_000, origin);
        assert_eq!(busy, Duration::from_secs(6));
        // Idle above the span saturates.
        assert_eq!(busy_time(origin + 1, 5, origin), Duration::ZERO);
        assert_eq!(busy_time(0, 0, origin), Duration::ZERO);
    }

    #[test]
    fn test_disk_windows_busy_time_survives_a_clock_step() {
        // 100 ns units. The first query sets the origin; queries that
        // run with the uptime keep it, to within the tick resolution.
        let (query, up) = (5_000_000_000_000u64, 1_000_000_000u64);
        let origin = anchored(0, query, up);
        assert_eq!(origin, query - up);
        assert_eq!(
            anchored(origin, query + 300_000_000, up + 300_160_000),
            origin
        );
        // The wall clock stepped back an hour: re-anchored, so busy time
        // keeps counting instead of reading zero for an hour.
        let back = query + 300_000_000 - 36_000_000_000;
        let moved = anchored(origin, back, up + 300_000_000);
        assert_eq!(moved, back - (up + 300_000_000));
        let idle = 200_000_000;
        assert_eq!(
            busy_time(back, idle, moved),
            hundred_ns(up + 300_000_000 - idle)
        );
    }

    #[test]
    fn test_disk_windows_wide_paths_short_long_and_nul() {
        let short = with_wide_path(Path::new(r"C:\x"), |p| Ok(p.to_vec())).unwrap();
        assert_eq!(short, units("C:\\x\0"));
        let long = "a".repeat(STACK_PATH + 10);
        let n = with_wide_path(Path::new(&long), |p| Ok(p.len())).unwrap();
        assert_eq!(n, STACK_PATH + 11);
        let edge = "b".repeat(STACK_PATH - 1);
        let n = with_wide_path(Path::new(&edge), |p| Ok(p.len())).unwrap();
        assert_eq!(n, STACK_PATH);
        assert!(matches!(
            with_wide_path(Path::new("a\0b"), |_| Ok(())),
            Err(Error::InvalidInput { .. })
        ));
    }

    #[test]
    fn test_disk_windows_live_space_list_and_counters() {
        let s = disk_space(Path::new(".")).unwrap();
        assert!(s.total.raw() > 0 && s.available <= s.free && s.free <= s.total);
        // A file: the space of the volume holding it.
        let file = disk_space(Path::new("Cargo.toml")).unwrap();
        assert_eq!(file.total, s.total);
        assert!(
            disk_space(Path::new(r"C:\definitely\not\here\sys-lib"))
                .is_err_and(|e| e.is_unavailable())
        );
        let disks = disks(&ListOptions::default()).unwrap();
        assert!(!disks.is_empty());
        for d in &disks {
            assert!(!d.filesystem.is_empty() && !d.device.is_empty(), "{d:?}");
            assert!(d.mount_point.to_string_lossy().ends_with('\\'), "{d:?}");
            assert_ne!(d.kind, DiskKind::Network);
        }
        let system = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".to_owned());
        assert!(
            disks.iter().any(|d| d.device.eq_ignore_ascii_case(&system)),
            "{disks:?}"
        );
        let small = ListOptions {
            max_mounts: 0,
            ..ListOptions::default()
        };
        assert!(matches!(super::disks(&small), Err(Error::TooLarge { .. })));
        match disk_io_counters() {
            Ok(drives) => {
                assert!(!drives.is_empty());
                let total = disk_io_totals().unwrap();
                assert!(total.busy.is_some() && total.op_time.is_some());
                assert!(
                    drives
                        .iter()
                        .all(|(name, _)| name.starts_with("PhysicalDrive"))
                );
            }
            Err(e) => assert!(e.is_unavailable(), "{e}"),
        }
        assert!(disk_pressure().unwrap().is_none());
    }
}
