# sys-lib - Roadmap

> Path from scaffold to a stable 1.0. Hard parts are front-loaded; each phase has hard exit criteria and ends with the release routine (bump, CHANGELOG, release notes, local gate, push, green CI, tag, GitHub release, `cargo doc`, `cargo publish`).
> Design, API item ids (ROOT-, BLD-, INS-, PRC-, OS-, CPU-, MEM-, DSK-, NET-, HST-, VRT-, PWR-, DEV-), threats (T1 to T16), and edge cases (E-1 to E-100): [`PLAN.md`](./PLAN.md).
>
> **Anti-deferral rule:** no listed task moves to a later phase unless this file records the move and the reason, with a decision-log entry in `PLAN.md`. P0 items ship in the version listed and never move. **Nothing is scheduled after 1.0** (D-028): 1.0 is the complete library.

## v0.1.0 - Scaffold (DONE, 2026-10-21)
Exit: CI green on every job; the crate published to claim the name; decision log D-001 to D-008 written.
- [x] Repository `jamesgober/sys-lib` created and cloned to `lib-collection/sys-lib`.
- [x] Manifest (edition 2024, MSRV 1.89, features `instance`, `guard`, `device-id` declared with no dependencies yet), README, CHANGELOG, REPS, dual license, `deny.toml`, `clippy.toml`, `rustfmt.toml`, `.editorconfig`, `.gitattributes`.
- [x] `src/lib.rs`: crate docs, lint attributes, `VERSION` (ROOT-01), one test.
- [x] `dev/PLAN.md`, `dev/DIRECTIVES.md`, `dev/ROADMAP.md`; `tests/fixtures/` and `fuzz/` skeletons.
- [x] CI: Linux, macOS, Windows on x86_64 and aarch64, stable and 1.89; cross-target `cargo check` (musl, i686 Windows, Android, iOS); security job (audit, deny); no-subprocess job.

## v0.2.0 - Design lock (DONE, 2026-10-22)
Exit: James approves `docs/API.md`; layout tests pass on every target; every open decision answered.
- [x] `docs/API.md` written for every item in `PLAN.md` section 13, with signatures, errors, platform tables, and examples; each item marked with the version it arrives in (the crate exposes only what is implemented). Approved by James, 2026-10-22.
- [x] `docs/SOURCES.md` first version: every reading, every OS, the exact file, call, or API.
- [x] `src/sys/<platform>/ffi.rs` declaration lists written and reviewed against the platform headers; `#[repr(C)]` layout assertions for every struct, and compile-time oracles against `libc` and `windows-sys` on all ten CI targets (D-012).
- [x] Fixture capture script `tests/fixtures/capture.sh`.
- [x] Fixtures: `wsl2`, `wsl2-systemd-scope-limited`, `docker-cgroup2-limited`, and `minimal-scratch` captured (the last two by the `Fixtures` workflow on a GitHub runner, D-019).
- Moved to 0.3 (D-027): `docker-cgroup1-limited` and `ubuntu-24.04-desktop-amd`, which need a cgroup v1 host and a bare-metal Linux desktop. 0.3 reads the CPU side of cgroups and the desktop's os-release and topology, so both are needed by 0.3's exit; nothing in 0.2 reads them.
- [x] Open decisions OD-4 to OD-6, OD-9, OD-11 to OD-17 accepted by James as recommended (D-021); his API additions recorded (D-022 to D-026).
- [x] One new defence idea recorded (`PLAN.md` section 22: the layout oracle).

## v0.3.0 - Core: the boot kit (boot phase 0) (DONE, 2026-10-23)
API: ROOT-02, ROOT-03, ROOT-04 · BLD-01 to BLD-06 (BLD-06 from 0.4, D-032) · INS-01 to INS-06 · PRC-01, PRC-11, PRC-12, PRC-20 to PRC-23 · OS-01 to OS-07 · CPU-01 to CPU-06 · HST-01.
Exit: a service's boot phase 0 can be written against 0.3 (build info first line, instance id in every log line, guard before any file is opened, worker pool sized by `cpu::available()`); every 0.3 item has unit, fixture, live, and edge-case tests; the guard tests pass on all three OSes including `kill -9` recovery.
- [x] Bounded reader (`Root` in `src/linux/mod.rs`, 1 MiB per file, small files on the stack); parser layer: `os_release` (and the legacy release files), `cpu_list`, `cpuinfo`, `cpu_name`, `proc_status`, `mountinfo`, `cgroup` (CPU side), `pid_file`, `version`.
- [x] Fixture moved from 0.2 (D-027): `docker-cgroup1-limited`, captured on a real cgroup v1 host in a VM (D-038).
- Moved to 0.4 (D-039): `ubuntu-24.04-desktop-amd`, which needs a bare-metal Linux desktop.
- [x] Distribution corpus: 64 images' os-release and legacy release files, each checked against a shell's reading of os-release, and the legacy path checked against os-release (D-022, D-038). It found two accuracy bugs, fixed (D-036).
- [x] `Error` with every variant and its "do" sentence tested; `Bytes` and `Percent` with the display rules of `PLAN.md` section 6.
- [x] `cpu::available()` complete: affinity, cpuset, and the cgroup v1/v2 CPU quota, with E-12 to E-15.
- [x] Process guard complete with every protection in `PLAN.md` section 9.3 and E-63 to E-68; first-party dependency path-lib wired; across processes with `kill -9` recovery (`tests/guard.rs`).
- [x] Build helper and macro with E-59 to E-61; instance info with id-forge and clock-lib wired, E-62.
- [x] Fuzz targets for every parser introduced (12); Miri job active in CI; fuzz smoke on every push, 10 minutes per target nightly (D-040).
- [x] Attack tests T4, T9, T10, T11, T16.
- [x] Live comparison with the OS's own tools on every runner (`tests/live.rs`), 64 threads at first use (`tests/concurrency.rs`).
- [x] README quick start (Tier 1 first).

