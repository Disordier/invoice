//! The PEC mailboxes: keeping them, with their passwords in the keychain, and
//! downloading their invoices on a thread of its own, when asked and by itself
//! from time to time.
//!
//! In the log goes only the number of a mailbox.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use invoice_core::pec::{
    self, FetchProgress, FetchReport, Mailbox, NewMailbox, Password, PecError, SecretError, Secrets,
};
use invoice_core::{Index, Store, StoreError};

use super::dto::{
    self, Event, MailboxInput, MailboxTest, PecProgress, PecResult, PecState, Removal,
};
use super::library::{Library, Session};
use super::{AppError, Backend, lock};
use crate::logging::{log_path, write_to};

/// Setting: the minutes between the end of a download and the next that starts
/// by itself; 0 for never.
pub(super) const PEC_INTERVAL: &str = "pec_interval";
/// The longest interval, in minutes: a day.
pub(super) const MAX_INTERVAL: u32 = 1440;
const DEFAULT_INTERVAL: u32 = 15;

/// Least time between two `PecProgress`.
const PROGRESS_EVERY: Duration = Duration::from_millis(100);

/// Longest wait for a download that was asked to stop.
const STOP_WAIT: Duration = Duration::from_secs(5);

/// The server of a mailbox that does not have its password yet. No name that
/// ends so can ever exist.
const NO_SERVER: &str = "da-completare.invalid";

/// The time, which the tests can move.
#[doc(hidden)]
pub type Clock = Box<dyn Fn() -> Instant + Send + Sync>;

/// How the mail servers are reached. The application has one way only, over TLS;
/// the tests have another, to a server on the same computer.
#[doc(hidden)]
pub trait Servers: Send + Sync {
    /// See [`pec::test_connection`].
    fn test_connection(&self, mailbox: &Mailbox, password: &Password) -> Result<u32, PecError>;

    /// See [`pec::fetch`].
    #[allow(clippy::too_many_arguments)]
    fn fetch(
        &self,
        mailbox: &Mailbox,
        password: &Password,
        work_folder: &Path,
        index: &Index,
        store: &Store,
        stop: &dyn Fn() -> bool,
        on_progress: &mut dyn FnMut(FetchProgress),
    ) -> Result<FetchReport, PecError>;
}

pub(super) struct TlsServers;

impl Servers for TlsServers {
    fn test_connection(&self, mailbox: &Mailbox, password: &Password) -> Result<u32, PecError> {
        pec::test_connection(mailbox, password)
    }

    fn fetch(
        &self,
        mailbox: &Mailbox,
        password: &Password,
        work_folder: &Path,
        index: &Index,
        store: &Store,
        stop: &dyn Fn() -> bool,
        on_progress: &mut dyn FnMut(FetchProgress),
    ) -> Result<FetchReport, PecError> {
        pec::fetch(
            mailbox,
            password,
            work_folder,
            index,
            store,
            stop,
            on_progress,
        )
    }
}

/// The part of [`Backend`] about the mailboxes, shared with its threads. The
/// locks are taken in this order: `changing`, those of the library, that of the
/// store. `state` is held for a moment only, and nothing is locked meanwhile.
pub(super) struct Pec {
    store: Arc<Mutex<Store>>,
    library: Arc<Library>,
    secrets: Box<dyn Secrets>,
    servers: Box<dyn Servers>,
    clock: Clock,
    store_path: PathBuf,
    /// Whoever changes the mailboxes or starts a download holds the lock, also
    /// while the keychain waits for the user: a download never starts in the
    /// middle of a change. In it, the thread of the last download, which does
    /// not take this lock.
    changing: Mutex<Option<JoinHandle<()>>>,
    state: Mutex<State>,
    /// Tells the timer, and who waits for the end of a download, to look at
    /// `state` again.
    changed: Condvar,
}

struct State {
    running: Option<Arc<Run>>,
    last_results: Vec<PecResult>,
    /// The next download is due now, whatever the interval.
    at_once: bool,
    /// From when the interval counts: the end of the last download or, before
    /// the first, the start of the application.
    since: Instant,
    /// `None` for never.
    interval: Option<Duration>,
    /// The application is ending: no download is to start.
    closed: bool,
}

