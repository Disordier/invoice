//! Incremental scan of the working folder into the index.

use std::fs;
use std::io::ErrorKind;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use sha2::{Digest, Sha256};
use walkdir::{DirEntry, WalkDir};

use crate::content::is_email_name;
use crate::email::{EmailFile, is_sdi_invoice_name};
use crate::index::{FileRecord, FileStatus, Index, IndexError, Invoices, Member, Room, Stamp};
use crate::input::{ReadError, read_invoice_file};
use crate::model::Container;
use crate::msg::{COMPOUND_FILE, email_files};
use crate::parse::{ParseError, parse_summaries};
use crate::unwrap::{UnwrapError, Unwrapped, unwrap_file};

/// Rows, of files and of invoices, that are put aside before writing them.
const BATCH: usize = 1000;

/// A transaction is closed after the file that takes it past this time, which
/// leaves as much again for that file and for the commit: others that want to
/// write wait 200 ms at most, unless a single file takes longer.
const WRITE_TIME: Duration = Duration::from_millis(100);

const EXTENSIONS: [&str; 5] = ["xml", "p7m", "tsd", "eml", "msg"];

const UNREADABLE: &str = "Impossibile leggere il file.";
const TOO_MUCH_TEXT: &str = "Il file contiene troppo testo da indicizzare: il massimo è 8 MB.";
const TOO_MUCH_TEXT_IN_MESSAGE: &str =
    "Il messaggio contiene troppo testo da indicizzare: il massimo è 8 MB.";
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
/// `on_progress` is called after each file is read; returning `Break` stops the
/// scan. Files are written in groups: at any time other users of the index see,
/// for each file, what it held before or what it holds now, and can write in
/// turn. What a stopped scan had read and not yet written is dropped, for the
/// next scan to read again; the report tells only what was written.
///
/// An index belongs to the first folder scanned into it: for any other this
/// fails with [`IndexError::OtherFolder`], changing nothing.
pub fn scan(
    root: &Path,
    index: &Index,
    on_progress: &mut dyn FnMut(ScanProgress) -> ControlFlow<()>,
) -> Result<ScanReport, IndexError> {
    scan_until(root, index, &|| false, on_progress)
}

/// Like [`scan`], for who can ask to stop at any time: writing a group can take
/// long, and `on_progress` is not called meanwhile. `stop` is asked before each
/// write; once it says so nothing more is written.
pub fn scan_until(
    root: &Path,
    index: &Index,
    stop: &dyn Fn() -> bool,
    on_progress: &mut dyn FnMut(ScanProgress) -> ControlFlow<()>,
) -> Result<ScanReport, IndexError> {
    scan_with(root, index, &read_invoice_file, stop, on_progress)
}

/// How the content of a file is obtained; the tests lower the size limit.
type Reader<'a> = &'a dyn Fn(&Path) -> Result<Vec<u8>, ReadError>;

fn scan_with(
    root: &Path,
    index: &Index,
    read: Reader,
    stop: &dyn Fn() -> bool,
    on_progress: &mut dyn FnMut(ScanProgress) -> ControlFlow<()>,
) -> Result<ScanReport, IndexError> {
    // A missing folder, e.g. an unplugged drive, must not empty the index.
    fs::read_dir(root).map_err(IndexError::Folder)?;
    index.claim(&fs::canonicalize(root).map_err(IndexError::Folder)?)?;

    let mut report = ScanReport::default();
    let (candidates, unlisted) = list(root, &mut report);
    let mut known = index.files()?;
    let total = candidates.len() as u64;

    let mut writer = Writer::new(index, stop);
    let mut pending: Vec<(FileRecord, Change)> = Vec::new();
    let mut rows = 0;
    for (position, candidate) in candidates.iter().enumerate() {
        let previous = known.remove(&candidate.relative);
        if let Some(read) = read_file(root, candidate, previous, read, &mut report) {
            rows += rows_of(&read.0);
            pending.push(read);
        }

        let done = position as u64 + 1;
        if on_progress(ScanProgress { done, total }).is_break() {
            report.interrupted = true;
            break;
        }
        if rows >= BATCH {
            write_read(&mut writer, root, &pending, &mut report)?;
            if report.interrupted {
                break;
            }
            pending.clear();
            rows = 0;
        }
    }
    if !report.interrupted {
        write_read(&mut writer, root, &pending, &mut report)?;
    }

    if !report.interrupted {
        // What is left was not found, unless its folder could not be listed.
        let removed: Vec<&String> = known
            .keys()
            .filter(|path| !unlisted.iter().any(|dir| Path::new(path).starts_with(dir)))
            .collect();
        let written = writer.write(&removed, |path| index.remove(path))?;
        report.removed += written as u64;
        report.interrupted = written < removed.len();
    }
    Ok(report)
}

