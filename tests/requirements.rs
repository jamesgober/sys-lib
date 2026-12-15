//! One test per requirement in `dev/PLAN.md` section 4, named after it, run on
//! whatever machine the tests run on. Requirements measured by a tool or by a
//! test that needs its own process (allocation counts, thread counts, open
//! descriptors, subprocesses, benchmarks, the CI matrix) point to that test
//! instead; `docs/STABILITY-1.0.md` lists every requirement with its test.

use std::{
    env, thread,
    time::{Duration, Instant},
};
#[cfg(feature = "guard")]
use std::{fs, path::PathBuf};

#[cfg(feature = "instance")]
use sys_lib::Instance;
#[cfg(feature = "guard")]
use sys_lib::process::Guard;
use sys_lib::{
    self as sys, Bytes, Error, Percent, Units, cpu, disk, mem, net,
    os::{self, FormFactor},
    power, process, virt,
};

#[cfg(feature = "guard")]
fn scratch(tag: &str) -> PathBuf {
    let dir = env::temp_dir().join(format!("sys-lib-req-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    dir
}

/// FR-1: Tier 1 readings are free functions that take no configuration and
/// return a plain value or a `Result` of one.
#[test]
fn test_fr_1_tier_one_is_free_functions_without_configuration() {
    let _: fn() -> &'static str = os::name;
    let _: fn() -> &'static str = os::kernel;
    let _: fn() -> FormFactor = os::form_factor;
    let _: fn() -> usize = cpu::logical;
    let _: fn() -> usize = cpu::available;
    let _: fn() -> &'static str = cpu::name;
    let _: fn() -> sys::Result<Bytes> = mem::total;
    let _: fn() -> sys::Result<Bytes> = mem::free;
    let _: fn() -> sys::Result<Vec<net::Interface>> = net::interfaces;
    let _: fn() -> bool = virt::is_container;
    let _: fn() -> sys::Result<Bytes> = process::memory;
}

/// FR-2: a static fact is read once; every later call returns the same cached
/// value, at the same address.
#[test]
fn test_fr_2_static_facts_are_cached() {
    assert!(std::ptr::eq(os::name(), os::name()));
    assert!(std::ptr::eq(os::kernel(), os::kernel()));
    assert!(std::ptr::eq(os::info(), os::info()));
    assert!(std::ptr::eq(cpu::name(), cpu::name()));
    assert!(std::ptr::eq(cpu::topology(), cpu::topology()));
    assert!(std::ptr::eq(cpu::features(), cpu::features()));
    assert!(std::ptr::eq(virt::detect(), virt::detect()));
    assert!(std::ptr::eq(
        os::detect_form_factor(),
        os::detect_form_factor()
    ));
}

/// FR-3: a live reading is read again on every call: CPU time used by this
/// process grows while it works.
#[test]
fn test_fr_3_live_readings_are_read_fresh() {
    let Ok(before) = process::cpu_time() else {
        return;
    };
    let start = Instant::now();
    let mut x = 0u64;
    while start.elapsed() < Duration::from_millis(200) {
        x = std::hint::black_box(x.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1));
    }
    let after = process::cpu_time().expect("cpu_time worked a moment ago");
    assert!(
        after.user + after.system > before.user + before.system,
        "{before:?} then {after:?}"
    );
}

/// FR-4: two-reading values come through caller-owned samplers, and
/// `cpu::usage()` blocks for its documented window.
#[test]
fn test_fr_4_samplers_and_the_blocking_convenience() {
    let mut cpu_s = cpu::Sampler::new().expect("cpu sampler");
    let mut proc_s = process::CpuSampler::new().expect("process sampler");
    let mut net_s = net::Sampler::new();
    thread::sleep(Duration::from_millis(150));
    match cpu_s.sample() {
        Ok(u) => assert!(u.user.value() + u.system.value() <= 100.0 + 0.01),
        Err(Error::TooSoon { .. }) => {}
        Err(e) => panic!("cpu sample: {e}"),
    }
    match proc_s.sample() {
        Ok(_) | Err(Error::TooSoon { .. }) => {}
        Err(e) => panic!("process sample: {e}"),
    }
    if let Ok(s) = net_s.as_mut() {
        match s.sample() {
            Ok(_) | Err(Error::TooSoon { .. } | Error::Unsupported { .. }) => {}
            Err(e) => panic!("net sample: {e}"),
        }
    }
    let start = Instant::now();
    if cpu::usage().is_ok() {
        assert!(start.elapsed() >= cpu::DEFAULT_WINDOW - Duration::from_millis(5));
    }
}

/// FR-5: memory and CPUs are the process's share: never above the host's.
/// `tests/container.rs` checks the limits inside real containers.
#[test]
fn test_fr_5_limits_are_never_above_the_host() {
    if let (Ok(total), Ok(host)) = (mem::total(), mem::host_total()) {
        assert!(total <= host, "{total} > {host}");
        if let Ok(Some(limit)) = mem::limit() {
            assert!(total.raw() <= limit.hard.raw().max(host.raw()));
        }
    }
    assert!(cpu::available() >= 1);
    assert!(cpu::available() <= cpu::logical());
}

/// FR-6: `Bytes` keeps the raw count and renders binary, decimal, and JEDEC.
#[test]
fn test_fr_6_bytes_raw_and_three_renderings() {
    let b = Bytes::from_gib(128);
    assert_eq!(b.raw(), 128 << 30);
    assert_eq!(b.to_string(), "128 GiB");
    assert_eq!(b.binary().to_string(), "128 GiB");
    assert_eq!(b.jedec().to_string(), "128 GB");
    assert_eq!(
        Bytes::new(1_500_000).display(Units::Decimal).to_string(),
        "1.5 MB"
    );
    assert_eq!(Bytes::new(1_500_000).decimal().to_string(), "1.5 MB");
}

/// FR-7: `Percent` is always within 0 to 100 and never NaN.
#[test]
fn test_fr_7_percent_is_bounded_and_never_nan() {
    for v in [
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        -1.0,
        0.0,
        50.0,
        100.0,
        150.0,
    ] {
        let p = Percent::from_value(v).value();
        assert!(!p.is_nan() && (0.0..=100.0).contains(&p), "{v} gave {p}");
    }
    assert_eq!(Percent::from_ratio(5, 0).value(), 0.0);
    assert_eq!(Percent::from_ratio(9, 3).value(), 100.0);
    if let Ok(p) = mem::used_percent() {
        assert!((0.0..=100.0).contains(&p.value()));
    }
}

/// FR-8: an unknown fact is `None`, `Unknown`, or `Unsupported`, never an
/// invented value: every value that is present is a real one.
#[test]
fn test_fr_8_unknown_is_none_never_invented() {
    match cpu::current_frequency() {
        Ok(Some(mhz)) => assert!(mhz.0 > 0),
        Ok(None) | Err(Error::Unsupported { .. } | Error::PermissionDenied { .. }) => {}
        Err(e) => panic!("current_frequency: {e}"),
    }
    let f = cpu::frequency();
    for mhz in [f.base, f.max].into_iter().flatten() {
        assert!(mhz.0 > 0);
    }
    if let Ok(total) = mem::total() {
        assert!(total.raw() > 0);
    }
    assert!(!os::name().is_empty() && !cpu::name().is_empty());
}

/// FR-9: the OS kind and the target architecture are known at compile time.
#[test]
fn test_fr_9_kind_and_arch_are_const() {
    const KIND: os::Kind = os::kind();
    const ARCH: cpu::Arch = cpu::arch();
    const WINDOWS: bool = os::is_windows();
    const LINUX: bool = os::is_linux();
    const MAC: bool = os::is_macos();
    assert_eq!(KIND, os::kind());
    assert_eq!(WINDOWS, cfg!(windows));
    assert_eq!(LINUX, cfg!(target_os = "linux"));
    assert_eq!(MAC, cfg!(target_os = "macos"));
    #[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
    assert_eq!(ARCH.name(), env::consts::ARCH);
    let _ = ARCH;
}

/// FR-10: the form factor comes with the source and confidence of its
/// detection, and the two calls agree.
#[test]
fn test_fr_10_form_factor_with_source_and_confidence() {
    let d = os::detect_form_factor();
    assert_eq!(d.value, os::form_factor());
    assert!(!d.source.is_empty());
    let _ = format!("{:?}", d.confidence);
    assert!(!d.value.name().is_empty());
}

/// FR-11: the processor name is cleaned of marks, speed, and core counts.
/// The parser's own tests cover each vendor's raw form.
#[test]
fn test_fr_11_cpu_name_is_clean() {
    let name = cpu::name();
    for bad in ["(R)", "(TM)", "(tm)", "CPU @", "  "] {
        assert!(!name.contains(bad), "{name:?} has {bad:?}");
    }
    assert_eq!(name, name.trim());
}

/// FR-12: cores, hardware threads, and this process's share are distinct and
/// ordered.
#[test]
fn test_fr_12_cpu_counts_are_distinct_and_ordered() {
    let (physical, logical, available) = (cpu::physical(), cpu::logical(), cpu::available());
    assert!(physical >= 1 && physical <= logical, "{physical} {logical}");
    assert!(
        available >= 1 && available <= logical,
        "{available} {logical}"
    );
    assert!(cpu::online() >= 1 && cpu::online() <= logical);
}

/// FR-13: CPU features report what the processor and the OS both allow: the
/// architecture's baseline is always present.
#[test]
fn test_fr_13_cpu_features_include_the_baseline() {
    #[cfg(target_arch = "x86_64")]
    {
        assert!(cpu::has(cpu::Feature::Sse2));
        assert_eq!(
            cpu::has(cpu::Feature::Avx2),
            std::arch::is_x86_feature_detected!("avx2")
        );
    }
    #[cfg(target_arch = "aarch64")]
    assert!(cpu::has(cpu::Feature::Neon));
    for f in cpu::features().iter() {
        assert!(cpu::has(f));
    }
}

/// FR-14: space for any path and every mounted filesystem, and the listing
/// returns promptly.
#[test]
fn test_fr_14_disk_space_for_a_path_and_every_mount() {
    let space = disk::space(env::temp_dir()).expect("space of the temp dir");
    assert!(space.total.raw() > 0);
    assert!(space.free <= space.total && space.available <= space.free);
    let start = Instant::now();
    match disk::list() {
        Ok(disks) => assert!(disks.iter().all(|d| !d.mount_point.as_os_str().is_empty())),
        Err(Error::Unsupported { .. }) => {}
        Err(e) => panic!("disk::list: {e}"),
    }
    assert!(start.elapsed() < Duration::from_secs(10));
}

/// FR-15: interfaces carry a name, a kind, a state, addresses with prefix
/// lengths, and the MAC with how permanent it is.
#[test]
fn test_fr_15_interfaces_are_described() {
    let list = match net::interfaces() {
        Ok(list) => list,
        Err(Error::Unsupported { .. }) => return,
        Err(e) => panic!("interfaces: {e}"),
    };
    for i in &list {
        assert!(!i.name.is_empty());
        let _ = (i.kind, i.up, i.running, i.mtu, i.speed_mbps);
        for a in &i.addresses {
            let max = if a.addr.is_ipv4() { 32 } else { 128 };
            assert!(a.prefix <= max, "{} has /{}", i.name, a.prefix);
        }
        if let Some(mac) = i.mac {
            assert!(mac.bytes != [0; 6]);
            let _ = mac.kind;
        }
    }
}

/// FR-16: virtualization reports what it found with the evidence used, and
/// the quick checks agree with it.
#[test]
fn test_fr_16_virtualization_with_evidence() {
    let v = virt::detect();
    assert_eq!(virt::is_container(), v.container.is_some());
    assert_eq!(virt::is_kubernetes(), v.kubernetes);
    assert_eq!(virt::is_wsl(), v.wsl.is_some());
    assert!(matches!(v.wsl, None | Some(1 | 2)));
    if v.container.is_some() || v.hypervisor.is_some() || v.wsl.is_some() {
        assert!(!v.evidence.is_empty());
    }
    assert!(v.evidence.iter().all(|e| !e.check.is_empty()));
}

/// FR-17: the battery is the system's own; none where there is none. The
/// Linux fixture tests drop peripheral batteries.
#[test]
fn test_fr_17_battery_is_the_systems() {
    match power::battery() {
        Ok(Some(b)) => assert!((0.0..=100.0).contains(&b.charge.value())),
        Ok(None) | Err(Error::Unsupported { .. } | Error::PermissionDenied { .. }) => {}
        Err(e) => panic!("battery: {e}"),
    }
    let _ = power::on_ac();
}

/// FR-18: the guard holds an exclusive lock, refuses a second holder with an
/// actionable error, and frees the lock when dropped. `tests/guard.rs` covers
/// a killed holder and the process-wide settings.
#[cfg(feature = "guard")]
#[test]
fn test_fr_18_guard_lock_is_exclusive_and_actionable() {
    let dir = scratch("guard");
    let build = || {
        Guard::builder("requirements")
            .lock_dir(&dir)
            .process_wide(false)
            .build()
    };
    let first = build().expect("first guard");
    match build() {
        Err(e @ Error::AlreadyRunning { .. }) => assert!(!e.to_string().is_empty()),
        other => panic!("second guard: {other:?}"),
    }
    drop(first);
    let again = build().expect("guard after the first was dropped");
    drop(again);
    let _ = fs::remove_dir_all(&dir);
}

/// FR-19: build info names the crate that expands the macro and never leaves
/// a field empty.
#[test]
fn test_fr_19_build_info_is_the_applications() {
    let info = sys::build_info!();
    assert_eq!(info.name, env!("CARGO_PKG_NAME"));
    assert_eq!(info.version, env!("CARGO_PKG_VERSION"));
    for field in [
        info.commit,
        info.commit_short,
        info.built_at,
        info.profile,
        info.target,
        info.rustc,
    ] {
        assert!(!field.is_empty());
    }
}

/// FR-20: one instance per process, the same for every caller and thread.
#[cfg(feature = "instance")]
#[test]
fn test_fr_20_instance_is_one_per_process() {
    let here = Instance::start();
    let there = thread::spawn(|| Instance::start().id())
        .join()
        .expect("thread");
    assert_eq!(here.id(), there);
    assert!(std::ptr::eq(here, Instance::start()));
    assert!(sys::instance::current().is_some());
}

/// FR-21: the device id is keyed by the application and its secret; the
/// machine's own identifiers never appear. `tests/attack_t1_device.rs` and
/// `tests/attack_t11_disclosure.rs` search every output for them.
#[cfg(feature = "device-id")]
#[test]
fn test_fr_21_device_id_is_keyed() {
    use sys::device;
    let Ok(a) = device::id("requirements-a") else {
        return;
    };
    let b = device::id("requirements-b").expect("same sources as a moment ago");
    assert!(!a.ct_eq(&b));
    let keyed = device::builder("requirements-a")
        .secret([7; 32])
        .id()
        .expect("same sources");
    assert!(!a.ct_eq(&keyed));
    assert_eq!(device::DeviceId::parse(&a.to_string()).ok(), Some(a));
}

/// FR-22: the stability report lists every source with its state, the clone
/// risks, and what changes the id.
#[cfg(feature = "device-id")]
#[test]
fn test_fr_22_device_report_lists_sources() {
    let r = sys::device::report();
    assert!(!r.sources.is_empty());
    let _ = (&r.clone_risk, r.confidence, &r.changes_on);
    let text = format!("{r:?}");
    assert!(!text.is_empty());
}

/// FR-23: a fingerprint survives storage and matches itself.
#[cfg(feature = "device-id")]
#[test]
fn test_fr_23_fingerprint_round_trip_and_compare() {
    use sys::device::{Fingerprint, Verdict};
    let Ok(fp) = sys::device::fingerprint("requirements") else {
        return;
    };
    let stored = Fingerprint::from_bytes(&fp.to_bytes()).expect("own bytes");
    let c = fp.compare(&stored);
    assert_eq!(c.verdict, Verdict::Same);
    assert!(c.changed.is_empty());
}

/// FR-24: values print with `Debug` and `Display`; the summary writes as
/// key-value pairs and as JSON with no other crate.
#[test]
fn test_fr_24_debug_display_kv_and_json() {
    let _ = format!("{:?}{:?}{:?}", os::info(), cpu::topology(), virt::detect());
    let _ = format!("{}", Percent::FULL);
    assert_eq!(os::form_factor().to_string(), os::form_factor().name());
    assert_eq!(os::kind().to_string(), os::kind().name());
    assert_eq!(cpu::arch().to_string(), cpu::arch().name());
    assert_eq!(cpu::vendor().to_string(), cpu::vendor().name());
    assert_eq!(format!("{:>8}", cpu::Feature::Sse41), "  sse4.1");
    let profile = sys::readiness::Profile::Database;
    assert_eq!(profile.to_string(), profile.name());
    let s = sys::summary();
    let (mut kv, mut json) = (String::new(), String::new());
    s.write_kv(&mut kv).expect("kv");
    s.write_json(&mut json).expect("json");
    assert!(kv.lines().all(|l| l.contains('=')), "{kv}");
    let json = json.trim();
    assert!(json.starts_with('{') && json.ends_with('}'), "{json}");
}

/// FR-25: on Android and iOS the OS, CPU, memory, form factor, and battery
/// answer; the rest is `Unsupported`. CI build-checks both; elsewhere this
/// checks the platform test the code branches on.
#[test]
fn test_fr_25_mobile_platforms_are_recognised() {
    assert_eq!(os::is_android(), cfg!(target_os = "android"));
    assert_eq!(os::is_ios(), cfg!(target_os = "ios"));
    if os::is_android() || os::is_ios() {
        assert!(!os::name().is_empty() && cpu::logical() >= 1);
        assert!(mem::total().is_ok());
    }
}

/// NFR-1: no public reading panics on this machine. The parsers behind them
/// are fuzzed (`fuzz/fuzz_targets`) and run against hostile trees.
#[test]
fn test_nfr_1_no_reading_panics() {
    let _ = sys::summary();
    let _ = sys::readiness::report(sys::readiness::Profile::Database);
    let _ = sys::bench::environment();
    let _ = sys::security::posture();
    let _ = (mem::snapshot(), mem::swap(), mem::limit(), mem::pressure());
    let _ = (disk::list(), net::interfaces(), net::primary(), net::dns());
    let _ = (
        sys::host::boot_time(),
        sys::host::uptime(),
        sys::host::name(),
    );
    let _ = (
        power::battery(),
        sys::sensors::temperatures(),
        sys::gpu::list(),
    );
    let _ = (process::info(), process::open_files(), process::user());
}

/// NFR-2: a cached static fact is cheap: a million reads take far less than a
/// second even unoptimised. `bench` measures the real cost.
#[test]
fn test_nfr_2_cached_facts_are_cheap() {
    let _ = (os::name(), cpu::logical(), cpu::name());
    let start = Instant::now();
    for _ in 0..1_000_000 {
        std::hint::black_box((os::name(), cpu::logical(), os::kind()));
    }
    assert!(
        start.elapsed() < Duration::from_secs(1),
        "{:?}",
        start.elapsed()
    );
}

/// NFR-11: for the same machine, the same output and the same order.
#[test]
fn test_nfr_11_output_is_deterministic() {
    assert_eq!(format!("{:?}", os::info()), format!("{:?}", os::info()));
    let names = |l: Vec<net::Interface>| l.into_iter().map(|i| i.name).collect::<Vec<_>>();
    if let (Ok(a), Ok(b)) = (net::interfaces(), net::interfaces()) {
        assert_eq!(names(a), names(b));
    }
    let mounts = |l: Vec<disk::Disk>| l.into_iter().map(|d| d.mount_point).collect::<Vec<_>>();
    if let (Ok(a), Ok(b)) = (disk::list(), disk::list()) {
        assert_eq!(mounts(a), mounts(b));
    }
}

/// NFR-14: public types are `Send + Sync`; samplers are `Send`.
#[test]
fn test_nfr_14_public_types_are_send_and_sync() {
    fn both<T: Send + Sync>() {}
    fn send<T: Send>() {}
    both::<Error>();
    both::<Bytes>();
    both::<Percent>();
    both::<os::OsInfo>();
    both::<cpu::Topology>();
    both::<mem::Memory>();
    both::<disk::Disk>();
    both::<net::Interface>();
    both::<virt::Virtualization>();
    both::<power::Battery>();
    #[cfg(feature = "instance")]
    both::<Instance>();
    #[cfg(feature = "guard")]
    both::<Guard>();
    both::<sys::Summary>();
    send::<cpu::Sampler>();
    send::<process::CpuSampler>();
    send::<net::Sampler>();
    send::<disk::IoSampler>();
    #[cfg(feature = "device-id")]
    {
        both::<sys::device::DeviceId>();
        both::<sys::device::Fingerprint>();
        both::<sys::device::StabilityReport>();
    }
}
