//! The soak run (dev/PLAN.md section 19, threat T12): every reading in a loop
//! for `seconds` (default 600), with this process's resident memory and open
//! descriptors (handles on Windows) sampled every 30 s. After the first tenth of
//! the run, neither may grow: descriptors not at all, memory by at most 10%
//! plus 4 MiB (allocator noise). Exits 1 when either grows.
//!
//! `cargo run --release --bin soak -- 28800` for the 8 hours of the release
//! checklist.

use std::{
    process::ExitCode,
    time::{Duration, Instant},
};

use sys_lib as sys;

fn every_reading(cpu: &mut sys::cpu::Sampler, disk: &mut sys::disk::IoSampler, net: &mut sys::net::Sampler) {
    let _ = (sys::os::info(), sys::os::is_64bit(), sys::os::form_factor());
    let _ = (sys::cpu::count(), sys::cpu::name(), sys::cpu::topology());
    let _ = (sys::cpu::load(), sys::cpu::times(), sys::cpu::frequency());
    let _ = (sys::cpu::current_frequency(), sys::cpu::quota(), sys::cpu::pressure());
    let _ = (sys::mem::snapshot(), sys::mem::activity(), sys::mem::events());
    let _ = (sys::mem::huge_pages(), sys::mem::modules(), sys::mem::pressure());
    let _ = (sys::mem::total(), sys::mem::limit(), sys::mem::host_total());
    let _ = (sys::disk::list(), sys::disk::of("."), sys::disk::space("."));
    let _ = (sys::disk::io_totals(), sys::disk::io_counters(), sys::disk::pressure());
    let _ = (sys::net::interfaces(), sys::net::totals(), sys::net::counters());
    let _ = (sys::net::connections(), sys::net::primary(), sys::net::dns());
    let _ = (sys::host::name(), sys::host::uptime(), sys::host::processes());
    let _ = (sys::host::open_files(), sys::host::timezone(), sys::host::sessions());
    let _ = (sys::host::clock_sync(), sys::host::model(), sys::host::firmware());
    let _ = (sys::process::user(), sys::process::is_elevated(), sys::process::limits());
    let _ = (sys::process::memory_detail(), sys::process::cpu_time(), sys::process::io());
    let _ = (sys::process::threads(), sys::process::launch());
    let _ = (sys::virt::detect(), sys::virt::cloud());
    let _ = (sys::power::batteries(), sys::power::on_ac());
    let _ = (sys::sensors::temperatures(), sys::gpu::list());
    let _ = (sys::security::posture(), sys::bench::environment(), sys::summary());
    let _ = sys::readiness::report_for(sys::readiness::Profile::Database, ".");
    let _ = (sys::device::id("com.example.soak"), sys::device::report());
    let _ = (cpu.sample(), disk.sample(), net.sample());
}

/// Resident bytes and open descriptors now.
fn usage() -> (u64, usize) {
    let resident = sys::process::memory().map_or(0, |b| b.raw());
    let files = sys::process::open_files().unwrap_or(0);
    (resident, files)
}

fn main() -> ExitCode {
    let seconds: u64 = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(600);
    let run = Duration::from_secs(seconds);
    let warm = run / 10;
    let every = Duration::from_secs(30).min(run / 20).max(Duration::from_secs(1));
    let (mut cpu, mut disk, mut net) = (
        sys::cpu::Sampler::new().expect("a CPU sampler"),
        sys::disk::IoSampler::new().expect("a disk sampler"),
        sys::net::Sampler::new().expect("a network sampler"),
    );
    let start = Instant::now();
    let mut next = start;
    let (mut calls, mut base, mut worst) = (0u64, (0u64, 0usize), (0u64, 0usize));
    println!("{:>8} {:>10} {:>12} {:>6}", "seconds", "calls", "resident", "files");
    while start.elapsed() < run {
        every_reading(&mut cpu, &mut disk, &mut net);
        calls += 1;
        if Instant::now() >= next {
            next += every;
            let (resident, files) = usage();
            println!("{:>8} {calls:>10} {resident:>12} {files:>6}", start.elapsed().as_secs());
            if start.elapsed() < warm {
                base = (base.0.max(resident), base.1.max(files));
            } else {
                worst = (worst.0.max(resident), worst.1.max(files));
            }
        }
    }
    let limit = base.0 + base.0 / 10 + (4 << 20);
    println!(
        "warm-up peak: {} bytes, {} files; after: {} bytes, {} files; {calls} rounds of every reading",
        base.0, base.1, worst.0, worst.1
    );
    if worst.1 > base.1 || worst.0 > limit {
        println!("GROWTH: memory above {limit} bytes or descriptors above {}", base.1);
        return ExitCode::FAILURE;
    }
    println!("no growth");
    ExitCode::SUCCESS
}
