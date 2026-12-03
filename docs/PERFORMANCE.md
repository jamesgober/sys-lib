# Performance

Measured for 0.8.0 on GitHub's runners, the same machines for every change, by the `Bench` workflow (`.github/workflows/bench.yml`) on the release pull request. The targets and the bar are in `dev/PLAN.md` section 18: at least 20% faster than the best competitor for each reading, at equal correctness, or a recorded reason.

## Machines

| Runner | Processor | CPUs | Memory |
|---|---|---|---|
| Linux x86-64 (`ubuntu-24.04`) | AMD EPYC 7763 | 4 | 16 GB |
| Linux Arm64 (`ubuntu-24.04-arm`) | Arm64 (the runner reports no model name) | 4 | 16 GB |
| Docker (`ubuntu:24.04` on the x86-64 runner) | the same | `--cpus=2` | `--memory=1g` |
| Windows (`windows-latest`) | AMD EPYC 7763 | 4 | 16 GB |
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
| `os::name()`, warm | sysinfo `System::name` | 5.5 ns / 1.54 µs (280.0x) | 0.9 ns / 2.58 µs (2866.7x) | 5.5 ns / 2.8 µs (509.1x) | 3.9 ns / 38 ns (9.9x) | 1.6 ns / 1.31 µs (818.8x) | 1.4 ns / 1.69 µs (1207.1x) |
| `cpu::physical()`, warm | num_cpus `get_physical` | 1 ns / 34.5 µs (34490.0x) | 0.8 ns / 12.4 µs (15562.5x) | 1 ns / 34.6 µs (34600.0x) | 1 ns / 2.5e+02 ns (252.6x) | 1.5 ns / 1.32 µs (880.0x) | 1 ns / 1.79 µs (1790.0x) |
| `cpu::has(Avx2)` | raw-cpuid | 1.1 ns / 3.77 µs (3427.3x) | n/a | 1.1 ns / 3.78 µs (3436.4x) | 1 ns / 11.9 µs (11910.0x) | n/a | 1.2 ns / 20.4 µs (17000.0x) |
| `mem::snapshot()` | sysinfo `refresh_memory` + `cgroup_limits` | 10.1 µs / 17.9 µs (1.8x) | 13.8 µs / 24.8 µs (1.8x) | 20.6 µs / 30.2 µs (1.5x) | 6e+02 ns / 7.65 µs (12.8x) | 1.85 µs / 1.47 µs (0.8x) | 3.15 µs / 2.22 µs (0.7x) |
| `cpu::Sampler::sample()` | sysinfo `refresh_cpu_usage` + global | 6.5 µs / 72.3 µs (11.1x) | 6.25 µs / 71.5 µs (11.4x) | 6.71 µs / 83 µs (12.4x) | 5.32 µs / 138 µs (25.9x) | 7.13 µs / 63.6 µs (8.9x) | 14.9 µs / 63.4 µs (4.3x) |
| `process::memory()` | sysinfo refresh of this pid | 1.52 µs / 13.3 µs (8.8x) | 2.63 µs / 20.5 µs (7.8x) | 1.81 µs / 15.9 µs (8.8x) | 1.4e+02 ns / 1.2 ms (8421.1x) | 8.1e+02 ns / 23.9 µs (29.7x) | 1.27 µs / 39.4 µs (31.1x) |
| `disk::list()` | sysinfo `Disks::new_with_refreshed_list` | 31.9 µs / 70.9 µs (2.2x) | 49 µs / 110 µs (2.2x) | 21.6 µs / 70.5 µs (3.3x) | 75.4 µs / 116 µs (1.5x) | 81.5 µs / 8.34 ms (102.3x) | 138 µs / 12 ms (86.9x) |
| `disk::IoSampler::sample()` | sysinfo `Disks::refresh` (usage) | 13.1 µs / 34.5 µs (2.6x) | 14.4 µs / 45.6 µs (3.2x) | 14.8 µs / 59.8 µs (4.0x) | 11.1 µs / 97.9 µs (8.8x) | 55 µs / 7.34 ms (133.4x) | 47.6 µs / 10.9 ms (229.8x) |
| `net::interfaces()` | sysinfo `Networks::new_with_refreshed_list` | 58.8 µs / 81 µs (1.4x) | 660 µs / 711 µs (1.1x) | 42.8 µs / 63 µs (1.5x) | 698 µs / 981 µs (1.4x) | 40.6 µs / 184 µs (4.5x) | 71.2 µs / 257 µs (3.6x) |
| `host::uptime()` | sysinfo `System::uptime` | 23 ns / 1.82 µs (78.1x) | 35 ns / 3.19 µs (91.1x) | 23 ns / 2.33 µs (100.0x) | 2 ns / 5.2 ns (2.6x) | 37 ns / 5.4e+02 ns (14.8x) | 36 ns / 1.03 µs (28.8x) |
| `host::processes()` | sysinfo process refresh, count | 47.6 µs / 2.27 ms (47.7x) | 44.7 µs / 3.17 ms (70.9x) | 14.6 µs / 21.8 µs (1.5x) | 7.22 µs / 1.18 ms (163.4x) | 8.56 µs / 4.85 ms (566.6x) | 9.58 µs / 4.83 ms (504.2x) |
| `device::id(app)` | machine-uid `get` + keyed BLAKE3 | 1.6 µs / 1.71 µs (1.1x) | 2.64 µs / 2.99 µs (1.1x) | n/a | 4.87 µs / 5.71 µs (1.2x) | 8.64 µs / 2.01 µs (0.2x) | 21.1 µs / 3.34 µs (0.2x) |

