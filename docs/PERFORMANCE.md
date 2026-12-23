# Performance

Measured for 0.9.2 on GitHub's runners, the same machines for every change, by the `Bench` workflow (`.github/workflows/bench.yml`) on the released commit. The hosted machines differ from run to run, so a ratio near 1.2x can land on either side of it; where another run of the same week disagreed, the text below says so. The targets and the bar are in `dev/PLAN.md` section 18: at least 20% faster than the best competitor for each reading, at equal correctness, or a recorded reason.

## Machines

| Runner | Processor | CPUs | Memory |
|---|---|---|---|
| Linux x86-64 (`ubuntu-24.04`) | AMD EPYC 9V74 | 4 | 16 GB |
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
| `os::name()`, warm | sysinfo `System::name` | 6 ns / 5.16 µs (860.0x) | 0.9 ns / 1.84 µs (2044.4x) | 6.5 ns / 10.8 µs (1661.5x) | 7.3 ns / 48.8 ns (6.7x) | 1.5 ns / 1.24 µs (826.7x) | 1.8 ns / 2.09 µs (1161.1x) |
| `cpu::physical()`, warm | num_cpus `get_physical` | 0.5 ns / 67.4 µs (134760.0x) | 1 ns / 8.91 µs (8910.0x) | 0.6 ns / 72.3 µs (120583.3x) | 0.6 ns / 668 ns (1112.7x) | 1.2 ns / 1.14 µs (950.0x) | 0.6 ns / 2.14 µs (3566.7x) |
| `cpu::has(Avx2)` | raw-cpuid | 0.8 ns / 2.35 µs (2937.5x) | n/a | 0.9 ns / 3 µs (3333.3x) | 0.9 ns / 13.9 µs (15422.2x) | n/a | 1.1 ns / 27.1 µs (24618.2x) |
| `mem::snapshot()` | sysinfo `refresh_memory` + `cgroup_limits` | 26.3 µs / 42.8 µs (1.6x) | 10.5 µs / 19.3 µs (1.8x) | 66.7 µs / 93.5 µs (1.4x) | 1.29 µs / 8.98 µs (7.0x) | 1.41 µs / 1.6 µs (1.1x) | 3.61 µs / 4.93 µs (1.4x) |
| `cpu::Sampler::sample()` | sysinfo `refresh_cpu_usage` + global | 12.4 µs / 66.9 µs (5.4x) | 5.49 µs / 59.9 µs (10.9x) | 15.3 µs / 70.1 µs (4.6x) | 7.19 µs / 119 µs (16.5x) | 6.52 µs / 70.9 µs (10.9x) | 57 µs / 197 µs (3.5x) |
| `process::memory()` | sysinfo refresh of this pid | 5.24 µs / 39.5 µs (7.5x) | 1.88 µs / 15.1 µs (8.0x) | 7.18 µs / 55.7 µs (7.8x) | 309 ns / 1.58 ms (5108.3x) | 662 ns / 20.9 µs (31.6x) | 2.09 µs / 94.5 µs (45.2x) |
| `disk::list()` | sysinfo `Disks::new_with_refreshed_list` | 93.2 µs / 191 µs (2.1x) | 36.2 µs / 79.6 µs (2.2x) | 93.3 µs / 221 µs (2.4x) | 172 µs / 233 µs (1.4x) | 101 µs / 9.76 ms (96.9x) | 195 µs / 19 ms (97.3x) |
| `disk::IoSampler::sample()` | sysinfo `Disks::refresh` (usage) | 30.3 µs / 80.6 µs (2.7x) | 11 µs / 33.6 µs (3.1x) | 41.1 µs / 188 µs (4.6x) | 18.2 µs / 204 µs (11.2x) | 39 µs / 9.87 ms (252.9x) | 76.2 µs / 16.6 ms (217.7x) |
| `net::interfaces()` | sysinfo `Networks::new_with_refreshed_list` | 687 µs / 828 µs (1.2x) | 77.8 µs / 133 µs (1.7x) | 122 µs / 242 µs (2.0x) | 1.42 ms / 2.11 ms (1.5x) | 37.1 µs / 158 µs (4.3x) | 131 µs / 372 µs (2.8x) |
| `host::uptime()` | sysinfo `System::uptime` | 24.3 ns / 5.88 µs (242.0x) | 31.6 ns / 2.27 µs (71.8x) | 29.2 ns / 8.52 µs (291.8x) | 3.8 ns / 8.1 ns (2.1x) | 33.1 ns / 555 ns (16.8x) | 42.7 ns / 1.64 µs (38.4x) |
| `host::processes()` | sysinfo process refresh, count | 83.1 µs / 5.52 ms (66.4x) | 32.7 µs / 2.01 ms (61.5x) | 36.1 µs / 64.5 µs (1.8x) | 7.86 µs / 1.54 ms (195.9x) | 7.17 µs / 4.38 ms (610.9x) | 12.6 µs / 12.6 ms (998.4x) |
| `device::id(app)` | machine-uid `get` + keyed BLAKE3 | 4.77 µs / 5.3 µs (1.1x) | 1.96 µs / 2 µs (1.0x) | n/a | 7.02 µs / 7.86 µs (1.1x) | 1.48 µs / 1.65 µs (1.1x) | 3.33 µs / 4.39 µs (1.3x) |

