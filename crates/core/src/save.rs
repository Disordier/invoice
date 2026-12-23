//! Writes a file next to others without ever replacing one of them.

use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};

use crate::attachments::{extension_at, fit, safe_file_name};

/// Writes `bytes` to a new file of `dir`, which must exist, and returns its
/// path. The name is `name` made safe as by [`safe_file_name`]; if it is taken,
/// ` (2)`, ` (3)`… are added before the extension.
///
/// Nothing is ever overwritten and symbolic links are not followed. A file that
/// could not be written completely is removed.
pub fn write_new_file(dir: &Path, name: &str, bytes: &[u8]) -> io::Result<PathBuf> {
    let name = safe_file_name(name, None, 0);
    for copy in 1..10_000 {
        let path = dir.join(numbered(&name, copy));
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                if let Err(error) = file.write_all(bytes) {
                    let _ = fs::remove_file(&path);
                    return Err(error);
                }
                return Ok(path);
            }
            // Whatever holds the name: Windows reports a folder as access
            // denied rather than as existing.
            Err(_) if path.symlink_metadata().is_ok() => {}
            Err(error) => return Err(error),
        }
    }
    Err(ErrorKind::AlreadyExists.into())
}

/// `name (copy).ext` from the second copy on.
fn numbered(name: &str, copy: u32) -> String {
    if copy == 1 {
        return name.to_owned();
    }
    let (stem, extension) = name.split_at(extension_at(name).unwrap_or(name.len()));
    fit(stem, &format!(" ({copy}){extension}"))
}