## v0.4.0 - Extended: live readings (DONE, 2026-10-30)
API: ROOT-05, ROOT-07, ROOT-08 · PRC-02 to PRC-10 (PRC-05 from 0.5, D-044), PRC-13 to PRC-15 · CPU-07 to CPU-12, CPU-14, CPU-15, CPU-20 to CPU-25, CPU-30 to CPU-32 (CPU-32 from 0.5, D-052) · MEM-01 to MEM-11, MEM-13 · DSK-01 to DSK-03, DSK-06, DSK-07 · NET-01 to NET-05, NET-07 to NET-09 · HST-02, HST-03, HST-09, HST-10.
Exit: tower's memory watermark and load shedding and metrics-lib's system collector can be built on 0.4; every live reading allocation-free where promised; all container fixtures pass.
- Moved to 0.5 (D-051): `ubuntu-24.04-desktop-amd`, which still needs a bare-metal Linux desktop.
- [x] cgroup v1 and v2 and job-object memory limits with E-1 to E-12; the container CI job (`--memory`, `--cpus`, `--cpuset-cpus`) asserts real limits; nested job objects settled from Microsoft's documentation (D-053). The hybrid host fix: each controller from its v1 hierarchy first (D-046).
- [x] CPU sampler with E-20 to E-27; per-core usage indexed by CPU number; Windows above 64 CPUs or with several processor groups is `Unsupported` per core with the total correct (D-047); counting-allocator test for every scalar reading and sampler (`tests/alloc.rs`).
- [x] Disk listing with E-36 to E-39; interfaces and `interfaces_with` with E-53 to E-58.
- [x] Network traffic (`totals`, `traffic`, `Sampler`) and connection counts, with counter resets and wraps tested; `cpu::load()` (D-023, D-025).
- [x] Disk I/O rates (`io`, `IoSampler`, totals, per disk) and `process::io()`, with re-attached disks and partitions not double counted (D-029).
- [x] Pressure for CPU, memory, and I/O (cgroup and host), out-of-memory events, swap and paging activity (Windows paging `Unsupported`, D-049), huge pages; system-wide process and open-file counts (D-029).
- [x] Memory with E-28 to E-35; attack tests T5, T6, T7, T8 (`src/linux/hostile.rs`, which found an uptime panic, fixed).
- [x] Fixtures recaptured with `capture.sh` v3 (the live-reading files); fuzz target `procfs` for the new parsers.

## v0.5.0 - Detection and identity (DONE, 2026-11-07; 0.5.1 docs.rs fix the same day)
API: OS-08 to OS-13 · CPU-13, CPU-40 to CPU-44 · MEM-12 · DSK-04, DSK-05 · NET-06, NET-10 · HST-05 to HST-08, HST-11 to HST-13 · VRT-01 to VRT-05 · PWR-01 to PWR-04 · PRC-24, PRC-25 · DEV-01 to DEV-07 · ROOT-06.
Exit: every item above implemented and tested on Linux, macOS, Windows; `docs/SOURCES.md`, `docs/PLATFORM-NOTES.md`, `docs/ARCHITECTURE.md` complete for everything shipped so far.
- Moved to 0.6 (D-062): `ubuntu-24.04-desktop-amd`, which still needs a bare-metal Linux desktop.
- [x] `Disk::label` on macOS (D-053).
- [x] Form factor, virtualization and cloud vendor (E-79 to E-91), power and each battery, time zone and locale (E-92 to E-95), hardware model, firmware and motherboard.
- [x] How the program was started (systemd, launchd, Windows service, container init, terminal, SSH, cron), with evidence strength.
- [x] DNS servers (resolv.conf, the systemd-resolved stub, SystemConfiguration, adapter lists); clock synchronization where it can be believed (D-054); sessions; memory modules (SMBIOS type 17; `Unsupported` on macOS, D-059).
- [x] Device identity with E-69 to E-78; crypt-io wired behind `device-id`; `docs/DEVICE-ID.md`; attack tests T1, T2, T3, T13, T14, T15.
- [x] Android and iOS best-effort paths, documented in `docs/PLATFORM-NOTES.md`. `os_proc_available_memory()` for `mem::free()` on iOS was not added: it needs a device to check, and moves to 0.6 (D-062).
- [x] Fuzz targets `smbios`, `uevent`, `resolv`, `utmp`, `windows_zones`, `fingerprint`; a Nano Server job in CI (D-055).

