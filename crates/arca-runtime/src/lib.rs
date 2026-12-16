//! Unattended maintenance runtime: pass claiming, durable audit records, the
//! policy planner and the headless pass shared by tray and scheduled modes.

mod audit;
mod claim;
mod plan;
mod scheduler;
mod worker;

pub use audit::{AuditLog, AuditRecord};
pub use claim::{PassClaim, STALE_AFTER_SECS, now_unix};
pub use plan::{PlannedUpdate, plan};
pub use scheduler::{
    RegisteredTask, SCHTASKS, SchedulerError, TASK_NAME, TaskQuery, TaskRegistration, WORKER_FLAG,
    create_task, delete_args, parse_registered_task, query_args, query_task, remove_task,
};
pub use worker::{
    PassOutcome, PassPaths, PassReport, WorkerOptions, acquire_mutation_lock, minute_of_day,
    run_pass, run_pass_at,
};