| Reports, warm | Linux x86-64 | Linux Arm64 | Docker 1 GiB, 2 CPUs | Windows | macOS Apple M1 | macOS Intel |
|---|---|---|---|---|---|---|
| `summary()` | 88.2 µs | 35.3 µs | 125 µs | 3.92 µs | 4.71 µs | 9.06 µs |
| `readiness::report(Database)` | 154 µs | 61.3 µs | 213 µs | 669 µs | 7.53 µs | 18.3 µs |
| `security::posture()` | 457 µs | 171 µs | 270 µs | 75.2 µs | 157 ns | 364 ns |

## Cold

| First call, fresh process | Compared with | Linux x86-64 | Linux Arm64 | Docker 1 GiB, 2 CPUs | Windows | macOS Apple M1 | macOS Intel |
|---|---|---|---|---|---|---|---|
| `os::name()` | os_info get | 23.6 µs / 6.66 ms (282.2x) | 20.5 µs / 4.31 ms (210.3x) | 36 µs / 709 µs (19.7x) | 50.8 µs / 39 µs (0.8x) | 24.9 µs / 153 µs (6.1x) | 53.2 µs / 255 µs (4.8x) |
| `os::name()` | sysinfo System::name | 23.6 µs / 11.4 µs (0.5x) | 20.5 µs / 7.6 µs (0.4x) | 36 µs / 22.2 µs (0.6x) | 50.8 µs / 2.3 µs (0.0x) | 24.9 µs / 3.6 µs (0.1x) | 53.2 µs / 7.5 µs (0.1x) |
| `cpu::logical()` | num_cpus get | 19.2 µs / 77.3 µs (4.0x) | 23.5 µs / 38 µs (1.6x) | 26 µs / 103 µs (4.0x) | 5.7 µs / 4.1 µs (0.7x) | 10.5 µs / 1.2 µs (0.1x) | 24.9 µs / 2.3 µs (0.1x) |
| `cpu::physical()` | num_cpus get_physical | 48 µs / 87.4 µs (1.8x) | 50.9 µs / 49.2 µs (1.0x) | 62.4 µs / 96.8 µs (1.6x) | 13 µs / 5.2 µs (0.4x) | 10.4 µs / 5.7 µs (0.5x) | 18.3 µs / 9.2 µs (0.5x) |
| `mem::snapshot()` | sysinfo memory + cgroup_limits | 113 µs / 87.3 µs (0.8x) | 67.3 µs / 49.1 µs (0.7x) | 182 µs / 151 µs (0.8x) | 8.2 µs / 63.3 µs (7.7x) | 22.1 µs / 61.3 µs (2.8x) | 26.7 µs / 76.3 µs (2.9x) |
| `device::id(app)` | machine-uid get + keyed blake3 | 15.5 µs / 13.8 µs (0.9x) | 13.8 µs / 7.7 µs (0.6x) | 23.7 µs / 24.5 µs (1.0x) | 64.3 µs / 58.6 µs (0.9x) | 28.3 µs / 28.6 µs (1.0x) | 94.2 µs / 92.5 µs (1.0x) |
| `summary()` | | 479 µs | 242 µs | 649 µs | 176 µs | 67.3 µs | 150 µs |

