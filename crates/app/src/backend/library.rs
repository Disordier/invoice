//! The working folder: opening it, scanning it on a thread of its own, and what
//! the list shows.

use std::collections::HashSet;
use std::fs;
use std::io::ErrorKind;
use std::ops::ControlFlow;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use invoice_core::{Index, IndexError, ReadError, find_content, read_invoice_file, scan_until};

use super::dto::{
    Event, Facet, FacetKind, Filter, InvoicePage, LibraryState, MonthCount, Removal, ScanError,
    ScanReport, file_name,
};
use super::{AppError, Backend, lock};
use crate::logging::{log_path, write_to};

/// Setting: the working folder, as the user chose it.
const FOLDER: &str = "folder";
/// Setting: where the index of that folder is. It is found from the folder, but
/// only as long as the folder exists. Internal, like all those whose name begins
/// with it: see `flags_due`.
const INDEX: &str = "index";
/// Setting: the working folder of before a reset. If it has been moved, its
/// flags are still to follow it. Internal.
const FORGOTTEN: &str = "index:forgotten";

/// Most rows given at once.
const MAX_ROWS: u32 = 500;

/// Least time between two `ScanProgress`.
const PROGRESS_EVERY: Duration = Duration::from_millis(100);

/// How often who waits for a scan looks whether it is still to wait.
const LOOK_EVERY: Duration = Duration::from_millis(100);

/// Says where the index of a working folder is kept.
pub type LocateIndex = Box<dyn Fn(&Path) -> Result<PathBuf, IndexError> + Send + Sync>;

type Handler = Arc<dyn Fn(Event) + Send + Sync>;

/// The part of [`Backend`] about the working folder. When both locks are taken,
/// `scan` comes first.
pub(super) struct Library {
    locate: LocateIndex,
    events: Arc<Events>,
    /// Whether `Scanner::restored` is, to know it without waiting.
    restored: AtomicBool,
    /// Whoever opens a folder or starts or stops a scan holds the lock, also
    /// while waiting for the thread to end.
    scan: Mutex<Scanner>,
    /// Held for a moment only.
    current: Mutex<Current>,
}

#[derive(Default)]
struct Scanner {
    /// Whether the remembered folder was opened, or another one instead.
    restored: bool,
    /// The thread of the last scan.
    thread: Option<JoinHandle<()>>,
    /// The application is ending: no scan is to start.
    closed: bool,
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
    /// `IDLE`, `SCANNING`, `CANCELLED` or `SCANNING_AND_AGAIN`.
    state: AtomicU8,
    ends: Mutex<Ends>,
    /// Tells that `ends` has changed.
    ended: Condvar,
    /// Why the last scan failed.
    failure: Mutex<Option<String>>,
    /// What the last scan could not import and the index does not hold:
    /// folders that cannot be listed, names that are not valid Unicode.
    unlisted: Mutex<Vec<ScanError>>,
}

/// The scans of a session that have ended.
#[derive(Clone, Copy, Default)]
struct Ends {
    count: u64,
    /// Whether the last one went to its end: neither cancelled nor failed.
    complete: bool,
}

const IDLE: u8 = 0;
/// From when the scan is decided, before its thread starts.
const SCANNING: u8 = 1;
/// The scan is to stop, but has not yet.
const CANCELLED: u8 = 2;
/// Another scan is to follow this one, which may have gone past what is new.
const SCANNING_AND_AGAIN: u8 = 3;

/// The file of an invoice, on its own or attached to a message.
#[derive(Debug, Clone)]
pub struct Source {
    /// The real path of the file on disk: without links, and on Windows in the `\\?\` form.
    pub path: PathBuf,
    /// Of the attached file, if it is inside a message.
    pub file_name: String,
    pub bytes: Vec<u8>,
    /// The name of the message, which is then the file at `path`.
    pub inside_email: Option<String>,
}

impl Library {
    pub(super) fn new(locate: LocateIndex) -> Library {
        Library {
            locate,
            events: Arc::default(),
            restored: AtomicBool::new(false),
            scan: Mutex::default(),
            current: Mutex::default(),
        }
    }

