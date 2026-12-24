//! What the application does, without any type of Tauri: the commands only
//! forward to [`Backend`].

mod content;
mod document;
mod dto;
mod error;
mod files;
mod library;
pub mod print;
mod settings;

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use invoice_core::{Store, default_index_path};

pub use dto::{
    AppInfo, Attachment, AttachmentData, AttachmentExport, AttachmentPreview, Confirmation,
    DeleteReport, Event, Facet, FacetKind, FailedAttachment, FileCount, Filter, InvoiceId,
    InvoicePage, LibraryState, MonthCount, Party, PrintReport, Row, ScanError, ScanProgress,
    ScanReport, Signature, Signatures, Stylesheet, Timestamp, ViewRef,
};
pub use error::AppError;
pub use files::{Bin, SystemBin, html_name, plain_path};
pub use library::{LocateIndex, Session, Source};
pub use print::PrintJob;

use crate::logging::log_path;
use library::Library;

pub struct Backend {
    store: Mutex<Store>,
    library: Library,
    bin: Box<dyn Bin>,
    printing: Mutex<Option<print::Pending>>,
}

impl Backend {
    pub fn new(store: Store) -> Backend {
        Backend::with_indexes(store, Box::new(default_index_path), Box::new(SystemBin))
    }

    /// With the indexes of the working folders where `locate` says, and deleted
    /// files going to `bin`.
    pub fn with_indexes(store: Store, locate: LocateIndex, bin: Box<dyn Bin>) -> Backend {
        Backend {
            store: Mutex::new(store),
            library: Library::new(locate),
            bin,
            printing: Mutex::default(),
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

/// A panic elsewhere is not a reason to stop: nothing here is left half done.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
