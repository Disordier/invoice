//! Desktop application to view FatturaPA e-invoices: the window, and the
//! commands through which its interface uses the engine.

pub mod backend;
mod commands;
pub mod logging;
pub mod navigation;
pub mod print_window;
pub mod startup;

use tauri::ipc::Invoke;
use tauri::{AppHandle, Emitter, Manager, RunEvent, Runtime, WindowEvent};
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};

use backend::{AppError, Backend, Event, ScanProgress};

/// The label of the window of the interface: that of the configuration.
const MAIN_WINDOW: &str = "main";

/// Opens the window and returns when it is closed. Without a backend it only
/// tells the user why.
pub fn run(backend: Result<Backend, AppError>) -> tauri::Result<()> {
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(navigation::guard())
        .register_uri_scheme_protocol(print_window::SCHEME, |context, request| {
            let backend = context.app_handle().try_state::<Backend>();
            print_window::response(
                backend.as_deref(),
                context.webview_label(),
                request.uri().path(),
            )
        })
        // Set here, before any window: no end of one is missed.
        .on_window_event(|window, event| {
            if !matches!(event, WindowEvent::Destroyed) {
                return;
            }
            let backend = window.try_state::<Backend>();
            print_window::gone(backend.as_deref(), window.label());
            // The window that prints does not keep the application open.
            if window.label() == MAIN_WINDOW {
                print_window::close(window.app_handle());
            }
        })
        .invoke_handler(only_main(tauri::generate_handler![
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
            commands::print_invoices,
            commands::reveal,
            commands::open_releases,
            commands::count_files,
            commands::delete_invoices,
            commands::stylesheets,
            commands::get_settings,
            commands::set_setting,
            commands::import_stylesheet,
            commands::remove_stylesheet,
            commands::reset_settings,
            commands::mailboxes,
            commands::save_mailbox,
            commands::delete_mailbox,
            commands::test_mailbox,
            commands::pec_state,
            commands::fetch_pec,
            commands::cancel_fetch,
            commands::refetch_all,
        ]));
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
    let app = builder.build(tauri::generate_context!())?;
    app.run(|app, event| {
        // The process ends just after, and the backend is not dropped.
        if let RunEvent::Exit = event
            && let Some(backend) = app.try_state::<Backend>()
        {
            backend.shut_down();
        }
    });
    Ok(())
}

/// Refuses the commands of any window but that of the interface. Tauri asks no
/// capability for the commands of the application: without this, any page of
/// its own protocols could call them, the document to print included.
pub fn only_main<R: Runtime>(
    handler: impl Fn(Invoke<R>) -> bool + Send + Sync + 'static,
) -> impl Fn(Invoke<R>) -> bool + Send + Sync + 'static {
    move |invoke| {
        if invoke.message.webview_ref().label() == MAIN_WINDOW {
            return handler(invoke);
        }
        invoke.resolver.reject("Comando non consentito.");
        true
    }
}

/// Tells the interface. If its window is gone there is nobody to tell.
fn emit(app: &AppHandle, event: Event) {
    let _ = match event {
        Event::ScanProgress { done, total } => {
            app.emit("scan-progress", ScanProgress { done, total })
        }
        Event::ScanFinished(report) => app.emit("scan-finished", report),
        Event::LibraryChanged => app.emit("library-changed", ()),
        Event::PecProgress(progress) => app.emit("pec-progress", progress),
        Event::PecFinished(results) => app.emit("pec-finished", results),
    };
}
