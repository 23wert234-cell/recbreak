//! SPEC.md 1.11 — logging.
//!
//! `tracing` at level `info` into `ufg.log` in the data directory, rotated
//! at start: the previous `ufg.log` becomes `ufg.log.1` and older rotated
//! files shift up. Five files are kept in total (`ufg.log` plus four
//! rotated); older ones are deleted. Development builds also print to stderr.

use std::fs;
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};

use tracing::level_filters::LevelFilter;
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::filter::Targets;
use tracing_subscriber::layer::{Context, SubscriberExt};
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::{Layer, fmt};

/// Log file name in the data directory.
pub const LOG_FILE: &str = "ufg.log";

/// Number of log files kept after rotation (`ufg.log` plus rotated ones).
pub const LOG_FILES_KEPT: usize = 5;

/// Messages with level `error` since the process started.
static ERRORS: AtomicU32 = AtomicU32::new(0);

/// Number of messages with level `error` since [`init`]. `--smoke-test`
/// fails when it is not 0 (SPEC.md 1.13).
pub fn error_count() -> u32 {
    ERRORS.load(Ordering::Relaxed)
}

/// Counts messages with level `error`.
struct ErrorCounter;

impl<S: Subscriber> Layer<S> for ErrorCounter {
    fn on_event(&self, event: &Event<'_>, _: Context<'_, S>) {
        if *event.metadata().level() == Level::ERROR {
            ERRORS.fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// Shift `ufg.log` to `ufg.log.1`, older rotated files up, keeping
/// `LOG_FILES_KEPT` files in total. Missing files are fine.
pub fn rotate(data_dir: &Path) -> io::Result<()> {
    fs::create_dir_all(data_dir)?;
    let current = data_dir.join(LOG_FILE);
    if current.is_file() {
        // Shift from the oldest end so index 1 is overwritten last.
        for i in (1..LOG_FILES_KEPT - 1).rev() {
            let from = data_dir.join(format!("{LOG_FILE}.{i}"));
            let to = data_dir.join(format!("{LOG_FILE}.{}", i + 1));
            if from.is_file() {
                fs::rename(&from, &to)?;
            }
        }
        fs::rename(&current, data_dir.join(format!("{LOG_FILE}.1")))?;
    }
    Ok(())
}

/// Install a `tracing` subscriber writing `ufg.log` in `data_dir` at level
/// `info`, rotating first. Fails only when the directory or file cannot be
/// used.
pub fn init(data_dir: &Path) -> Result<(), LogError> {
    rotate(data_dir)?;
    let file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(data_dir.join(LOG_FILE))
        .map_err(LogError::Io)?;
    let levels = Targets::new()
        .with_default(LevelFilter::INFO)
        .with_target("wgpu", LevelFilter::ERROR)
        .with_target("naga", LevelFilter::WARN);
    let to_stderr = cfg!(debug_assertions).then(|| fmt::layer().with_writer(io::stderr));
    tracing_subscriber::registry()
        .with(levels)
        .with(ErrorCounter)
        .with(
            fmt::layer()
                .with_ansi(false)
                .with_writer(std::sync::Mutex::new(file)),
        )
        .with(to_stderr)
        .try_init()
        .map_err(|e| LogError::AlreadyInit(e.to_string()))?;
    Ok(())
}

/// Why logging could not start.
#[derive(Debug, thiserror::Error)]
pub enum LogError {
    #[error("log directory: {0}")]
    Io(#[from] io::Error),
    #[error("subscriber already installed: {0}")]
    AlreadyInit(String),
}
