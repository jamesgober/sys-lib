# Performance

Measured for 0.9.2 on GitHub's runners, the same machines for every change, by the `Bench` workflow (`.github/workflows/bench.yml`) on the release pull request. The targets and the bar are in `dev/PLAN.md` section 18: at least 20% faster than the best competitor for each reading, at equal correctness, or a recorded reason.

## Machines

| Runner | Processor | CPUs | Memory |
|---|---|---|---|
| Linux x86-64 (`ubuntu-24.04`) | Intel Xeon Platinum 8573C | 4 | 16 GB |
| Linux Arm64 (`ubuntu-24.04-arm`) | Arm64 (the runner reports no model name) | 4 | 16 GB |
| Docker (`ubuntu:24.04` on the x86-64 runner) | the same | `--cpus=2` | `--memory=1g` |
| Windows (`windows-latest`) | Intel Xeon Platinum 8370C | 4 | 16 GB |
| macOS Apple M1 (`macos-latest`) | Apple M1, virtual | 3 | 7 GB |
| macOS Intel (`macos-15-intel`) | Intel Core i7-8700B | 4 | 14 GB |

Rust 1.100.1, release profile, `strip = true`. The competitors: sysinfo 0.40, num_cpus 1.17, os_info 3.15 (default features off), raw-cpuid 11.6, machine-uid 0.6, with blake3 1.8 for the keyed hash a caller of machine-uid would add.

## Method

- **Warm:** criterion 0.8, the median of 100 samples (10 for the CPU samplers, which wait between readings). A static fact after its first call measures the cache.
- **Cold:** the first call in a fresh process, the cost a service pays at start-up: 200 processes per case, each timing one call (`bench/src/bin/cold.rs`). The median is shown; the workflow log has p90 and the minimum.
- **Equal work:** sysinfo skips a CPU refresh within 200 ms of the last one, so its CPU benchmark sleeps past that interval outside the timed part; the competitor's device id derives its per-application key inside the loop, as `device::id` does on every call.
- **Container:** the same binaries inside Docker with cgroup v2 limits, where sys-lib reports the container's memory and CPUs.
- **Regression gate:** on every pull request, the base branch and the change are built apart and run alternately on one runner for 3 rounds; a sys-lib benchmark more than 5% slower in every round fails the change (`bench/gate.sh`, D-105). The base is measured in the same job instead of stored, because a stored baseline from another runner is not comparable.

## Warm

Each cell is sys-lib / the competitor (how many times faster sys-lib is; below 1.0 it is slower).

