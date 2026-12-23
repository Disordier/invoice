//! Desktop application to view FatturaPA e-invoices: the window, and the
//! commands through which its interface uses the engine.

pub mod backend;
mod commands;
pub mod logging;
pub mod navigation;
pub mod startup;

use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};

use backend::{AppError, Backend, Event, ScanProgress};

/// Opens the window and returns when it is closed. Without a backend it only
/// tells the user why.
pub fn run(backend: Result<Backend, AppError>) -> tauri::Result<()> {
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(navigation::guard())
        .invoke_handler(tauri::generate_handler![
            commands::app_info,
            commands::library_state,
            commands::open_folder,
            commands::start_scan,
            commands::cancel_scan,
            commands::scan_errors,
            commands::list_invoices,
            commands::years,
            commands::months,
            commands::facets,
            commands::set_flag,
            commands::render_invoice,
            commands::signatures,
            commands::attachments,
            commands::attachment_data,
            commands::export_attachments,
            commands::html_name,
            commands::export_html,
            commands::reveal,
            commands::count_files,
            commands::delete_invoices,
            commands::stylesheets,
            commands::get_settings,
            commands::set_setting,
        ]);
    let builder = match backend {
        Ok(backend) => builder.manage(backend).setup(|app| {
            let handle = app.handle().clone();
            let backend = app.state::<Backend>();
            backend.set_events(Box::new(move |event| emit(&handle, event)));
            Ok(())
        }),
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

/// Tells the interface. If its window is gone there is nobody to tell.
fn emit(app: &AppHandle, event: Event) {
    let _ = match event {
        Event::ScanProgress { done, total } => {
            app.emit("scan-progress", ScanProgress { done, total })
        }
        Event::ScanFinished(report) => app.emit("scan-finished", report),
        Event::LibraryChanged => app.emit("library-changed", ()),
    };
}
