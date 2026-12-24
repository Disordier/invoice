// Without this Windows opens a console beside the window.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::Path;
use std::process::ExitCode;

use invoice_app::backend::{AppError, Backend};
use invoice_app::{logging, startup};
use invoice_core::{
    CappedAllocator, Store, StoreError, default_store_path, start_renderer_if_asked,
};

/// Caps the memory of the process that applies a stylesheet of the user.
#[global_allocator]
static ALLOCATOR: CappedAllocator = CappedAllocator;

fn main() -> ExitCode {
    // Before the log and the window, which that process must not touch.
    start_renderer_if_asked();
    // Before anything that can panic: where the log is, is not known yet.
    logging::install_panic_hook(None);
    let store = default_store_path();
    let log = store
        .as_ref()
        .ok()
        .map(|path| logging::log_path(path.parent().unwrap_or(Path::new(""))));
    logging::install_panic_hook(log.as_deref());

    let run = || {
        let backend = store.and_then(|path| start(&path, log.as_deref()));
        invoice_app::run(backend.map_err(AppError::from))
    };
    match startup::run_guarded(log.as_deref(), run) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            startup::show_error(&message);
            ExitCode::FAILURE
        }
    }
}

fn start(store: &Path, log: Option<&Path>) -> Result<Backend, StoreError> {
    let write = |text| {
        if let Some(log) = log {
            logging::write_to(log, text);
        }
    };
    write(concat!("start ", env!("CARGO_PKG_VERSION")));
    let store = Store::open(store).inspect_err(|_| write("store: error"))?;
    Ok(Backend::new(store))
}
