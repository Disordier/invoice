//! What is done with the files of the invoices: replaced by an export, shown in
//! their folder, counted and moved to the trash.

use std::collections::BTreeSet;
use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::path::{Component, Path, PathBuf};
use std::process;
use std::sync::atomic::{AtomicU32, Ordering};

use invoice_core::{ReadError, content_hash, read_invoice_file, safe_file_name};

use super::dto::{DeleteReport, FileCount};
use super::{AppError, Backend};
use crate::logging::{log_path, write_to};

/// Why a file stays where it is, for the user. No names in them.
const CHANGED: &str = "Il file è cambiato: non è stato spostato nel cestino.";
const OUTSIDE: &str = "Il file è fuori dalla cartella di lavoro: non è stato spostato nel cestino.";
const UNREADABLE: &str = "Impossibile leggere il file: non è stato spostato nel cestino.";
const NO_BIN: &str =
    "Il cestino di sistema non è disponibile per questo file, che è rimasto dov'era.";
const NO_INDEX: &str = "Impossibile aggiornare l'elenco delle fatture.";

/// Longest path, in bytes, that Windows takes without the verbatim prefix.
const MAX_PLAIN: usize = 259;

/// Where deleted files go.
pub trait Bin: Send + Sync {
    /// Moves one file to the trash, or fails leaving it where it is: nothing is
    /// ever removed for good.
    fn trash(&self, path: &Path) -> io::Result<()>;
}

/// The trash of the system.
pub struct SystemBin;

impl Bin for SystemBin {
    fn trash(&self, path: &Path) -> io::Result<()> {
        // The text of the error names the file: it goes no further.
        system_trash(path).map_err(|_| ErrorKind::Other.into())
    }
}

/// Not through the Finder, which is the default: it needs a permission, and
/// where there is no trash it offers to delete for good.
#[cfg(target_os = "macos")]
fn system_trash(path: &Path) -> Result<(), trash::Error> {
    use trash::macos::{DeleteMethod, TrashContextExtMacos};

    let mut context = trash::TrashContext::new();
    context.set_delete_method(DeleteMethod::NsFileManager);
    context.delete(path)
}

/// On Windows this only ever moves to the Recycle Bin, and elsewhere to the
/// trash of the freedesktop specification: both fail where there is none.
#[cfg(not(target_os = "macos"))]
fn system_trash(path: &Path) -> Result<(), trash::Error> {
    trash::delete(path)
}

/// The name proposed for the export of an invoice file.
pub fn html_name(file_name: &str) -> String {
    let name = safe_file_name(&format!("{file_name}.html"), None, 0);
    // Nothing was left but the extension.
    if name.ends_with(".html") {
        name
    } else {
        "fattura.html".into()
    }
}