## Footprint

| Measure | Target | Measured |
|---|---|---|
| Third-party runtime dependencies | 0 | 0 by default (clock-lib, id-forge, path-lib, and mod-rand through them, all first-party); `device-id` brings crypt-io's BLAKE3 stack; `--no-default-features`: none |
| Added to a stripped binary using every module, default features | at most 640 KiB (D-128) | 304 to 589 KiB |
| The same with `device-id` | at most 768 KiB | 337 to 686 KiB |
| Clean release build of sys-lib, its dependencies built | at most 10 s on a runner (a warning, not a failure: one macOS Intel run took 16.8 s) | 3.1 to 9.2 s |
| Descriptors held between calls | 0 (the guard 1) | 0, checked by `tests/descriptors.rs` |
| Allocations per scalar live reading | 0 | 0, checked by `tests/alloc.rs` |
| Threads started | 0 | 0 |

| Runner | Added, default features | Added, `device-id` | Baseline binary | Clean build |
|---|---|---|---|---|
| Linux x86-64 | 589 KiB | 686 KiB | 329 KiB | 4.7 s |
| Linux Arm64 | 514 KiB | 578 KiB | 325 KiB | 3.1 s |
| Windows | 486 KiB | 568 KiB | 128 KiB | 7.5 s |
| macOS Apple silicon | 304 KiB | 337 KiB | 335 KiB | 4.9 s |
| macOS Intel | 318 KiB | 408 KiB | 320 KiB | 9.2 s |

## Every reading

What each function of [`API.md`](./API.md) costs: the first call in a fresh process (the median of 20 processes) / later calls (the median of up to 100 batches). `none` marks a machine with nothing to report, such as no battery or no limit, so the time is that of finding out; `n/a` a reading the machine does not have. GitHub gives a job whichever processor is free, so the same reading varies up to threefold between runs. The timing itself adds about a nanosecond, so nothing under 2 ns is told apart. Functions that wait for a window (`cpu::usage`, `mem::activity`, `disk::io`, `net::traffic`) take as long as the window.