## v0.6.0 - Environment and reports (feature complete) (DONE, 2026-11-08)
API: RDY-01 to RDY-04 · BEN-01 to BEN-03 · SEC-01 to SEC-05 · SNS-01 · GPU-01 · PRB-01.
Exit: every item in `docs/API.md` implemented and tested; FreeBSD and 32-bit Linux implemented; nothing left for 1.x.
- [ ] Fixture moved from 0.5 (D-062): `ubuntu-24.04-desktop-amd`, captured with `tests/fixtures/capture.sh` on a bare-metal Linux desktop. **Carried** (see Carried items): it needs a bare-metal Linux desktop, which no build machine is.
- [x] iOS `os_proc_available_memory()` for `mem::free()` (D-062, D-087).
- [x] Server readiness report for the General, Database, WebServer, and Benchmark profiles, every check with its why and fix, read-only (D-030, D-064).
- [x] Benchmark environment report, with `is_reproducible()`.
- [x] Security posture report (Secure Boot, TPM, disk encryption, SELinux/AppArmor, ASLR, lockdown, code integrity, firewall, CPU vulnerabilities).
- [x] Temperatures (Linux hwmon and thermal zones; drives on Windows; FreeBSD), GPU adapters, `probe::Probe::with_root` (D-065).
- [x] FreeBSD backend, with a FreeBSD VM job in CI (D-090 to D-099); 32-bit Linux (i686, armv7) layouts verified against `libc` and implemented, with a test job (D-031, D-063).
- [x] Every [verify] in `docs/SOURCES.md` confirmed or replaced.

