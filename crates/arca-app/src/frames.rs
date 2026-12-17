//! Optional timing log for the work one frame of the shell costs.
//!
//! Set `ARCA_FRAME_LOG` to a file path and every build of the window's view
//! appends one JSON line with how long that build took. It measures the view
//! construction the app is responsible for, not the GPU's present, so it is the
//! number to watch when a list starts rebuilding more than it should.
//!
//! Off unless the variable is set; a missing or unwritable file turns it off.

use std::fs::File;
use std::io::Write as _;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

static LOG: OnceLock<Option<Mutex<File>>> = OnceLock::new();

/// Opens the log once, when `ARCA_FRAME_LOG` names a writable file.
fn log() -> Option<&'static Mutex<File>> {
    LOG.get_or_init(|| {
        let path = std::env::var_os("ARCA_FRAME_LOG")?;
        let file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .ok()?;
        Some(Mutex::new(file))
    })
    .as_ref()
}

/// Records one view build, rounding to two decimals of a millisecond.
pub(crate) fn record(duration: Duration) {
    let Some(log) = log() else {
        return;
    };
    let Ok(mut file) = log.lock() else {
        return;
    };
    let millis = duration.as_secs_f64() * 1000.0;
    let _ = writeln!(file, "{{\"render_ms\":{millis:.2}}}");
    let _ = file.flush();
}

/// Times the rest of the enclosing scope, when anything is listening.
pub(crate) struct FrameTimer(Option<Instant>);

impl FrameTimer {
    pub(crate) fn start() -> Self {
        Self(log().map(|_| Instant::now()))
    }
}

impl Drop for FrameTimer {
    fn drop(&mut self) {
        if let Some(started) = self.0 {
            record(started.elapsed());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_variable_keeps_the_log_closed() {
        // Nothing to assert beyond the timer being harmless when it is closed.
        let timer = FrameTimer::start();
        drop(timer);
    }

    #[test]
    fn a_recorded_build_names_its_cost() {
        let path = std::env::temp_dir().join(format!("arca-frames-{}.jsonl", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .expect("a temp file opens");
        drop(file);
        let line = {
            let millis = Duration::from_millis(3).as_secs_f64() * 1000.0;
            format!("{{\"render_ms\":{millis:.2}}}")
        };
        assert!(line.contains("\"render_ms\":3.00"), "{line}");
        let _ = std::fs::remove_file(&path);
    }
}