    /// Stops the scan, if there is one, and waits for it to end.
    fn stop(&self, scan: &mut Scanner) {
        if let Some(session) = &lock(&self.current).session {
            session.cancel();
        }
        scan.join();
    }

    /// Stops the scan, and lets no other start. The index is not kept open by who
    /// still has the library, as the timer of the downloads until it ends.
    pub(super) fn close(&self) {
        let mut scan = lock(&self.scan);
        scan.closed = true;
        self.stop(&mut scan);
        let session = lock(&self.current).session.take();
        // Not with the lock held: it can close the index.
        drop(session);
    }

    /// Tells the interface.
    pub(super) fn tell(&self, event: Event) {
        self.events.emit(event);
    }

    /// The open folder, as long as it is there. The remembered one may still
    /// have to be opened.
    pub(super) fn session(&self) -> Result<Arc<Session>, AppError> {
        let current = lock(&self.current);
        let (session, folder) = (current.session.clone(), current.folder.is_some());
        drop(current);
        match session {
            Some(session) if session.folder.is_dir() => Ok(session),
            None if !folder => Err(no_folder("Nessuna cartella aperta.")),
            _ => Err(no_folder("La cartella di lavoro non è disponibile.")),
        }
    }

    /// Whether the open folder is the one with this index.
    pub(super) fn is_open(&self, db_path: &Path) -> bool {
        let current = lock(&self.current);
        let session = current.session.as_ref();
        session.is_some_and(|session| session.db_path == db_path)
    }

    /// Scans the folder with this index, if it is still the open one, for what
    /// has just been put there. If a scan is running another follows it.
    pub(super) fn scan_for_new(&self, db_path: &Path) {
        let mut scan = lock(&self.scan);
        let session = lock(&self.current).session.clone();
        let Some(session) = session.filter(|session| session.db_path == db_path) else {
            return;
        };
        if !scan.closed && check_folder(&session.folder).is_ok() && !session.scan_again() {
            self.start(session, &mut scan);
        }
    }

    /// Brings the index at `db_path` up to date with its folder, if that is still
    /// the open one: waits for the scan that is running, or for one that it
    /// starts. Returns `false` if the scan was cancelled or failed, or if
    /// `stopped` says not to wait any more. No lock is held meanwhile.
    pub(super) fn bring_up_to_date(&self, db_path: &Path, stopped: &dyn Fn() -> bool) -> bool {
        loop {
            let (session, state, before) = {
                let mut scan = lock(&self.scan);
                let session = lock(&self.current).session.clone();
                let Some(session) = session.filter(|session| session.db_path == db_path) else {
                    return false;
                };
                if scan.closed || check_folder(&session.folder).is_err() {
                    return false;
                }
                let (state, before) = session.progress();
                if state == IDLE {
                    self.start(session.clone(), &mut scan);
                }
                (session, state, before)
            };
            let Some(end) = session.wait_end(before, stopped) else {
                return false;
            };
            // It had been cancelled before: it does not count.
            if state == CANCELLED {
                continue;
            }
            // Whoever opens a folder holds the lock until it is the open one.
            let _scan = lock(&self.scan);
            let current = lock(&self.current).session.clone();
            let same = current.is_some_and(|current| Arc::ptr_eq(&current, &session));
            if same && !end.complete {
                return false;
            }
            if same && !session.scanning() {
                return true;
            }
            // Another scan follows, asked for because of new files; or the same
            // folder has been opened again, which has cancelled this scan and
            // started another.
        }
    }

    /// Starts a scan, once the last one, which is not to go on, has ended.
    fn start(&self, session: Arc<Session>, scan: &mut Scanner) {
        // It is stopping, or telling that it ended.
        scan.join();
        session.state.store(SCANNING, Ordering::Release);
        self.launch(session, scan);
    }

    /// Starts the scan of a session that is already marked as `SCANNING`: it can
    /// be cancelled from then on.
    fn launch(&self, session: Arc<Session>, scan: &mut Scanner) {
        self.launch_on(thread::Builder::new(), session, scan);
    }

