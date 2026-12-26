//! What the application does, without any type of Tauri: the commands only
//! forward to [`Backend`].

mod content;
mod document;
mod dto;
mod error;
mod files;
mod library;
mod pec;
pub mod print;
mod settings;

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use invoice_core::pec::{Secrets, system_secrets};
use invoice_core::{Store, default_index_path};

pub use dto::{
    AppInfo, Attachment, AttachmentData, AttachmentExport, AttachmentPreview, Confirmation,
    DeleteReport, Event, Facet, FacetKind, FailedAttachment, FileCount, Filter, InvoiceId,
    InvoicePage, LibraryState, Mailbox, MailboxInput, MailboxTest, MonthCount, Party, PecProgress,
    PecResult, PecState, PrintReport, Removal, Row, ScanError, ScanProgress, ScanReport, Signature,
    Signatures, Stylesheet, Timestamp, ViewRef,
};
pub use error::AppError;
pub use files::{Bin, SystemBin, html_name, plain_path};
pub use library::{LocateIndex, Session, Source};
#[doc(hidden)]
pub use pec::{Clock, Servers};
pub use print::PrintJob;

use crate::logging::log_path;
use library::Library;
use pec::{Pec, TlsServers};

/// Where the new versions are: the only address the application opens.
pub const RELEASES_URL: &str = "https://github.com/Disordier/invoice/releases";

/// Has `open` show the releases page in the browser.
pub fn open_releases<E>(open: impl FnOnce(&str) -> Result<(), E>) -> Result<(), AppError> {
    open(RELEASES_URL)
        .map_err(|_| AppError::new("browser", "Non è stato possibile aprire il browser."))
}

pub struct Backend {
    store: Arc<Mutex<Store>>,
    library: Arc<Library>,
    pec: Arc<Pec>,
    bin: Box<dyn Bin>,
    printing: Mutex<Option<print::Pending>>,
    /// The number of the last preview asked.
    previews: AtomicU64,
}

/// What the backend uses of the computer, so that the tests can put other
/// things in its place. The application only has [`World::system`].
#[doc(hidden)]
pub struct World {
    /// Where the indexes of the working folders are.
    pub locate: LocateIndex,
    /// Where deleted files go.
    pub bin: Box<dyn Bin>,
    pub secrets: Box<dyn Secrets>,
    pub servers: Box<dyn Servers>,
    /// For the timer of the downloads.
    pub clock: Clock,
}

impl World {
    /// The folders and the trash of the user, the keychain of the system, and
    /// the mail servers over TLS.
    pub fn system() -> World {
        World {
            locate: Box::new(default_index_path),
            bin: Box::new(SystemBin),
            secrets: system_secrets(),
            servers: Box::new(TlsServers),
            clock: Box::new(Instant::now),
        }
    }
}

impl Backend {
    pub fn new(store: Store) -> Backend {
        Backend::in_world(store, World::system())
    }

    /// With the passwords somewhere else than in the keychain, for the tests.
    #[doc(hidden)]
    pub fn with_secrets(store: Store, secrets: Box<dyn Secrets>) -> Backend {
        let world = World {
            secrets,
            ..World::system()
        };
        Backend::in_world(store, world)
    }

    #[doc(hidden)]
    pub fn in_world(store: Store, world: World) -> Backend {
        let library = Arc::new(Library::new(world.locate));
        let store = Arc::new(Mutex::new(store));
        let pec = Pec::start(
            store.clone(),
            library.clone(),
            world.secrets,
            world.servers,
            world.clock,
        );
        Backend {
            store,
            library,
            pec,
            bin: world.bin,
            printing: Mutex::default(),
            previews: AtomicU64::new(0),
        }
    }

    fn store(&self) -> MutexGuard<'_, Store> {
        lock(&self.store)
    }

    /// The application's data is where its store is.
    fn data_folder(&self) -> PathBuf {
        let store = self.store();
        store.path().parent().unwrap_or(Path::new("")).to_owned()
    }

    pub fn app_info(&self) -> AppInfo {
        let data = self.data_folder();
        AppInfo {
            version: env!("CARGO_PKG_VERSION").into(),
            log_path: log_path(&data).display().to_string(),
            data_path: data.display().to_string(),
        }
    }
}

/// No thread must outlive who listens to it, as far as possible.
impl Drop for Backend {
    fn drop(&mut self) {
        self.shut_down();
        self.library.close();
    }
}

/// A panic elsewhere is not a reason to stop: nothing here is left half done.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
