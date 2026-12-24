//! Writes a file next to others without ever replacing one of them.

use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::process;
use std::sync::atomic::{AtomicU32, Ordering};

use crate::attachments::{extension_at, fit, safe_file_name};

/// Writes `bytes` to a new file of `dir`, which must exist, and returns its
/// path. The name is `name` made safe as by [`safe_file_name`]; if it is taken,
/// ` (2)`, ` (3)`… are added before the extension.
///
/// Nothing is ever overwritten and symbolic links are not followed. The file
/// has its name only once it is whole and on the disk: until then it has one
/// that no scan reads, which stays behind if the program is killed (see
/// [`remove_leftovers`]).
pub fn write_new_file(dir: &Path, name: &str, bytes: &[u8]) -> io::Result<PathBuf> {
    let name = safe_file_name(name, None, 0);
    let temporary = write_temporary(dir, bytes)?;
    let path = give_name(&temporary, dir, &name, &|from, to| fs::hard_link(from, to));
    // Gone already if it was renamed; otherwise the file has its other name.
    let _ = fs::remove_file(&temporary);
    path
}

/// How the name of a file being written begins and ends. Between them are the
/// number of the process and that of the file.
const TEMPORARY: (&str, &str) = (".invoice-", ".tmp");

/// Writes a new file with a name of its own, and waits for it to be on the disk.
fn write_temporary(dir: &Path, bytes: &[u8]) -> io::Result<PathBuf> {
    static NUMBER: AtomicU32 = AtomicU32::new(0);
    let (start, end) = TEMPORARY;
    loop {
        let number = NUMBER.fetch_add(1, Ordering::Relaxed);
        let path = dir.join(format!("{start}{}-{number}{end}", process::id()));
        let mut file = match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => file,
            // Of a process that had the same number.
            Err(_) if path.symlink_metadata().is_ok() => continue,
            Err(error) => return Err(error),
        };
        let written = file
            .write_all(bytes)
            .and_then(|()| if_supported(file.sync_all()));
        drop(file);
        if let Err(error) = written {
            let _ = fs::remove_file(&path);
            return Err(error);
        }
        return Ok(path);
    }
}

/// Takes as done what a disk cannot do, as some shared folders with waiting for
/// a file to be on the disk; some systems call it an argument that is not valid.
fn if_supported(done: io::Result<()>) -> io::Result<()> {
    match done {
        Err(error)
            if matches!(
                error.kind(),
                ErrorKind::Unsupported | ErrorKind::InvalidInput
            ) =>
        {
            Ok(())
        }
        done => done,
    }
}

/// Gives to `temporary` the first free name. `link` gives a file a second name
/// and fails if it is taken, on every system; renaming would replace what has
/// it.
fn give_name(
    temporary: &Path,
    dir: &Path,
    name: &str,
    link: &dyn Fn(&Path, &Path) -> io::Result<()>,
) -> io::Result<PathBuf> {
    for copy in 1..10_000 {
        let path = dir.join(numbered(name, copy));
        if link(temporary, &path).is_ok() {
            return Ok(path);
        }
        // Whatever holds the name: Windows reports a folder as access denied
        // rather than as existing.
        if path.symlink_metadata().is_ok() {
            continue;
        }
        // Some disks, as those formatted FAT, have no second names. The name is
        // taken with an empty file, which is then replaced: that one is ours.
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(_) => {}
            Err(_) if path.symlink_metadata().is_ok() => continue,
            Err(error) => return Err(error),
        }
        if let Err(error) = fs::rename(temporary, &path) {
            let _ = fs::remove_file(&path);
            return Err(error);
        }
        return Ok(path);
    }
    Err(ErrorKind::AlreadyExists.into())
}

/// Removes from `dir` the files that [`write_new_file`] was writing when the
/// program was killed. To be called when nobody is writing there. One that
/// cannot be removed stays: it does no harm.
pub(crate) fn remove_leftovers(dir: &Path) {
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let ours = entry.file_name().to_str().is_some_and(is_temporary);
        if ours && entry.file_type().is_ok_and(|kind| kind.is_file()) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

fn is_temporary(name: &str) -> bool {
    let number = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    name.strip_prefix(TEMPORARY.0)
        .and_then(|rest| rest.strip_suffix(TEMPORARY.1))
        .and_then(|numbers| numbers.split_once('-'))
        .is_some_and(|(process, file)| number(process) && number(file))
}

/// Whether [`write_new_file`] has already written these bytes with this name to
/// `dir`: under the name itself, or under one of those with a number that follow
/// without gaps.
pub(crate) fn is_written(dir: &Path, name: &str, bytes: &[u8]) -> io::Result<bool> {
    let name = safe_file_name(name, None, 0);
    for copy in 1..10_000 {
        let path = dir.join(numbered(&name, copy));
        let metadata = match path.symlink_metadata() {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(error),
        };
        let same_size = metadata.is_file() && metadata.len() == bytes.len() as u64;
        if same_size && fs::read(&path)? == bytes {
            return Ok(true);
        }
    }
    Ok(false)
}

/// `name (copy).ext` from the second copy on.
fn numbered(name: &str, copy: u32) -> String {
    if copy == 1 {
        return name.to_owned();
    }
    let (stem, extension) = name.split_at(extension_at(name).unwrap_or(name.len()));
    fit(stem, &format!(" ({copy}){extension}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_disk_without_second_names() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        fs::write(dir.join("a.xml"), b"altro").unwrap();
        let temporary = write_temporary(dir, b"mio").unwrap();
        let refuse = |_: &Path, _: &Path| Err(ErrorKind::Unsupported.into());
        let path = give_name(&temporary, dir, "a.xml", &refuse).unwrap();
        assert_eq!(path, dir.join("a (2).xml"));
        assert_eq!(fs::read(path).unwrap(), b"mio");
        assert_eq!(fs::read(dir.join("a.xml")).unwrap(), b"altro");
        assert_eq!(fs::read_dir(dir).unwrap().count(), 2);
    }

    #[test]
    fn only_a_sync_that_is_not_supported_is_passed_over() {
        assert!(if_supported(Ok(())).is_ok());
        for kind in [ErrorKind::Unsupported, ErrorKind::InvalidInput] {
            assert!(if_supported(Err(kind.into())).is_ok(), "{kind:?}");
        }
        for kind in [ErrorKind::StorageFull, ErrorKind::PermissionDenied] {
            let error = if_supported(Err(kind.into())).unwrap_err();
            assert_eq!(error.kind(), kind);
        }
    }

    #[test]
    fn a_file_being_written_is_told_by_its_name() {
        let temp = tempfile::tempdir().unwrap();
        let path = write_temporary(temp.path(), b"x").unwrap();
        assert!(is_temporary(path.file_name().unwrap().to_str().unwrap()));
        remove_leftovers(temp.path());
        assert!(!path.exists());
        for name in [
            ".invoice-1-.tmp",
            ".invoice-1.tmp",
            ".invoice-1-a.tmp",
            "1-1.tmp",
        ] {
            assert!(!is_temporary(name), "{name}");
        }
    }
}
