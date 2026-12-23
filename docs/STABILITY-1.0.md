# Stability for 1.0

**Status: draft, 0.9.x beta.** This file becomes the 1.0 audit: the guarantees sys-lib makes for all of 1.x, the 1.0 checklist with the evidence for each item, and the test behind every requirement, edge case, and threat. Until 1.0 it also lists what is still open.

## What 1.x guarantees

**The API.** From 0.9.1 the public API is frozen: the 0.9.x releases and every 1.x release only fix and add. Nothing public is removed, renamed, or given a different signature until 2.0. CI runs `cargo semver-checks` against the last release on every change. Enums and structs marked `#[non_exhaustive]` may gain variants and fields in a minor release; match them with a wildcard arm.

**The minimum Rust version.** 1.89 for all of 1.x. Raising it is a major change.

**Default features.** `instance` and `guard` stay on by default for all of 1.x. `device-id` stays off: device identifiers carry privacy obligations, and the caller opts in.

**The device id derivation.** `sys-lib/device/v1` is frozen for 1.x: the same machine and application id give the same device id in every 1.x release. `test_device_derivation_is_frozen` (`src/device/mod.rs`) pins one known output. A new derivation would be `v2`, chosen by the caller, never a silent change.

**Stored forms.** What a caller may write to disk and read back in a later release:

| Form | Guarantee | Pinned by |
|---|---|---|
| `Fingerprint::to_bytes()` | 112 bytes, format version 1; every 1.x release reads it | `test_fingerprint_round_trip`, `test_fingerprint_e78_every_bad_form_is_malformed` |
| `DeviceId` text | the UUID-shaped form `Display` writes; `DeviceId::parse` accepts it in every 1.x release | `test_device_id_shape` |
| `InstanceId` text | 26 Crockford base32 characters; `InstanceId::parse` accepts it in every 1.x release | `test_instance_id_round_trip_and_strict_parse` |

**Printed forms.** The `Display` of `Bytes`, `Percent`, `Rate`, and `Mhz` keeps its rules (`"125.6 GiB"`, `"32.8%"`, `"12.5 MiB/s"`), and the key-value and JSON writers (`Summary`, `BuildInfo`, `Instance`, the readiness `Report`, the bench `Environment`) keep every key they write today. New keys may be added; a key is never renamed or dropped in 1.x. Error messages are written for people and may be reworded; error variants and their fields are part of the API.

**What may change in a minor release.** Detection can get better: a machine reported as `Unknown`, or a runtime sys-lib could not name, may be named in a later release, and a reading that was `Unsupported` on a platform may start to answer. Evidence strings in `virt::Virtualization` and form factor sources are for people and may be added to or reworded. None of this changes a type or a signature.

## The 1.0 checklist

The exit conditions from `dev/ROADMAP.md`, with where each one stands.

| Item | Status | Evidence |
|---|---|---|
| Every item in `docs/API.md` on Linux, macOS, Windows, and FreeBSD, or a documented `Unsupported` | to audit | `docs/PLATFORM-NOTES.md` lists every `Unsupported`; the audit walks `docs/API.md` against it |
| Every FR and NFR has a named, passing test; every edge case E-1 to E-100; every threat T1 to T16 | every FR, NFR, and threat; 99 of 100 edge cases (E-98 open) | `tests/requirements.rs`, the tests named below |
| Every parser fuzzed 24 hours with no open finding; counting-allocator and 8-hour soak tests pass | done in 0.8.0 | `docs/SECURITY.md`, Long runs: 24 hours per target, no crash; soak with no growth on Linux, macOS, and Windows |
| Benchmarks published; zero third-party runtime dependencies by default; `cargo deny` and `cargo audit` clean | done | `docs/PERFORMANCE.md`; CI job `Security (audit + deny)` |
| `unsafe` only in `src/sys/`, every block documented, layout assertions on every target, Miri clean on the parsers; no subprocess | done | `#![deny(unsafe_code)]` at the root; CI jobs `Miri (parsers and units)`, `No subprocess at run time`, the layout oracles in every `Check (target)` job |
| CI green on every platform and target, the container and FreeBSD jobs included; every document in `dev/PLAN.md` section 20 complete and matching the build | green on 0.9.0; documents to audit | CI on v0.9.0 |
| A service's boot phase 0 and a database start-up run on every 0.9 environment | done in 0.9.0 | the `Integration` workflow; Windows 11 and WSL 2 by hand |
| Full audit recorded here; API frozen until 2.0; MSRV raise is major; `sys-lib/device/v1` frozen | this file | |

## Open before 1.0

Nothing here blocks the beta. Each item is either fixed before 1.0 or recorded here, with its reason, as a known limit of 1.x.