| Reports, warm | Linux x86-64 | Linux Arm64 | Docker 1 GiB, 2 CPUs | Windows | macOS Apple M1 | macOS Intel |
|---|---|---|---|---|---|---|
| `summary()` | 31.1 µs | 46.9 µs | 37.8 µs | 1.74 µs | 4.87 µs | 7.57 µs |
| `readiness::report(Database)` | 54.4 µs | 83 µs | 62.4 µs | 362 µs | 9.36 µs | 15 µs |
| `security::posture()` | 212 µs | 394 µs | 79.4 µs | 50.9 µs | 1.9e+02 ns | 3.2e+02 ns |

## Cold

| First call, fresh process | Compared with | Linux x86-64 | Linux Arm64 | Docker 1 GiB, 2 CPUs | Windows | macOS Apple M1 | macOS Intel |
|---|---|---|---|---|---|---|---|
| `os::name()` | os_info get | 18.5 µs / 5.09 ms (275.3x) | 36.8 µs / 8.03 ms (218.2x) | 20.1 µs / 446 µs (22.2x) | 49.1 µs / 35.8 µs (0.7x) | 19.8 µs / 106 µs (5.3x) | 41.4 µs / 222 µs (5.4x) |
| `os::name()` | sysinfo System::name | 18.5 µs / 8 µs (0.4x) | 36.8 µs / 19.1 µs (0.5x) | 20.1 µs / 9.6 µs (0.5x) | 49.1 µs / 3.9 µs (0.1x) | 19.8 µs / 2.6 µs (0.1x) | 41.4 µs / 6.2 µs (0.1x) |
| `cpu::logical()` | num_cpus get | 13.3 µs / 46.6 µs (3.5x) | 37.1 µs / 86.7 µs (2.3x) | 13 µs / 41.4 µs (3.2x) | 8.5 µs / 5 µs (0.6x) | 6.4 µs / 2 µs (0.3x) | 13.7 µs / 1.8 µs (0.1x) |
| `cpu::physical()` | num_cpus get_physical | 49.6 µs / 48.7 µs (1.0x) | 104 µs / 102 µs (1.0x) | 50.6 µs / 48.5 µs (1.0x) | 17.8 µs / 7.7 µs (0.4x) | 7.2 µs / 3.5 µs (0.5x) | 20.4 µs / 7.8 µs (0.4x) |
| `mem::snapshot()` | sysinfo memory + cgroup_limits | 72.2 µs / 59 µs (0.8x) | 126 µs / 84 µs (0.7x) | 79.7 µs / 73 µs (0.9x) | 11.3 µs / 86.6 µs (7.7x) | 15.8 µs / 34 µs (2.2x) | 24.7 µs / 53.5 µs (2.2x) |
| `device::id(app)` | machine-uid get + keyed blake3 | 14.6 µs / 11.3 µs (0.8x) | 22.4 µs / 14.8 µs (0.7x) | 14.1 µs / 12.5 µs (0.9x) | 44.2 µs / 34.3 µs (0.8x) | 70.6 µs / 25.7 µs (0.4x) | 147 µs / 72.5 µs (0.5x) |
| `summary()` | | 267 µs | 413 µs | 279 µs | 164 µs | 63.4 µs | 113 µs |