| Reading | Linux x86-64 | Linux Arm64 | Docker 1 GiB, 2 CPUs | Windows | macOS Intel |
|---|---|---|---|---|---|
| `os::name()` | 19 µs / 2.1 ns | 45 µs / under 2 ns | 33 µs / 2.7 ns | 32 µs / 2.2 ns | 70 µs / 4.0 ns |
| `os::version()` | 19 µs / 2.1 ns | 45 µs / under 2 ns | 32 µs / 2.7 ns | 28 µs / 2.2 ns | 69 µs / 3.7 ns |
| `os::is_like()` | 19 µs / 6.3 ns | 46 µs / 8.5 ns | 31 µs / 10 ns | 30 µs / under 2 ns | 69 µs / 7.8 ns |
| `os::is_64bit()` | 19 µs / 4.7 ns | 44 µs / under 2 ns | 32 µs / 5.8 ns | 31 µs / 2.2 ns | 69 µs / 3.7 ns |
| `os::form_factor()` | 89 µs / 4.7 ns | 163 µs / under 2 ns | 196 µs / 5.8 ns | 67 µs / 2.4 ns | 86 µs / 3.4 ns |
| `cpu::name()` | 48 µs / 2.1 ns | 41 µs / 2.5 ns | 82 µs / 2.7 ns | 25 µs / 2.2 ns | 82 µs / 3.2 ns |
| `cpu::logical()` | 13 µs / under 2 ns | 35 µs / under 2 ns | 22 µs / under 2 ns | 2.5 µs / under 2 ns | 27 µs / 2.9 ns |
| `cpu::physical()` | 33 µs / under 2 ns | 78 µs / under 2 ns | 60 µs / under 2 ns | 6.8 µs / under 2 ns | 32 µs / 3.2 ns |
| `cpu::packages()` | 48 µs / under 2 ns | 103 µs / under 2 ns | 78 µs / 2.4 ns | 7.1 µs / 2.2 ns | 46 µs / 3.4 ns |
| `cpu::native_arch()` | 10 µs / 4.7 ns | 25 µs / under 2 ns | 17 µs / 5.8 ns | 1.1 µs / 2.2 ns | 24 µs / 3.8 ns |
| `cpu::available()` | 81 µs / 12 µs | 147 µs / 19 µs | 143 µs / 29 µs | 8.0 µs / 600 ns | 40 µs / 3.5 µs |
| `cpu::online()` | 16 µs / 2.0 µs | 44 µs / 3.3 µs | 31 µs / 7.4 µs | 3.5 µs / 196 ns | 42 µs / 3.2 µs |
| `cpu::count()` | 119 µs / 14 µs | 228 µs / 22 µs | 206 µs / 36 µs | 14 µs / 823 ns | 55 µs / 5.6 µs |
| `cpu::quota()` | 63 µs / 4.6 µs, none | 108 µs / 8.4 µs, none | 96 µs / 7.3 µs | 2.2 µs / 171 ns, none | 2.5 µs / 4.2 ns, none |
| `cpu::frequency()` | 9.0 µs / under 2 ns | 28 µs / under 2 ns | 15 µs / 2.4 ns | 23 µs / 2.2 ns | 28 µs / 2.9 ns |
| `cpu::current_frequency()` | 27 µs / 16 µs, none | 58 µs / 22 µs, none | 42 µs / 28 µs, none | 7.8 µs / 350 ns | 2.5 µs / 2.8 ns, none |
| `cpu::features()` | 11 µs / under 2 ns | 1.0 µs / 2.0 ns | 5.3 µs / under 2 ns | 22 µs / under 2 ns | 76 µs / 2.9 ns |
| `cpu::topology()` | 1.4 ms / under 2 ns | 2.4 ms / under 2 ns | 3.9 ms / 2.4 ns | 24 µs / 2.2 ns | 120 µs / 3.4 ns |
| `cpu::caches()` | 1.4 ms / under 2 ns | 2.4 ms / under 2 ns | 3.9 ms / 2.4 ns | 24 µs / 2.2 ns | 104 µs / 4.2 ns |
| `cpu::numa_nodes()` | 1.4 ms / under 2 ns | 2.4 ms / under 2 ns | 3.9 ms / 2.4 ns | 19 µs / 2.2 ns | 124 µs / 3.9 ns |
| `cpu::times()` | 20 µs / 6.3 µs | 34 µs / 6.3 µs | 28 µs / 14 µs | 8.9 µs / 4.8 µs | 96 µs / 45 µs |
| `cpu::Sampler::sample()` | 7.4 µs / 6.4 µs | 7.7 µs / 6.3 µs | 15 µs / 14 µs | 5.6 µs / 4.9 µs | 51 µs / 51 µs |
| `cpu::Sampler::sample_per_core()` | 8.4 µs / 7.1 µs | 8.8 µs / 6.7 µs | 15 µs / 14 µs | 14 µs / 9.8 µs | 60 µs / 61 µs |
| `cpu::load()` | 9.6 µs / 1.6 µs | 26 µs / 2.7 µs | 17 µs / 6.2 µs | 400 ns / under 2 ns, none | 12 µs / 1.7 µs |
| `cpu::pressure()` | 58 µs / 2.8 µs | 108 µs / 4.5 µs | 99 µs / 8.7 µs | 300 ns / under 2 ns, none | 2.4 µs / 4.2 ns, none |
| `mem::total()` | 73 µs / 10 µs | 129 µs / 14 µs | 116 µs / 21 µs | 5.6 µs / 533 ns | 30 µs / 18 ns |
| `mem::used()` | 72 µs / 10 µs | 149 µs / 14 µs | 145 µs / 43 µs | 6.2 µs / 543 ns | 38 µs / 2.9 µs |
| `mem::used_percent()` | 75 µs / 10 µs | 124 µs / 14 µs | 143 µs / 44 µs | 5.8 µs / 541 ns | 44 µs / 2.7 µs |
| `mem::snapshot()` | 74 µs / 10 µs | 125 µs / 14 µs | 159 µs / 57 µs | 5.4 µs / 545 ns | 45 µs / 3.2 µs |
| `mem::host_total()` | 66 µs / 5.4 µs | 108 µs / 6.2 µs | 108 µs / 13 µs | 2.9 µs / 331 ns | 31 µs / 25 ns |
| `mem::host_free()` | 66 µs / 5.4 µs | 109 µs / 6.1 µs | 109 µs / 13 µs | 3.4 µs / 329 ns | 41 µs / 2.6 µs |
| `mem::limit()` | 75 µs / 10 µs, none | 126 µs / 14 µs, none | 131 µs / 34 µs | 6.0 µs / 532 ns, none | 30 µs / 27 ns, none |
| `mem::swap()` | 66 µs / 5.5 µs | 114 µs / 6.2 µs | 107 µs / 13 µs | 2.9 µs / 336 ns | 33 µs / 1.7 µs |
| `mem::page_size()` | 2.5 µs / under 2 ns | 6.9 µs / under 2 ns | 3.4 µs / 2.4 ns | 2.8 µs / 2.3 ns | 22 µs / 3.8 ns |
| `mem::pressure()` | 59 µs / 2.8 µs | 104 µs / 4.5 µs | 101 µs / 8.7 µs | 9.5 µs / 873 ns | 22 µs / 4.5 µs |
| `mem::events()` | 58 µs / 2.2 µs | 142 µs / 3.8 µs | 100 µs / 7.7 µs | 400 ns / under 2 ns, none | 2.8 µs / 2.3 ns, none |
| `mem::Sampler::sample()` | 15 µs / 12 µs | 16 µs / 14 µs | 34 µs / 31 µs | 1.3 µs / 176 ns | 9.8 µs / 3.0 µs |
| `mem::huge_pages()` | 23 µs / 7.4 µs | 42 µs / 9.5 µs | 36 µs / 20 µs | 2.8 µs / 2.9 ns | 2.9 µs / 2.7 ns, none |
| `mem::modules()` | n/a | n/a | n/a | 41 µs / 149 ns | 285 µs / 92 µs |
| `disk::space()` | 3.5 µs / 388 ns | 11 µs / 527 ns | 5.9 µs / 1.3 µs | 35 µs / 6.1 µs | 20 µs / 2.4 µs |
| `disk::list()` | 63 µs / 32 µs | 134 µs / 50 µs | 99 µs / 70 µs | 218 µs / 77 µs | 635 µs / 307 µs |
| `disk::of()` | 39 µs / 17 µs | 87 µs / 23 µs | 68 µs / 49 µs | 328 µs / 165 µs | 654 µs / 286 µs |
| `disk::io_totals()` | 30 µs / 13 µs | 54 µs / 15 µs | 52 µs / 35 µs | 54 µs / 10 µs | 379 µs / 126 µs |
| `disk::io_counters()` | 29 µs / 13 µs | 51 µs / 15 µs | 53 µs / 36 µs | 46 µs / 11 µs | 462 µs / 182 µs |
| `disk::IoSampler::sample()` | 15 µs / 13 µs | 16 µs / 15 µs | 38 µs / 35 µs | 12 µs / 10 µs | 136 µs / 104 µs |
| `disk::pressure()` | 58 µs / 2.9 µs | 113 µs / 4.5 µs | 98 µs / 8.7 µs | 200 ns / under 2 ns, none | 2.9 µs / 4.3 ns, none |
| `net::interfaces()` | 89 µs / 48 µs | 773 µs / 595 µs | 142 µs / 99 µs | 2.3 ms / 821 µs | 203 µs / 157 µs |
| `net::primary()` | 104 µs / 56 µs | 824 µs / 656 µs | 166 µs / 120 µs | 2.8 ms / 812 µs | 373 µs / 201 µs |
| `net::addresses()` | 40 µs / 13 µs | 104 µs / 20 µs | 60 µs / 31 µs | 2.3 ms / 462 µs | 114 µs / 36 µs |
| `net::dns()` | 16 µs / 4.3 µs | 32 µs / 3.0 µs | 20 µs / 6.8 µs | 2.2 ms / 613 µs | 3.2 ms / 442 µs |
| `net::totals()` | 15 µs / 5.0 µs | 40 µs / 8.1 µs | 27 µs / 15 µs | 438 µs / 277 µs | 137 µs / 84 µs |
| `net::counters()` | 18 µs / 5.0 µs | 45 µs / 8.3 µs | 28 µs / 13 µs | 431 µs / 270 µs | 145 µs / 102 µs |
| `net::Sampler::sample()` | 6.9 µs / 5.0 µs | 10 µs / 8.1 µs | 14 µs / 13 µs | 298 µs / 284 µs | 113 µs / 108 µs |
| `net::connections()` | 37 µs / 22 µs | 75 µs / 35 µs | 92 µs / 74 µs | 92 µs / 5.9 µs | 23 µs / 6.6 µs |
| `host::name()` | 7.4 µs / 1.7 µs | 18 µs / 2.7 µs | 14 µs / 6.7 µs | 24 µs / 28 ns | 28 µs / 3.4 µs |
| `host::uptime()` | 1.3 µs / 24 ns | 3.5 µs / 34 ns | 1.9 µs / 25 ns | 1.0 µs / 2.8 ns | 15 µs / 59 ns |
| `host::boot_time()` | 19 µs / 7.2 µs | 31 µs / 6.1 µs | 26 µs / 14 µs | 2.6 µs / 2.2 ns | 20 µs / 3.5 µs |
| `host::processes()` | 88 µs / 47 µs | 160 µs / 44 µs | 50 µs / 32 µs | 27 µs / 6.9 µs | 121 µs / 18 µs |
| `host::open_files()` | 9.5 µs / 1.8 µs | 24 µs / 2.9 µs | 16 µs / 7.4 µs | 21 µs / 6.9 µs | 27 µs / 8.0 µs |
| `host::timezone()` | 13 µs / 667 ns | 35 µs / 938 ns | 16 µs / 2.8 µs | 206 µs / 245 ns | 1.1 ms / 7.4 µs |
| `host::locale()` | 3.9 µs / under 2 ns | 8.0 µs / 2.5 ns | 4.1 µs / 2.4 ns | 40 µs / 2.2 ns | 49 µs / 4.0 ns |
| `host::model()` | 35 µs / under 2 ns | 86 µs / under 2 ns | 103 µs / 2.4 ns | 26 µs / 2.2 ns | 491 µs / 3.8 ns |
| `host::firmware()` | 36 µs / 2.1 ns | 87 µs / under 2 ns | 103 µs / 2.7 ns | 27 µs / 2.3 ns | 466 µs / 3.9 ns |
| `host::board()` | 35 µs / under 2 ns | 89 µs / 2.6 ns | 103 µs / 2.4 ns | 28 µs / 2.2 ns | 523 µs / 4.2 ns |
| `host::clock_sync()` | 1.6 µs / 634 ns | 3.2 µs / 899 ns | 2.3 µs / 1.4 µs | 300 ns / under 2 ns, none | 7.4 µs / 846 ns, none |
| `host::sessions()` | 11 µs / 2.9 µs | 31 µs / 4.8 µs | 10 µs / 4.0 µs | 2.2 ms / 737 µs | 177 µs / 87 µs |
| `virt::detect()` | 80 µs / under 2 ns | 159 µs / under 2 ns | 181 µs / 2.4 ns | 52 µs / 2.2 ns | 88 µs / 3.9 ns |
| `virt::cloud()` | 96 µs / 4.7 ns | 194 µs / under 2 ns | 243 µs / 5.8 ns | 56 µs / 2.2 ns | 9.2 µs / 3.2 ns |
| `power::has_battery()` | 8.3 µs / 4.7 ns | 30 µs / under 2 ns | 17 µs / 5.8 ns | 2.6 µs / 2.2 ns | 720 µs / 3.4 ns |
| `power::battery()` | 8.6 µs / 2.6 µs, none | 28 µs / 4.8 µs, none | 21 µs / 12 µs, none | 2.2 µs / 95 ns, none | 688 µs / 135 µs, none |
| `power::on_ac()` | 7.5 µs / 1.5 µs, none | 27 µs / 2.8 µs, none | 16 µs / 6.8 µs, none | 1.8 µs / 91 ns | 1.5 ms / 377 µs |
| `process::id()` | 2.9 µs / 108 ns | 6.5 µs / 211 ns | 3.5 µs / 385 ns | 800 ns / 2.2 ns | 7.5 µs / 13 ns |
| `process::parent_id()` | 15 µs / 3.8 µs | 34 µs / 5.2 µs | 25 µs / 13 µs | 1.2 ms / 2.2 ns | 5.5 µs / 441 ns |
| `process::memory()` | 11 µs / 1.6 µs | 29 µs / 2.8 µs | 19 µs / 6.6 µs | 1.7 µs / 127 ns | 12 µs / 1.8 µs |
| `process::peak_memory()` | 16 µs / 4.0 µs | 32 µs / 5.4 µs | 26 µs / 13 µs | 1.7 µs / 126 ns | 8.6 µs / 872 ns |
| `process::memory_detail()` | 18 µs / 5.8 µs | 33 µs / 6.8 µs | 29 µs / 14 µs | 2.9 µs / 443 ns | 24 µs / 4.8 µs |
| `process::cpu_time()` | 2.1 µs / 254 ns | 5.4 µs / 386 ns | 3.4 µs / 795 ns | 1.2 µs / 96 ns | 7.9 µs / 727 ns |
| `process::threads()` | 16 µs / 4.2 µs | 31 µs / 5.5 µs | 27 µs / 13 µs | 1.3 ms / 1.2 ms | 11 µs / 1.3 µs |
| `process::open_files()` | 14 µs / 2.4 µs | 28 µs / 3.7 µs | 24 µs / 8.0 µs | 800 ns / 87 ns | 17 µs / 3.3 µs |
| `process::limits()` | 3.2 µs / 688 ns | 7.9 µs / 1.2 µs | 5.4 µs / 2.2 µs | 1.6 µs / 196 ns | 14 µs / 2.8 µs |
| `process::started_at()` | 27 µs / 9.9 µs | 49 µs / 10 µs | 42 µs / 23 µs | 1.2 µs / 97 ns | 17 µs / 1.3 µs |
| `process::user()` | 38 µs / 4.1 µs | 74 µs / 6.1 µs | 71 µs / 11 µs | 543 µs / 12 µs | 3.5 ms / 1.7 µs |
| `process::is_elevated()` | 2.8 µs / 103 ns | 6.3 µs / 213 ns | 3.9 µs / 399 ns | 3.9 µs / 667 ns | 6.6 µs / 547 ns |
| `process::io()` | 10 µs / 1.8 µs | 24 µs / 3.1 µs | 19 µs / 6.8 µs | 1.7 µs / 253 ns | 12 µs / 1.4 µs |
| `process::info()` | 100 µs / 33 µs | 169 µs / 42 µs | 184 µs / 88 µs | 2.5 ms / 13 µs | 3.8 ms / 22 µs |
| `process::launch()` | 92 µs / 2.1 ns | 180 µs / under 2 ns | 196 µs / 2.7 ns | 106 µs / 2.2 ns | 116 µs / 3.6 ns |
| `process::CpuSampler::sample()` | 12 µs / 304 ns | 29 µs / 439 ns | 23 µs / 826 ns | 3.1 µs / 140 ns | 33 µs / 1.1 µs |
| `process::Guard, taken and released` | 448 µs / 405 µs | 845 µs / 665 µs | 778 µs / 880 µs | 6.2 ms / 4.8 ms | 10 ms / 9.9 ms |
| `Instance::start()` | 51 µs / under 2 ns | 109 µs / under 2 ns | 89 µs / 2.4 ns | 687 µs / 2.2 ns | 3.6 ms / 3.4 ns |
| `Instance::uptime()` | 181 ns / 27 ns | 176 ns / 38 ns | 151 ns / 27 ns | 300 ns / 30 ns | 3.5 µs / 77 ns |
| `Instance::is_current_process()` | 337 ns / 109 ns | 432 ns / 211 ns | 601 ns / 392 ns | 500 ns / 2.9 ns | 870 ns / 15 ns |
| `gpu::list()` | 27 µs / 11 µs | 662 µs / 584 µs | 83 µs / 56 µs | 76 µs / 38 µs | 715 µs / 488 µs |
| `sensors::temperatures()` | 499 ms / 500 ms | 32 µs / 6.2 µs | 280 µs / 196 µs | 25 ms / 32 ms | n/a |
| `summary()` | 278 µs / 32 µs | 408 µs / 49 µs | 577 µs / 109 µs | 102 µs / 1.6 µs | 239 µs / 13 µs |
| `security::posture()` | 335 µs / 175 µs | 641 µs / 367 µs | 433 µs / 230 µs | 276 µs / 46 µs | 6.3 µs / 530 ns |
| `readiness::report()` | 1.5 ms / 55 µs | 2.6 ms / 86 µs | 4.2 ms / 189 µs | 825 µs / 306 µs | 222 µs / 26 µs |
| `bench::environment()` | 140 µs / 29 µs | 238 µs / 48 µs | 312 µs / 99 µs | 101 ms / 101 ms | 1.7 ms / 489 µs |
| `device::id()` | 15 µs / 1.7 µs | 26 µs / 2.8 µs | n/a | 22 µs / 4.5 µs | 102 µs / 4.0 µs |
| `device::fingerprint()` | 230 µs / 63 µs | 935 µs / 634 µs | 439 µs / 156 µs | 2.5 ms / 808 µs | 647 µs / 214 µs |
| `device::report()` | 219 µs / 63 µs | 941 µs / 651 µs | 435 µs / 152 µs | 2.4 ms / 828 µs | 467 µs / 199 µs |