/// The rows that writing a record takes, in all the tables.
fn rows_of(record: &FileRecord) -> usize {
    let members = record.members.iter();
    let attached: usize = members.map(|m| 1 + m.invoices.summaries.len()).sum();
    1 + record.invoices.summaries.len() + attached
}

/// Writes what was read, and adds to the report what was written of it.
fn write_read(
    writer: &mut Writer,
    root: &Path,
    pending: &[(FileRecord, Change)],
    report: &mut ScanReport,
) -> Result<(), IndexError> {
    let index = writer.index;
    let written = writer.write(pending, |(record, _)| save(root, index, record))?;
    for (record, change) in &pending[..written] {
        match change {
            Change::Added => report.added += 1,
            Change::Updated => report.updated += 1,
            Change::NotInvoice => report.skipped_not_invoice += 1,
            Change::Removed => report.removed += 1,
            Change::Failed(message) => {
                let path = record.path.as_str().into();
                report.errors.push((path, message.clone()));
            }
            Change::Nothing => {}
        }
    }
    report.interrupted = written < pending.len();
    Ok(())
}

/// What writing a file that was read adds to the report.
enum Change {
    Added,
    Updated,
    NotInvoice,
    Removed,
    /// With the message for the user.
    Failed(String),
    /// It came and went during the scan.
    Nothing,
}

/// Records what was read of a file. If it has been removed meanwhile it is
/// forgotten instead: who removed it may already have made the index do so, and
/// what was read must not come back. To be called in a transaction.
fn save(root: &Path, index: &Index, record: &FileRecord) -> Result<(), IndexError> {
    // In error without a message: `read_file` found it gone. It may be back by
    // now, for the next scan to read.
    let was_gone = matches!(record.status, FileStatus::Error) && record.error.is_none();
    if was_gone || gone(root, &root.join(&record.path)) {
        index.remove(&record.path)
    } else {
        index.save(record)
    }
}

/// Whether a file of the folder has been removed. Not so if the folder cannot
/// be listed: an unplugged drive too makes its files look removed.
fn gone(root: &Path, path: &Path) -> bool {
    fs::symlink_metadata(path).is_err_and(|error| error.kind() == ErrorKind::NotFound)
        && fs::read_dir(root).is_ok()
}

/// Writes in short transactions, leaving room between them for other users of
/// the index.
struct Writer<'a> {
    index: &'a Index,
    stop: &'a dyn Fn() -> bool,
    /// When the last transaction ended and how long it had lasted.
    released: Instant,
    held: Duration,
}

impl<'a> Writer<'a> {
    fn new(index: &'a Index, stop: &'a dyn Fn() -> bool) -> Writer<'a> {
        Writer {
            index,
            stop,
            released: Instant::now(),
            held: Duration::ZERO,
        }
    }

    /// Calls `write` for each item until asked to stop, and returns for how
    /// many it did. What it does for one is never split.
    fn write<T>(
        &mut self,
        items: &[T],
        write: impl Fn(&T) -> Result<(), IndexError>,
    ) -> Result<usize, IndexError> {
        let mut written = 0;
        let mut stopped = false;
        while written < items.len() && !stopped {
            // SQLite has no queue: who waits looks from time to time, at least
            // every 100 ms, whether the database is free. It must be so for as
            // long as it was not, or they could wait until they give up.
            let pause = self.held.min(WRITE_TIME);
            thread::sleep(pause.saturating_sub(self.released.elapsed()));

            let transaction = self.index.begin()?;
            let start = Instant::now();
            for item in &items[written..] {
                stopped = (self.stop)();
                if stopped {
                    break;
                }
                write(item)?;
                written += 1;
                if start.elapsed() >= WRITE_TIME {
                    break;
                }
            }
            transaction.commit()?;
            self.released = Instant::now();
            self.held = self.released - start;
        }
        Ok(written)
    }
}

