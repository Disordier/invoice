//! The working folder: opening it, scanning it on a thread of its own, and what
//! the list shows.

use std::fs;
use std::io::ErrorKind;
use std::ops::ControlFlow;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Once};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use invoice_core::{Index, IndexError, ReadError, read_invoice_file, scan};

use super::dto::{
    Event, Facet, FacetKind, Filter, InvoicePage, LibraryState, ScanError, ScanReport, file_name,
};
use super::{AppError, Backend, lock};

/// Setting: the working folder, as the user chose it.
const FOLDER: &str = "folder";
/// Setting: where the index of that folder is. It is found from the folder, but
/// only as long as the folder exists.
const INDEX: &str = "index";

/// Most rows given at once.
const MAX_ROWS: u32 = 500;

/// Least time between two `ScanProgress`.
const PROGRESS_EVERY: Duration = Duration::from_millis(100);

/// How many invoices are looked for in a folder to tell if it is a moved one.
const MOVED_SAMPLE: u32 = 50;

/// Says where the index of a working folder is kept.
pub type LocateIndex = Box<dyn Fn(&Path) -> Result<PathBuf, IndexError> + Send + Sync>;

type Handler = Arc<dyn Fn(Event) + Send + Sync>;

/// The part of [`Backend`] about the working folder. When both locks are taken,
/// `scan` comes first.
pub(super) struct Library {
    locate: LocateIndex,
    events: Arc<Events>,
    /// Done once the remembered folder was opened, or another one instead.
    restored: Once,
    /// The thread of the last scan. Whoever starts or stops one holds the lock,
    /// also while waiting for the thread to end.
    scan: Mutex<Option<JoinHandle<()>>>,
    /// Held for a moment only.
    current: Mutex<Current>,
}

#[derive(Default)]
struct Current {
    folder: Option<String>,
    session: Option<Arc<Session>>,
    /// Why there is a folder but not a session.
    problem: Option<String>,
}

#[derive(Default)]
struct Events(Mutex<Option<Handler>>);

impl Events {
    fn emit(&self, event: Event) {
        let handler = lock(&self.0).clone();
        if let Some(handler) = handler {
            handler(event);
        }
    }
}

/// An open working folder.
pub struct Session {
    folder: PathBuf,
    db_path: PathBuf,
    /// For everything but the scan, which has its own.
    reader: Mutex<Index>,
    cancel: AtomicBool,
    scanning: AtomicBool,
    /// Why the last scan failed.
    failure: Mutex<Option<String>>,
}

/// The file of an invoice.
#[derive(Debug, Clone)]
pub struct Source {
    pub path: PathBuf,
    pub file_name: String,
    pub bytes: Vec<u8>,
}

impl Library {
    pub(super) fn new(locate: LocateIndex) -> Library {
        Library {
            locate,
            events: Arc::default(),
            restored: Once::new(),
            scan: Mutex::default(),
            current: Mutex::default(),
        }
    }

    /// Stops the scan, if there is one, and waits for it to end.
    fn stop(&self, scan: &mut Option<JoinHandle<()>>) {
        if let Some(session) = &lock(&self.current).session {
            session.cancel.store(true, Ordering::Relaxed);
        }
        if let Some(thread) = scan.take() {
            // If it panicked there is nothing else to do about it.
            let _ = thread.join();
        }
    }

    /// Starts a scan, unless there is one that goes on.
    fn start(&self, session: &Arc<Session>, scan: &mut Option<JoinHandle<()>>) {
        let cancelled = session.cancel.load(Ordering::Relaxed);
        if session.scanning.load(Ordering::Acquire) && !cancelled {
            return;
        }
        // The last one is stopping, or telling that it ended.
        if let Some(thread) = scan.take() {
            let _ = thread.join();
        }
        session.cancel.store(false, Ordering::Relaxed);
        session.scanning.store(true, Ordering::Release);
        let (session, events) = (session.clone(), self.events.clone());
        *scan = Some(thread::spawn(move || run_scan(&session, &events)));
    }
}

/// The scan must not outlive who listens to it.
impl Drop for Library {
    fn drop(&mut self) {
        let mut scan = lock(&self.scan);
        self.stop(&mut scan);
    }
}