/// A download, from when it is decided.
struct Run {
    /// The folder where it puts the invoices, whichever is open now.
    session: Arc<Session>,
    stop: AtomicBool,
    /// Its mailboxes are gone: its results are not to be kept.
    forgotten: AtomicBool,
}

impl Run {
    fn stop(&self) {
        self.stop.store(true, Ordering::Release);
    }

    fn is_stopped(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }
}

impl State {
    /// How long until a download is to start by itself; `None` if it is not
    /// known, which only a change can make so.
    fn left(&self, now: Instant) -> Option<Duration> {
        if self.running.is_some() {
            return None;
        }
        if self.at_once {
            return Some(Duration::ZERO);
        }
        Some((self.since + self.interval?).saturating_duration_since(now))
    }
}

impl Pec {
    /// Starts the timer too.
    pub(super) fn start(
        store: Arc<Mutex<Store>>,
        library: Arc<Library>,
        secrets: Box<dyn Secrets>,
        servers: Box<dyn Servers>,
        clock: Clock,
    ) -> Arc<Pec> {
        let (store_path, setting) = {
            let store = lock(&store);
            let setting = store.get(PEC_INTERVAL).ok().flatten();
            (store.path().to_owned(), setting)
        };
        let state = State {
            running: None,
            last_results: Vec::new(),
            at_once: false,
            since: clock(),
            interval: interval(setting.as_deref()),
            closed: false,
        };
        let pec = Arc::new(Pec {
            store,
            library,
            secrets,
            servers,
            clock,
            store_path,
            changing: Mutex::default(),
            state: Mutex::new(state),
            changed: Condvar::new(),
        });
        let timer = pec.clone();
        thread::spawn(move || timer.run_timer());
        pec
    }

    /// Changes the state and wakes up who waits for it.
    fn update(&self, change: impl FnOnce(&mut State)) {
        change(&mut lock(&self.state));
        self.changed.notify_all();
    }

    /// The setting has this value now; `None` if it has none.
    pub(super) fn set_interval(&self, setting: Option<&str>) {
        self.update(|state| state.interval = interval(setting));
    }

    /// The remembered folder has been opened, at the start of the application.
    pub(super) fn fetch_at_once(&self) {
        self.update(|state| state.at_once = true);
    }

    /// The folder with this index is the open one now: a download for another
    /// is to stop.
    pub(super) fn folder_opened(&self, db_path: &Path) {
        if let Some(run) = self.running()
            && run.session.db_path() != db_path
        {
            run.stop();
        }
    }

    fn running(&self) -> Option<Arc<Run>> {
        lock(&self.state).running.clone()
    }

    /// For what would pull the rug from under a download.
    fn check_idle(&self) -> Result<(), AppError> {
        match self.running() {
            None => Ok(()),
            Some(_) => Err(AppError::new(
                "pec_in_corso",
                "È in corso uno scaricamento dalle caselle PEC: attendere che finisca o \
                 annullarlo, poi riprovare.",
            )),
        }
    }

    /// Asks the download to stop, and waits for it a little.
    fn stop_and_wait(&self) {
        let Some(run) = self.running() else { return };
        run.stop();
        let running = |state: &mut State| state.running.is_some();
        // If it does not end in time it is left behind: it does no harm.
        drop(
            self.changed
                .wait_timeout_while(lock(&self.state), STOP_WAIT, running),
        );
    }

    fn mailbox(&self, id: i64) -> Result<Mailbox, AppError> {
        let mailboxes = lock(&self.store).mailboxes()?;
        let found = mailboxes.into_iter().find(|mailbox| mailbox.id == id);
        found.ok_or_else(|| StoreError::NoSuchMailbox.into())
    }

    fn active_mailboxes(&self) -> Result<Vec<Mailbox>, AppError> {
        let mut mailboxes = lock(&self.store).mailboxes()?;
        mailboxes.retain(|mailbox| mailbox.active);
        Ok(mailboxes)
    }

    /// Starts to download from these mailboxes, one after the other. None must
    /// be running.
    fn launch(
        self: &Arc<Self>,
        thread: &mut Option<JoinHandle<()>>,
        session: Arc<Session>,
        mailboxes: Vec<Mailbox>,
    ) -> Result<(), AppError> {
        self.launch_on(thread::Builder::new(), thread, session, mailboxes)
    }