/// The files to index, in a stable order, and the entries that could not be
/// listed. Symbolic links are not followed, and the folders of a trash are not
/// looked into.
fn list(root: &Path, report: &mut ScanReport) -> (Vec<Candidate>, Vec<PathBuf>) {
    let mut candidates = Vec::new();
    let mut unlisted = Vec::new();
    let entries = WalkDir::new(root)
        .sort_by_file_name()
        .into_iter()
        .filter_entry(|entry| entry.depth() == 0 || !is_trash(entry));
    for entry in entries {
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

/// Whether this is a folder where what was thrown away is kept. Those, and no
/// others, are:
///
/// - `$RECYCLE.BIN`, in any case (Windows);
/// - `.Trashes` (volumes of macOS);
/// - `.Trash`, and `.Trash-` followed by digits only (drives, freedesktop);
/// - `Trash` with both a folder `files` and a folder `info` in it, wherever it
///   is: the trash of the user, as `.local/share/Trash` (freedesktop).
///
/// A folder of the user whose name only begins or looks like these is read.
fn is_trash(entry: &DirEntry) -> bool {
    let Some(name) = entry.file_name().to_str() else {
        return false;
    };
    let of_a_user = name
        .strip_prefix(".Trash-")
        .is_some_and(|uid| !uid.is_empty() && uid.bytes().all(|byte| byte.is_ascii_digit()));
    let of_the_user = || {
        name == "Trash"
            && ["files", "info"]
                .iter()
                .all(|part| entry.path().join(part).is_dir())
    };
    entry.file_type().is_dir()
        && (of_a_user
            || matches!(name, ".Trash" | ".Trashes")
            || name.eq_ignore_ascii_case("$RECYCLE.BIN")
            || of_the_user())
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

/// Reads one file; `None` if it has not changed since it was last read, which
/// is counted here. `previous` is `None` for a new path.
fn read_file(
    root: &Path,
    candidate: &Candidate,
    previous: Option<Option<Stamp>>,
    read: Reader,
    report: &mut ScanReport,
) -> Option<(FileRecord, Change)> {
    // Taken before reading: a later change is then seen by the next scan.
    let stamp = stamp(&candidate.path);
    if stamp.is_some() && previous == Some(stamp) {
        report.unchanged += 1;
        return None;
    }

    let mut record = FileRecord {
        path: candidate.relative.clone(),
        stamp,
        content_hash: None,
        container: None,
        status: FileStatus::Error,
        error: None,
        invoices: Invoices::default(),
        members: Vec::new(),
    };
    let change = match analyse(&candidate.path, read, &mut record) {
        Ok(()) => match (record.status, previous) {
            (FileStatus::NotInvoice, _) => Change::NotInvoice,
            (_, Some(_)) => Change::Updated,
            (_, None) => Change::Added,
        },
        // It was removed after it was listed: there is nothing wrong to tell.
        // The record, without a message, makes `save` forget what was known.
        Err(_) if gone(root, &candidate.path) => match previous {
            Some(_) => Change::Removed,
            None => Change::Nothing,
        },
        Err(message) => {
            record.error = Some(message.clone());
            Change::Failed(message)
        }
    };
    Some((record, change))
}

/// Fills the record with the content of the file, or returns the message for
/// the user that says why it is in error. A message in error can still have
/// invoices, in the files attached to it that could be read.
fn analyse(path: &Path, read: Reader, record: &mut FileRecord) -> Result<(), String> {
    let bytes = read(path).map_err(|error| {
        // Permissions and locks can change without touching the stamp.
        if let ReadError::Io(_) = error {
            record.stamp = None;
        }
        error.to_string()
    })?;
    if is_email_name(&record.path) {
        return analyse_message(&bytes, record);
    }
    record.content_hash = Some(content_hash(&bytes));
    if let Some(unwrapped) = unwrap(&record.path, &bytes)? {
        record.container = Some(unwrapped.container);
        if let Some(invoices) = invoices_of(&unwrapped)? {
            if !Room::new().take(&invoices.summaries) {
                return Err(TOO_MUCH_TEXT.to_owned());
            }
            record.status = FileStatus::Ok;
            record.invoices = invoices;
            return Ok(());
        }
    }
    record.status = FileStatus::NotInvoice;
    Ok(())
}

/// Like `analyse`, for the content of an email message.
fn analyse_message(bytes: &[u8], record: &mut FileRecord) -> Result<(), String> {
    record.container = Some(if bytes.starts_with(&COMPOUND_FILE) {
        Container::Msg
    } else {
        Container::Eml
    });
    let mut room = Room::new();
    let mut first_error = None;
    let mut other_errors = 0;
    for file in email_files(bytes).map_err(|error| error.to_string())? {
        match member(file, &mut room) {
            Ok(Some(member)) => record.members.push(member),
            // Receipts and other documents are normal in a message.
            Ok(None) => {}
            Err(error) if first_error.is_none() => first_error = Some(error),
            Err(_) => other_errors += 1,
        }
    }
    match first_error {
        // Not all of them: there can be hundreds.
        Some(error) if other_errors > 0 => {
            let error = error.trim_end_matches('.');
            Err(format!(
                "{error}. Altri allegati con errori: {other_errors}."
            ))
        }
        Some(error) => Err(error),
        None => {
            record.status = match record.members.is_empty() {
                true => FileStatus::NotInvoice,
                false => FileStatus::Ok,
            };
            Ok(())
        }
    }
}

/// Reads a file attached to a message; `None` if it is not an invoice. One that
/// cannot be read is an error only if it is named as an invoice: the signature
/// of ordinary mail, or an encrypted document, is nothing to tell the user.
fn member(file: EmailFile, room: &mut Room) -> Result<Option<Member>, String> {
    let (container, invoices) = match read_invoices(&file.name, &file.bytes) {
        Ok(Some(read)) => read,
        Err(error) if is_sdi_invoice_name(&file.name) => {
            return Err(format!("Allegato «{}»: {error}", file.name));
        }
        Ok(None) | Err(_) => return Ok(None),
    };
    if !room.take(&invoices.summaries) {
        return Err(TOO_MUCH_TEXT_IN_MESSAGE.to_owned());
    }
    Ok(Some(Member {
        content_hash: content_hash(&file.bytes),
        name: file.name,
        container,
        from_pec: file.from_pec,
        invoices,
    }))
}

/// Whether a file, on its own or attached to a message, can be read as an
/// invoice: by the rule of the scan, which lists it if so.
pub fn is_invoice(file_name: &str, bytes: &[u8]) -> bool {
    matches!(read_invoices(file_name, bytes), Ok(Some(_)))
}

/// The invoices in a file, whatever envelopes it has; `None` if it is something
/// else.
fn read_invoices(name: &str, bytes: &[u8]) -> Result<Option<(Container, Invoices)>, String> {
    let Some(unwrapped) = unwrap(name, bytes)? else {
        return Ok(None);
    };
    let invoices = invoices_of(&unwrapped)?;
    Ok(invoices.map(|invoices| (unwrapped.container, invoices)))
}

/// Opens the envelopes of an invoice file; `None` if what they hold is
/// something else.
fn unwrap(name: &str, bytes: &[u8]) -> Result<Option<Unwrapped>, String> {
    match unwrap_file(name, bytes) {
        Ok(unwrapped) => Ok(Some(unwrapped)),
        Err(UnwrapError::NotAnInvoice) => Ok(None),
        Err(error) => Err(error.to_string()),
    }
}

/// The invoices in a file; `None` if the XML, signed or not, is something else.
fn invoices_of(unwrapped: &Unwrapped) -> Result<Option<Invoices>, String> {
    match parse_summaries(&unwrapped.xml) {
        Ok(summaries) => Ok(Some(Invoices {
            signed: unwrapped.signed,
            timestamped: unwrapped.timestamped,
            summaries,
        })),
        Err(ParseError::NotAnInvoice) => Ok(None),
        // These messages are ours and carry no file content.
        Err(error) => Err(error.to_string()),
    }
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

/// What identifies the content of a file in the index: its SHA-256, in lower
/// case hexadecimal digits.
pub fn content_hash(bytes: &[u8]) -> String {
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
            scan_with(&root, &index, &read, &|| false, &mut |_| {
                ControlFlow::Continue(())
            })
            .unwrap()
        };

        let report = scan();
        let message = "Il file è troppo grande: il massimo è 100 MB.".to_owned();
        assert_eq!(report.errors, [(PathBuf::from("a.xml"), message)]);
        assert_eq!(report.added, 1);
        // Too large until it changes: not even opened again.
        assert_eq!(scan().unchanged, 2);
    }

    /// A file taken away after it was read, as when the user deletes it.
    #[test]
    fn the_invoices_of_a_file_removed_before_they_are_written_are_not_recorded() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("fatture");
        fs::create_dir(&root).unwrap();
        fs::copy(
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/ordinaria.xml"),
            root.join("a.xml"),
        )
        .unwrap();
        let index = Index::open(&temp.path().join("index.sqlite")).unwrap();
        let read = |path: &Path| {
            let bytes = read_invoice_file(path);
            fs::remove_file(path).unwrap();
            bytes
        };
        scan_with(&root, &index, &read, &|| false, &mut |_| {
            ControlFlow::Continue(())
        })
        .unwrap();
        assert_eq!(index.count(&Default::default()).unwrap(), 0);
        assert_eq!(index.files().unwrap().len(), 0);
    }
}
