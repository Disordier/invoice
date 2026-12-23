// Without this Windows opens a console beside the window.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::Path;
use std::process::ExitCode;

use invoice_app::backend::{AppError, Backend};
use invoice_app::logging;
use invoice_core::{Store, StoreError, default_store_path};

fn main() -> ExitCode {
    let backend = default_store_path()
        .and_then(|path| start(&path))
        .map_err(AppError::from);
    match invoice_app::run(backend) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}

fn start(store: &Path) -> Result<Backend, StoreError> {
    let log = logging::log_path(store.parent().unwrap_or(Path::new("")));
    logging::install_panic_hook(&log);
    logging::write_to(&log, concat!("start ", env!("CARGO_PKG_VERSION")));
    let store = Store::open(store).inspect_err(|_| logging::write_to(&log, "store: error"))?;
    Ok(Backend::new(store))
}