impl Backend {
    /// Sets who is told what happens, from any thread. It must not open a
    /// folder, nor start a scan, before returning: they may be waiting for it.
    pub fn set_events(&self, handler: Box<dyn Fn(Event) + Send + Sync>) {
        *lock(&self.library.events.0) = Some(handler.into());
    }

    /// The first call of any method on the library opens the folder that was
    /// remembered, and starts to scan it.
    fn restore(&self) {
        self.library.restored.call_once(|| {
            let folder = self.store().get(FOLDER);
            match folder {
                Ok(None) => {}
                Ok(Some(folder)) => {
                    lock(&self.library.current).folder = Some(folder.clone());
                    // The problem is kept for `library_state`.
                    let _ = self.reopen(&folder);
                }
                Err(error) => {
                    lock(&self.library.current).problem = Some(AppError::from(error).message);
                }
            }
        });
    }

    fn reopen(&self, folder: &str) -> Result<(), AppError> {
        let result = self.open(folder);
        if let Err(error) = &result {
            lock(&self.library.current).problem = Some(error.message.clone());
        }
        result
    }

    /// Opens a folder in place of the present one and starts to scan it. If it
    /// cannot be opened the present one stays.
    pub fn open_folder(&self, path: &str) -> Result<(), AppError> {
        // From now on the remembered folder is not to be opened any more.
        self.library.restored.call_once(|| {});
        self.open(path)
    }

    fn open(&self, path: &str) -> Result<(), AppError> {
        let library = &self.library;
        let folder = Path::new(path);
        let mut scan = lock(&library.scan);
        check_folder(folder)?;
        let db_path = (library.locate)(folder)?;
        self.adopt_index(folder, &db_path, &mut scan);
        let session = Arc::new(Session::open(folder, db_path)?);

        {
            let store = self.store();
            store.set(INDEX, &session.db_path.to_string_lossy())?;
            store.set(FOLDER, path)?;
        }
        library.stop(&mut scan);
        *lock(&library.current) = Current {
            folder: Some(path.to_owned()),
            session: Some(session.clone()),
            problem: None,
        };
        library.start(&session, &mut scan);
        Ok(())
    }

    /// If `folder` is the remembered one, which was moved, its index becomes
    /// the one at `db_path`: it has the flags of the user. If that does not
    /// succeed there will be a new index.
    fn adopt_index(&self, folder: &Path, db_path: &Path, scan: &mut Option<JoinHandle<()>>) {
        let (old_folder, old_db) = {
            let store = self.store();
            match (store.get(FOLDER), store.get(INDEX)) {
                (Ok(Some(folder)), Ok(Some(index))) => (folder, PathBuf::from(index)),
                _ => return,
            }
        };
        let gone =
            fs::metadata(&old_folder).is_err_and(|error| error.kind() == ErrorKind::NotFound);
        if !gone || old_db == db_path || db_path.exists() || !old_db.is_file() {
            return;
        }
        // Its folder is not there any more, and the index is to be closed.
        self.library.stop(scan);
        let mut current = lock(&self.library.current);
        if current.session.take().is_some() {
            current.problem = check_folder(Path::new(&old_folder))
                .err()
                .map(|error| error.message);
        }
        drop(current);

        let copy = db_path.with_extension("tmp");
        if copy_moved_index(&old_db, folder, &copy).unwrap_or(false) {
            let _ = fs::rename(&copy, db_path);
        }
        let _ = fs::remove_file(&copy);
    }

    /// Never fails: what is wrong with the folder is part of the state.
    pub fn library_state(&self) -> LibraryState {
        self.restore();
        let current = lock(&self.library.current);
        let session = current.session.clone();
        let (folder, problem) = (current.folder.clone(), current.problem.clone());
        drop(current);
        match session {
            None => LibraryState {
                folder,
                folder_problem: problem,
                scanning: false,
            },
            Some(session) => LibraryState {
                folder,
                folder_problem: match check_folder(&session.folder) {
                    Ok(()) => lock(&session.failure).clone(),
                    Err(error) => Some(error.message),
                },
                scanning: session.scanning.load(Ordering::Acquire),
            },
        }
    }