    fn launch_on(&self, builder: thread::Builder, session: Arc<Session>, scan: &mut Scanner) {
        let (events, scanned) = (self.events.clone(), session.clone());
        match builder.spawn(move || run_scan(&scanned, &events)) {
            Ok(thread) => scan.thread = Some(thread),
            // Told as any scan that fails, or it would seem to run for ever.
            Err(_) => {
                let failure = "Non è stato possibile avviare l'aggiornamento.".to_owned();
                finish_scan(&session, &self.events, stopped(), Some(failure));
            }
        }
    }
}

impl Scanner {
    fn join(&mut self) {
        if let Some(thread) = self.thread.take() {
            // If it panicked there is nothing else to do about it.
            let _ = thread.join();
        }
    }
}

impl Backend {
    /// Sets who is told what happens, from any thread. It must not open a
    /// folder, nor start a scan, before returning: they may be waiting for it.
    pub fn set_events(&self, handler: Box<dyn Fn(Event) + Send + Sync>) {
        *lock(&self.library.events.0) = Some(handler.into());
    }

    /// The first call of any method on the library opens the folder that was
    /// remembered, and starts to scan it. The others wait for that.
    fn restore(&self) {
        if self.library.restored.load(Ordering::Acquire) {
            return;
        }
        let mut scan = lock(&self.library.scan);
        // Set before: what panicked once is not to be tried at each call.
        if !std::mem::replace(&mut scan.restored, true) {
            let folder = self.store().get(FOLDER);
            match folder {
                Ok(None) => {}
                Ok(Some(folder)) => {
                    lock(&self.library.current).folder = Some(folder.clone());
                    // The problem is kept for `library_state`.
                    if self.reopen(&folder, &mut scan).is_ok() {
                        self.pec.fetch_at_once();
                    }
                }
                Err(error) => {
                    lock(&self.library.current).problem = Some(AppError::from(error).message);
                }
            }
        }
        self.library.restored.store(true, Ordering::Release);
    }

    fn reopen(&self, folder: &str, scan: &mut Scanner) -> Result<(), AppError> {
        let result = self.open(folder, scan);
        if let Err(error) = &result {
            lock(&self.library.current).problem = Some(error.message.clone());
        }
        result
    }

    /// Opens a folder in place of the present one and starts to scan it. If it
    /// cannot be opened the present one stays.
    pub fn open_folder(&self, path: &str) -> Result<(), AppError> {
        let mut scan = lock(&self.library.scan);
        self.open(path, &mut scan)?;
        // The remembered folder is not to be opened any more.
        scan.restored = true;
        self.library.restored.store(true, Ordering::Release);
        Ok(())
    }

    fn open(&self, path: &str, scan: &mut Scanner) -> Result<(), AppError> {
        let library = &self.library;
        let folder = Path::new(path);
        check_folder(folder)?;
        let db_path = (library.locate)(folder)?;
        let session = Arc::new(Session::open(folder, db_path)?);
        self.import_flags(&session)?;
        // One transaction: all of it or nothing, and one wait for the disk.
        self.store().reset(|mut settings| {
            settings.insert(INDEX.into(), session.db_path.to_string_lossy().into_owned());
            settings.insert(FOLDER.into(), path.to_owned());
            // Its flags have been looked for.
            settings.remove(FORGOTTEN);
            settings
        })?;

        library.stop(scan);
        session.state.store(SCANNING, Ordering::Release);
        *lock(&library.current) = Current {
            folder: Some(path.to_owned()),
            session: Some(session.clone()),
            problem: None,
        };
        self.pec.folder_opened(&session.db_path);
        library.launch(session, scan);
        Ok(())
    }

