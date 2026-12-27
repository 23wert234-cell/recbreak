//! SPEC.md 1.11 — logging.
//!
//! `tracing` at level `info` into `ufg.log` in the data directory, rotated
//! at start: the previous `ufg.log` becomes `ufg.log.1` and older rotated
//! files shift up. Five files are kept in total (`ufg.log` plus four
//! rotated); older ones are deleted.

use std::fs;
use std::io;
use std::path::Path;

/// Log file name in the data directory.
pub const LOG_FILE: &str = "ufg.log";

/// Number of log files kept after rotation (`ufg.log` plus rotated ones).
pub const LOG_FILES_KEPT: usize = 5;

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
    tracing_subscriber::fmt()
        .with_max_level(tracing::level_filters::LevelFilter::INFO)
        .with_writer(std::sync::Mutex::new(file))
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
