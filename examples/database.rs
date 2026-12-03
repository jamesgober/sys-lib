//! A database start-up on sys-lib: the lock beside the data, the cache sized
//! from the memory this process may use, workers from the CPUs it may use,
//! the data directory's disk, and the Database readiness report.
//!
//! ```text
//! cargo run --example database [data-directory]
//! ```
//!
//! It exits 1 when a reading breaks its own rules (a total above the limit, a
//! second copy that is not refused) or differs from what the environment is
//! known to give: `SYS_LIB_EXPECT_MEMORY` (bytes) and `SYS_LIB_EXPECT_CPUS`,
//! which the integration workflow sets for its containers. A failed readiness
//! check is printed, not fatal: it describes the machine, not the library.

use std::{path::PathBuf, process::ExitCode};

use sys_lib::{
    self as sys, Bytes, Error,
    process::Guard,
    readiness::{self, Profile},
};

const NAME: &str = "sys-lib-example-db";

/// A quarter of the memory this process may use, at least 64 MiB and never
/// more than half.
fn cache_size(total: Bytes) -> Bytes {
    let total = total.raw();
    Bytes::new((total / 4).max(64 << 20).min(total / 2))
}

fn expected(name: &str) -> Option<u64> {
    std::env::var(name).ok().and_then(|v| v.trim().parse().ok())
}

fn main() -> ExitCode {
    let data: PathBuf = std::env::args_os()
        .nth(1)
        .map_or_else(|| std::env::temp_dir().join(NAME), Into::into);
    let mut problems: Vec<String> = Vec::new();

    // The lock comes first, before any data file is opened: two copies on one
    // data directory corrupt it. Beside the data, so copies started by
    // different users or with different run directories still exclude each
    // other.
    let guard = match Guard::builder(NAME)
        .lock_dir(&data)
        .open_files_target(1_048_576)
        .build()
    {
        Ok(guard) => guard,
        Err(e) => {
            eprintln!("cannot start: {e}");
            return ExitCode::FAILURE;
        }
    };
    let report = guard.report();
    println!("data        {}", data.display());
    if let Some(lock) = guard.lock_file() {
        println!("lock        {}", lock.display());
    }
    println!(
        "open files  {:?} -> {:?} (hard {:?})",
        report.open_files_before.soft, report.open_files_after.soft, report.open_files_after.hard
    );
    for warning in &report.warnings {
        println!("warning     {warning:?}");
    }

    // A second copy is refused, and the refusal names this one.
    match Guard::builder(NAME)
        .lock_dir(&data)
        .process_wide(false)
        .build()
    {
        Err(Error::AlreadyRunning { pid, .. }) => {
            println!("second copy refused, naming pid {pid:?}");
            if pid != Some(std::process::id()) {
                problems.push(format!(
                    "the refusal named {pid:?}, not this process ({})",
                    std::process::id()
                ));
            }
        }
        Ok(_) => problems.push("a second copy took the lock".into()),
        Err(e) => problems.push(format!("a second copy failed with: {e}")),
    }

    // The cache, from the memory this process may use: a container's or a
    // job's limit when there is one, else the machine's.
    match (sys::mem::total(), sys::mem::host_total(), sys::mem::limit()) {
        (Ok(total), Ok(host), Ok(limit)) => {
            println!("memory      {total} of {host} on the host");
            match &limit {
                Some(l) => println!("limit       {} from {:?}", l.hard, l.source),
                None => println!("limit       none"),
            }
            println!("cache       {}", cache_size(total));
            if total > host {
                problems.push(format!("the total {total} is above the host's {host}"));
            }
            if let Some(l) = limit
                && total > l.hard
            {
                problems.push(format!("the total {total} is above the limit {}", l.hard));
            }
            if let Some(want) = expected("SYS_LIB_EXPECT_MEMORY")
                && total.raw() != want
            {
                problems.push(format!("the total is {} bytes, not {want}", total.raw()));
            }
        }
        (total, host, limit) => problems.push(format!(
            "memory unreadable: {:?} {:?} {:?}",
            total.err(),
            host.err(),
            limit.err()
        )),
    }

    // Workers, from the CPUs this process may use.
    let workers = sys::cpu::available();
    println!(
        "workers     {workers} of {} logical CPUs",
        sys::cpu::logical()
    );
    if workers == 0 || workers > sys::cpu::logical() {
        problems.push(format!(
            "{workers} CPUs available of {}",
            sys::cpu::logical()
        ));
    }
    if let Some(want) = expected("SYS_LIB_EXPECT_CPUS")
        && workers as u64 != want
    {
        problems.push(format!("{workers} CPUs available, not {want}"));
    }

    // The data directory's disk: room to grow, and what kind of device.
    match (sys::disk::space(&data), sys::disk::of(&data)) {
        (Ok(space), Ok(disk)) => {
            println!(
                "disk        {} free of {} on {} ({}, {:?})",
                space.available,
                space.total,
                disk.mount_point.display(),
                disk.filesystem,
                disk.kind
            );
            if space.available > space.total || space.free > space.total {
                problems.push(format!("{space:?} has more free than in total"));
            }
        }
        (space, disk) => problems.push(format!(
            "the data directory's disk is unreadable: {:?} {:?}",
            space.err(),
            disk.err()
        )),
    }

    let ready = readiness::report_for(Profile::Database, &data);
    println!(
        "\nreadiness ({})",
        if ready.passed() { "passed" } else { "failed" }
    );
    println!("{ready}");

    drop(guard);
    if problems.is_empty() {
        println!("\nok");
        ExitCode::SUCCESS
    } else {
        for p in &problems {
            eprintln!("PROBLEM: {p}");
        }
        ExitCode::FAILURE
    }
}
