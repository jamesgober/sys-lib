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
| `cpu::logical()` | num_cpus get | 19.2 µs / 77.3 µs (4.0x) | 23.5 µs / 38 µs (1.6x) | 26 µs / 103 µs (4.0x) | 5.7 µs / 4.1 µs (0.7x) | 5.1 µs / 2.4 µs (0.5x) | 8.3 µs / 2.1 µs (0.3x) |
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

| Reading | Linux x86-64 | Linux Arm64 | Docker 1 GiB, 2 CPUs | Windows | macOS Apple M1 | macOS Intel |
|---|---|---|---|---|---|---|
| `os::name()` | 30 µs / 3.0 ns | 21 µs / under 2 ns | 26 µs / 2.4 ns | 40 µs / 4.2 ns | 24 µs / under 2 ns | 58 µs / 3.3 ns |
| `os::version()` | 30 µs / 2.4 ns | 20 µs / under 2 ns | 23 µs / under 2 ns | 42 µs / 2.8 ns | 25 µs / under 2 ns | 52 µs / 2.8 ns |
| `os::is_like()` | 28 µs / 10 ns | 24 µs / 6.9 ns | 24 µs / 6.6 ns | 44 µs / 4.2 ns | 25 µs / 2.6 ns | 65 µs / 3.8 ns |
| `os::is_64bit()` | 28 µs / 5.8 ns | 29 µs / under 2 ns | 23 µs / 4.7 ns | 46 µs / 2.8 ns | 26 µs / under 2 ns | 56 µs / 3.3 ns |
| `os::form_factor()` | 171 µs / 5.8 ns | 109 µs / under 2 ns | 100 µs / 4.7 ns | 88 µs / 2.8 ns | 35 µs / under 2 ns | 76 µs / 2.7 ns |
| `cpu::name()` | 82 µs / 2.4 ns | 27 µs / under 2 ns | 53 µs / under 2 ns | 40 µs / 3.1 ns | 22 µs / 3.5 ns | 68 µs / 3.6 ns |
| `cpu::logical()` | 21 µs / under 2 ns | 18 µs / 2.2 ns | 14 µs / under 2 ns | 3.7 µs / 2.6 ns | 4.5 µs / under 2 ns | 8.9 µs / under 2 ns |
| `cpu::physical()` | 60 µs / under 2 ns | 47 µs / 2.2 ns | 37 µs / under 2 ns | 11 µs / 2.6 ns | 13 µs / 2.1 ns | 22 µs / under 2 ns |
| `cpu::packages()` | 83 µs / 2.4 ns | 67 µs / under 2 ns | 54 µs / under 2 ns | 13 µs / 2.8 ns | 12 µs / under 2 ns | 32 µs / 2.9 ns |
| `cpu::native_arch()` | 19 µs / 5.8 ns | 12 µs / under 2 ns | 13 µs / 4.7 ns | 2.3 µs / 3.1 ns | 13 µs / under 2 ns | 19 µs / 3.1 ns |
| `cpu::available()` | 159 µs / 37 µs | 83 µs / 14 µs | 76 µs / 10 µs | 12 µs / 1.6 µs | 17 µs / 906 ns | 35 µs / 3.8 µs |
| `cpu::online()` | 32 µs / 6.3 µs | 22 µs / 2.4 µs | 18 µs / 2.4 µs | 4.6 µs / 529 ns | 15 µs / 930 ns | 42 µs / 2.1 µs |
| `cpu::count()` | 213 µs / 43 µs | 142 µs / 16 µs | 119 µs / 13 µs | 22 µs / 2.1 µs | 19 µs / 1.8 µs | 36 µs / 23 µs |
| `cpu::quota()` | 112 µs / 16 µs, none | 57 µs / 6.1 µs, none | 52 µs / 2.2 µs | 3.1 µs / 387 ns, none | 375 ns / under 2 ns, none | 1.8 µs / 2.1 ns, none |
| `cpu::frequency()` | 19 µs / 3.4 ns | 11 µs / under 2 ns | 11 µs / 2.1 ns | 34 µs / 3.1 ns | 13 µs / under 2 ns | 28 µs / 11 ns |
| `cpu::current_frequency()` | 43 µs / 27 µs, none | 33 µs / 15 µs, none | 29 µs / 17 µs, none | 11 µs / 906 ns | 334 ns / under 2 ns, none | 2.2 µs / 2.5 ns, none |
| `cpu::features()` | 5.3 µs / under 2 ns | 1.4 µs / 2.3 ns | 10 µs / under 2 ns | 30 µs / 2.5 ns | 69 µs / under 2 ns | 69 µs / 2.9 ns |
| `cpu::topology()` | 518 µs / 2.4 ns | 505 µs / under 2 ns | 303 µs / under 2 ns | 25 µs / 3.1 ns | 40 µs / under 2 ns | 116 µs / 3.6 ns |
| `cpu::caches()` | 527 µs / 2.4 ns | 508 µs / under 2 ns | 303 µs / under 2 ns | 23 µs / 3.4 ns | 38 µs / 2.0 ns | 108 µs / 3.5 ns |
| `cpu::numa_nodes()` | 528 µs / 2.4 ns | 503 µs / under 2 ns | 303 µs / under 2 ns | 21 µs / 3.1 ns | 37 µs / under 2 ns | 105 µs / 3.4 ns |
| `cpu::times()` | 31 µs / 13 µs | 19 µs / 5.4 µs | 22 µs / 6.6 µs | 15 µs / 6.8 µs | 18 µs / 5.9 µs | 64 µs / 49 µs |
| `cpu::Sampler::sample()` | 14 µs / 13 µs | 6.5 µs / 5.6 µs | 7.6 µs / 6.7 µs | 8.6 µs / 6.8 µs | 7.0 µs / 5.1 µs | 60 µs / 33 µs |
| `cpu::Sampler::sample_per_core()` | 14 µs / 13 µs | 7.0 µs / 5.9 µs | 8.5 µs / 7.2 µs | 19 µs / 14 µs | 8.5 µs / 5.3 µs | 53 µs / 74 µs |
| `cpu::load()` | 19 µs / 5.4 µs | 13 µs / 1.8 µs | 11 µs / 1.8 µs | 400 ns / 2.5 ns, none | 3.2 µs / 447 ns | 12 µs / 1.6 µs |
| `cpu::pressure()` | 99 µs / 8.4 µs | 62 µs / 3.3 µs | 56 µs / 2.9 µs | 300 ns / 2.2 ns, none | 291 ns / under 2 ns, none | 2.7 µs / 3.6 ns, none |
| `mem::total()` | 131 µs / 28 µs | 74 µs / 11 µs | 67 µs / 7.4 µs | 5.0 µs / 1.3 µs | 16 µs / 8.2 ns | 29 µs / 24 ns |
| `mem::used()` | 128 µs / 27 µs | 70 µs / 11 µs | 83 µs / 16 µs | 5.5 µs / 1.3 µs | 17 µs / 1.7 µs | 37 µs / 2.3 µs |
| `mem::used_percent()` | 126 µs / 28 µs | 72 µs / 11 µs | 91 µs / 16 µs | 5.1 µs / 1.3 µs | 16 µs / 738 ns | 44 µs / 2.6 µs |
| `mem::snapshot()` | 125 µs / 27 µs | 67 µs / 11 µs | 89 µs / 21 µs | 5.1 µs / 1.3 µs | 17 µs / 1.2 µs | 38 µs / 3.4 µs |
| `mem::host_total()` | 115 µs / 12 µs | 56 µs / 4.7 µs | 64 µs / 5.0 µs | 3.2 µs / 819 ns | 11 µs / 8.2 ns | 33 µs / 34 ns |
| `mem::host_free()` | 103 µs / 12 µs | 56 µs / 4.7 µs | 63 µs / 5.0 µs | 3.2 µs / 819 ns | 15 µs / 711 ns | 45 µs / 2.5 µs |
| `mem::limit()` | 127 µs / 27 µs, none | 69 µs / 11 µs, none | 73 µs / 12 µs | 4.5 µs / 1.3 µs, none | 12 µs / 9.5 ns, none | 30 µs / 19 ns, none |
| `mem::swap()` | 110 µs / 12 µs | 63 µs / 4.8 µs | 64 µs / 5.0 µs | 2.6 µs / 827 ns | 12 µs / 444 ns | 30 µs / 1.5 µs |
| `mem::page_size()` | 4.8 µs / 2.7 ns | 2.4 µs / under 2 ns | 2.9 µs / 2.2 ns | 2.7 µs / 2.8 ns | 9.4 µs / under 2 ns | 21 µs / 2.8 ns |
| `mem::pressure()` | 96 µs / 8.3 µs | 67 µs / 3.3 µs | 57 µs / 2.9 µs | 8.7 µs / 1.6 µs | 12 µs / 1.5 µs | 23 µs / 5.2 µs |
| `mem::events()` | 96 µs / 7.3 µs | 66 µs / 2.7 µs | 56 µs / 2.4 µs | 400 ns / 2.2 ns, none | 334 ns / under 2 ns, none | 2.7 µs / 3.9 ns, none |
| `mem::Sampler::sample()` | 32 µs / 29 µs | 12 µs / 9.7 µs | 14 µs / 10 µs | 1.6 µs / 395 ns | 2.0 µs / 768 ns | 11 µs / 1.8 µs |
| `mem::huge_pages()` | 35 µs / 18 µs | 21 µs / 7.3 µs | 23 µs / 7.5 µs | 2.5 µs / 4.6 ns | 334 ns / under 2 ns, none | 2.7 µs / 2.6 ns, none |
| `mem::modules()` | n/a | n/a | n/a | 50 µs / 234 ns | n/a | 336 µs / 92 µs |
| `disk::space()` | 5.7 µs / 1.1 µs | 2.4 µs / 361 ns | 3.9 µs / 458 ns | 49 µs / 12 µs | 11 µs / 804 ns | 19 µs / 2.0 µs |
| `disk::list()` | 140 µs / 95 µs | 69 µs / 37 µs | 45 µs / 20 µs | 323 µs / 186 µs | 316 µs / 82 µs | 689 µs / 311 µs |
| `disk::of()` | 78 µs / 46 µs | 42 µs / 17 µs | 39 µs / 19 µs | 527 µs / 388 µs | 289 µs / 80 µs | 620 µs / 289 µs |
| `disk::io_totals()` | 52 µs / 31 µs | 24 µs / 11 µs | 33 µs / 15 µs | 68 µs / 19 µs | 155 µs / 40 µs | 306 µs / 104 µs |
| `disk::io_counters()` | 52 µs / 32 µs | 24 µs / 11 µs | 33 µs / 15 µs | 69 µs / 19 µs | 191 µs / 61 µs | 312 µs / 90 µs |
| `disk::IoSampler::sample()` | 33 µs / 32 µs | 12 µs / 11 µs | 16 µs / 15 µs | 21 µs / 18 µs | 46 µs / 38 µs | 73 µs / 61 µs |
| `disk::pressure()` | 98 µs / 8.4 µs | 51 µs / 3.3 µs | 56 µs / 3.0 µs | 400 ns / 2.2 ns, none | 292 ns / under 2 ns, none | 2.7 µs / 2.3 ns, none |
| `net::interfaces()` | 757 µs / 665 µs | 125 µs / 79 µs | 71 µs / 32 µs | 4.3 ms / 1.5 ms | 70 µs / 31 µs | 196 µs / 118 µs |
| `net::primary()` | 815 µs / 720 µs | 156 µs / 89 µs | 89 µs / 40 µs | 4.4 ms / 1.5 ms | 124 µs / 55 µs | 300 µs / 227 µs |
| `net::addresses()` | 80 µs / 44 µs | 43 µs / 16 µs | 37 µs / 11 µs | 3.5 ms / 854 µs | 43 µs / 11 µs | 124 µs / 28 µs |
| `net::dns()` | 29 µs / 12 µs | 22 µs / 4.8 µs | 15 µs / 2.2 µs | 3.8 ms / 1.1 ms | 1.1 ms / 87 µs | 3.4 ms / 300 µs |
| `net::totals()` | 30 µs / 15 µs | 21 µs / 6.2 µs | 16 µs / 4.7 µs | 1.5 ms / 576 µs | 51 µs / 20 µs | 129 µs / 179 µs |
| `net::counters()` | 35 µs / 15 µs | 19 µs / 6.3 µs | 17 µs / 4.7 µs | 927 µs / 582 µs | 52 µs / 21 µs | 142 µs / 100 µs |
| `net::Sampler::sample()` | 16 µs / 15 µs | 7.6 µs / 6.2 µs | 5.6 µs / 4.7 µs | 613 µs / 579 µs | 24 µs / 21 µs | 102 µs / 93 µs |
| `net::connections()` | 90 µs / 70 µs | 45 µs / 26 µs | 46 µs / 24 µs | 163 µs / 10 µs | 12 µs / 2.2 µs | 22 µs / 7.0 µs |
| `host::name()` | 16 µs / 5.6 µs | 9.3 µs / 2.0 µs | 10 µs / 2.1 µs | 46 µs / 44 ns | 10 µs / 889 ns | 25 µs / 8.0 µs |
| `host::uptime()` | 3.9 µs / 25 ns | 2.3 µs / 28 ns | 2.6 µs / 23 ns | 1.7 µs / 4.6 ns | 7.5 µs / 30 ns | 11 µs / 42 ns |
| `host::boot_time()` | 25 µs / 13 µs | 20 µs / 5.5 µs | 20 µs / 7.2 µs | 5.0 µs / 4.3 ns | 8.2 µs / 902 ns | 29 µs / 3.0 µs |
| `host::processes()` | 127 µs / 86 µs | 90 µs / 33 µs | 36 µs / 15 µs | 73 µs / 8.4 µs | 35 µs / 6.3 µs | 126 µs / 19 µs |
| `host::open_files()` | 18 µs / 6.3 µs | 15 µs / 2.1 µs | 11 µs / 2.2 µs | 71 µs / 8.3 µs | 10 µs / 2.0 µs | 25 µs / 6.5 µs |
| `host::timezone()` | 21 µs / 1.5 µs | 14 µs / 669 ns | 11 µs / 923 ns | 478 µs / 534 ns | 444 µs / 2.1 µs | 980 µs / 5.2 µs |
| `host::locale()` | 6.1 µs / 2.4 ns | 3.0 µs / 2.6 ns | 4.2 µs / under 2 ns | 78 µs / 3.1 ns | 14 µs / under 2 ns | 45 µs / 3.5 ns |
| `host::model()` | 95 µs / 2.4 ns | 55 µs / under 2 ns | 46 µs / under 2 ns | 52 µs / 3.1 ns | 80 µs / under 2 ns | 491 µs / 3.0 ns |
| `host::firmware()` | 96 µs / 2.7 ns | 54 µs / under 2 ns | 46 µs / 2.1 ns | 55 µs / 2.8 ns | 78 µs / under 2 ns | 496 µs / 3.5 ns |
| `host::board()` | 95 µs / 2.4 ns | 45 µs / 2.6 ns | 46 µs / under 2 ns | 57 µs / 3.1 ns | 83 µs / under 2 ns | 467 µs / 3.8 ns |
| `host::clock_sync()` | 4.3 µs / 1.3 µs | 2.5 µs / 652 ns | 2.8 µs / 641 ns | 400 ns / under 2 ns, none | 3.6 µs / 206 ns, none | 6.9 µs / 710 ns, none |
| `host::sessions()` | 20 µs / 8.5 µs | 12 µs / 3.4 µs | 6.0 µs / 1.1 µs | 4.7 ms / 2.0 ms | 1.4 ms / 28 µs | 170 µs / 74 µs |
| `virt::detect()` | 171 µs / 2.4 ns | 84 µs / under 2 ns | 91 µs / under 2 ns | 90 µs / 3.1 ns | 35 µs / under 2 ns | 67 µs / 3.2 ns |
| `virt::cloud()` | 220 µs / 5.8 ns | 105 µs / under 2 ns | 108 µs / 4.7 ns | 92 µs / 3.1 ns | 4.3 µs / under 2 ns | 10 µs / 3.0 ns |
| `power::has_battery()` | 17 µs / 5.8 ns | 10 µs / under 2 ns | 13 µs / 4.6 ns | 4.2 µs / 2.8 ns | 280 µs / under 2 ns | 746 µs / 3.1 ns |
| `power::battery()` | 19 µs / 9.1 µs, none | 10 µs / 3.3 µs, none | 12 µs / 3.7 µs, none | 3.8 µs / 269 ns, none | 271 µs / 22 µs, none | 823 µs / 107 µs, none |
| `power::on_ac()` | 15 µs / 5.3 µs, none | 8.3 µs / 1.9 µs, none | 10 µs / 2.1 µs, none | 3.2 µs / 262 ns | 504 µs / 72 µs | 1.3 ms / 408 µs |
| `process::id()` | 3.7 µs / 347 ns | 2.5 µs / 132 ns | 2.6 µs / 123 ns | 900 ns / 3.4 ns | 1.8 µs / 2.8 ns | 7.4 µs / 11 ns |
| `process::parent_id()` | 26 µs / 12 µs | 19 µs / 3.7 µs | 14 µs / 3.9 µs | 2.9 ms / 2.8 ns | 2.2 µs / 148 ns | 6.3 µs / 455 ns |
| `process::memory()` | 22 µs / 5.8 µs | 12 µs / 2.0 µs | 13 µs / 1.9 µs | 3.1 µs / 306 ns | 5.3 µs / 683 ns | 16 µs / 2.0 µs |
| `process::peak_memory()` | 27 µs / 13 µs | 22 µs / 3.9 µs | 16 µs / 4.0 µs | 2.9 µs / 304 ns | 3.8 µs / 265 ns | 8.3 µs / 815 ns |
| `process::memory_detail()` | 31 µs / 14 µs | 24 µs / 5.2 µs | 18 µs / 5.4 µs | 5.3 µs / 1.1 µs | 9.0 µs / 1.5 µs | 25 µs / 4.6 µs |
| `process::cpu_time()` | 3.7 µs / 754 ns | 1.9 µs / 277 ns | 2.2 µs / 268 ns | 2.3 µs / 238 ns | 4.2 µs / 240 ns | 7.9 µs / 829 ns |
| `process::threads()` | 27 µs / 13 µs | 16 µs / 4.0 µs | 15 µs / 4.2 µs | 2.9 ms / 1.8 ms | 4.5 µs / 351 ns | 10 µs / 776 ns |
| `process::open_files()` | 28 µs / 7.2 µs | 19 µs / 2.8 µs | 13 µs / 2.5 µs | 1.6 µs / 221 ns | 6.4 µs / 1.1 µs | 16 µs / 2.9 µs |
| `process::limits()` | 5.1 µs / 2.0 µs | 3.1 µs / 789 ns | 3.4 µs / 752 ns | 3.2 µs / 419 ns | 3.6 µs / 858 ns | 13 µs / 2.7 µs |
| `process::started_at()` | 43 µs / 21 µs | 31 µs / 8.6 µs | 30 µs / 10 µs | 2.4 µs / 243 ns | 5.6 µs / 327 ns | 15 µs / 1.1 µs |
| `process::user()` | 68 µs / 8.9 µs | 38 µs / 4.5 µs | 37 µs / 3.3 µs | 923 µs / 30 µs | 1.2 ms / 419 ns | 3.2 ms / 1.3 µs |
| `process::is_elevated()` | 4.2 µs / 361 ns | 5.1 µs / 141 ns | 2.5 µs / 118 ns | 6.7 µs / 1.3 µs | 1.9 µs / 146 ns | 5.8 µs / 464 ns |
| `process::io()` | 19 µs / 6.0 µs | 13 µs / 2.1 µs | 10.0 µs / 2.1 µs | 2.5 µs / 526 ns | 4.7 µs / 351 ns | 11 µs / 1.2 µs |
| `process::info()` | 194 µs / 81 µs | 95 µs / 32 µs | 99 µs / 32 µs | 3.7 ms / 31 µs | 1.2 ms / 5.3 µs | 3.3 ms / 17 µs |
| `process::launch()` | 195 µs / 2.7 ns | 89 µs / under 2 ns | 103 µs / 2.1 ns | 181 µs / 2.8 ns | 44 µs / under 2 ns | 116 µs / 3.1 ns |
| `process::CpuSampler::sample()` | 23 µs / 777 ns | 17 µs / 331 ns | 14 µs / 313 ns | 3.4 µs / 305 ns | 7.9 µs / 295 ns | 32 µs / 954 ns |
| `process::Guard, taken and released` | 715 µs / 691 µs | 510 µs / 501 µs | 461 µs / 342 µs | 7.8 ms / 5.9 ms | 1.8 ms / 1.6 ms | 9.5 ms / 8.9 ms |
| `Instance::start()` | 89 µs / 2.4 ns | 63 µs / under 2 ns | 49 µs / under 2 ns | 1.3 ms / 2.8 ns | 1.2 ms / under 2 ns | 3.4 ms / 3.0 ns |
| `Instance::uptime()` | 150 ns / 27 ns | 80 ns / 35 ns | 145 ns / 26 ns | 400 ns / 41 ns | 459 ns / 32 ns | 3.2 µs / 68 ns |
| `Instance::is_current_process()` | 521 ns / 355 ns | 216 ns / 132 ns | 304 ns / 126 ns | 400 ns / 4.3 ns | 459 ns / 3.2 ns | 887 ns / 15 ns |
| `gpu::list()` | 641 µs / 595 µs | 568 µs / 492 µs | 33 µs / 12 µs | 132 µs / 58 µs | 246 µs / 96 µs | 691 µs / 405 µs |
| `sensors::temperatures()` | 262 µs / 187 µs | 217 µs / 157 µs | 40 µs / 19 µs | 289 µs / 132 µs | n/a | n/a |
| `summary()` | 509 µs / 93 µs | 252 µs / 36 µs | 298 µs / 38 µs | 165 µs / 3.9 µs | 68 µs / 3.8 µs | 231 µs / 12 µs |
| `security::posture()` | 666 µs / 454 µs | 315 µs / 171 µs | 191 µs / 80 µs | 484 µs / 75 µs | 1.9 µs / 148 ns | 6.0 µs / 474 ns |
| `readiness::report()` | 824 µs / 167 µs | 640 µs / 64 µs | 456 µs / 63 µs | 1.6 ms / 670 µs | 64 µs / 7.3 µs | 209 µs / 26 µs |
| `bench::environment()` | 324 µs / 85 µs | 143 µs / 34 µs | 156 µs / 34 µs | 102 ms / 101 ms | 533 µs / 78 µs | 1.5 ms / 379 µs |
| `device::id()` | 20 µs / 5.4 µs | 11 µs / 2.1 µs | n/a | 54 µs / 7.1 µs | 28 µs / 1.4 µs | 103 µs / 4.9 µs |
| `device::fingerprint()` | 1.1 ms / 738 µs | 243 µs / 94 µs | 225 µs / 54 µs | 4.4 ms / 1.6 ms | 178 µs / 44 µs | 594 µs / 234 µs |
| `device::report()` | 1.0 ms / 735 µs | 241 µs / 93 µs | 215 µs / 53 µs | 4.4 ms / 1.6 ms | 186 µs / 42 µs | 525 µs / 219 µs |