    fn launch_on(
        self: &Arc<Self>,
        builder: thread::Builder,
        thread: &mut Option<JoinHandle<()>>,
        session: Arc<Session>,
        mailboxes: Vec<Mailbox>,
    ) -> Result<(), AppError> {
        // The last one may still be telling that it ended.
        join(thread);
        let run = Arc::new(Run {
            session,
            stop: AtomicBool::new(false),
            forgotten: AtomicBool::new(false),
        });
        {
            let mut state = lock(&self.state);
            if state.closed {
                return Ok(());
            }
            state.at_once = false;
            state.running = Some(run.clone());
        }
        // Another folder may have been opened just before.
        if !self.library.is_open(run.session.db_path()) {
            run.stop();
        }
        let pec = self.clone();
        let started = builder.spawn(move || pec.download(&run, &mailboxes));
        *thread = Some(started.map_err(|_| {
            // Or it would seem to be running for ever.
            self.update(|state| {
                state.running = None;
                state.since = (self.clock)();
            });
            let message = "Non è stato possibile avviare lo scaricamento.";
            AppError::new("interno", message)
        })?);
        Ok(())
    }

    /// The thread of the timer.
    fn run_timer(self: Arc<Self>) {
        while self.wait_until_due() {
            if !self.launch_by_itself() {
                self.update(|state| state.since = (self.clock)());
            }
        }
    }

    /// Returns `false` if the application is ending.
    fn wait_until_due(&self) -> bool {
        let mut state = lock(&self.state);
        loop {
            if state.closed {
                return false;
            }
            state = match state.left((self.clock)()) {
                Some(Duration::ZERO) => {
                    state.at_once = false;
                    return true;
                }
                Some(left) => {
                    let waited = self.changed.wait_timeout(state, left);
                    waited.unwrap_or_else(PoisonError::into_inner).0
                }
                None => {
                    let waited = self.changed.wait(state);
                    waited.unwrap_or_else(PoisonError::into_inner)
                }
            };
        }
    }

    /// Returns `false` if there is nothing to download or nowhere to put it: it
    /// is not worth telling, nobody has asked.
    fn launch_by_itself(self: &Arc<Self>) -> bool {
        let mut thread = lock(&self.changing);
        if self.running().is_some() {
            return true;
        }
        let Ok(session) = self.library.session() else {
            return false;
        };
        match self.active_mailboxes() {
            Ok(mailboxes) if !mailboxes.is_empty() => {
                self.launch(&mut thread, session, mailboxes).is_ok()
            }
            _ => false,
        }
    }

    /// The thread of a download.
    fn download(&self, run: &Run, mailboxes: &[Mailbox]) {
        let mut told = None;
        // Whether there may be new files.
        let mut to_scan = false;
        let mut results = Vec::new();
        // A panic must not leave the interface waiting, nor stop the other
        // mailboxes. The hook has logged it.
        let ready = match mailboxes {
            [] => Ok(()),
            _ => unless_panic(|| self.prepare(run)),
        };
        for mailbox in mailboxes {
            let result = ready
                .clone()
                .and_then(|()| unless_panic(|| self.fetch(run, mailbox, &mut told, &mut to_scan)));
            results.push(self.result(mailbox, result));
        }

        let kept = results.clone();
        self.update(|state| {
            state.running = None;
            state.since = (self.clock)();
            if !run.forgotten.load(Ordering::Acquire) {
                state.last_results = kept;
            }
        });
        self.library.tell(Event::PecFinished(results));
        if to_scan {
            self.library.scan_for_new(run.session.db_path());
        }
    }

    /// Brings the index up to date: from it the engine knows which invoices are
    /// already in the folder, and would save again those that it does not have.
    fn prepare(&self, run: &Run) -> Result<(), AppError> {
        let db_path = run.session.db_path();
        let done = self.library.bring_up_to_date(db_path, &|| run.is_stopped());
        // If it was asked to stop, that is said for each mailbox.
        if done || run.is_stopped() {
            return Ok(());
        }
        Err(AppError::new(
            "pec",
            "Non è stato possibile aggiornare l'elenco delle fatture: per non salvarne di \
             doppie non è stato scaricato nulla.",
        ))
    }

