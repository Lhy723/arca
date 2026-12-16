//! Unattended maintenance runtime: pass claiming, durable audit records, the
//! policy planner and the headless pass shared by tray and scheduled modes.

mod audit;
mod claim;
mod plan;
mod scheduler;
mod worker;

pub use audit::{AuditLog, AuditRecord};
pub use claim::{ClaimError, PassClaim, STALE_AFTER_SECS, now_unix};
pub use plan::{PlannedUpdate, plan};
pub use scheduler::{
    RegisteredTask, SchedulerError, TASK_NAME, TaskRegistration, WORKER_FLAG, delete_args,
    parse_registered_task, query_args,
};
pub use worker::{
    PassOutcome, PassPaths, PassReport, WorkerOptions, acquire_mutation_lock, minute_of_day,
    run_pass, run_pass_at,
};