## Below the bar

Every reading not at least 20% ahead, with the reason as far as it is known. The pre-1.0 pass has been over every row; none is open.

| Reading | Where | Result | Reason |
|---|---|---|---|
| `mem::snapshot()` warm | macOS | 1.1x, 1.4x (1.0x, 1.2x in another run) | Close to level: both read `host_statistics64` and `vm.swapusage`, now by number on both sides (0.7x and 0.8x in 0.8). No cheaper source gives the same values (D-137). |
| `net::interfaces()` warm | Linux | 1.2x (x86-64), 1.7x (Arm64); the other way round in another run | The slower runner of the pair each time (D-129). sys-lib fills each interface's kind, speed, and MTU from sysfs, which sysinfo does not report, so the data is not equal; in Docker it is 2.0x ahead. |
| `device::id(app)` warm and cold | every platform | 1.0x to 1.3x warm, 0.6x to 1.0x cold | Identifiers are never cached (threat T1), so both sides read the same source on every call and the hash is the same. macOS now uses `gethostuuid`, as machine-uid does (0.2x to 0.5x before, D-136); what is left is the keyed hash and the wipe of the identifier buffer. |
| `os::name()` cold against os_info | Windows | 0.8x | Both make the same calls (`RtlGetVersion`, one registry key), and opening the key is more than half of the time. sys-lib then reads `UBR` and `EditionID` too, so the first call fills every OS fact. Reading the name alone puts `os::name()` ahead by about a tenth, but a program that also asks for the version or the edition opens the key twice and pays about 25% more, so the one read stays (D-143). |
| `os::name()` cold against sysinfo | everywhere | 0.05x to 0.6x | Not the plan's comparator: sysinfo's `System::name` reads only the distribution name, while the first `os::name()` fills every OS fact. Against os_info, the comparator in the plan, it is 4.8x to 282x ahead outside Windows. |
| `cpu::logical()`, `cpu::physical()` cold | Windows | 0.4x to 0.7x (a few µs) | Not equal correctness: num_cpus reads only the calling thread's processor group, so it undercounts past 64 logical processors; sys-lib asks every group. Once per process. |
| `cpu::logical()`, `cpu::physical()` cold | macOS | 0.3x to 0.5x (3 to 12 µs) | Both sides make one system call for the logical count, by number since 0.9.5, which halved ours or better (D-142); what is left is the first run of sys-lib's own code. `cpu::physical()` makes the same named call as num_cpus and also reads the logical count, which the answer may never exceed. Once per process. |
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