    /// Downloads from a mailbox. `told` is when the interface was last told of
    /// the progress.
    fn fetch(
        &self,
        run: &Run,
        mailbox: &Mailbox,
        told: &mut Option<Instant>,
        to_scan: &mut bool,
    ) -> Result<FetchReport, AppError> {
        let interrupted = FetchReport {
            interrupted: true,
            ..FetchReport::default()
        };
        if run.is_stopped() {
            return Ok(interrupted);
        }
        let password = self.secrets.get(mailbox.id)?.ok_or_else(no_password)?;
        // The keychain may have waited for the user.
        if run.is_stopped() {
            return Ok(interrupted);
        }
        // Of its own: those of the backend are for the interface, which does not
        // wait for a download.
        let index = Index::open(run.session.db_path()).map_err(PecError::from)?;
        let store = Store::open(&self.store_path).map_err(PecError::from)?;
        // From here on, also with an error: it can come after some files.
        *to_scan = true;
        let report = self.servers.fetch(
            mailbox,
            &password,
            run.session.folder(),
            &index,
            &store,
            &|| run.is_stopped(),
            &mut |progress| {
                if told.is_none_or(|told| told.elapsed() >= PROGRESS_EVERY) {
                    *told = Some(Instant::now());
                    self.library.tell(Event::PecProgress(PecProgress {
                        mailbox_id: mailbox.id,
                        done: progress.done,
                        total: progress.total,
                    }));
                }
            },
        )?;
        Ok(report)
    }

    fn result(&self, mailbox: &Mailbox, result: Result<FetchReport, AppError>) -> PecResult {
        let (report, problem) = match result {
            Ok(report) => (report, None),
            Err(error) => {
                let log = log_path(self.store_path.parent().unwrap_or(Path::new("")));
                let line = format!("pec mailbox {}: error {}", mailbox.id, error.code);
                write_to(&log, &line);
                (FetchReport::default(), Some(error.message))
            }
        };
        PecResult {
            mailbox_id: mailbox.id,
            name: mailbox.name.clone(),
            saved: report.saved,
            already_there: report.already_there,
            skipped: report.skipped,
            interrupted: report.interrupted,
            problem,
        }
    }

    /// Adds a mailbox with this password, or with none.
    fn add(&self, mailbox: Mailbox, password: Option<&Password>) -> Result<Mailbox, AppError> {
        // Its number, under which the password is kept, is known only once it is
        // added; and a store that was created again gives the same numbers again,
        // with the password of an earlier mailbox still in the keychain. So it is
        // added without its server, and has it only when the old password is gone
        // and its own is there. If the application ends in between, which is when
        // the keychain asks the user something, what remains can send nothing to
        // anybody, and to give it a server its password is wanted again.
        let added = lock(&self.store).add_mailbox(&NewMailbox {
            name: mailbox.name.clone(),
            host: NO_SERVER.into(),
            port: mailbox.port,
            user: mailbox.user.clone(),
            folder: mailbox.folder.clone(),
            active: false,
        })?;
        let id = added.id;
        let mailbox = Mailbox { id, ..mailbox };
        let completed = self.complete(&mailbox, password);
        if completed.is_err() {
            // The error to tell is the first.
            let _ = lock(&self.store).remove_mailbox(id);
        }
        completed.map(|()| mailbox)
    }

    /// Gives a mailbox just added its password, then its server.
    fn complete(&self, mailbox: &Mailbox, password: Option<&Password>) -> Result<(), AppError> {
        self.secrets.delete(mailbox.id)?;
        if let Some(password) = password {
            self.secrets.set(mailbox.id, password)?;
        }
        let updated = lock(&self.store).update_mailbox(mailbox);
        if updated.is_err() {
            let _ = self.secrets.delete(mailbox.id);
        }
        Ok(updated?)
    }

    /// Fails if the password that the mailbox has in the keychain was not given
    /// for this server and this user.
    fn check_same_server(&self, mailbox: &Mailbox) -> Result<(), AppError> {
        let saved = self.mailbox(mailbox.id)?;
        if (&saved.host, saved.port, &saved.user) == (&mailbox.host, mailbox.port, &mailbox.user) {
            return Ok(());
        }
        let problem = "server o utente sono cambiati: inserisci di nuovo la password";
        Err(StoreError::InvalidMailbox(problem).into())
    }

