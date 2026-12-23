//! Desktop application to view FatturaPA e-invoices: the window, and the
//! commands through which its interface uses the engine.

pub mod backend;
mod commands;
pub mod logging;
pub mod startup;

use tauri_plugin_dialog::{DialogExt, MessageDialogKind};

use backend::{AppError, Backend};

/// Opens the window and returns when it is closed. Without a backend it only
/// tells the user why.
pub fn run(backend: Result<Backend, AppError>) -> tauri::Result<()> {
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![commands::app_info]);
    let builder = match backend {
        Ok(backend) => builder.manage(backend),
        Err(error) => builder.setup(move |app| {
            let handle = app.handle().clone();
            app.dialog()
                .message(error.message)
                .title("Fatture")
                .kind(MessageDialogKind::Error)
                .show(move |_| handle.exit(1));
            Ok(())
        }),
    };
    builder.run(tauri::generate_context!())
}