## Footprint

| Measure | Target | Measured |
|---|---|---|
| Third-party runtime dependencies | 0 | 0 by default (clock-lib, id-forge, path-lib, and mod-rand through them, all first-party); `device-id` brings crypt-io's BLAKE3 stack; `--no-default-features`: none |
| Added to a stripped binary using every module | under 300 KiB [est.] | 337 to 670 KiB, below |
| Clean release build of the crate | under 2 s [est.] | 17 to 27 s on a shared 32-CPU machine (not measured on the runners) |
| Descriptors held between calls | 0 (the guard 1) | 0, checked by `tests/descriptors.rs` |
| Allocations per scalar live reading | 0 | 0, checked by `tests/alloc.rs` |
| Threads started | 0 | 0 |

| Runner | Added | Baseline binary | With every module |
|---|---|---|---|
| Linux x86-64 | 670 KiB | 329 KiB | 1000 KiB |
| Linux Arm64 | 512 KiB | 324 KiB | 837 KiB |
| Windows | 565 KiB | 127 KiB | 693 KiB |
| macOS Apple M1 | 337 KiB | 334 KiB | 672 KiB |
| macOS Intel | 403 KiB | 320 KiB | 724 KiB |

## Below the bar

Every reading not at least 20% ahead, with the reason as far as it is known. Those marked **open** are carried into the pre-1.0 pass; none is final.

| Reading | Where | Result | Reason |
|---|---|---|---|
| `mem::snapshot()` warm | macOS | 0.8x, 0.7x | **Open.** Up from 0.3x and 0.4x in 0.7, now that the host port is kept instead of fetched on every reading. sys-lib also reads the swap usage and the memory pressure level, which sysinfo's memory refresh leaves out. |
| `net::interfaces()` warm | Linux Arm64 | 1.1x | **Open.** sys-lib fills each interface's kind, speed, and MTU from sysfs, which sysinfo does not report, so the data is not equal; on x86-64 and in Docker it is 1.4x and 1.5x ahead. |
| `device::id(app)` warm and cold | Linux, Windows; macOS | 0.7x to 1.2x; 0.2x to 0.5x | Identifiers are never cached (threat T1), so both sides read the same source on every call and the hash is the same. **Open** on macOS, where the IOKit lookup still costs 9 to 21 µs against 2 to 3 µs (11 to 32 µs in 0.7, before it went by path). |
| `os::name()` cold against os_info | Windows | 0.7x | **Open.** The first call fills every OS fact (name, version, build, edition) from the registry in one cache; os_info reads fewer values. |
| `os::name()` cold against sysinfo | everywhere | 0.1x to 0.5x | Not the plan's comparator: sysinfo's `System::name` reads only the distribution name, while the first `os::name()` fills every OS fact. Against os_info, the comparator in the plan, it is 5x to 275x ahead outside Windows. |
| `cpu::logical()`, `cpu::physical()` cold | Windows, macOS | 0.1x to 0.6x (a few µs) | **Open.** Both sides make one or two system calls; the difference is a few microseconds, likely the first execution of a larger binary's code. On Linux, the target platform for this row, `cpu::logical()` is 2x to 4x ahead. |
| `cpu::physical()` cold | Linux | 1.0x | **Open.** sys-lib reads the topology files (one list per package), num_cpus parses `/proc/cpuinfo`; on 4-CPU runners the walk is as costly as the parse. |
| `mem::snapshot()` cold | Linux, Docker | 0.7x to 0.9x | The first call finds the process's cgroup and caches the paths, which makes every later call cheaper (1.5x to 1.8x ahead warm, with the container limit). |
| Binary size | every platform | 337 to 670 KiB | The estimate counted sys-lib's code only; the measurement includes the parts of std that every module brings (formatting, filesystem, errors). D-103 removed 26 KiB of duplicated generic code. |
| Build time | | 17 to 27 s | The estimate was for a crate a tenth of this size (47 000 lines today). |

## Reproducing

```bash
cd bench
cargo bench --bench readings          # warm
cargo run --release --bin cold 200    # cold
bash gate.sh ../base .. 3             # the regression gate against another checkout
```