## Below the bar

Every reading not at least 20% ahead, with the reason as far as it is known. Those marked **open** are carried into the pre-1.0 pass; none is final.

| Reading | Where | Result | Reason |
|---|---|---|---|
| `mem::snapshot()` warm | macOS | 1.1x, 1.4x (1.0x, 1.2x in another run) | Close to level: both read `host_statistics64` and `vm.swapusage`, now by number on both sides (0.7x and 0.8x in 0.8). No cheaper source gives the same values (D-137). |
| `net::interfaces()` warm | Linux | 1.2x (x86-64), 1.7x (Arm64); the other way round in another run | The slower runner of the pair each time (D-129). sys-lib fills each interface's kind, speed, and MTU from sysfs, which sysinfo does not report, so the data is not equal; in Docker it is 2.0x ahead. |
| `device::id(app)` warm and cold | every platform | 1.0x to 1.3x warm, 0.6x to 1.0x cold | Identifiers are never cached (threat T1), so both sides read the same source on every call and the hash is the same. macOS now uses `gethostuuid`, as machine-uid does (0.2x to 0.5x before, D-136); what is left is the keyed hash and the wipe of the identifier buffer. |
| `os::name()` cold against os_info | Windows | 0.8x | **Open.** Both make the same calls (`RtlGetVersion`, one registry key); sys-lib also reads `UBR` and `EditionID` and fills every OS fact into one cache. A faster registry path made no difference on the runners (D-132). |
| `os::name()` cold against sysinfo | everywhere | 0.05x to 0.6x | Not the plan's comparator: sysinfo's `System::name` reads only the distribution name, while the first `os::name()` fills every OS fact. Against os_info, the comparator in the plan, it is 4.8x to 282x ahead outside Windows. |
| `cpu::logical()`, `cpu::physical()` cold | Windows | 0.4x to 0.7x (a few µs) | Not equal correctness: num_cpus reads only the calling thread's processor group, so it undercounts past 64 logical processors; sys-lib asks every group. Once per process. |
| `cpu::logical()`, `cpu::physical()` cold | macOS | 0.1x to 0.5x (a few µs) | **Open.** One `host_info` call now gives both counts (D-138); the difference left is first-call cost outside the call, and num_cpus counts online CPUs. |
| `cpu::physical()` cold | Linux Arm64 | 1.0x (1.3x in another run) | Not equal correctness: Arm's `/proc/cpuinfo` has no core count, so num_cpus reads it and gives the logical count; sys-lib reads the topology, one list per core. Every other Linux count is 1.6x to 4.0x ahead. |
| `mem::snapshot()` cold | Linux, Docker | 0.7x to 0.8x | The first call finds the process's cgroup and caches the paths, which makes every later call cheaper (1.4x to 1.8x ahead warm, with the container limit). |

## Reproducing

```bash
cd bench
cargo bench --bench readings          # warm
cargo run --release --bin cold 200    # cold
cargo run --release --bin costs 20    # every reading, first and later calls
bash gate.sh ../base .. 3             # the regression gate against another checkout
```