**Readings below the speed bar.** The rows marked open in `docs/PERFORMANCE.md`, "Below the bar": Windows `os::name()` cold against os_info (0.8x), and the cold `cpu::logical()` and `cpu::physical()` on macOS (a few microseconds of first-call cost). The others below 1.2x have a recorded reason: the same system call as the competitor, or a competitor that does less.

**Footprint.** The NFR-13 estimates (300 KiB, 2 seconds) were replaced by a measured budget that the bench workflow enforces (D-128): at most 640 KiB with default features, 768 KiB with `device-id`, and a 10-second clean build, which only warns because build time varies on hosted runners. 0.9.2 measures 304 to 589 KiB, 337 to 686 KiB, and 3.1 to 9.2 seconds (one slow macOS Intel run took 16.8).

**Gaps accepted during the build, to revisit.**

- Windows per-core CPU usage past 64 CPUs or with several processor groups is `Unsupported` (the total stays correct), D-047. Checking it needs a Windows machine with more than 64 logical processors, or a VM split into processor groups with `bcdedit /set groupsize`.
- Windows `host::clock_sync()` is `Ok(None)`, D-054. The Windows Time counters answer nothing where W32Time is stopped, as on a default desktop; a machine running it (a server or domain member) could show whether they can be believed.
- Windows combines several batteries into one, and a NUMA node's memory is `None` on machines with several nodes, D-058 (`net::primary()` falls back to IPv6 since D-131). Checking them needs a laptop with two batteries and a machine (or VM) with two NUMA nodes.
- macOS memory modules and the Intel firmware version are checked on a virtual Intel Mac only (D-135).

**Edge cases short of a full test.**

- E-98 (gVisor and Firecracker) has no test: it needs fixtures captured with `tests/fixtures/capture.sh` under gVisor's `runsc` and inside a Firecracker VM, and no CI runner offers either (Firecracker needs KVM).
- E-38 is tested for the dialog mode and the drive kinds; a drive with no media and a locked BitLocker volume need hardware CI does not have.
- E-45 and E-73 are tested for the anchor readings and the report; the last step, `device::id` returning `NoIdentifierSource`, reads the real machine.
- E-97: `PermissionDenied` names the reading and the sandbox, not the call that was refused. A `call` field would change the public error, so it waits for 2.0.

**The bare-metal desktop fixture.** `ubuntu-24.04-desktop-amd` needs a Linux desktop on real hardware (DMI chassis, hwmon, cpufreq, a real battery). Those paths are tested with hand-built trees until it is captured with `tests/fixtures/capture.sh`.

## Requirement-to-test map

Test names are unique; the file is given for tests outside `tests/requirements.rs`. A test named here runs in CI on every platform it applies to.

### Functional requirements