    /// If the remembered folder is not there any more, the one being opened may
    /// be the same, moved: it takes the flags, which are tied to the content of
    /// the files and so do no harm in any other. What cannot be read now is
    /// remembered, and tried again whenever this folder is opened.
    ///
    /// Flags are only added. One removed here comes back if the folder returns
    /// to an earlier path, whose index still has it.
    fn import_flags(&self, session: &Session) -> Result<(), AppError> {
        let due_here = flags_due(&session.db_path);
        let (due, moved, log) = {
            let store = self.store();
            let due = store.get(&due_here)?.unwrap_or_default();
            let folder = match store.get(FOLDER)? {
                Some(folder) => Some(folder),
                None => store.get(FORGOTTEN)?,
            };
            let moved = folder.zip(store.get(INDEX)?);
            let log = log_path(store.path().parent().unwrap_or(Path::new("")));
            (due, moved, log)
        };
        let mut sources: Vec<String> = due.lines().map(str::to_owned).collect();
        if let Some((folder, index)) = moved
            && fs::metadata(folder).is_err_and(|error| error.kind() == ErrorKind::NotFound)
            && Path::new(&index) != session.db_path
        {
            // With what that one was still to receive.
            let older = self.store().get(&flags_due(Path::new(&index)))?;
            sources.extend(older.unwrap_or_default().lines().map(str::to_owned));
            sources.push(index);
        }
        sources.sort();
        sources.dedup();
        // An index that was deleted has nothing more to give. One that cannot
        // be looked at now is kept.
        sources.retain(|source| Path::new(source).try_exists().unwrap_or(true));
        sources.retain(|source| {
            let failed = session.index().import_flags(Path::new(source)).is_err();
            if failed {
                write_to(&log, "flags import: error");
            }
            failed
        });
        let failed = sources.join("\n");
        if failed != due {
            self.store().set(&due_here, &failed)?;
        }
        Ok(())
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
                scanning: session.state.load(Ordering::Acquire) != IDLE,
            },
        }
    }

    /// The open folder, as long as it is there.
    pub fn session(&self) -> Result<Arc<Session>, AppError> {
        self.restore();
        self.library.session()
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
                if !session.scanning() {
                    self.library.start(session, &mut scan);
                }
                Ok(())
            }
            // It was missing: it may be back.
            (None, Some(folder)) => self.reopen(&folder, &mut scan),
            (None, None) => Err(no_folder("Nessuna cartella aperta.")),
        }
    }

    /// Asks the scan to stop: `ScanFinished` tells when it did.
    pub fn cancel_scan(&self) {
        if let Some(session) = &lock(&self.library.current).session {
            session.cancel();
        }
    }

    /// The files of the folder that are not imported, by path.
    pub fn scan_errors(&self) -> Result<Vec<ScanError>, AppError> {
        Ok(self.session()?.errors()?)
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

    /// The years with invoices: the filter counts, except for the year and
    /// the month already chosen.
    pub fn years(&self, filter: Filter) -> Result<Vec<i32>, AppError> {
        Ok(self.session()?.index().years_of(&filter.into())?)
    }

    /// The months with invoices and how many each has: the filter counts,
    /// except for the month already chosen.
    pub fn months(&self, filter: Filter) -> Result<Vec<MonthCount>, AppError> {
        let counts = self.session()?.index().month_counts(&filter.into())?;
        Ok(counts
            .into_iter()
            .map(|(month, count)| MonthCount { month, count })
            .collect())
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
        self.changed();
        Ok(())
    }

    /// Forgets the settings and the PEC mailboxes, with their passwords, and
    /// closes the folder. What was downloaded, the imported stylesheets, the
    /// indexes with their flags and what is still to be moved from one to
    /// another stay. If the keychain refuses the password of a mailbox, that
    /// mailbox and the settings stay, and the error says so.
    pub fn reset_settings(&self) -> Result<Removal, AppError> {
        // Held until the end: no download is to start meanwhile.
        let forgotten = self.forget_mailboxes()?;
        // First: a folder being opened is not to come back after.
        let mut scan = lock(&self.library.scan);
        self.forget_settings()
            .map_err(|error| forgotten.explain(error))?;
        self.library.stop(&mut scan);
        *lock(&self.library.current) = Current::default();
        scan.restored = true;
        self.library.restored.store(true, Ordering::Release);
        self.pec.set_interval(None);
        Ok(forgotten.removal())
    }

    /// Removes every setting but the internal ones.
    fn forget_settings(&self) -> Result<(), AppError> {
        let internal = |key: &str| key == INDEX || key.starts_with(&flags_due(Path::new("")));
        Ok(self.store().reset(|mut settings| {
            if let Some(folder) = settings.remove(FOLDER) {
                settings.insert(FORGOTTEN.into(), folder);
            }
            settings.retain(|key, _| internal(key));
            settings
        })?)
    }

    /// Tells the interface to ask again for what it shows.
    pub(super) fn changed(&self) {
        self.library.tell(Event::LibraryChanged);
    }
}