/// Puts `bytes` in place of `target`, if it exists, in one step: a failure
/// leaves it as it was.
pub(super) fn replace_file(target: &Path, bytes: &[u8]) -> io::Result<()> {
    static NEXT: AtomicU32 = AtomicU32::new(0);

    let folder = target.parent().ok_or(ErrorKind::InvalidInput)?;
    let (temporary, mut file) = loop {
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = folder.join(format!(".fatture-{}-{number}.tmp", process::id()));
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => break (path, file),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    };
    let written = file.write_all(bytes).and_then(|()| file.sync_all());
    // Windows does not rename an open file.
    drop(file);
    let result = written.and_then(|()| fs::rename(&temporary, target));
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

/// The path without the `\\?\` that the real paths of Windows begin with, which
/// not every program of the system takes; unchanged if without it the path
/// would name something else.
fn plain_path(path: &Path) -> PathBuf {
    let Some(rest) = path.to_str().and_then(|text| text.strip_prefix(r"\\?\")) else {
        return path.to_owned();
    };
    let (plain, names) = match rest.strip_prefix(r"UNC\") {
        Some(share) => (format!(r"\\{share}"), share),
        None => match rest.split_once(r":\") {
            Some((drive, names)) if drive.len() == 1 => (rest.to_owned(), names),
            _ => return path.to_owned(),
        },
    };
    let ordinary = |name: &str| {
        let stem = name.split('.').next().unwrap_or_default().trim_end();
        let device = ["CON", "PRN", "AUX", "NUL"]
            .iter()
            .any(|device| stem.eq_ignore_ascii_case(device))
            || stem.len() == 4
                && stem.get(..3).is_some_and(|start| {
                    start.eq_ignore_ascii_case("COM") || start.eq_ignore_ascii_case("LPT")
                })
                && stem.ends_with(|c: char| c.is_ascii_digit());
        !name.is_empty() && !name.ends_with(['.', ' ']) && !device
    };
    if plain.len() > MAX_PLAIN || !names.split('\\').all(ordinary) {
        return path.to_owned();
    }
    plain.into()
}

/// What is now at a path of the index.
enum Found {
    Gone,
    /// The real path of a file that still holds the content.
    Here(PathBuf),
    /// Something that is not to be touched, and why.
    Refused(&'static str),
}

fn look(folder: &Path, relative: &Path, hash: &str) -> Found {
    let mut parts = relative.components();
    if !parts.all(|part| matches!(part, Component::Normal(_))) {
        return Found::Refused(OUTSIDE);
    }
    let path = folder.join(relative);
    match fs::symlink_metadata(&path) {
        Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
            return Found::Gone;
        }
        Err(_) => return Found::Refused(UNREADABLE),
        // The scan does not follow links: this one was put here afterwards.
        Ok(metadata) if metadata.is_symlink() => return Found::Refused(CHANGED),
        Ok(_) => {}
    }
    // One of the folders of the path can be a link that leads out.
    let (Ok(real), Ok(root)) = (fs::canonicalize(&path), fs::canonicalize(folder)) else {
        return Found::Refused(UNREADABLE);
    };
    if !real.starts_with(root) {
        return Found::Refused(OUTSIDE);
    }
    if !real.is_file() {
        return Found::Refused(CHANGED);
    }
    match read_invoice_file(&real) {
        Ok(bytes) if content_hash(&bytes) == hash => Found::Here(real),
        Ok(_) | Err(ReadError::TooLarge) => Found::Refused(CHANGED),
        Err(ReadError::Io(error)) if error.kind() == ErrorKind::NotFound => Found::Gone,
        Err(ReadError::Io(_)) => Found::Refused(UNREADABLE),
    }
}

impl DeleteReport {
    fn refuse(&mut self, reason: &str) {
        self.failed += 1;
        self.explain(reason);
    }

    fn explain(&mut self, reason: &str) {
        if !self.reasons.iter().any(|given| given == reason) {
            self.reasons.push(reason.to_owned());
        }
    }
}

impl Backend {
    /// Gives to `show` the file of an invoice, to be shown in its folder: a copy
    /// that was just checked, and never one that the interface names.
    pub fn reveal<E>(
        &self,
        hash: &str,
        show: impl FnOnce(&Path) -> Result<(), E>,
    ) -> Result<(), AppError> {
        let source = self.session()?.source(hash)?;
        show(&plain_path(&source.path))
            .map_err(|_| AppError::new("mostra", "Impossibile aprire il gestore dei file."))
    }

    /// The files that deleting these invoices would move to the trash, and the
    /// invoices that they hold.
    pub fn count_files(&self, hashes: &[String]) -> Result<FileCount, AppError> {
        let session = self.session()?;
        let mut count = FileCount {
            files: 0,
            invoices: 0,
        };
        for hash in hashes.iter().collect::<BTreeSet<_>>() {
            let paths = session.index().paths(hash)?;
            let here = paths.iter().filter(|relative| {
                matches!(look(session.folder(), relative, hash), Found::Here(_))
            });
            count.files += here.count() as u64;
            let row = session.index().get(hash, 0)?;
            count.invoices += row.map_or(0, |row| u64::from(row.summary.body_count));
        }
        Ok(count)
    }

    /// Moves to the trash every copy of these files, and takes from the list
    /// the invoices of those that have no copy left. Each copy is checked right
    /// before it is moved. It can take long: no lock is held meanwhile.
    pub fn delete_invoices(&self, hashes: &[String]) -> Result<DeleteReport, AppError> {
        let session = self.session()?;
        let folder = session.folder();
        let mut report = DeleteReport::default();
        for hash in hashes.iter().collect::<BTreeSet<_>>() {
            // What fails from here on is told in the report, which also says
            // what was already done.
            let Ok(paths) = session.index().paths(hash) else {
                report.explain(NO_INDEX);
                continue;
            };
            let mut gone = Vec::new();
            for relative in paths {
                match look(folder, &relative, hash) {
                    // An unplugged drive too looks like this.
                    Found::Gone if fs::read_dir(folder).is_err() => report.refuse(UNREADABLE),
                    Found::Gone => gone.push(relative),
                    Found::Here(path) => match self.bin.trash(&plain_path(&path)) {
                        Ok(()) => {
                            report.trashed += 1;
                            gone.push(relative);
                        }
                        Err(_) => report.refuse(NO_BIN),
                    },
                    Found::Refused(reason) => report.refuse(reason),
                }
            }
            let index = session.index();
            match index.forget(hash, &gone).and_then(|()| index.paths(hash)) {
                Ok(left) if left.is_empty() => report.removed.push(hash.clone()),
                Ok(_) => {}
                Err(_) => report.explain(NO_INDEX),
            }
        }
        let data = self.data_folder();
        let (trashed, failed) = (report.trashed, report.failed);
        write_to(
            &log_path(&data),
            &format!("delete: {trashed} trashed, {failed} failed"),
        );
        self.changed();
        Ok(report)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use invoice_core::content_hash;

    use super::*;

    #[test]
    fn a_path_of_the_index_with_dots_is_refused_even_if_the_content_matches() {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().join("fatture");
        fs::create_dir_all(folder.join("sub")).unwrap();
        fs::write(temp.path().join("fuori.xml"), "uguale").unwrap();
        fs::write(folder.join("dentro.xml"), "uguale").unwrap();
        let hash = content_hash(b"uguale");
        let look = |relative: &str| look(&folder, Path::new(relative), &hash);
        assert!(matches!(look("dentro.xml"), Found::Here(_)));
        assert!(matches!(look("../fuori.xml"), Found::Refused(_)));
        assert!(matches!(look("sub/../dentro.xml"), Found::Refused(_)));
        let outside = temp.path().join("fuori.xml");
        assert!(matches!(look(outside.to_str().unwrap()), Found::Refused(_)));
        assert!(matches!(look("no.xml"), Found::Gone));
    }

    #[test]
    fn the_verbatim_prefix_of_windows_is_removed_where_it_changes_nothing() {
        for (given, plain) in [
            (r"\\?\C:\Fatture\a b.xml", r"C:\Fatture\a b.xml"),
            (r"\\?\UNC\server\dati\a.xml", r"\\server\dati\a.xml"),
            ("/home/prova/a.xml", "/home/prova/a.xml"),
            (r"C:\a.xml", r"C:\a.xml"),
        ] {
            assert_eq!(plain_path(Path::new(given)), Path::new(plain), "{given}");
        }
        // Without the prefix these would name something else.
        let long = format!(r"\\?\C:\{}\a.xml", "n".repeat(260));
        for kept in [
            r"\\?\Volume{0f0f}\a.xml",
            r"\\?\C:\punto.\a.xml",
            r"\\?\C:\spazio \a.xml",
            r"\\?\C:\NUL.xml",
            r"\\?\C:\com1\a.xml",
            long.as_str(),
        ] {
            assert_eq!(plain_path(Path::new(kept)), Path::new(kept), "{kept}");
        }
    }
}