| Id | Requirement | Tests |
|---|---|---|
| FR-1 | Every Tier 1 function is a free function in its module (`sys_lib::os::name()`), takes no configuration, ... | `test_fr_1_tier_one_is_free_functions_without_configuration` |
| FR-2 | Static facts are read at most once per process and cached in `OnceLock`; every later call returns the ... | `test_fr_2_static_facts_are_cached` |
| FR-3 | Live readings are read fresh on every call; no live reading is ever cached by the library | `test_fr_3_live_readings_are_read_fresh` |
| FR-4 | Values that need two readings over time come through caller-owned samplers (`cpu::Sampler`, ... | `test_fr_4_samplers_and_the_blocking_convenience` |
| FR-5 | Memory totals and CPU availability respect the limits imposed on the process: cgroup v1 and v2 on Linux ... | `test_fr_5_limits_are_never_above_the_host`<br>`test_container_limits_are_the_containers` (tests/container.rs) |
| FR-6 | Byte quantities are returned as `Bytes` (raw `u64` through `raw()`), whose `Display` chooses the unit ... | `test_fr_6_bytes_raw_and_three_renderings` |
| FR-7 | Percentages are returned as `Percent`, always within 0.0 to 100.0, never NaN | `test_fr_7_percent_is_bounded_and_never_nan` |
| FR-8 | Unknown facts are reported as `None`, an `Unknown` variant, or `Error::Unsupported`, never as invented values | `test_fr_8_unknown_is_none_never_invented` |
| FR-9 | The OS kind and target architecture are compile-time constants (`const fn`) | `test_fr_9_kind_and_arch_are_const` |
| FR-10 | `os::form_factor()` reports desktop, laptop, convertible, tablet, phone, handheld, server, embedded, ... | `test_fr_10_form_factor_with_source_and_confidence` |
| FR-11 | `cpu::name()` returns a cleaned product name (no "(R)", "(TM)", "CPU @ 3.00GHz", core-count suffixes, or ... | `test_fr_11_cpu_name_is_clean` |
| FR-12 | `cpu::physical()`, `cpu::logical()`, and `cpu::available()` are distinct and documented: cores, hardware ... | `test_fr_12_cpu_counts_are_distinct_and_ordered` |
| FR-13 | CPU features are reported for x86 (SSE through AVX-512, AES, SHA, and more) and AArch64 (NEON, AES, SHA2, ... | `test_fr_13_cpu_features_include_the_baseline` |
| FR-14 | Disk space is available for any path (`disk::space(path)`) and for every mounted filesystem ... | `test_fr_14_disk_space_for_a_path_and_every_mount` |
| FR-15 | Network interfaces report name, kind, state, MTU, speed when known, addresses with prefix lengths, and the ... | `test_fr_15_interfaces_are_described` |
| FR-16 | Virtualization detection reports VM and hypervisor vendor, container runtime, Kubernetes, and WSL (1 or ... | `test_fr_16_virtualization_with_evidence` |
| FR-17 | Battery and AC state are reported where a battery exists; peripheral batteries (mice, keyboards) are excluded | `test_fr_17_battery_is_the_systems`<br>`test_power_laptop_tree` (src/linux/power.rs) |
| FR-18 | The process guard acquires an exclusive lock that the OS releases on process death, sets the umask (Unix), ... | `test_fr_18_guard_lock_is_exclusive_and_actionable`<br>`test_guard_killed_holder_frees_the_lock` (tests/guard.rs)<br>`test_guard_second_process_is_refused_with_the_holder_pid` (tests/guard.rs) |
| FR-19 | Build info reads the **application's** name and version (macro expansion in the application crate) and ... | `test_fr_19_build_info_is_the_applications`<br>`test_build_info_without_emit_compiles_with_unknowns` (src/build.rs)<br>`test_build_source_date_epoch_rules` (src/build.rs) |
| FR-20 | Instance info is created once per process and is identical for every caller | `test_fr_20_instance_is_one_per_process` |
| FR-21 | The device id is derived with a keyed hash from an application identifier (and an optional application ... | `test_fr_21_device_id_is_keyed`<br>`test_device_derivation_is_frozen` (src/device/mod.rs)<br>`test_attack_t1_no_output_contains_a_raw_identifier` (tests/attack_t1_device.rs) |
| FR-22 | The device module reports which identifier sources were used, which were missing and why, the clone risk ... | `test_fr_22_device_report_lists_sources` |
| FR-23 | A device fingerprint of per-source hashes can be compared with a stored one to tell "same device, one part ... | `test_fr_23_fingerprint_round_trip_and_compare`<br>`test_fingerprint_verdicts` (src/device/fingerprint.rs) |
| FR-24 | Every public type implements `Debug`; every value a person reads implements `Display`; summaries can be ... | `test_fr_24_debug_display_kv_and_json` |
| FR-25 | Android and iOS: build-checked, best effort for OS, CPU, memory, form factor, and battery; everything else ... | `test_fr_25_mobile_platforms_are_recognised` |

### Non-functional requirements

| Id | Requirement | Tests and measures |
|---|---|---|
| NFR-1 | No panic reachable from any public function on any input the OS can produce (malformed `/proc`, `/sys`, ... | `test_nfr_1_no_reading_panics`<br>Every parser fuzzed 24 hours per target (0.8.0), `Fuzz (smoke)` in CI; `clippy::unwrap_used`, `clippy::panic` denied |
| NFR-2 | Cached static facts cost at most 2 ns after the first call [est. target] | `test_nfr_2_cached_facts_are_cheap`<br>`bench` (criterion), `docs/PERFORMANCE.md` |
| NFR-3 | Scalar live readings allocate nothing | `test_alloc_scalar_readings_and_samplers_allocate_nothing` (tests/alloc.rs) |
| NFR-4 | Every live reading at least 20% faster than the best Rust competitor offering the same reading, measured | `bench` (criterion) against the named competitors, `docs/PERFORMANCE.md`; rows below the bar are listed there |
| NFR-5 | No background threads, no timers, zero CPU between calls | `test_attack_t12_no_reading_holds_a_descriptor` (tests/descriptors.rs) |
| NFR-6 | No subprocess at run time | `test_attack_t16_no_program_is_started` (tests/attack_t16_subprocess.rs)<br>CI job `No subprocess at run time` |
| NFR-7 | Zero third-party runtime dependencies with default features; `device-id` adds only the crypt-io chain | CI job `Security (audit + deny)`; `cargo tree` |
| NFR-8 | Every file read is bounded (default 1 MiB per file, raised only through Tier 2/3 options) and every list ... | `test_attack_t7_oversized_files_and_lists_are_too_large` (src/linux/hostile.rs) |
| NFR-9 | `unsafe` only in `src/sys/<platform>/`; every block has a `SAFETY:` comment | `#![deny(unsafe_code)]` at the root; `clippy::undocumented_unsafe_blocks`; CI job `Miri (parsers and units)` |
| NFR-10 | Linux, macOS, Windows first class in CI on stable and MSRV, x86_64 and aarch64; musl, 32-bit Windows, ... | CI jobs `Test`, `Check (target)`, `Test (target)`, `FreeBSD 14 VM` |
| NFR-11 | Deterministic: for the same OS state, the same output, including formatting and ordering of lists | `test_nfr_11_output_is_deterministic` |
| NFR-12 | No file descriptors, handles, or OS references held after a call returns (except the guard's lock file) | `test_attack_t12_no_reading_holds_a_descriptor` (tests/descriptors.rs)<br>soak runs (`bench/src/bin/soak.rs`), 0.8.0 |
| NFR-13 | A program using every module grows by at most 640 KiB stripped with default features (768 KiB with ... | measured per release, `docs/PERFORMANCE.md` Footprint |
| NFR-14 | All public types `Send + Sync` (samplers `Send`) | `test_nfr_14_public_types_are_send_and_sync` |
| NFR-15 | Every error variant says what to do | `test_error_display_every_variant_says_what_to_do` (src/error.rs) |

### Edge cases

| Id | Case | Tests |
|---|---|---|
| E-1 | cgroup v2 `memory.max` is `max` | `test_linux_mem_without_a_limit_is_the_host` (src/linux/mem.rs) |
| E-2 | cgroup v2 nested | `test_linux_mem_scope_limit_found_through_max_ancestors` (src/linux/mem.rs) |
| E-3 | cgroup v1 unlimited sentinel (2^63 minus one page, `9223372036854771712` on 4 KiB ... | `test_linux_mem_cgroup_v1_unlimited_sentinel_is_no_limit` (src/linux/mem.rs) |
| E-4 | hybrid hierarchy (v1 controllers plus a v2 unified mount at `/sys/fs/cgroup/unified`) | `test_cgroups_v1_controllers_win_over_a_unified_mount` (src/linux/cgroup.rs)<br>`test_linux_mem_cgroup_v1_hierarchical_limit` (src/linux/mem.rs) |
| E-5 | cgroup namespace (path `/`) versus no namespace (path `/system.slice/site.service` ... | `test_cgroup_dir_without_a_namespace_walks_to_the_mount` (src/linux/cgroup.rs)<br>`test_linux_mem_scope_limit_found_through_max_ancestors` (src/linux/mem.rs) |
| E-6 | cgroupfs mounted at a non-standard path | `test_cgroup_found_at_a_non_standard_mount` (src/linux/cgroup.rs) |
| E-7 | no cgroupfs at all (gVisor, minimal sandboxes) | `test_cgroups_v2_controllers_are_the_unified_hierarchy` (src/linux/cgroup.rs) |
| E-8 | `/proc/self/cgroup` unreadable | `test_cgroups_unreadable_membership_gives_host_values` (src/linux/cgroup.rs) |
| E-9 | a limit larger than host RAM (1 TiB on a 64 GiB host) | `test_mem_limit_at_or_above_host_is_no_limit` (src/mem.rs) |
| E-10 | LXCFS present | `test_linux_mem_lxcfs_is_not_limited_twice` (src/linux/mem.rs) |
| E-11 | `inactive_file` larger than `memory.current` (values read at different instants) | `test_linux_mem_inactive_file_above_current_saturates_at_zero` (src/linux/mem.rs) |
| E-12 | CPU quota fractional (`150000 100000` | `test_linux_cpu_docker_quota_and_cpuset` (src/linux/cpu.rs)<br>`test_linux_cpu_systemd_scope_quota_is_one_and_a_half` (src/linux/cpu.rs)<br>`test_cgroup_cpu_max_and_cfs` (src/parse/cgroup.rs) |
| E-13 | Windows with more than 64 logical processors | `test_linux_cpu_docker_cgroup_v1_quota_and_cpuset` (src/linux/cpu.rs) |
| E-14 | Linux affinity list with ranges and gaps (`0-3,8-11,64`), and more than 1 024 CPUs | `test_cpu_list_more_than_1024_cpus` (src/parse/cpu_list.rs) |
| E-15 | `possible` greater than `present` greater than `online` (VMs often report `possible` ... | `test_linux_cpu_logical_counts_present_not_possible` (src/linux/cpu.rs)<br>`test_linux_cpu_smt_off_at_run_time` (src/linux/cpu.rs) |
| E-16 | hybrid cores | `test_cpu_name_arm_big_cores_first` (src/parse/cpu_name.rs) |
| E-17 | SMT disabled in firmware | `test_linux_cpu_smt_off_at_run_time` (src/linux/cpu.rs) |
| E-18 | topology hidden in a container | `test_cpu_hidden_topology_falls_back_to_logical` (src/cpu/mod.rs)<br>`test_linux_cpu_hidden_topology_gives_no_core_count` (src/linux/cpu.rs) |
| E-19 | Apple silicon | `test_detect_apple_native_arch` (src/sys/apple/detect.rs)<br>`test_topology_apple_silicon_has_no_smt` (src/sys/apple/topology.rs) |
| E-20 | counters go backwards (a CPU offlined and back, VM live migration, counter wrap) | `test_cpu_usage_no_time_and_backwards_counters` (src/cpu/usage.rs) |
| E-21 | two samples within one tick | `test_cpu_usage_no_time_and_backwards_counters` (src/cpu/usage.rs) |
| E-22 | the set of CPU lines changes between samples (hot-plug adds `cpu17`) | `test_cpu_sampler_per_core_follows_hot_plug` (src/cpu/usage.rs) |
| E-23 | CPU hot-plug after `topology()` was first called | `test_cpu_topology_live_is_consistent` (src/cpu/topology.rs)<br>`test_linux_cpu_online_is_read_each_time` (src/linux/cpu.rs) |
| E-24 | high steal time on an overcommitted VM | `test_cpu_usage_steal_busy_iowait_idle` (src/cpu/usage.rs) |
| E-25 | iowait counts as idle in `used()` (the CPU was free to run other work), reported ... | `test_cpu_usage_steal_busy_iowait_idle` (src/cpu/usage.rs) |
| E-26 | Windows `GetSystemTimes` | `test_cpu_windows_times_kernel_includes_idle_saturates` (src/sys/windows/cpu.rs) |
| E-27 | `/proc/stat` larger than 4 KiB (hundreds of CPUs) | `test_linux_stat_hundreds_of_cpus` (src/linux/stat.rs) |
| E-28 | kernels before 3.14 without `MemAvailable` | `test_procfs_meminfo_old_kernel_and_junk` (src/parse/procfs.rs) |
| E-29 | Hyper-V dynamic memory or a balloon driver changes `MemTotal` while running | `test_linux_mem_total_follows_meminfo` (src/linux/mem.rs) |
| E-30 | Kubernetes in-place resize changes `memory.max` | `test_linux_mem_total_follows_a_resized_limit` (src/linux/mem.rs) |
| E-31 | no swap (`SwapTotal | `test_linux_mem_no_swap_is_all_zero` (src/linux/mem.rs) |
| E-32 | zram and zswap | `test_linux_mem_swap_is_swaptotal_and_zswap_is_not_counted` (src/linux/mem.rs) |
| E-33 | macOS compressed memory | `test_mem_apple_compressed_pages_count_as_used` (src/sys/apple/mem.rs) |
| E-34 | 32-bit process on 64-bit Windows | `test_process_windows_address_space_is_the_limit_not_the_total` (src/sys/windows/process.rs) |
| E-35 | ZFS ARC on Linux appears as used memory in `MemAvailable` (the kernel does not count ... | `test_linux_mem_available_is_taken_as_the_kernel_gives_it` (src/linux/mem.rs) |
| E-36 | an unreachable NFS mount | `test_attack_t8_network_mounts_are_never_listed_by_default` (src/linux/hostile.rs) |
| E-37 | mountinfo escapes (`\040` space, `\011` tab, `\012` newline, `\134` backslash), bind ... | `test_mountinfo_unescape_octal` (src/parse/mountinfo.rs) |
| E-38 | Windows | `test_disk_windows_no_dialogs_and_absent_media` (src/sys/windows/disk.rs) |
| E-39 | macOS APFS volumes sharing one container (System, Data, Preboot, VM) | `test_disk_apple_classify_by_type_and_flags` (src/sys/apple/disk.rs) |
| E-40 | WSL 1 (`osrelease` contains `Microsoft`) versus WSL 2 (`microsoft-standard-WSL2`) | `test_virt_wsl2_fixture` (src/linux/virt.rs) |
| E-41 | WSL 2 has no DMI | `test_device_no_dmi_is_unsupported` (src/linux/device.rs)<br>`test_hardware_wsl2_has_no_dmi` (src/linux/hardware.rs) |
| E-42 | WSL 2 memory is the utility VM's (limited by `.wslconfig`, by default a share of host RAM) | `test_linux_mem_without_a_limit_is_the_host` (src/linux/mem.rs) |
| E-43 | WSL 2's `eth0` MAC changes per boot | `test_canon_permanent_mac_not_used_under_wsl` (src/device/canon.rs) |
| E-44 | WSL file systems | `test_linux_disk_wsl_windows_drives_are_network` (src/linux/disk.rs) |
| E-45 | the WSL host name equals the Windows host name; `/etc/machine-id` may be missing when ... | `test_report_missing_install_id_says_why` (src/device/report.rs)<br>`test_device_wsl_without_machine_id_is_absent` (src/linux/device.rs) |
| E-46 | inside WSL 2, CPUID reports `Microsoft Hv` | `test_virt_wsl2_fixture` (src/linux/virt.rs) |
| E-47 | no os-release and no legacy release file (scratch, distroless) | `test_linux_os_fixture_minimal_scratch_falls_back_to_linux` (src/linux/os.rs) |
| E-48 | os-release with single and double quotes, backslash escapes, comments, blank lines, ... | `test_os_release_quoting_and_escapes` (src/parse/os_release.rs) |
| E-49 | Windows 11 whose registry `ProductName` says "Windows 10" | `test_sys_windows_names_from_build_and_registry` (src/sys/windows/mod.rs) |
| E-50 | an executable without a Windows 10 compatibility manifest | `test_sys_windows_version_is_real_without_a_manifest` (src/sys/windows/mod.rs) |
| E-51 | macOS with `SYSTEM_VERSION_COMPAT=1` | `test_attack_t4_macos_compat_version_is_what_the_sysctl_answers` (tests/attack_t4_environment.rs) |
| E-52 | a future macOS major with no known codename, and the jump from 15 to 26 | `test_sys_apple_future_major_named_without_codename` (src/sys/apple/mod.rs) |
| E-53 | interfaces without a MAC (loopback, `tun`, WireGuard) | `test_net_windows_kind_speed_and_mac` (src/sys/windows/net.rs) |
| E-54 | randomized MACs (Android, iOS private addresses, Windows random hardware addresses, ... | `test_linux_net_random_mac_and_unknown_speed` (src/linux/net.rs)<br>`test_net_mac_display_and_kind` (src/net.rs) |
| E-55 | Windows friendly names with non-ASCII characters; Linux alternative names | `test_net_windows_names_convert_lossily` (src/sys/windows/net.rs) |
| E-56 | thousands of `veth` interfaces on a Kubernetes node | `test_net_interface_budget_bounds_the_list` (src/net.rs) |
| E-57 | IPv6 link-local addresses with scope ids; addresses on down interfaces | `test_net_link_local_listed_but_not_in_addresses` (src/net.rs) |
| E-58 | link speed unknown (Linux `-1` or an error, Windows maximum values) | `test_linux_net_random_mac_and_unknown_speed` (src/linux/net.rs)<br>`test_net_windows_kind_speed_and_mac` (src/sys/windows/net.rs) |
| E-59 | build helper | `test_build_git_commit_of_this_repository` (src/build.rs) |
| E-60 | the application forgot `build::emit()` | `test_build_info_without_emit_compiles_with_unknowns` (src/build.rs) |
| E-61 | `SOURCE_DATE_EPOCH` invalid or negative | `test_build_source_date_epoch_rules` (src/build.rs) |
| E-62 | `Instance::start()` called from 64 threads at once | `test_instance_start_once_from_64_threads` (src/instance.rs) |
| E-63 | a stale `.pid` file from a crashed run while the lock is free | `test_guard_stale_pid_file_is_replaced` (src/process/guard.rs) |
| E-64 | lock directory is a symlink, group- or world-writable, or on NFS; the lock file is a ... | `test_attack_t9_symlinked_lock_file_is_refused` (src/process/guard.rs)<br>`test_attack_t9_writable_lock_dir_is_refused` (src/process/guard.rs) |
| E-65 | the guard called after threads started | `test_guard_report_with_threads_warns` (src/process/guard.rs) |
| E-66 | macOS hard limit `RLIM_INFINITY` | `test_guard_open_files_plan` (src/process/guard.rs) |
| E-67 | hard limit below the minimum | `test_guard_open_files_plan` (src/process/guard.rs) |
| E-68 | Windows | `test_guard_second_process_is_refused_with_the_holder_pid` (tests/guard.rs) |
| E-69 | `/etc/machine-id` empty, `uninitialized`, all zeros, or missing | `test_report_clone_risks` (src/device/report.rs)<br>`test_device_machine_id_states` (src/linux/device.rs) |
| E-70 | SMBIOS placeholder UUIDs and serials (section 12.2 list) | `test_device_dmi_values_and_placeholders` (src/linux/device.rs) |
| E-71 | VM clones sharing MachineGuid or SMBIOS UUID | `test_report_clone_risks` (src/device/report.rs) |
| E-72 | containers started from one image with a baked-in machine id | `test_report_clone_risks` (src/device/report.rs) |
| E-73 | Linux without root | `test_report_dmi_without_root_shows_permission_denied` (src/device/report.rs)<br>`test_device_dmi_without_root_is_permission_denied` (src/linux/device.rs) |
| E-74 | a 32-bit process on 64-bit Windows | `test_firmware_windows_machine_guid_from_the_64_bit_view` (src/sys/windows/firmware.rs) |
| E-75 | SMBIOS UUID byte order | `test_canon_uuid_text_and_raw_table_agree` (src/device/canon.rs)<br>`test_smbios_uuid_order_matches_the_linux_text` (src/parse/smbios.rs) |
| E-76 | dual boot | `test_canon_uuid_text_and_raw_table_agree` (src/device/canon.rs) |
| E-77 | randomized MACs never become the `PermanentMac` anchor. | `test_canon_mac_rules` (src/device/canon.rs) |
| E-78 | `Fingerprint::from_bytes` with truncated, extended, wrong-magic, future-version, ... | `test_fingerprint_e78_every_bad_form_is_malformed` (src/device/fingerprint.rs) |
| E-79 | a VM reporting chassis "Other" | `test_hardware_form_factor_order` (src/linux/hardware.rs)<br>`test_detect_windows_form_factor_order` (src/sys/windows/detect.rs) |
| E-80 | wrong firmware chassis (a desktop BIOS value on a laptop) | `test_hardware_form_factor_order` (src/linux/hardware.rs) |
| E-81 | peripheral batteries (`scope=Device` | `test_power_laptop_tree` (src/linux/power.rs) |
| E-82 | two internal batteries | `test_power_combine_by_energy_not_percentage` (src/power.rs) |
| E-83 | battery present but status unknown or capacity missing | `test_power_charge_units_and_unknown_status` (src/linux/power.rs)<br>`test_power_apple_missing_capacity_is_unknown` (src/sys/apple/power.rs)<br>`test_power_windows_states` (src/sys/windows/power.rs) |
| E-84 | Windows host with Hyper-V, WSL 2, or VBS enabled | `test_live_windows_identity_and_firmware_match_cim` (tests/live.rs) |
| E-85 | nested virtualization (KVM inside Hyper-V) | `test_detect_windows_cpuid_and_firmware_combine` (src/sys/windows/detect.rs) |
| E-86 | a container inside a VM | `test_virt_docker_fixtures` (src/linux/virt.rs) |
| E-87 | `KUBERNETES_SERVICE_HOST` set outside Kubernetes | `test_attack_t14_environment_is_weak_evidence` (src/linux/virt.rs) |
| E-88 | Rosetta 2 | `test_detect_apple_native_arch` (src/sys/apple/detect.rs) |
| E-89 | Windows on ARM running an x64 process | `test_detect_windows_machines_name_architectures` (src/sys/windows/detect.rs) |
| E-90 | Android SELinux denying `/sys/class/power_supply` | `test_power_refused_class_directory_is_permission_denied` (src/linux/power.rs) |
| E-91 | iOS simulator | `test_detect_apple_simulator_identifier` (src/sys/apple/detect.rs) |
| E-92 | `/etc/localtime` is a copy, not a symlink | `test_host_apple_zone_name_order` (src/sys/apple/host.rs) |
| E-93 | `TZ` empty, `:Europe/London` (leading colon), a path, or hostile | `test_host_apple_zone_name_order` (src/sys/apple/host.rs)<br>`test_host_freebsd_zone_name_order` (src/sys/freebsd/host.rs) |
| E-94 | locale `C`, `POSIX`, or `C.UTF-8` | `test_locale_no_preference_and_hostile` (src/parse/locale.rs) |
| E-95 | host name not valid UTF-8 or longer than 255 bytes | `test_linux_host_name_lossy_and_bounded` (src/linux/host.rs) |
| E-96 | `/proc` mounted with `hidepid=2` | `test_virt_hidepid_leaves_the_other_checks` (src/linux/virt.rs) |
| E-97 | seccomp or a sandbox blocking a call (`statvfs` returns `EPERM`, `sysctl` denied in ... | `test_error_refused_call_is_permission_denied_naming_the_sandbox` (src/error.rs) |
| E-98 | gVisor and Firecracker | **none yet**: needs fixtures captured under gVisor and in a Firecracker VM (see Open before 1.0) |
| E-99 | the wall clock stepping backwards | `test_host_boot_time_stable_and_uptime_monotonic` (src/host.rs)<br>`test_linux_stat_boot_time_is_btime_whatever_the_clock` (src/linux/stat.rs) |
| E-100 | no cpufreq directory (many VMs, some ARM boards) | `test_linux_cpu_packages_and_frequency_from_fixtures` (src/linux/cpu.rs) |

### Threats

| Id | Threat | Attack tests |
|---|---|---|
| T1 | Raw hardware identifiers disclosed through logs, errors, `Debug`, `Display`, or the API | `test_device_raw_is_wiped` (src/device/mod.rs)<br>`test_attack_t1_fingerprint_debug_names_anchors_only` (tests/attack_t1_device.rs)<br>`test_attack_t1_no_output_contains_a_raw_identifier` (tests/attack_t1_device.rs) |
| T2 | One device id correlated across applications | `test_device_t2_apps_do_not_correlate` (src/device/mod.rs)<br>`test_attack_t2_applications_see_unrelated_fingerprints` (tests/attack_t1_device.rs) |
| T3 | A device id used to authenticate a machine, then spoofed | `test_attack_t3_the_warning_is_in_the_documentation` (tests/attack_t1_device.rs) |
| T4 | Paths or values injected through the environment (`TZ=../../etc/shadow`, a hostile ... | `test_linux_backend_opens_only_reviewed_files` (src/linux/mod.rs)<br>`test_attack_t4_hostile_environment_changes_no_answer` (tests/attack_t4_environment.rs)<br>`test_attack_t4_macos_compat_version_is_what_the_sysctl_answers` (tests/attack_t4_environment.rs) |
| T5 | Files that change between reads, and pids reused | `test_attack_t5_values_read_at_different_instants_keep_invariants` (src/linux/hostile.rs)<br>`test_mem_invariants_hold_for_inconsistent_readings` (src/mem.rs)<br>`test_mem_apple_raw_from_speculative_above_free_saturates` (src/sys/apple/mem.rs)<br>`test_mem_freebsd_swap_sums_devices` (src/sys/freebsd/mem.rs) |
| T6 | Hostile `/proc` and `/sys` in a container: huge or negative numbers, binary junk, ... | `test_attack_t6_hostile_values_in_every_file_never_panic` (src/linux/hostile.rs)<br>`test_attack_t6_hostile_brand_strings_clean_in_bounded_time` (src/parse/cpu_name.rs) |
| T7 | Resource exhaustion through huge files or lists (100 000 mounts, 4 096 CPUs) | `test_attack_t7_oversized_files_and_lists_are_too_large` (src/linux/hostile.rs)<br>`test_cpu_list_hostile_wide_ranges_are_cheap` (src/parse/cpu_list.rs)<br>`test_linux_root_fifo_does_not_block` (src/sys/linux/mod.rs) |
| T8 | Hangs on a dead network filesystem, a FIFO, or a removable drive | `test_attack_t8_network_mounts_are_never_listed_by_default` (src/linux/hostile.rs)<br>`test_disk_apple_classify_by_type_and_flags` (src/sys/apple/disk.rs)<br>`test_disk_freebsd_classify_by_type_and_flags` (src/sys/freebsd/disk.rs) |
| T9 | Attacks on the guard's lock file: a symbolic link at the lock path, a lock file ... | `test_attack_t9_pid_names_only_a_process_that_can_hold_the_lock` (src/process/guard.rs)<br>`test_attack_t9_symlinked_lock_dir_is_refused` (src/process/guard.rs)<br>`test_attack_t9_symlinked_lock_file_is_refused` (src/process/guard.rs)<br>`test_attack_t9_windows_lock_dir_is_private_and_checked` (src/process/guard.rs)<br>`test_attack_t9_writable_lock_dir_is_refused` (src/process/guard.rs) |
| T10 | The guard's umask change racing other threads | `test_guard_report_with_threads_warns` (src/process/guard.rs)<br>`test_attack_t10_guard_after_threads_warns_and_sets_the_umask_once` (tests/attack_t10_threads.rs) |
| T11 | Build and instance information disclosing the build host, user, or source path | `test_build_head_ref_rejects_tampered_heads` (src/build.rs)<br>`test_build_hostile_values_become_unknown` (src/build.rs)<br>`test_build_info_display_and_writers_with_every_field` (src/build.rs)<br>`test_attack_t11_nothing_records_host_user_or_path` (tests/attack_t11_disclosure.rs)<br>`test_attack_t11_public_shows_name_and_version_only` (tests/attack_t11_disclosure.rs)<br>`test_attack_t11_writers_escape_hostile_values` (tests/attack_t11_disclosure.rs) |
| T12 | Memory-safety bugs at the system-call boundary: wrong layouts, overruns in ... | `test_attack_t12_no_reading_holds_a_descriptor` (tests/descriptors.rs) |
| T13 | Identifying values (host name, user, MAC address) leaving the machine in logs | `test_attack_t13_summary_has_no_identifying_values` (src/summary.rs) |
| T14 | A spoofed environment (`KUBERNETES_SERVICE_HOST`, a planted `/.dockerenv`, fake DMI ... | `test_attack_t14_environment_is_weak_evidence` (src/linux/virt.rs) |
| T15 | Malformed firmware tables: bad lengths, missing terminators, structure loops | `test_attack_t15_hostile_smbios_tables_stop_cleanly` (src/parse/smbios.rs) |
| T16 | A planted program run in place of a system tool (`PATH` with a fake `lsb_release`) | `test_attack_t16_no_program_is_started` (tests/attack_t16_subprocess.rs) |
