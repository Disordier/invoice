//! What the application does, without any type of Tauri: the commands only
//! forward to [`Backend`].

mod content;
mod document;
mod dto;
mod error;
mod library;
mod settings;

use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

use invoice_core::{Store, default_index_path};

pub use dto::{
    AppInfo, Attachment, AttachmentData, AttachmentExport, AttachmentPreview, Event, Facet,
    FacetKind, FailedAttachment, Filter, InvoiceId, InvoicePage, LibraryState, Party, Row,
    ScanError, ScanProgress, ScanReport, Signature, Signatures, Stylesheet, Timestamp, ViewRef,
};
pub use error::AppError;
pub use library::{LocateIndex, Session, Source};

use crate::logging::log_path;
use library::Library;

pub struct Backend {
    store: Mutex<Store>,
    library: Library,
}

impl Backend {
    pub fn new(store: Store) -> Backend {
        Backend::with_indexes(store, Box::new(default_index_path))
    }

    /// With the indexes of the working folders where `locate` says.
    pub fn with_indexes(store: Store, locate: LocateIndex) -> Backend {
        Backend {
            store: Mutex::new(store),
            library: Library::new(locate),
        }
    }

    fn store(&self) -> MutexGuard<'_, Store> {
        lock(&self.store)
    }

    pub fn app_info(&self) -> AppInfo {
        let store = self.store();
        // The application's data is where its store is.
        let data = store.path().parent().unwrap_or(Path::new(""));
        AppInfo {
            version: env!("CARGO_PKG_VERSION").into(),
            log_path: log_path(data).display().to_string(),
            data_path: data.display().to_string(),
        }
    }
}

/// A panic elsewhere is not a reason to stop: nothing here is left half done.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
