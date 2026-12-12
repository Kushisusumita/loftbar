//! A small log. Loftbar has no console and no window to complain in, so what goes wrong,
//! and what explains a thing the user may wonder at, is written to a file next to the
//! settings.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

/// The log starts over once it grows past this.
const LIMIT: u64 = 256 * 1024;

static FILE: OnceLock<PathBuf> = OnceLock::new();

/// Chooses the log file. Until this is called, errors go to standard error only.
pub fn init(path: PathBuf) {
    if fs::metadata(&path).is_ok_and(|m| m.len() > LIMIT) {
        let _ = fs::remove_file(&path);
    }
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let _ = FILE.set(path);
}

/// Something that is no fault of the program, written down because it explains what the
/// user sees.
pub fn note(message: &str) {
    error(message);
}

pub fn error(message: &str) {
    eprintln!("loftbar: {message}");
    let Some(path) = FILE.get() else { return };
    let seconds = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "{seconds} {message}");
    }
}