    /// Removes a mailbox with its password and progress: all of it or, if the
    /// keychain refuses, nothing. Without a keychain it goes all the same, or it
    /// could never be removed: returns whether the password may still be there.
    fn remove(&self, mailbox: i64) -> Result<bool, AppError> {
        let left = match self.secrets.delete(mailbox) {
            Ok(()) => false,
            Err(SecretError::Unavailable) => true,
            Err(error) => return Err(error.into()),
        };
        lock(&self.store).remove_mailbox(mailbox)?;
        Ok(left)
    }

    /// Changes a mailbox, and its password if there is one.
    fn change(&self, mailbox: Mailbox, password: Option<&Password>) -> Result<Mailbox, AppError> {
        self.check_idle()?;
        let Some(password) = password else {
            self.check_same_server(&mailbox)?;
            lock(&self.store).update_mailbox(&mailbox)?;
            return Ok(mailbox);
        };
        // Before the keychain is touched: what the user got wrong is found here.
        lock(&self.store).check_update(&mailbox)?;
        let before = self.secrets.get(mailbox.id)?;
        self.secrets.set(mailbox.id, password)?;
        let updated = lock(&self.store).update_mailbox(&mailbox);
        if let Err(error) = updated {
            // The mailbox is as it was, and so is to be its password.
            let restored = match &before {
                Some(before) => self.secrets.set(mailbox.id, before),
                None => self.secrets.delete(mailbox.id),
            };
            let mut error = AppError::from(error);
            if restored.is_err() {
                // The new one is for another server, perhaps: better none.
                let _ = self.secrets.delete(mailbox.id);
                error.message.push_str(
                    " La casella è rimasta com'era, ma non è stato possibile rimettere la sua \
                     password: inseriscila di nuovo.",
                );
            }
            return Err(error);
        }
        Ok(mailbox)
    }

    fn has_password(&self, mailbox: i64) -> bool {
        matches!(self.secrets.get(mailbox), Ok(Some(_)))
    }
}

impl Backend {
    /// The PEC mailboxes, by name.
    pub fn mailboxes(&self) -> Result<Vec<dto::Mailbox>, AppError> {
        // Not in the loop: the keychain can take its time.
        let mailboxes = self.store().mailboxes()?;
        Ok(mailboxes
            .into_iter()
            .map(|mailbox| {
                let has_password = self.pec.has_password(mailbox.id);
                dto::Mailbox::new(mailbox, has_password)
            })
            .collect())
    }

    /// Adds a mailbox or changes the one with the same number. If the keychain
    /// does not take the password nothing is saved. Another server or user wants
    /// the password again.
    pub fn save_mailbox(&self, input: MailboxInput) -> Result<dto::Mailbox, AppError> {
        let is_new = input.id.is_none();
        let (mailbox, password) = parts(input);
        let _changing = lock(&self.pec.changing);
        let mailbox = match is_new {
            true => self.pec.add(mailbox, password.as_ref())?,
            false => self.pec.change(mailbox, password.as_ref())?,
        };
        let has_password = password.is_some() || !is_new && self.pec.has_password(mailbox.id);
        Ok(dto::Mailbox::new(mailbox, has_password))
    }

    /// Removes a mailbox, its password and the progress of its download. What
    /// was downloaded stays. If the keychain refuses nothing is removed; if there
    /// is none, a warning says that the password may still be there.
    pub fn delete_mailbox(&self, id: i64) -> Result<Removal, AppError> {
        let _changing = lock(&self.pec.changing);
        self.pec.check_idle()?;
        let left = self.pec.remove(id)?;
        self.pec
            .update(|state| state.last_results.retain(|result| result.mailbox_id != id));
        Ok(removal(usize::from(left)))
    }

