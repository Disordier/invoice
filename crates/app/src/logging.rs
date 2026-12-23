//! The log file of the application. Only names of operations, counts and paths
//! relative to the working folder go in it: never the content of an invoice nor
//! what the interface and the backend say to each other.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::panic;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::SystemTime;

use chrono::{DateTime, SecondsFormat, Utc};

/// Size in bytes beyond which the log starts again. The previous one is kept.
pub const MAX_SIZE: u64 = 1024 * 1024;

/// Keeps the threads from rotating the file together.
static WRITING: Mutex<()> = Mutex::new(());

/// The log file in the folder of the application's data.
pub fn log_path(data_folder: &Path) -> PathBuf {
    data_folder.join("invoice.log")
}

/// Adds a line to the log at `path`. A log that cannot be written is not a
/// reason to stop the application: errors are ignored.
pub fn write_to(path: &Path, text: &str) {
    let now = DateTime::<Utc>::from(SystemTime::now());
    let now = now.to_rfc3339_opts(SecondsFormat::Secs, true);
    let line = format!("{now} {}\n", text.replace(['\n', '\r'], " "));
    let _guard = WRITING.lock().unwrap_or_else(PoisonError::into_inner);
    let _ = append(path, &line);
}

fn append(path: &Path, line: &str) -> io::Result<()> {
    let size = fs::metadata(path).map_or(0, |metadata| metadata.len());
    if size > 0 && size + line.len() as u64 > MAX_SIZE {
        // If it fails, better a log too large than none.
        let _ = fs::rename(path, path.with_extension("log.1"));
    }
    let mut file = OpenOptions::new().create(true).append(true).open(path)?;
    file.write_all(line.as_bytes())
}

/// From now on a panic, whatever thread it is on, only leaves in the log the
/// source file and the line; on the standard error if there is no log. Its
/// message may quote an invoice, and the default hook would write it there.
pub fn install_panic_hook(log: Option<&Path>) {
    let log = log.map(Path::to_owned);
    panic::set_hook(Box::new(move |info| {
        let place = info
            .location()
            .map(|location| format!(" {}:{}", location.file(), location.line()));
        let line = format!("panic{}", place.unwrap_or_default());
        match &log {
            Some(log) => write_to(log, &line),
            // `eprintln!` could panic in turn.
            None => _ = writeln!(io::stderr(), "{line}"),
        }
    }));
}
