//! What the application does, without any type of Tauri: the commands only
//! forward to [`Backend`].

mod dto;
mod error;

use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

use invoice_core::Store;

pub use dto::AppInfo;
pub use error::AppError;

use crate::logging::log_path;

pub struct Backend {
    store: Mutex<Store>,
}

impl Backend {
    pub fn new(store: Store) -> Backend {
        Backend {
            store: Mutex::new(store),
        }
    }

    fn store(&self) -> MutexGuard<'_, Store> {
        self.store.lock().unwrap_or_else(PoisonError::into_inner)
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