    /// Tries a mailbox as it is given, saved or not. If no password is given it
    /// uses that of the keychain, but only with the server and the user that the
    /// mailbox is saved with.
    pub fn test_mailbox(&self, input: MailboxInput) -> Result<MailboxTest, AppError> {
        let id = input.id;
        let (mailbox, given) = parts(input);
        if mailbox.port == 0 {
            let error = StoreError::InvalidMailbox("la porta non è valida");
            return Err(error.into());
        }
        let password = match (given, id) {
            (Some(password), _) => password,
            (None, Some(id)) => {
                // Or the password could be changed, with the server, between the
                // two. Not held while the server is asked.
                let _changing = lock(&self.pec.changing);
                self.pec.check_same_server(&mailbox)?;
                self.pec.secrets.get(id)?.ok_or_else(no_password)?
            }
            (None, None) => {
                let error = StoreError::InvalidMailbox("manca la password della casella");
                return Err(error.into());
            }
        };
        let messages = self.pec.servers.test_connection(&mailbox, &password)?;
        Ok(MailboxTest { messages })
    }

    pub fn pec_state(&self) -> PecState {
        let state = lock(&self.pec.state);
        PecState {
            fetching: state.running.is_some(),
            last_results: state.last_results.clone(),
        }
    }

    /// Starts to download from a mailbox, or from all the active ones:
    /// `PecFinished` tells the end. Nothing to do if a download is running.
    pub fn fetch_pec(&self, mailbox: Option<i64>) -> Result<(), AppError> {
        let pec = &self.pec;
        let mut thread = lock(&pec.changing);
        if pec.running().is_some() {
            return Ok(());
        }
        let session = self.session()?;
        let mailboxes = match mailbox {
            Some(id) => vec![pec.mailbox(id)?],
            None => pec.active_mailboxes()?,
        };
        pec.launch(&mut thread, session, mailboxes)
    }

    /// Asks the download to stop: `PecFinished` tells when it did.
    pub fn cancel_fetch(&self) {
        if let Some(run) = self.pec.running() {
            run.stop();
        }
    }

    /// Downloads again all the messages of a mailbox. The invoices that the
    /// working folder has are not written again.
    pub fn refetch_all(&self, mailbox: i64) -> Result<(), AppError> {
        let pec = &self.pec;
        let mut thread = lock(&pec.changing);
        pec.check_idle()?;
        let session = self.session()?;
        let mailbox = pec.mailbox(mailbox)?;
        self.store()
            .clear_pec_progress(mailbox.id, session.folder())?;
        pec.launch(&mut thread, session, vec![mailbox])
    }

    /// Stops the download, if there is one, waiting for it 5 seconds at most, and
    /// lets no other start. To be called when the application ends.
    pub fn shut_down(&self) {
        self.pec.update(|state| state.closed = true);
        self.pec.stop_and_wait();
    }

    /// Makes the timer look at the clock, which the tests have moved.
    #[doc(hidden)]
    pub fn look_at_the_clock(&self) {
        self.pec.update(|_| {});
    }

    /// Stops the download and removes the mailboxes, each as
    /// [`Backend::delete_mailbox`] does. If one cannot be removed the others go
    /// all the same, and the error says which are left. No download starts as
    /// long as what is returned is held.
    pub(super) fn forget_mailboxes(&self) -> Result<Forgotten<'_>, AppError> {
        let pec = &self.pec;
        let mut thread = lock(&pec.changing);
        if let Some(run) = pec.running() {
            run.forgotten.store(true, Ordering::Release);
            pec.stop_and_wait();
        }
        if pec.running().is_none() {
            // It may still be telling that it ended.
            join(&mut thread);
        }
        let mailboxes = self.store().mailboxes()?;
        let (mut removed, mut kept) = (Vec::new(), Vec::new());
        let (mut passwords_left, mut problem) = (0, None);
        // A download left behind keeps no progress of a mailbox that is gone.
        for mailbox in &mailboxes {
            let name = format!("«{}»", mailbox.name);
            match pec.remove(mailbox.id) {
                Ok(password_left) => {
                    passwords_left += usize::from(password_left);
                    removed.push(name);
                }
                Err(error) => {
                    kept.push(name);
                    problem.get_or_insert(error);
                }
            }
        }
        pec.update(|state| {
            state.last_results.clear();
            state.at_once = false;
        });
        let forgotten = Forgotten {
            _changing: thread,
            removed,
            passwords_left,
        };
        let Some(mut error) = problem else {
            return Ok(forgotten);
        };
        let kept = kept.join(", ");
        error
            .message
            .push_str(&format!(" Caselle rimaste: {kept}."));
        Err(forgotten.explain(error))
    }
}

