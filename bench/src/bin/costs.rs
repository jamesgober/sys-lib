//! What every reading costs: the first call in a fresh process and the later
//! calls, for each function in `docs/API.md`. The functions that wait for a
//! window (`cpu::usage`, `mem::activity`, `disk::io`, `net::traffic`) are not
//! here: they take as long as the window.
//!
//! ```text
//! cargo run --release --bin costs [processes per first call]
//! ```
//!
//! Prints a Markdown table. `none` after a time means the machine had nothing
//! to report (no battery, no limit), so the time is that of finding out; a
//! reading the machine cannot make prints `error`.

use std::{
    hint::black_box,
    process::Command,
    time::{Duration, Instant},
};

use sys_lib as sys;

/// What one call returned.
#[derive(Clone, Copy, PartialEq)]
enum Got {
    Value,
    Nothing,
    Failed,
}

type Call = Box<dyn FnMut() -> Got>;
/// The setup (a sampler, a guard) runs before the clock starts.
type Case = (&'static str, fn() -> Call);

/// A cached or infallible reading.
macro_rules! fact {
    ($name:literal, $e:expr) => {
        ($name, || {
            Box::new(|| {
                black_box($e);
                Got::Value
            })
        })
    };
}

/// A reading that returns a `Result`.
macro_rules! read {
    ($name:literal, $e:expr) => {
        ($name, || {
            Box::new(|| match black_box($e) {
                Ok(_) => Got::Value,
                Err(_) => Got::Failed,
            })
        })
    };
}

/// A reading that returns a `Result<Option<_>>`.
macro_rules! maybe {
    ($name:literal, $e:expr) => {
        ($name, || {
            Box::new(|| match black_box($e) {
                Ok(Some(_)) => Got::Value,
                Ok(None) => Got::Nothing,
                Err(_) => Got::Failed,
            })
        })
    };
}

/// A sampler's `sample`, the sampler made before the clock starts.
macro_rules! sample {
    ($name:literal, $new:expr, $s:ident => $e:expr) => {
        ($name, || match $new {
            Ok(mut $s) => Box::new(move || {
                // `TooSoon` is an answer: the reading was made.
                black_box($e).ok();
                Got::Value
            }),
            Err(_) => Box::new(|| Got::Failed),
        })
    };
}

const APP: &str = "com.example.bench";

/// Where disk and guard readings look.
fn temp() -> std::path::PathBuf {
    std::env::temp_dir()
}

const CASES: &[Case] = &[
    fact!("os::name()", sys::os::name()),
    fact!("os::version()", sys::os::version()),
    fact!("os::is_like()", sys::os::is_like(black_box("debian"))),
    fact!("os::is_64bit()", sys::os::is_64bit()),
    fact!("os::form_factor()", sys::os::form_factor()),
    fact!("cpu::name()", sys::cpu::name()),
    fact!("cpu::logical()", sys::cpu::logical()),
    fact!("cpu::physical()", sys::cpu::physical()),
    fact!("cpu::packages()", sys::cpu::packages()),
    fact!("cpu::native_arch()", sys::cpu::native_arch()),
    fact!("cpu::available()", sys::cpu::available()),
    fact!("cpu::online()", sys::cpu::online()),
    fact!("cpu::count()", sys::cpu::count()),
    maybe!("cpu::quota()", sys::cpu::quota()),
    fact!("cpu::frequency()", sys::cpu::frequency()),
    maybe!("cpu::current_frequency()", sys::cpu::current_frequency()),
    fact!("cpu::features()", sys::cpu::features()),
    fact!("cpu::topology()", sys::cpu::topology()),
    fact!("cpu::caches()", sys::cpu::caches()),
    fact!("cpu::numa_nodes()", sys::cpu::numa_nodes()),
    read!("cpu::times()", sys::cpu::times()),
    sample!("cpu::Sampler::sample()", sys::cpu::Sampler::new(), s => s.sample()),
    sample!("cpu::Sampler::sample_per_core()", sys::cpu::Sampler::new(), s => s.sample_per_core()),
    maybe!("cpu::load()", sys::cpu::load()),
    maybe!("cpu::pressure()", sys::cpu::pressure()),
    read!("mem::total()", sys::mem::total()),
    read!("mem::used()", sys::mem::used()),
    read!("mem::used_percent()", sys::mem::used_percent()),
    read!("mem::snapshot()", sys::mem::snapshot()),
    read!("mem::host_total()", sys::mem::host_total()),
    read!("mem::host_free()", sys::mem::host_free()),
    maybe!("mem::limit()", sys::mem::limit()),
    read!("mem::swap()", sys::mem::swap()),
    fact!("mem::page_size()", sys::mem::page_size()),
    maybe!("mem::pressure()", sys::mem::pressure()),
    maybe!("mem::events()", sys::mem::events()),
    sample!("mem::Sampler::sample()", sys::mem::Sampler::new(), s => s.sample()),
    maybe!("mem::huge_pages()", sys::mem::huge_pages()),
    read!("mem::modules()", sys::mem::modules()),
    read!("disk::space()", sys::disk::space(".")),
    read!("disk::list()", sys::disk::list()),
    read!("disk::of()", sys::disk::of(".")),
    read!("disk::io_totals()", sys::disk::io_totals()),
    read!("disk::io_counters()", sys::disk::io_counters()),
    sample!("disk::IoSampler::sample()", sys::disk::IoSampler::new(), s => s.sample()),
    maybe!("disk::pressure()", sys::disk::pressure()),
    read!("net::interfaces()", sys::net::interfaces()),
    maybe!("net::primary()", sys::net::primary()),
    read!("net::addresses()", sys::net::addresses()),
    read!("net::dns()", sys::net::dns()),
    read!("net::totals()", sys::net::totals()),
    read!("net::counters()", sys::net::counters()),
    sample!("net::Sampler::sample()", sys::net::Sampler::new(), s => s.sample()),
    read!("net::connections()", sys::net::connections()),
    read!("host::name()", sys::host::name()),
    read!("host::uptime()", sys::host::uptime()),
    read!("host::boot_time()", sys::host::boot_time()),
    read!("host::processes()", sys::host::processes()),
    read!("host::open_files()", sys::host::open_files()),
    read!("host::timezone()", sys::host::timezone()),
    fact!("host::locale()", sys::host::locale()),
    fact!("host::model()", sys::host::model()),
    fact!("host::firmware()", sys::host::firmware()),
    fact!("host::board()", sys::host::board()),
    maybe!("host::clock_sync()", sys::host::clock_sync()),
    read!("host::sessions()", sys::host::sessions()),
    fact!("virt::detect()", sys::virt::detect()),
    fact!("virt::cloud()", sys::virt::cloud()),
    fact!("power::has_battery()", sys::power::has_battery()),
    maybe!("power::battery()", sys::power::battery()),
    maybe!("power::on_ac()", sys::power::on_ac()),
    fact!("process::id()", sys::process::id()),
    fact!("process::parent_id()", sys::process::parent_id()),
    read!("process::memory()", sys::process::memory()),
    read!("process::peak_memory()", sys::process::peak_memory()),
    read!("process::memory_detail()", sys::process::memory_detail()),
    read!("process::cpu_time()", sys::process::cpu_time()),
    read!("process::threads()", sys::process::threads()),
    read!("process::open_files()", sys::process::open_files()),
    read!("process::limits()", sys::process::limits()),
    read!("process::started_at()", sys::process::started_at()),
    read!("process::user()", sys::process::user()),
    read!("process::is_elevated()", sys::process::is_elevated()),
    read!("process::io()", sys::process::io()),
    read!("process::info()", sys::process::info()),
    fact!("process::launch()", sys::process::launch()),
    sample!("process::CpuSampler::sample()", sys::process::CpuSampler::new(), s => s.sample()),
    ("process::Guard, taken and released", || {
        let dir = temp().join(format!("sys-lib-costs-{}", std::process::id()));
        Box::new(move || {
            let guard = sys::process::Guard::builder("costs")
                .lock_dir(&dir)
                .process_wide(false)
                .build();
            match black_box(guard) {
                Ok(_) => Got::Value,
                Err(_) => Got::Failed,
            }
        })
    }),
    fact!("Instance::start()", sys::Instance::start()),
    ("Instance::uptime()", || {
        let i = sys::Instance::start();
        Box::new(move || {
            black_box(i.uptime());
            Got::Value
        })
    }),
    ("Instance::is_current_process()", || {
        let i = sys::Instance::start();
        Box::new(move || {
            black_box(i.is_current_process());
            Got::Value
        })
    }),
    read!("gpu::list()", sys::gpu::list()),
    read!("sensors::temperatures()", sys::sensors::temperatures()),
    fact!("summary()", sys::summary()),
    fact!("security::posture()", sys::security::posture()),
    fact!(
        "readiness::report()",
        sys::readiness::report(sys::readiness::Profile::Database)
    ),
    fact!("bench::environment()", sys::bench::environment()),
    read!("device::id()", sys::device::id(APP)),
    read!("device::fingerprint()", sys::device::fingerprint(APP)),
    fact!("device::report()", sys::device::report()),
];

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

/// Nanoseconds per call once warm: batches long enough for the clock, the
/// median of up to 100 batches within a third of a second.
fn later(call: &mut Call) -> f64 {
    let mut n = 1u64;
    loop {
        let t = Instant::now();
        for _ in 0..n {
            black_box(call());
        }
        if t.elapsed() >= Duration::from_micros(200) || n >= 1 << 22 {
            break;
        }
        n *= 2;
    }
    let (start, mut batches) = (Instant::now(), Vec::new());
    while batches.len() < 100 && (batches.len() < 5 || start.elapsed() < Duration::from_millis(330))
    {
        let t = Instant::now();
        for _ in 0..n {
            black_box(call());
        }
        batches.push(t.elapsed().as_nanos() as f64 / n as f64);
    }
    median(batches)
}

/// Three figures at most; the harness itself costs about a nanosecond, so
/// nothing under 2 ns is told apart.
fn show(ns: f64) -> String {
    let (v, unit) = match ns {
        n if n < 2.0 => return "under 2 ns".to_owned(),
        n if n < 1e3 => (n, "ns"),
        n if n < 1e6 => (n / 1e3, "µs"),
        n => (n / 1e6, "ms"),
    };
    if v < 10.0 {
        format!("{v:.1} {unit}")
    } else {
        format!("{v:.0} {unit}")
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let first = args.next();
    if first.as_deref() == Some("--one") {
        // A child: one first call, its time in nanoseconds.
        let i: usize = args.next().and_then(|a| a.parse().ok()).unwrap();
        let mut call = (CASES[i].1)();
        let start = Instant::now();
        black_box(call());
        println!("{}", start.elapsed().as_nanos());
        return;
    }
    let processes: usize = first.and_then(|a| a.parse().ok()).unwrap_or(20);
    let me = std::env::current_exe().unwrap();
    println!("| Reading | First call | Later calls |\n|---|---|---|");
    for (i, (name, setup)) in CASES.iter().enumerate() {
        let mut call = setup();
        let got = call();
        if got == Got::Failed {
            println!("| `{name}` | error | error |");
            continue;
        }
        let warm = later(&mut call);
        let firsts = (0..processes)
            .map(|_| {
                let out = Command::new(&me)
                    .args(["--one", &i.to_string()])
                    .output()
                    .unwrap();
                String::from_utf8_lossy(&out.stdout).trim().parse().unwrap()
            })
            .collect();
        let none = if got == Got::Nothing { ", none" } else { "" };
        println!(
            "| `{name}` | {}{none} | {}{none} |",
            show(median(firsts)),
            show(warm)
        );
    }
}