impl Session {
    fn open(folder: &Path, db_path: PathBuf) -> Result<Session, AppError> {
        Ok(Session {
            folder: folder.to_owned(),
            reader: Mutex::new(Index::open(&db_path)?),
            db_path,
            state: AtomicU8::new(IDLE),
            ends: Mutex::default(),
            ended: Condvar::new(),
            failure: Mutex::default(),
            unlisted: Mutex::default(),
        })
    }

    /// What is not imported: the files in error in the index, whichever scan
    /// read them, and what the last scan could not even list.
    fn errors(&self) -> Result<Vec<ScanError>, IndexError> {
        let held = self.index().errors()?.into_iter();
        let mut errors: Vec<_> = held
            .map(|(path, message)| ScanError { path, message })
            .collect();
        errors.extend(lock(&self.unlisted).iter().cloned());
        errors.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(errors)
    }

    /// The working folder.
    pub(super) fn folder(&self) -> &Path {
        &self.folder
    }

    /// Where the index is: it tells a folder from another.
    pub(super) fn db_path(&self) -> &Path {
        &self.db_path
    }

    /// To be held only for as long as a query takes.
    pub(super) fn index(&self) -> MutexGuard<'_, Index> {
        lock(&self.reader)
    }

    /// Asks the scan to stop. If there is none this does nothing, also to the
    /// next one.
    fn cancel(&self) {
        self.change(|state| match state {
            SCANNING | SCANNING_AND_AGAIN => CANCELLED,
            other => other,
        });
    }

    /// Asks the scan to be followed by another; `false` if none is running that
    /// will go on.
    fn scan_again(&self) -> bool {
        let before = self.change(|state| match state {
            SCANNING => SCANNING_AND_AGAIN,
            other => other,
        });
        before == SCANNING || before == SCANNING_AND_AGAIN
    }

    /// The state, and how many scans had ended when it was so.
    fn progress(&self) -> (u8, u64) {
        let ends = lock(&self.ends);
        (self.state.load(Ordering::Acquire), ends.count)
    }

    /// Waits until more scans than `before` have ended, and says how the last
    /// one did; `None` if `stopped` says so first.
    fn wait_end(&self, before: u64, stopped: &dyn Fn() -> bool) -> Option<Ends> {
        let mut ends = lock(&self.ends);
        while ends.count <= before {
            if stopped() {
                return None;
            }
            let waited = self.ended.wait_timeout(ends, LOOK_EVERY);
            ends = waited.unwrap_or_else(PoisonError::into_inner).0;
        }
        Some(*ends)
    }

    /// Marks the scan as ended; `true` if another is to follow, which is then
    /// already marked as running.
    fn end(&self, complete: bool) -> bool {
        // Held for both changes: see `progress`.
        let mut ends = lock(&self.ends);
        ends.count += 1;
        ends.complete = complete;
        self.ended.notify_all();
        let before = self.change(|state| match state {
            SCANNING_AND_AGAIN => SCANNING,
            _ => IDLE,
        });
        before == SCANNING_AND_AGAIN
    }

    /// Whether there is a scan that has not been cancelled.
    fn scanning(&self) -> bool {
        let state = self.state.load(Ordering::Acquire);
        state == SCANNING || state == SCANNING_AND_AGAIN
    }

    /// Changes the state in one step, and returns what it was.
    fn change(&self, to: impl Fn(u8) -> u8) -> u8 {
        self.state.update(Ordering::AcqRel, Ordering::Acquire, to)
    }

    fn cancelled(&self) -> bool {
        self.state.load(Ordering::Acquire) == CANCELLED
    }

    /// The first copy that still holds this content. One that cannot be read
    /// counts only if there is no other.
    pub fn source(&self, hash: &str) -> Result<Source, AppError> {
        let paths = self.index().paths(hash)?;
        let mut problem = None;
        for relative in paths {
            match self.read_copy(hash, &relative) {
                Ok(Some(source)) => return Ok(source),
                Ok(None) => {}
                Err(error) => {
                    problem.get_or_insert(error);
                }
            }
        }
        Err(problem.unwrap_or_else(|| {
            AppError::new(
                "file_assente",
                "Il file della fattura non è più nella cartella di lavoro.",
            )
        }))
    }

    /// The real paths of all the copies that still hold this content, each read
    /// to be sure of it. Those that cannot be read are left out.
    pub fn copies(&self, hash: &str) -> Result<Vec<PathBuf>, AppError> {
        let paths = self.index().paths(hash)?;
        let copies = paths.iter().filter_map(|relative| {
            let source = self.read_copy(hash, relative).ok()??;
            Some(source.path)
        });
        Ok(copies.collect())
    }

    /// Reads a file of the index, or what is attached to it; `None` if it is not
    /// there any more or does not hold this content as when it was scanned.
    fn read_copy(&self, hash: &str, relative: &Path) -> Result<Option<Source>, AppError> {
        let Some(path) = file_inside(&self.folder, relative) else {
            return Ok(None);
        };
        match read_invoice_file(&path) {
            Ok(bytes) => {
                let on_disk = file_name(relative);
                let found = find_content(&on_disk, bytes, hash);
                Ok(found.map(|found| Source {
                    path,
                    file_name: found.file_name,
                    bytes: found.bytes,
                    inside_email: found.inside_email.then_some(on_disk),
                }))
            }
            Err(ReadError::Io(error)) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(ReadError::Io(error)) => Err(error.into()),
            Err(error @ ReadError::TooLarge) => Err(AppError::new("file", error.to_string())),
        }
    }
}