/// The mailboxes that a reset has removed.
pub(super) struct Forgotten<'a> {
    /// No download starts as long as it is held.
    _changing: MutexGuard<'a, Option<JoinHandle<()>>>,
    /// Their names, as they are shown.
    removed: Vec<String>,
    /// How many passwords may still be in the keychain.
    passwords_left: usize,
}

impl Forgotten<'_> {
    pub(super) fn removal(&self) -> Removal {
        removal(self.passwords_left)
    }

    /// Adds to the reason why the reset has stopped what it had already done.
    pub(super) fn explain(&self, mut error: AppError) -> AppError {
        if !self.removed.is_empty() {
            let removed = self.removed.join(", ");
            error
                .message
                .push_str(&format!(" Caselle eliminate: {removed}."));
        }
        error
            .message
            .push_str(" Le altre impostazioni non sono state ripristinate.");
        if let Some(warning) = self.removal().warning {
            error.message.push_str(&format!(" {warning}"));
        }
        error
    }
}

/// What to say when so many passwords may still be in the keychain.
fn removal(left: usize) -> Removal {
    let passwords = match left {
        0 => return Removal::default(),
        1 => "la password della casella eliminata può esservi rimasta",
        _ => "le password delle caselle eliminate possono esservi rimaste",
    };
    Removal {
        warning: Some(format!(
            "Il portachiavi del sistema non è disponibile: {passwords}."
        )),
    }
}

fn unless_panic<T>(work: impl FnOnce() -> Result<T, AppError>) -> Result<T, AppError> {
    catch_unwind(AssertUnwindSafe(work)).unwrap_or_else(|_| {
        let message = "Lo scaricamento si è interrotto per un errore imprevisto.";
        Err(AppError::new("interno", message))
    })
}

fn join(thread: &mut Option<JoinHandle<()>>) {
    if let Some(thread) = thread.take() {
        // If it panicked there is nothing else to do about it.
        let _ = thread.join();
    }
}

/// The interval that a setting says; `None` for never.
fn interval(setting: Option<&str>) -> Option<Duration> {
    let minutes = setting
        .and_then(|setting| setting.parse().ok())
        .filter(|&minutes| minutes <= MAX_INTERVAL)
        .unwrap_or(DEFAULT_INTERVAL);
    (minutes > 0).then(|| Duration::from_secs(u64::from(minutes) * 60))
}

/// The mailbox, with 0 for the number of a new one, and the password if there is
/// one. A port that cannot be is 0, which is refused.
fn parts(input: MailboxInput) -> (Mailbox, Option<Password>) {
    let mailbox = Mailbox {
        id: input.id.unwrap_or_default(),
        name: input.name,
        host: input.host,
        port: input.port.try_into().unwrap_or_default(),
        user: input.user,
        folder: input.folder,
        active: input.active,
    };
    let password = input.password;
    (mailbox, password.filter(|given| !given.expose().is_empty()))
}

fn no_password() -> AppError {
    AppError::new("pec_accesso", "Manca la password della casella.")
}

// The only test is for Linux.
#[cfg(all(test, target_os = "linux"))]
mod tests {
    use invoice_core::pec::MemorySecrets;

    use super::*;
    use crate::backend::World;

    /// The system has no memory for such a thread.
    #[test]
    fn a_thread_that_cannot_start_leaves_no_download_running() {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().join("fatture");
        std::fs::create_dir(&folder).unwrap();
        let index = temp.path().join("index.sqlite");
        let world = World {
            locate: Box::new(move |_| Ok(index.clone())),
            secrets: Box::new(MemorySecrets::default()),
            ..World::system()
        };
        let store = Store::open(&temp.path().join("app.sqlite")).unwrap();
        let backend = Backend::in_world(store, world);
        backend.open_folder(folder.to_str().unwrap()).unwrap();
        let session = backend.session().unwrap();

        let impossible = thread::Builder::new().stack_size(1 << 60);
        let mut thread = lock(&backend.pec.changing);
        let result = backend
            .pec
            .launch_on(impossible, &mut thread, session, Vec::new());
        assert_eq!(result.unwrap_err().code, "interno");
        drop(thread);
        assert!(!backend.pec_state().fetching);
        // The next one can.
        backend.fetch_pec(None).unwrap();
    }
}