    /// The open folder, as long as it is there.
    pub fn session(&self) -> Result<Arc<Session>, AppError> {
        self.restore();
        let current = lock(&self.library.current);
        let (session, folder) = (current.session.clone(), current.folder.is_some());
        drop(current);
        match session {
            Some(session) if session.folder.is_dir() => Ok(session),
            None if !folder => Err(no_folder("Nessuna cartella aperta.")),
            _ => Err(no_folder("La cartella di lavoro non è disponibile.")),
        }
    }

    /// Brings the list up to date with the folder. Nothing to do if a scan is
    /// already running.
    pub fn start_scan(&self) -> Result<(), AppError> {
        self.restore();
        let mut scan = lock(&self.library.scan);
        let current = lock(&self.library.current);
        let (session, folder) = (current.session.clone(), current.folder.clone());
        drop(current);
        match (session, folder) {
            (Some(session), _) => {
                check_folder(&session.folder)?;
                self.library.start(&session, &mut scan);
                Ok(())
            }
            // It was missing: it may be back.
            (None, Some(folder)) => {
                drop(scan);
                self.reopen(&folder)
            }
            (None, None) => Err(no_folder("Nessuna cartella aperta.")),
        }
    }

    /// Asks the scan to stop: `ScanFinished` tells when it did.
    pub fn cancel_scan(&self) {
        if let Some(session) = &lock(&self.library.current).session {
            session.cancel.store(true, Ordering::Relaxed);
        }
    }

    pub fn scan_errors(&self) -> Result<Vec<ScanError>, AppError> {
        let errors = self.session()?.index().errors()?.into_iter();
        Ok(errors
            .map(|(path, message)| ScanError { path, message })
            .collect())
    }

    /// A page of the list, of 500 rows at most.
    pub fn list_invoices(
        &self,
        filter: Filter,
        offset: u32,
        limit: u32,
    ) -> Result<InvoicePage, AppError> {
        let session = self.session()?;
        let filter = filter.into();
        let index = session.index();
        let total = index.count(&filter)?;
        let rows = index.query(&filter, limit.min(MAX_ROWS), offset)?;
        Ok(InvoicePage {
            total,
            rows: rows.into_iter().map(Into::into).collect(),
        })
    }

    pub fn years(&self) -> Result<Vec<i32>, AppError> {
        Ok(self.session()?.index().years()?)
    }

    pub fn months(&self, year: i32) -> Result<Vec<u32>, AppError> {
        Ok(self.session()?.index().months(year)?)
    }

    /// The parties to choose from: the filter counts, except for the choice
    /// already made among them.
    pub fn facets(
        &self,
        kind: FacetKind,
        filter: Filter,
        search: Option<&str>,
    ) -> Result<Vec<Facet>, AppError> {
        let session = self.session()?;
        let filter = filter.into();
        let index = session.index();
        let facets = match kind {
            FacetKind::Supplier => index.suppliers(&filter, search)?,
            FacetKind::Customer => index.customers(&filter, search)?,
        };
        Ok(facets.into_iter().map(Into::into).collect())
    }

    pub fn set_flag(&self, hash: &str, flagged: bool) -> Result<(), AppError> {
        self.session()?.index().set_flag(hash, flagged)?;
        self.library.events.emit(Event::LibraryChanged);
        Ok(())
    }
}

impl Session {
    fn open(folder: &Path, db_path: PathBuf) -> Result<Session, AppError> {
        Ok(Session {
            folder: folder.to_owned(),
            reader: Mutex::new(Index::open(&db_path)?),
            db_path,
            cancel: AtomicBool::new(false),
            scanning: AtomicBool::new(false),
            failure: Mutex::default(),
        })
    }

    /// To be held only for as long as a query takes.
    pub(super) fn index(&self) -> MutexGuard<'_, Index> {
        lock(&self.reader)
    }

    /// The first copy of a content that still exists. One that cannot be read
    /// counts only if there is no other.
    pub fn source(&self, hash: &str) -> Result<Source, AppError> {
        let copies = self.index().paths(hash)?;
        let mut problem = None;
        for relative in copies {
            let Some(real) = file_inside(&self.folder, &relative) else {
                continue;
            };
            match read_invoice_file(&real) {
                Ok(bytes) => {
                    return Ok(Source {
                        path: self.folder.join(&relative),
                        file_name: file_name(&relative),
                        bytes,
                    });
                }
                Err(ReadError::Io(error)) if error.kind() == ErrorKind::NotFound => {}
                Err(error) => {
                    problem.get_or_insert(error);
                }
            }
        }
        Err(match problem {
            Some(ReadError::Io(error)) => error.into(),
            Some(error @ ReadError::TooLarge) => AppError::new("file", error.to_string()),
            None => AppError::new(
                "file_assente",
                "Il file della fattura non è più nella cartella di lavoro.",
            ),
        })
    }
}