/// Setting: the indexes whose flags are still to be added to this one, a line
/// for each.
fn flags_due(db_path: &Path) -> String {
    format!("{INDEX}:{}", db_path.to_string_lossy())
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

/// The thread of a scan, and of those that were asked for while it ran.
fn run_scan(session: &Session, events: &Events) {
    while scan_once(session, events) {}
}

/// Returns whether another scan is to follow.
fn scan_once(session: &Session, events: &Events) -> bool {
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
    finish_scan(session, events, report, failure)
}

/// Marks a scan as ended and tells it. Returns whether another is to follow.
fn finish_scan(
    session: &Session,
    events: &Events,
    mut report: ScanReport,
    failure: Option<String>,
) -> bool {
    // Not those of this scan only: a file is not read again until it changes.
    report.errors = session.errors().map_or(0, |errors| errors.len() as u64);
    let complete = failure.is_none() && !report.interrupted;
    *lock(&session.failure) = failure;
    let again = session.end(complete);
    events.emit(Event::ScanFinished(report));
    events.emit(Event::LibraryChanged);
    again
}

/// What is said of a scan that did nothing. If it failed, why is in
/// `library_state`.
fn stopped() -> ScanReport {
    ScanReport {
        interrupted: true,
        ..ScanReport::default()
    }
}

fn scan_session(session: &Session, events: &Events) -> Result<ScanReport, IndexError> {
    if session.cancelled() {
        return Ok(stopped());
    }
    let index = Index::open(&session.db_path)?;
    let mut last: Option<Instant> = None;
    let stop = || session.cancelled();
    let report = scan_until(&session.folder, &index, &stop, &mut |progress| {
        if session.cancelled() {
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
    *lock(&session.unlisted) = unlisted(&index, &report.errors)?;
    Ok(report.into())
}

/// Those of the errors of a scan that the index does not hold.
fn unlisted(index: &Index, errors: &[(PathBuf, String)]) -> Result<Vec<ScanError>, IndexError> {
    let held: HashSet<String> = index.errors()?.into_iter().map(|(path, _)| path).collect();
    let unlisted = errors.iter().filter_map(|(path, message)| {
        let parts: Vec<_> = path.iter().map(|part| part.to_string_lossy()).collect();
        let shown = parts.join("/");
        // A name that is not Unicode can look like one that the index holds.
        let listed = path.to_str().is_some() && held.contains(&shown);
        (!listed).then(|| ScanError {
            path: shown,
            message: message.clone(),
        })
    });
    Ok(unlisted.collect())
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
    /// The thread of a scan may start long after it was decided.
    #[test]
    fn a_scan_cancelled_before_its_thread_starts_does_nothing() {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().join("fatture");
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("a.xml"), "").unwrap();
        let session = Session::open(&folder, temp.path().join("index.sqlite")).unwrap();
        let events = Events::default();
        let told = Arc::new(Mutex::new(Vec::new()));
        let listener = told.clone();
        *lock(&events.0) = Some(Arc::new(move |event| lock(&listener).push(event)));

        // Without a scan there is nothing to cancel.
        session.cancel();
        assert!(!session.cancelled());

        session.state.store(SCANNING, Ordering::Release);
        session.cancel();
        run_scan(&session, &events);
        assert_eq!(
            *lock(&told),
            [Event::ScanFinished(stopped()), Event::LibraryChanged]
        );
        assert_eq!(session.state.load(Ordering::Acquire), IDLE);
    }

    /// The system has no memory for such a thread. Whoever waits for the scan,
    /// as a download does, is told that it failed.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_scan_whose_thread_cannot_start_has_failed() {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().join("fatture");
        fs::create_dir(&folder).unwrap();
        let db_path = temp.path().join("index.sqlite");
        let session = Arc::new(Session::open(&folder, db_path.clone()).unwrap());
        let library = Library::new(Box::new(|_| Err(IndexError::NotAnIndex)));
        let told = Arc::new(Mutex::new(Vec::new()));
        let listener = told.clone();
        *lock(&library.events.0) = Some(Arc::new(move |event| lock(&listener).push(event)));
        lock(&library.current).session = Some(session.clone());

        session.state.store(SCANNING, Ordering::Release);
        let start = Instant::now();
        thread::scope(|scope| {
            let waiting = scope.spawn(|| {
                let stopped = || start.elapsed() > Duration::from_secs(5);
                let done = library.bring_up_to_date(&db_path, &stopped);
                (done, stopped())
            });
            thread::sleep(Duration::from_millis(100));
            let impossible = thread::Builder::new().stack_size(1 << 60);
            let mut scan = lock(&library.scan);
            library.launch_on(impossible, session.clone(), &mut scan);
            drop(scan);
            assert_eq!(waiting.join().unwrap(), (false, false));
        });
        assert_eq!(session.state.load(Ordering::Acquire), IDLE);
        assert_eq!(
            *lock(&told),
            [Event::ScanFinished(stopped()), Event::LibraryChanged]
        );
        assert!(lock(&session.failure).is_some());
        // The next one can.
        assert!(library.bring_up_to_date(&db_path, &|| false));
        library.close();
    }

    /// The files of a download can be where the scan has already been.
    #[test]
    fn a_scan_asked_for_during_another_follows_it() {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().join("fatture");
        fs::create_dir(&folder).unwrap();
        let session = Session::open(&folder, temp.path().join("index.sqlite")).unwrap();
        let events = Events::default();
        let told = Arc::new(Mutex::new(Vec::new()));
        let listener = told.clone();
        *lock(&events.0) = Some(Arc::new(move |event| lock(&listener).push(event)));

        // None is running: it is to be started.
        assert!(!session.scan_again());
        session.state.store(SCANNING, Ordering::Release);
        // However many times, one is enough.
        assert!(session.scan_again() && session.scan_again());
        assert!(session.scanning());
        run_scan(&session, &events);
        let one = [
            Event::ScanFinished(ScanReport::default()),
            Event::LibraryChanged,
        ];
        assert_eq!(*lock(&told), [one.clone(), one].concat());
        assert_eq!(session.state.load(Ordering::Acquire), IDLE);

        // Cancelling stops both.
        session.state.store(SCANNING, Ordering::Release);
        session.scan_again();
        session.cancel();
        assert!(!session.scan_again());
        lock(&told).clear();
        run_scan(&session, &events);
        assert_eq!(lock(&told).len(), 2);
    }
}
