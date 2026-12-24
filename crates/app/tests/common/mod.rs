//! What the tests of the backend share. Not every file uses all of it.
#![allow(dead_code)]

use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use invoice_app::backend::{
    AppError, Backend, Bin, Event, Filter, InvoicePage, PecResult, Row, ScanReport, Servers, World,
};
use invoice_core::pec::testing::{self, Limits};
use invoice_core::pec::{
    FetchProgress, FetchReport, Mailbox, MemorySecrets, Password, PecError, SecretError, Secrets,
};
use invoice_core::{Index, IndexError, Store};
use tempfile::{TempDir, tempdir};

#[path = "../../../core/tests/common/load_gen.rs"]
pub mod load_gen;

#[path = "../../../core/tests/common/eml.rs"]
pub mod eml;

/// How long to wait for what must happen sooner or later.
pub const PATIENCE: Duration = Duration::from_secs(60);

pub const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../core/tests/fixtures");

/// A temporary folder with the invoices in `fatture` and the application's data
/// in `dati`.
pub struct Lab {
    pub temp: TempDir,
    /// The trash that the backends of this folder are given: never that of the system.
    pub bin: FakeBin,
    /// The keychain that they are given: never that of the system.
    pub secrets: FakeSecrets,
    /// The time of their timer.
    pub clock: FakeClock,
}