| Reading | Compared with | Linux x86-64 | Linux Arm64 | Docker 1 GiB, 2 CPUs | Windows | macOS Apple M1 | macOS Intel |
|---|---|---|---|---|---|---|---|
| `os::name()`, warm | sysinfo `System::name` | 5.9 ns / 1.87 µs (316.9x) | 0.9 ns / 2.58 µs (2866.7x) | 3.5 ns / 8.7 µs (2485.7x) | 6.1 ns / 54.9 ns (9.0x) | 1.1 ns / 904 ns (821.9x) | 1.4 ns / 1.72 µs (1228.6x) |
| `cpu::physical()`, warm | num_cpus `get_physical` | 1.2 ns / 40.7 µs (33925.0x) | 0.8 ns / 12.5 µs (15675.0x) | 1.3 ns / 66.5 µs (51130.8x) | 1.2 ns / 420 ns (349.9x) | 1.1 ns / 967 ns (879.0x) | 1.2 ns / 1.86 µs (1550.0x) |
| `cpu::has(Avx2)` | raw-cpuid | 1.4 ns / 1.97 µs (1407.1x) | n/a | 1.3 ns / 2.16 µs (1661.5x) | 1.5 ns / 11.2 µs (7453.3x) | n/a | 1.2 ns / 20.5 µs (17091.7x) |
| `mem::snapshot()` | sysinfo `refresh_memory` + `cgroup_limits` | 12 µs / 22.2 µs (1.9x) | 13.8 µs / 24.9 µs (1.8x) | 50.8 µs / 68.6 µs (1.4x) | 840 ns / 11.2 µs (13.3x) | 1.18 µs / 1.2 µs (1.0x) | 2.28 µs / 2.66 µs (1.2x) |
| `cpu::Sampler::sample()` | sysinfo `refresh_cpu_usage` + global | 5.46 µs / 56.1 µs (10.3x) | 6.24 µs / 76 µs (12.2x) | 12.8 µs / 20.5 µs (1.6x) | 5.54 µs / 135 µs (24.3x) | 5.27 µs / 47.6 µs (9.0x) | 31.4 µs / 65.5 µs (2.1x) |
| `process::memory()` | sysinfo refresh of this pid | 2.14 µs / 16.2 µs (7.6x) | 2.69 µs / 20.7 µs (7.7x) | 5.71 µs / 43 µs (7.5x) | 197 ns / 1.94 ms (9862.7x) | 629 ns / 15 µs (23.9x) | 1.27 µs / 52.8 µs (41.6x) |
| `disk::list()` | sysinfo `Disks::new_with_refreshed_list` | 44.9 µs / 95.5 µs (2.1x) | 49.1 µs / 110 µs (2.2x) | 73.8 µs / 171 µs (2.3x) | 141 µs / 190 µs (1.4x) | 112 µs / 3.84 ms (34.4x) | 145 µs / 12 ms (82.7x) |
| `disk::IoSampler::sample()` | sysinfo `Disks::refresh` (usage) | 14 µs / 43 µs (3.1x) | 14.6 µs / 45.9 µs (3.2x) | 33.6 µs / 141 µs (4.2x) | 16.9 µs / 161 µs (9.5x) | 32.3 µs / 2.88 ms (89.1x) | 49.9 µs / 11.1 ms (223.5x) |
| `net::interfaces()` | sysinfo `Networks::new_with_refreshed_list` | 92.8 µs / 154 µs (1.7x) | 623 µs / 723 µs (1.2x) | 89.2 µs / 181 µs (2.0x) | 1.36 ms / 2.05 ms (1.5x) | 32.6 µs / 145 µs (4.4x) | 71.3 µs / 259 µs (3.6x) |
| `host::uptime()` | sysinfo `System::uptime` | 20.6 ns / 2.43 µs (118.0x) | 35 ns / 3.18 µs (90.9x) | 20.6 ns / 6.52 µs (316.5x) | 2.9 ns / 7.6 ns (2.6x) | 29.1 ns / 448 ns (15.4x) | 36 ns / 1.03 µs (28.6x) |
| `host::processes()` | sysinfo process refresh, count | 46.4 µs / 2.18 ms (47.0x) | 44.9 µs / 3.25 ms (72.5x) | 28.2 µs / 48.5 µs (1.7x) | 10.6 µs / 2.06 ms (194.2x) | 6.21 µs / 3.1 ms (499.2x) | 10.6 µs / 5.67 ms (533.9x) |
| `device::id(app)` | machine-uid `get` + keyed BLAKE3 | 1.92 µs / 2.04 µs (1.1x) | 2.64 µs / 2.83 µs (1.1x) | n/a | 7.58 µs / 8.48 µs (1.1x) | 1.25 µs / 1.68 µs (1.3x) | 2.77 µs / 3.28 µs (1.2x) |

| Reports, warm | Linux x86-64 | Linux Arm64 | Docker 1 GiB, 2 CPUs | Windows | macOS Apple M1 | macOS Intel |
|---|---|---|---|---|---|---|
| `summary()` | 39.1 µs | 46.4 µs | 95 µs | 2.54 µs | 3.48 µs | 6.85 µs |
| `readiness::report(Database)` | 81.7 µs | 82.7 µs | 155 µs | 561 µs | 7.16 µs | 14.8 µs |
| `security::posture()` | 173 µs | 418 µs | 206 µs | 78.6 µs | 140 ns | 326 ns |

## Cold

| First call, fresh process | Compared with | Linux x86-64 | Linux Arm64 | Docker 1 GiB, 2 CPUs | Windows | macOS Apple M1 | macOS Intel |
|---|---|---|---|---|---|---|---|
| `os::name()` | os_info get | 20.2 µs / 5.44 ms (269.4x) | 35.2 µs / 8.45 ms (240.1x) | 25.7 µs / 506 µs (19.7x) | 63.5 µs / 49.7 µs (0.8x) | 14.7 µs / 92.5 µs (6.3x) | 34.7 µs / 237 µs (6.8x) |
| `os::name()` | sysinfo System::name | 20.2 µs / 9 µs (0.4x) | 35.2 µs / 15.8 µs (0.4x) | 25.7 µs / 16.5 µs (0.6x) | 63.5 µs / 3.9 µs (0.1x) | 14.7 µs / 3 µs (0.2x) | 34.7 µs / 7.1 µs (0.2x) |
| `cpu::logical()` | num_cpus get | 14.2 µs / 54 µs (3.8x) | 34.2 µs / 84.7 µs (2.5x) | 17.6 µs / 76.3 µs (4.3x) | 8.6 µs / 3.4 µs (0.4x) | 7.5 µs / 2.2 µs (0.3x) | 14.2 µs / 3 µs (0.2x) |
| `cpu::physical()` | num_cpus get_physical | 39.1 µs / 59.7 µs (1.5x) | 78 µs / 104 µs (1.3x) | 44.5 µs / 82.8 µs (1.9x) | 20.2 µs / 8.2 µs (0.4x) | 7 µs / 4.6 µs (0.7x) | 16.7 µs / 8.1 µs (0.5x) |
| `mem::snapshot()` | sysinfo memory + cgroup_limits | 81.5 µs / 62.5 µs (0.8x) | 125 µs / 80.7 µs (0.6x) | 143 µs / 114 µs (0.8x) | 9.3 µs / 100 µs (10.8x) | 16.7 µs / 56.6 µs (3.4x) | 22.9 µs / 55.1 µs (2.4x) |
| `device::id(app)` | machine-uid get + keyed blake3 | 11.6 µs / 9.5 µs (0.8x) | 19 µs / 14.4 µs (0.8x) | 15.1 µs / 15 µs (1.0x) | 59.9 µs / 45.8 µs (0.8x) | 24.1 µs / 26.1 µs (1.1x) | 69 µs / 77 µs (1.1x) |
| `summary()` | | 322 µs | 418 µs | 488 µs | 210 µs | 61.1 µs | 104 µs |

