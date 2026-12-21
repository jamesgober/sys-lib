//! Device anchors: the platform UUID and serial number of
//! `IOPlatformExpertDevice`. macOS has no installation id, and the product
//! serial is the same value as the board's, so it is not counted twice. The
//! UUID comes from `gethostuuid`, the kernel's copy of the same property, and
//! from the registry when that call fails.
//!
//! Each value goes from the call or its `CFString` through a buffer that is
//! wiped when it goes, into the caller's, and nowhere else (threat T1).

#[cfg(target_os = "macos")]
use super::iokit::{Cf, Io};
use crate::device::{ANCHOR_BUF, Anchor, Reading};
#[cfg(target_os = "macos")]
use crate::device::{Raw, canon};

/// One string property of the platform device, in canonical form.
#[cfg(target_os = "macos")]
fn platform_string(
    key: &str,
    out: &mut [u8; ANCHOR_BUF],
    canonical: fn(&[u8], &mut [u8; ANCHOR_BUF]) -> Reading,
) -> Reading {
    let Ok(key) = Cf::string("device identity", key) else {
        return Reading::Absent;
    };
    // The root of the service plane is the platform device: a path lookup,
    // where matching by class searches the registry (several times the cost).
    let value = Io::at_path(c"IOService:/")
        .and_then(|root| root.property(&key))
        .or_else(|| Io::service(c"IOPlatformExpertDevice")?.property(&key));
    let Some(value) = value else {
        return Reading::Absent;
    };
    let mut text = Raw::new();
    match value.get().text(&mut text.0) {
        Some(bytes) => canonical(bytes, out),
        None => Reading::Absent,
    }
}

/// The platform UUID from `gethostuuid`, which the kernel parses from the same
/// `IOPlatformUUID` property: one call, where the registry lookup costs
/// several times as much. The reading is the one the registry's text gives:
/// the same 16 bytes, and the same placeholders. `None` when the call fails (a
/// sandbox may refuse it), and the registry is read instead.
#[cfg(target_os = "macos")]
fn host_uuid(out: &mut [u8; ANCHOR_BUF]) -> Option<Reading> {
    /// The 16 bytes, wiped when they go.
    struct Uuid([u8; 16]);
    impl Drop for Uuid {
        fn drop(&mut self) {
            crypt_io::wipe(&mut self.0);
        }
    }
    let mut uuid = Uuid([0; 16]);
    // Not zero, which waits for ever: the UUID is published early in boot,
    // and a call this early falls back to the registry.
    let wait = super::ffi::Timespec {
        sec: 0,
        nsec: 1_000_000,
    };
    // SAFETY: the buffer is the 16 writable bytes of a `uuid_t`, and `wait`
    // is a valid `timespec` the call only reads.
    let rc = unsafe { super::ffi::gethostuuid(uuid.0.as_mut_ptr(), &raw const wait) };
    if rc != 0 {
        return None;
    }
    if crate::parse::smbios::uuid_is_placeholder(&uuid.0) {
        return Some(Reading::Placeholder);
    }
    out[..16].copy_from_slice(&uuid.0);
    Some(Reading::Value(16))
}

#[cfg(target_os = "macos")]
pub(crate) fn device_anchor(anchor: Anchor, out: &mut [u8; ANCHOR_BUF]) -> Reading {
    match anchor {
        Anchor::PlatformUuid => host_uuid(out)
            .unwrap_or_else(|| platform_string("IOPlatformUUID", out, canon::uuid_text)),
        Anchor::BoardSerial => platform_string("IOPlatformSerialNumber", out, canon::serial),
        _ => Reading::Unsupported,
    }
}

/// iOS exposes no device identifier to apps.
#[cfg(not(target_os = "macos"))]
pub(crate) fn device_anchor(_anchor: Anchor, _out: &mut [u8; ANCHOR_BUF]) -> Reading {
    Reading::Unsupported
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    /// `gethostuuid` and the registry give the same canonical UUID.
    #[test]
    fn test_device_apple_host_uuid_matches_the_registry() {
        let mut fast = [0u8; ANCHOR_BUF];
        let mut registry = [0u8; ANCHOR_BUF];
        let a = host_uuid(&mut fast).expect("gethostuuid answers outside a sandbox");
        let b = platform_string("IOPlatformUUID", &mut registry, canon::uuid_text);
        assert_eq!(a, b);
        assert_eq!(fast, registry);
    }

    #[test]
    fn test_device_apple_anchors() {
        let mut out = [0u8; ANCHOR_BUF];
        assert_eq!(
            device_anchor(Anchor::InstallId, &mut out),
            Reading::Unsupported
        );
        assert_eq!(
            device_anchor(Anchor::ProductSerial, &mut out),
            Reading::Unsupported
        );
        // Every Mac has a platform UUID: 16 bytes in canonical form.
        assert_eq!(
            device_anchor(Anchor::PlatformUuid, &mut out),
            Reading::Value(16)
        );
        // A virtual Mac's serial may be a placeholder or absent.
        assert!(matches!(
            device_anchor(Anchor::BoardSerial, &mut [0u8; ANCHOR_BUF]),
            Reading::Value(_) | Reading::Placeholder | Reading::Absent
        ));
    }
}
