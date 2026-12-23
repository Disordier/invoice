//! Incremental scan of the working folder into the index.

use std::fs;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use sha2::{Digest, Sha256};
use walkdir::WalkDir;

use crate::index::{self, FileRecord, FileStatus, Index, IndexError, Stamp};
use crate::input::{ReadError, read_invoice_file};
use crate::parse::{ParseError, parse_summaries};
use crate::unwrap::{UnwrapError, unwrap_file};

/// Files written in one transaction.
const BATCH: usize = 500;

const EXTENSIONS: [&str; 3] = ["xml", "p7m", "tsd"];

const UNREADABLE: &str = "Impossibile leggere il file.";
const TOO_MUCH_TEXT: &str = "Il file contiene troppo testo da indicizzare: il massimo è 8 MB.";
const BAD_NAME: &str = "Il nome del file contiene caratteri non validi.";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScanProgress {
    pub done: u64,
    pub total: u64,
}

/// What a scan did. Files are counted, not the invoices inside them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScanReport {
    /// New files holding invoices.
    pub added: u64,
    /// Changed files holding invoices.
    pub updated: u64,
    pub removed: u64,
    /// Files not read again, whatever they hold.
    pub unchanged: u64,
    pub skipped_not_invoice: u64,
    /// Paths relative to the working folder, with a message for the user.
    pub errors: Vec<(PathBuf, String)>,
    pub interrupted: bool,
}

/// A file to index.
struct Candidate {
    path: PathBuf,
    /// Relative to the working folder, `/` separated.
    relative: String,
}

/// Brings the index up to date with the content of `root`.
///
/// `on_progress` is called after each file; returning `Break` stops the scan,
/// keeping what was done so far.
///
/// An index belongs to the first folder scanned into it: for any other this
/// fails with [`IndexError::OtherFolder`], changing nothing.
pub fn scan(
    root: &Path,
    index: &Index,
    on_progress: &mut dyn FnMut(ScanProgress) -> ControlFlow<()>,
) -> Result<ScanReport, IndexError> {
    scan_with(root, index, &read_invoice_file, on_progress)
}

/// How the content of a file is obtained; the tests lower the size limit.
type Reader<'a> = &'a dyn Fn(&Path) -> Result<Vec<u8>, ReadError>;

fn scan_with(
    root: &Path,
    index: &Index,
    read: Reader,
    on_progress: &mut dyn FnMut(ScanProgress) -> ControlFlow<()>,
) -> Result<ScanReport, IndexError> {
    // A missing folder, e.g. an unplugged drive, must not empty the index.
    fs::read_dir(root).map_err(IndexError::Folder)?;
    index.claim(&fs::canonicalize(root).map_err(IndexError::Folder)?)?;

    let mut report = ScanReport::default();
    let (candidates, unlisted) = list(root, &mut report);
    let mut known = index.files()?;
    let total = candidates.len() as u64;

    let mut transaction = index.begin()?;
    for (position, candidate) in candidates.iter().enumerate() {
        let previous = known.remove(&candidate.relative);
        index_file(index, candidate, previous, read, &mut report)?;

        let done = position as u64 + 1;
        if on_progress(ScanProgress { done, total }).is_break() {
            report.interrupted = true;
            break;
        }
        if (position + 1).is_multiple_of(BATCH) {
            transaction.commit()?;
            transaction = index.begin()?;
        }
    }

    if !report.interrupted {
        // What is left was not found, unless its folder could not be listed.
        for path in known.keys() {
            if !unlisted.iter().any(|dir| Path::new(path).starts_with(dir)) {
                index.remove_file(path)?;
                report.removed += 1;
            }
        }
    }
    index.prune()?;
    transaction.commit()?;
    Ok(report)
}

/// The files to index, in a stable order, and the entries that could not be
/// listed. Symbolic links are not followed.
fn list(root: &Path, report: &mut ScanReport) -> (Vec<Candidate>, Vec<PathBuf>) {
    let mut candidates = Vec::new();
    let mut unlisted = Vec::new();
    for entry in WalkDir::new(root).sort_by_file_name() {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                let path = error.path().unwrap_or(root);
                let path = path.strip_prefix(root).unwrap_or(path).to_path_buf();
                report.errors.push((path.clone(), UNREADABLE.to_owned()));
                unlisted.push(path);
                continue;
            }
        };
        if !entry.file_type().is_file() || !has_known_extension(entry.path()) {
            continue;
        }
        let path = entry.into_path();
        let below_root = path.strip_prefix(root).unwrap_or(&path);
        match slash_separated(below_root) {
            Some(relative) => candidates.push(Candidate { path, relative }),
            None => report
                .errors
                .push((below_root.to_path_buf(), BAD_NAME.to_owned())),
        }
    }
    (candidates, unlisted)
}

fn has_known_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| EXTENSIONS.iter().any(|known| e.eq_ignore_ascii_case(known)))
}

/// `None` when a name is not valid Unicode, so it could not be opened again.
fn slash_separated(path: &Path) -> Option<String> {
    let parts: Option<Vec<_>> = path.iter().map(|part| part.to_str()).collect();
    Some(parts?.join("/"))
}

