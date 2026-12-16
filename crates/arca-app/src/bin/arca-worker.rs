//! Headless maintenance worker: one pass, no window, no prompts.
//!
//! `--dry-run` decides and records without asking any provider to mutate.

use std::process::ExitCode;

use arca_runtime::{PassOutcome, WorkerOptions, run_pass};

fn main() -> ExitCode {
    let dry_run = std::env::args().skip(1).any(|arg| arg == "--dry-run");
    let report = run_pass(WorkerOptions { dry_run });
    for record in &report.executed {
        println!(
            "{} {} {} {}",
            record.state,
            record.package,
            record.version.as_deref().unwrap_or("-"),
            record.message.as_deref().unwrap_or("")
        );
    }
    match report.outcome {
        PassOutcome::Ran(_) => ExitCode::SUCCESS,
        PassOutcome::Disabled => {
            println!("automatic installation is disabled");
            ExitCode::SUCCESS
        }
        PassOutcome::AlreadyRunning => {
            println!("another update pass is running");
            ExitCode::SUCCESS
        }
        PassOutcome::Failed(reason) => {
            eprintln!("update pass failed: {reason}");
            ExitCode::FAILURE
        }
    }
}