/// The real path of a file of the index; `None` if there is no such file, or
/// if it is outside the working folder.
fn file_inside(folder: &Path, relative: &Path) -> Option<PathBuf> {
    let mut parts = relative.components();
    if !parts.all(|part| matches!(part, Component::Normal(_))) {
        return None;
    }
    let real = fs::canonicalize(folder.join(relative)).ok()?;
    let inside = real.starts_with(fs::canonicalize(folder).ok()?);
    (inside && real.is_file()).then_some(real)
}

fn no_folder(message: &str) -> AppError {
    AppError::new("nessuna_cartella", message)
}

/// Fails if the folder is missing or cannot be listed.
fn check_folder(folder: &Path) -> Result<(), AppError> {
    fs::read_dir(folder).map_err(IndexError::Folder)?;
    Ok(())
}

/// Copies to `copy` the index at `old_db`, making it of `folder`, if this holds
/// the invoices of the index. It may instead be another one, chosen because the
/// drive of the first is not connected: that is why the index is not moved.
fn copy_moved_index(old_db: &Path, folder: &Path, copy: &Path) -> Result<bool, AppError> {
    let rows = Index::open(old_db)?.query(&Default::default(), MOVED_SAMPLE, 0)?;
    if !rows
        .iter()
        .any(|row| file_inside(folder, &row.path).is_some())
    {
        return Ok(false);
    }
    // Closing the index leaves everything in one file, unless others use it.
    let mut log = old_db.as_os_str().to_owned();
    log.push("-wal");
    if Path::new(&log).exists() {
        return Ok(false);
    }
    fs::copy(old_db, copy)?;
    Index::open(copy)?.rebind(folder)?;
    Ok(true)
}

/// The thread of a scan.
fn run_scan(session: &Session, events: &Events) {
    // A panic must not leave the interface waiting. The hook has logged it.
    let result = catch_unwind(AssertUnwindSafe(|| scan_session(session, events)));
    let (report, failure) = match result {
        Ok(Ok(report)) => (report, None),
        Ok(Err(error)) => (stopped(), Some(AppError::from(error).message)),
        Err(_) => (
            stopped(),
            Some("L'aggiornamento si è interrotto per un errore imprevisto.".to_owned()),
        ),
    };
    *lock(&session.failure) = failure;
    session.scanning.store(false, Ordering::Release);
    events.emit(Event::ScanFinished(report));
    events.emit(Event::LibraryChanged);
}

/// What is said of a scan that failed: why is in `library_state`.
fn stopped() -> ScanReport {
    ScanReport {
        interrupted: true,
        ..ScanReport::default()
    }
}

fn scan_session(session: &Session, events: &Events) -> Result<ScanReport, IndexError> {
    let index = Index::open(&session.db_path)?;
    let mut last: Option<Instant> = None;
    let report = scan(&session.folder, &index, &mut |progress| {
        if session.cancel.load(Ordering::Relaxed) {
            return ControlFlow::Break(());
        }
        if last.is_none_or(|last| last.elapsed() >= PROGRESS_EVERY) {
            last = Some(Instant::now());
            events.emit(Event::ScanProgress {
                done: progress.done,
                total: progress.total,
            });
        }
        ControlFlow::Continue(())
    })?;
    Ok(report.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_of_the_index_stays_in_the_folder() {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().join("fatture");
        fs::create_dir_all(folder.join("sub")).unwrap();
        let outside = temp.path().join("fuori.xml");
        for path in [&folder.join("sub/a.xml"), &outside] {
            fs::write(path, "").unwrap();
        }
        let inside = |relative: &str| file_inside(&folder, Path::new(relative));
        assert!(inside("sub/a.xml").is_some());
        for relative in ["", "sub", "no.xml", "../fuori.xml", "sub/../sub/a.xml"] {
            assert_eq!(inside(relative), None, "{relative}");
        }
        assert_eq!(file_inside(&folder, &outside), None);
    }
}