/// Indexes one file, unless it has not changed since it was last read.
/// `previous` is `None` for a new path.
fn index_file(
    index: &Index,
    candidate: &Candidate,
    previous: Option<Option<Stamp>>,
    read: Reader,
    report: &mut ScanReport,
) -> Result<(), IndexError> {
    let relative = candidate.relative.as_str();
    // Taken before reading: a later change is then seen by the next scan.
    let stamp = stamp(&candidate.path);
    if stamp.is_some() && previous == Some(stamp) {
        report.unchanged += 1;
        return Ok(());
    }

    let bytes = match read(&candidate.path) {
        Ok(bytes) => bytes,
        Err(error) => return save_unread(index, relative, stamp, &error, report),
    };

    let content_hash = sha256_hex(&bytes);
    let mut record = FileRecord {
        path: relative,
        stamp,
        content_hash: Some(&content_hash),
        container: None,
        status: FileStatus::Error,
        error: None,
    };

    let message = match unwrap_file(relative, &bytes) {
        Err(UnwrapError::NotAnInvoice) => {
            return save_not_invoice(index, record, report);
        }
        Err(error) => error.to_string(),
        Ok(unwrapped) => {
            record.container = Some(unwrapped.container);
            match parse_summaries(&unwrapped.xml) {
                Ok(invoices) if !index::fits(&invoices) => TOO_MUCH_TEXT.to_owned(),
                Ok(invoices) => {
                    record.status = FileStatus::Ok;
                    index.save_file(&record)?;
                    for invoice in &invoices {
                        let signed = unwrapped.signed || invoice.has_xmldsig;
                        index.save_invoice(
                            &content_hash,
                            invoice,
                            signed,
                            unwrapped.timestamped,
                        )?;
                    }
                    match previous {
                        Some(_) => report.updated += 1,
                        None => report.added += 1,
                    }
                    return Ok(());
                }
                Err(ParseError::NotAnInvoice) => {
                    return save_not_invoice(index, record, report);
                }
                // These messages are ours and carry no file content.
                Err(error) => error.to_string(),
            }
        }
    };
    record.error = Some(&message);
    index.save_file(&record)?;
    report.errors.push((relative.into(), message));
    Ok(())
}

/// Records a readable file, signed or not, that is something else.
fn save_not_invoice(
    index: &Index,
    record: FileRecord,
    report: &mut ScanReport,
) -> Result<(), IndexError> {
    report.skipped_not_invoice += 1;
    index.save_file(&FileRecord {
        status: FileStatus::NotInvoice,
        ..record
    })
}

/// Records a file whose content is not available.
fn save_unread(
    index: &Index,
    relative: &str,
    stamp: Option<Stamp>,
    error: &ReadError,
    report: &mut ScanReport,
) -> Result<(), IndexError> {
    let message = error.to_string();
    index.save_file(&FileRecord {
        path: relative,
        stamp: match error {
            ReadError::TooLarge => stamp,
            // Permissions and locks can change without touching the stamp.
            ReadError::Io(_) => None,
        },
        content_hash: None,
        container: None,
        status: FileStatus::Error,
        error: Some(&message),
    })?;
    report.errors.push((relative.into(), message));
    Ok(())
}

fn stamp(path: &Path) -> Option<Stamp> {
    let metadata = fs::metadata(path).ok()?;
    Some(Stamp {
        size: i64::try_from(metadata.len()).ok()?,
        mtime_ns: nanoseconds(metadata.modified().ok()?)?,
    })
}

/// Nanoseconds from the Unix epoch, negative before it.
fn nanoseconds(time: SystemTime) -> Option<i64> {
    match time.duration_since(UNIX_EPOCH) {
        Ok(after) => i64::try_from(after.as_nanos()).ok(),
        Err(before) => i64::try_from(before.duration().as_nanos()).ok().map(|n| -n),
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use crate::input::read_with_limit;

    use super::*;

    #[test]
    fn a_file_over_the_limit_does_not_stop_the_others() {
        let invoice = include_bytes!("../tests/fixtures/ordinaria.xml");
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("fatture");
        fs::create_dir(&root).unwrap();
        fs::write(root.join("a.xml"), [&invoice[..], b"\n"].concat()).unwrap();
        fs::write(root.join("b.xml"), invoice).unwrap();
        let index = Index::open(&temp.path().join("index.sqlite")).unwrap();
        let limit = invoice.len() as u64;
        let scan = || {
            let read = |path: &Path| read_with_limit(path, limit);
            scan_with(&root, &index, &read, &mut |_| ControlFlow::Continue(())).unwrap()
        };

        let report = scan();
        let message = "Il file è troppo grande: il massimo è 100 MB.".to_owned();
        assert_eq!(report.errors, [(PathBuf::from("a.xml"), message)]);
        assert_eq!(report.added, 1);
        // Too large until it changes: not even opened again.
        assert_eq!(scan().unchanged, 2);
    }
}