## v0.7.0 - Optimisation
Exit: every target in `PLAN.md` section 18 measured and published; at least 20% faster than the best competitor for each reading at equal correctness, or a recorded, reviewed reason.
- [x] Benchmarks for every row against sysinfo, num_cpus, os_info, raw-cpuid, machine-uid; warm and cold; runners for Linux x86-64 and Arm64, Windows, macOS Apple silicon and Intel, and Docker with cgroup v2 limits; the new readings included (disk I/O against sysinfo's disk usage, counts, reports) (D-105).
- [x] Footprint measurements (dependencies, build time, binary size, descriptors held).
- [ ] Optimise until every bar is met or the reason it cannot be is recorded: done for the cold CPU count, Windows memory and disks, and the Linux file reads (D-101 to D-104); the readings still below the bar are listed in `docs/PERFORMANCE.md`, those marked open carried into the pre-1.0 pass.
- [x] `docs/PERFORMANCE.md` published; the 5% regression gate active, measuring the base in the same job instead of a stored baseline (D-105).

## v0.8.0 - Hardening
Exit: no open finding; every threat has a passing attack test.
- [x] The guard, memory, error-code, and Windows hardening items left from 0.7 (D-112 to D-118).
- [ ] The readings marked open in `docs/PERFORMANCE.md`, macOS `device::id` and `mem::snapshot` first: macOS `mem::snapshot()` went from 0.3x to 0.8x and `device::id` from 11.5 to 8.6 µs (D-120), and Linux `disk::list()` now clears the bar; the rest stay open in `docs/PERFORMANCE.md` and are carried into the pre-1.0 pass.
- [x] Fuzzing: 24 hours per target with no finding open (the new parsers included: diskstats, vmstat, PSI, resolv.conf, utmp, sysctl text, SMBIOS types 0, 2, 17). All 20 targets, about 190 billion inputs, no crash; the one finding (quadratic cleaning of long CPU names) fixed with a test and fuzzed again (results in `docs/SECURITY.md`).
- [x] Attack tests for T1 to T16 complete; `docs/SECURITY.md` with the cost of each defence.
- [x] Soak: 8 hours, no growth in memory, descriptors, handles, CF references. 8 hours on a Windows 11 workstation, and 5 h 40 min (the hosted job limit) on Linux, macOS, and Windows runners; a leaked CF reference shows as resident growth (results in `docs/SECURITY.md`).
- [x] AddressSanitizer job on Linux and macOS clean; the `hostile` fixture passes every function without panic. Leak checking on Linux; the values kept for the life of the process are the only suppression (`.github/lsan.supp`).

## v0.9.0 - Alpha and beta
Exit: both integrations run on every listed environment; two weeks without an API change; every document checked against the build.
- [x] 0.9.0 (alpha): integrated in a service's boot phase 0 and in a database start-up (guard beside the data directory, cache sizing from `mem::total()`, the Database readiness report) on Windows 11, WSL 2 Ubuntu, a Linux server, macOS on Apple silicon, FreeBSD, a Docker container with limits, and a Kubernetes pod if available. `examples/boot.rs` and `examples/database.rs`, run by the `Integration` workflow on Linux x86-64 and Arm64, Windows Server, macOS Apple silicon and Intel, FreeBSD 14, Docker (1 GiB, 2 CPUs), and a kind pod (512 MiB, 1 CPU); by hand on Windows 11 and WSL 2 Ubuntu (D-122).
- [x] API review against real use; changes made in 0.9.0, not later. `GuardBuilder::process_wide` (D-121), containerd named in a cgroup v2 pod (D-124), the access-time fix per platform; what was kept and why in D-123.
- [x] 0.9.x (beta): API frozen; only fixes. Documentation complete; `docs/STABILITY-1.0.md` drafted with the requirement-to-test map. 0.9.1: `cargo semver-checks` in CI against the last release; `tests/requirements.rs`, one test per requirement; every edge case test names its id; `docs/API.md` checked against the public items rustdoc lists (D-125). The exit's two weeks without an API change run from 0.9.1.
- [x] 0.9.2 (beta 2): the pre-1.0 pass, no API change. Windows paging (D-130) and the IPv6 primary interface (D-131); Intel Mac memory modules and firmware (D-135); faster macOS device id, memory, and counts (D-136 to D-138) and Linux reads (D-129); the cgroup v1 swap fixture (D-127); NFR-13 made a measured, enforced budget (D-128). What stays open, and the hardware each gap needs, is in `docs/STABILITY-1.0.md`.
- [x] 0.9.3 (beta 3): no API change. E-98 tested in gVisor and Firecracker, with the CPU name fixed there (D-139); the documents 0.9.2 left behind corrected.
- [x] 0.9.4 (beta 4): no API change. Every cost in `docs/API.md` measured on the six runners; the first Linux topology call down from 1.4 to 2.4 ms to about 0.5 ms (D-141); EC2's NVMe drives left out of the temperatures (D-140).
- [x] 0.9.5 (beta 5): no API change. The last two readings marked open in `docs/PERFORMANCE.md` settled (D-142, D-143); E-38, E-45, and E-73 tested to their last step; the documents audited against the code (D-144).
- [ ] Release candidates `1.0.0-rc.N` as needed, once two weeks pass without an API change.

## v1.0.0 - Stable
Exit: the audit passes; the definition of done in `DIRECTIVES.md` and the 1.0 checklist below hold.
- [ ] Every item in `docs/API.md` implemented on Linux, macOS, Windows, and FreeBSD, or a documented `Unsupported` where the OS has no such fact, listed in `docs/PLATFORM-NOTES.md`.
- [ ] Every FR and NFR has a named, passing test; every edge case E-1 to E-100 has a passing test; every threat T1 to T16 has a passing attack test.
- [ ] Every parser fuzzed 24 hours with no open finding; counting-allocator and 8-hour soak tests pass.
- [ ] Benchmarks published; zero third-party runtime dependencies with default features; `cargo deny` and `cargo audit` clean.
- [ ] `unsafe` only in `src/sys/`, every block documented, layout assertions on every target, Miri clean on the parser layer; no subprocess at run time.
- [ ] CI green on every platform and target, the container and FreeBSD jobs included; every document in `PLAN.md` section 20 complete and matching the build.
- [ ] A service's boot phase 0 and a database start-up run on sys-lib on every 0.9 environment.
- [ ] Full audit recorded in `docs/STABILITY-1.0.md`; API frozen until 2.0; an MSRV raise is a major change; the device id derivation `sys-lib/device/v1` frozen for 1.x.

## Carried items
- **The `ubuntu-24.04-desktop-amd` fixture** (from 0.5 through 0.6, D-062): it must be captured on a bare-metal Linux desktop, and none is reachable from the build machines. The desktop paths it would cover (DMI chassis type, hwmon, cpufreq, a real battery) are tested with hand-built trees meanwhile. James can capture it with `tests/fixtures/capture.sh` on any Linux desktop; it lands in the first version after.