## Footprint

| Measure | Target | Measured |
|---|---|---|
| Third-party runtime dependencies | 0 | 0 by default (clock-lib, id-forge, path-lib, and mod-rand through them, all first-party); `device-id` brings crypt-io's BLAKE3 stack; `--no-default-features`: none |
| Added to a stripped binary using every module, default features | at most 640 KiB (D-128) | 304 to 589 KiB |
| The same with `device-id` | at most 768 KiB | 337 to 685 KiB |
| Clean release build of sys-lib, its dependencies built | at most 10 s on a runner (a warning, not a failure: one macOS Intel run took 16.8 s) | 3.3 to 8.1 s |
| Descriptors held between calls | 0 (the guard 1) | 0, checked by `tests/descriptors.rs` |
| Allocations per scalar live reading | 0 | 0, checked by `tests/alloc.rs` |
| Threads started | 0 | 0 |

| Runner | Added, default features | Added, `device-id` | Baseline binary | Clean build |
|---|---|---|---|---|
| Linux x86-64 | 589 KiB | 685 KiB | 329 KiB | 5.0 s |
| Linux Arm64 | 514 KiB | 578 KiB | 325 KiB | 5.2 s |
| Windows | 487 KiB | 566 KiB | 128 KiB | 8.1 s |
| macOS Apple silicon | 304 KiB | 337 KiB | 335 KiB | 3.3 s |
| macOS Intel | 317 KiB | 407 KiB | 320 KiB | 6.3 s |

## Below the bar

Every reading not at least 20% ahead, with the reason as far as it is known. Those marked **open** are carried into the pre-1.0 pass; none is final.

| Reading | Where | Result | Reason |
|---|---|---|---|
| `mem::snapshot()` warm | macOS | 1.0x, 1.2x | Level: both read `host_statistics64` and `vm.swapusage`, now by number on both sides (0.7x and 0.8x in 0.8). No cheaper source gives the same values (D-137). |
| `net::interfaces()` warm | Linux Arm64 | 1.2x | Up from 1.1x (D-129). sys-lib fills each interface's kind, speed, and MTU from sysfs, which sysinfo does not report, so the data is not equal; on x86-64 and in Docker it is 1.7x and 2.0x ahead. |
| `device::id(app)` warm and cold | every platform | 0.8x to 1.3x | Identifiers are never cached (threat T1), so both sides read the same source on every call and the hash is the same. macOS now uses `gethostuuid`, as machine-uid does (0.2x to 0.5x before, D-136); what is left is the keyed hash and the wipe of the identifier buffer. |
| `os::name()` cold against os_info | Windows | 0.8x | **Open.** Both make the same calls (`RtlGetVersion`, one registry key); sys-lib also reads `UBR` and `EditionID` and fills every OS fact into one cache. A faster registry path made no difference on the runners (D-132). |
| `os::name()` cold against sysinfo | everywhere | 0.1x to 0.6x | Not the plan's comparator: sysinfo's `System::name` reads only the distribution name, while the first `os::name()` fills every OS fact. Against os_info, the comparator in the plan, it is 6x to 269x ahead outside Windows. |
| `cpu::logical()`, `cpu::physical()` cold | Windows | 0.4x (a few µs) | Not equal correctness: num_cpus reads only the calling thread's processor group, so it undercounts past 64 logical processors; sys-lib asks every group. Once per process. |
| `cpu::logical()`, `cpu::physical()` cold | macOS | 0.2x to 0.7x (a few µs) | **Open.** One `host_info` call now gives both counts (D-138); the difference left is first-call cost outside the call, and num_cpus counts online CPUs. On Linux, the target platform for this row, both are 1.3x to 4.3x ahead. |
| `mem::snapshot()` cold | Linux, Docker | 0.6x to 0.8x | The first call finds the process's cgroup and caches the paths, which makes every later call cheaper (1.4x to 1.9x ahead warm, with the container limit). |

## Reproducing

```bash
cd bench
cargo bench --bench readings          # warm
cargo run --release --bin cold 200    # cold
bash gate.sh ../base .. 3             # the regression gate against another checkout
```