type SecretsHook = Arc<dyn Fn(&'static str, i64) + Send + Sync>;

/// A keychain in memory, which can be missing.
#[derive(Clone, Default)]
pub struct FakeSecrets {
    pub kept: Arc<MemorySecrets>,
    pub missing: Arc<AtomicBool>,
    /// The mailboxes whose password it does not let go.
    pub refusing: Arc<Mutex<Vec<i64>>>,
    /// Called with what is asked (`get`, `set` or `delete`) and the mailbox,
    /// before it is done.
    pub before: Arc<Mutex<Option<SecretsHook>>>,
}

impl FakeSecrets {
    fn kept(&self, asked: &'static str, mailbox: i64) -> Result<&MemorySecrets, SecretError> {
        // Not called with the lock: it can wait.
        let before = self.before.lock().unwrap().clone();
        if let Some(before) = before {
            before(asked, mailbox);
        }
        match self.missing.load(Ordering::Relaxed) {
            true => Err(SecretError::Unavailable),
            false => Ok(&self.kept),
        }
    }
}

impl Secrets for FakeSecrets {
    fn get(&self, mailbox: i64) -> Result<Option<Password>, SecretError> {
        self.kept("get", mailbox)?.get(mailbox)
    }

    fn set(&self, mailbox: i64, password: &Password) -> Result<(), SecretError> {
        self.kept("set", mailbox)?.set(mailbox, password)
    }

    fn delete(&self, mailbox: i64) -> Result<(), SecretError> {
        let kept = self.kept("delete", mailbox)?;
        if self.refusing.lock().unwrap().contains(&mailbox) {
            return Err(SecretError::Refused);
        }
        kept.delete(mailbox)
    }
}

/// A clock that moves only when it is told.
#[derive(Clone)]
pub struct FakeClock(Arc<Mutex<Instant>>);

impl FakeClock {
    pub fn advance(&self, time: Duration) {
        *self.0.lock().unwrap() += time;
    }
}

/// The servers of the tests, on this computer and without TLS.
struct PlainServers;

impl Servers for PlainServers {
    fn test_connection(&self, mailbox: &Mailbox, password: &Password) -> Result<u32, PecError> {
        testing::test_connection(Limits::default(), mailbox, password)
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
        testing::fetch(
            Limits::default(),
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

type Hook = Box<dyn FnMut(&Path) + Send>;

/// Removes what it is given and remembers it.
#[derive(Clone, Default)]
pub struct FakeBin {
    pub taken: Arc<Mutex<Vec<PathBuf>>>,
    /// While set, nothing can be moved to it.
    pub broken: Arc<AtomicBool>,
    /// Called for each file, before it is taken.
    pub before: Arc<Mutex<Option<Hook>>>,
}

impl Bin for FakeBin {
    fn trash(&self, path: &Path) -> std::io::Result<()> {
        if self.broken.load(Ordering::Relaxed) {
            return Err(std::io::ErrorKind::Unsupported.into());
        }
        if let Some(before) = self.before.lock().unwrap().as_mut() {
            before(path);
        }
        self.taken.lock().unwrap().push(path.to_owned());
        fs::remove_file(path)
    }
}

/// A backend with what it says. Fields are dropped in this order: the gate must
/// open before the backend waits for its scan.
pub struct App {
    /// Each `ScanProgress` waits for a message here, until this is dropped.
    pub gate: Option<Sender<()>>,
    pub backend: Backend,
    pub events: Receiver<Event>,
}

impl Lab {
    pub fn empty() -> Lab {
        let lab = Lab {
            temp: tempdir().unwrap(),
            bin: FakeBin::default(),
            secrets: FakeSecrets::default(),
            clock: FakeClock(Arc::new(Mutex::new(Instant::now()))),
        };
        fs::create_dir(lab.root()).unwrap();
        fs::create_dir(lab.temp.path().join("dati")).unwrap();
        lab
    }

    /// Four files with six invoices, one that is not an invoice, a broken one.
    pub fn with_fixtures() -> Lab {
        let lab = Lab::empty();
        for (fixture, path) in [
            ("ordinaria.xml", "ordinaria.xml"),
            ("lotto.xml", "2026/lotto.xml"),
            ("semplificata.xml", "2026/semplificata.xml"),
            ("ordinaria.xml.p7m", "PEC/ordinaria.xml.p7m"),
            ("metadati_MT.xml", "metadati_MT.xml"),
            ("rotto.xml", "rotto.xml"),
        ] {
            copy_fixture(fixture, &lab.root().join(path));
        }
        lab
    }

    pub fn with_many(files: usize) -> Lab {
        let lab = Lab::empty();
        load_gen::write(&lab.root(), files).unwrap();
        lab
    }

    pub fn root(&self) -> PathBuf {
        self.temp.path().join("fatture")
    }

    pub fn app(&self) -> App {
        let mut app = self.gated();
        app.gate = None;
        app
    }

    pub fn gated(&self) -> App {
        let data = self.temp.path().join("dati");
        let store = Store::open(&data.join("app.sqlite")).unwrap();
        let clock = self.clock.clone();
        let world = World {
            locate: Box::new(move |folder| index_path(&data, folder)),
            bin: Box::new(self.bin.clone()),
            secrets: Box::new(self.secrets.clone()),
            servers: Box::new(PlainServers),
            clock: Box::new(move || *clock.0.lock().unwrap()),
        };
        let backend = Backend::in_world(store, world);
        let (gate, gate_receiver) = channel();
        let gate_receiver = Mutex::new(gate_receiver);
        let (sender, events) = channel();
        backend.set_events(Box::new(move |event| {
            let _ = sender.send(event.clone());
            if let Event::ScanProgress { .. } = event {
                let _ = gate_receiver.lock().unwrap().recv();
            }
        }));
        App {
            gate: Some(gate),
            backend,
            events,
        }
    }

    /// The store of the application, to put in it what the backend cannot yet.
    pub fn store(&self) -> Store {
        Store::open(&self.temp.path().join("dati/app.sqlite")).unwrap()
    }

    pub fn index(&self, folder: &Path) -> Index {
        Index::open(&index_path(&self.temp.path().join("dati"), folder).unwrap()).unwrap()
    }
}

/// Like the default one, but in a folder of the test.
pub fn index_path(data: &Path, folder: &Path) -> Result<PathBuf, IndexError> {
    let mut hasher = DefaultHasher::new();
    fs::canonicalize(folder)
        .map_err(IndexError::Folder)?
        .hash(&mut hasher);
    Ok(data.join(format!("index-{:016x}.sqlite", hasher.finish())))
}

pub fn copy_fixture(fixture: &str, to: &Path) {
    fs::create_dir_all(to.parent().unwrap()).unwrap();
    fs::copy(Path::new(FIXTURES).join(fixture), to).unwrap();
}

/// Writes an `.eml` message with these fixtures attached, each with its name.
pub fn write_message(to: &Path, attached: &[(&str, &str)]) {
    let parts: Vec<String> = attached
        .iter()
        .map(|(fixture, name)| {
            let bytes = fs::read(Path::new(FIXTURES).join(fixture)).unwrap();
            eml::attachment(name, &bytes)
        })
        .collect();
    fs::create_dir_all(to.parent().unwrap()).unwrap();
    fs::write(to, eml::message("", "confine", &parts)).unwrap();
}

pub fn copy_folder(from: &Path, to: &Path) {
    fs::create_dir(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_folder(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

impl App {
    pub fn open(&self, folder: &Path) {
        self.backend.open_folder(folder.to_str().unwrap()).unwrap();
    }

    pub fn next(&self) -> Event {
        self.events.recv_timeout(PATIENCE).expect("no event")
    }

    pub fn wait_progress(&self) {
        while !matches!(self.next(), Event::ScanProgress { .. }) {}
    }

    /// Waits for the end of a scan, and that the interface is told to reload.
    pub fn wait_finished(&self) -> ScanReport {
        let report = loop {
            if let Event::ScanFinished(report) = self.next() {
                break report;
            }
        };
        assert_eq!(self.next(), Event::LibraryChanged);
        report
    }

    /// Waits for the end of a download from the mailboxes.
    pub fn wait_fetched(&self) -> Vec<PecResult> {
        loop {
            if let Event::PecFinished(results) = self.next() {
                return results;
            }
        }
    }

    pub fn list(&self, filter: Filter) -> InvoicePage {
        self.backend.list_invoices(filter, 0, 50).unwrap()
    }

    pub fn flagged(&self) -> u64 {
        let filter = Filter {
            flagged: Some(true),
            ..Filter::default()
        };
        self.list(filter).total
    }

    pub fn row(&self, file_name: &str) -> Row {
        let rows = self.list(Filter::default()).rows;
        rows.into_iter().find(|r| r.file_name == file_name).unwrap()
    }

    /// Everything said until the backend is gone, its threads included.
    pub fn close(self) -> Vec<Event> {
        let App {
            gate,
            backend,
            events,
        } = self;
        drop(gate);
        drop(backend);
        // Ends only when nobody can say anything more.
        events.iter().collect()
    }
}

pub fn code<T: std::fmt::Debug>(result: Result<T, AppError>) -> &'static str {
    result.unwrap_err().code
}
