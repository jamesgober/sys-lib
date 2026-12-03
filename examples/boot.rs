//! The boot kit, as a long-running service uses it in its first milliseconds
//! (phase 0): the guard before any file is opened, then build and instance
//! info on the first log line, then a worker pool sized to what this process
//! may use, and where it runs.
//!
//! ```text
//! cargo run --example boot
//! ```
//!
//! It exits 1 when a reading breaks its own rules or differs from what the
//! environment is known to give, which the integration workflow sets:
//! `SYS_LIB_EXPECT_CONTAINER` (`docker`, `containerd`, ..., or `none`),
//! `SYS_LIB_EXPECT_KUBERNETES` (`true` or `false`), `SYS_LIB_EXPECT_WSL`
//! (`2`), and `SYS_LIB_EXPECT_CPUS`. A second copy started while the first
//! runs is refused with the first copy's process id.

use std::process::ExitCode;

use sys_lib as sys;

fn expected(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|v| v.trim().to_ascii_lowercase())
}

fn main() -> ExitCode {
    let guard = match sys::process::guard("sys-lib-boot-example") {
        Ok(guard) => guard,
        Err(e) => {
            eprintln!("cannot start: {e}");
            return ExitCode::FAILURE;
        }
    };
    let build = sys::build_info!();
    let instance = sys::Instance::start();
    let mut problems: Vec<String> = Vec::new();

    println!("{build}");
    println!("{instance}");
    let report = guard.report();
    println!(
        "lock       {:?} on {:?}",
        report.lock_file, report.lock_filesystem
    );
    println!(
        "umask      {:?} -> {:?}",
        report.umask_before, report.umask_after
    );
    println!(
        "open files {:?} -> {:?}",
        report.open_files_before.soft, report.open_files_after.soft
    );
    for warning in &report.warnings {
        println!("warning    {warning:?}");
    }
    if let (Some(before), Some(after)) =
        (report.open_files_before.soft, report.open_files_after.soft)
        && after < before
    {
        problems.push(format!("the open-file limit fell from {before} to {after}"));
    }

    // A second copy is refused, and the refusal names this one.
    match sys::process::guard("sys-lib-boot-example") {
        Err(sys::Error::AlreadyRunning { pid, .. }) => {
            println!("second copy refused, naming pid {pid:?}");
            if pid != Some(std::process::id()) {
                problems.push(format!(
                    "the refusal named {pid:?}, not {}",
                    std::process::id()
                ));
            }
        }
        Ok(_) => problems.push("a second copy took the lock".into()),
        Err(e) => problems.push(format!("a second copy failed with: {e}")),
    }

    let workers = sys::cpu::available();
    println!(
        "workers    {workers} (of {} logical CPUs)",
        sys::cpu::logical()
    );
    if let Some(want) = expected("SYS_LIB_EXPECT_CPUS")
        && workers.to_string() != want
    {
        problems.push(format!("{workers} CPUs available, not {want}"));
    }
    match sys::process::is_elevated() {
        Ok(e) => println!("elevated   {e}"),
        Err(e) => problems.push(format!("elevation unreadable: {e}")),
    }
    match sys::mem::used_percent() {
        Ok(p) => println!("memory     {p} used"),
        Err(e) => problems.push(format!("memory unreadable: {e}")),
    }

    // Where it runs: the evidence, and what the environment says it is.
    let virt = sys::virt::detect();
    println!(
        "runs in    hypervisor {:?}, container {:?}, kubernetes {}, wsl {:?}",
        virt.hypervisor, virt.container, virt.kubernetes, virt.wsl
    );
    for e in &virt.evidence {
        println!("evidence   {} ({:?})", e.check, e.strength);
    }
    if let Some(want) = expected("SYS_LIB_EXPECT_CONTAINER") {
        let got = virt.container.map_or_else(
            || "none".to_owned(),
            |c| format!("{c:?}").to_ascii_lowercase(),
        );
        if got != want {
            problems.push(format!("container {got}, not {want}"));
        }
    }
    if let Some(want) = expected("SYS_LIB_EXPECT_KUBERNETES")
        && virt.kubernetes.to_string() != want
    {
        problems.push(format!("kubernetes {}, not {want}", virt.kubernetes));
    }
    if let Some(want) = expected("SYS_LIB_EXPECT_WSL")
        && virt.wsl.map(|v| v.to_string()) != Some(want.clone())
    {
        problems.push(format!("wsl {:?}, not {want}", virt.wsl));
    }

    println!("\n{}", sys::summary());
    println!("public     {}", build.public());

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
