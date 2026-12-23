//! The window that shows the document to print, and the system dialog on it.
//!
//! What the document holds comes from invoices and from imported style sheets:
//! the window runs no script, goes nowhere, opens nothing, has no capability
//! and can call no command.

use std::sync::atomic::{AtomicBool, Ordering};

use tauri::http::{Response, StatusCode, header};
use tauri::webview::{NewWindowResponse, PageLoadEvent};
use tauri::{
    AppHandle, Manager, Url, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent,
};

use crate::backend::print::{CSP, PRINT_WINDOW};
use crate::backend::{AppError, Backend};

/// The scheme that the document is loaded from.
pub const SCHEME: &str = "print";

/// What the scheme answers to the window with this label: the document of the
/// job whose token is `path`, to the window that prints, once.
pub fn response(backend: Option<&Backend>, label: &str, path: &str) -> Response<Vec<u8>> {
    let token = path.strip_prefix('/').unwrap_or(path);
    let page = backend.and_then(|backend| backend.take_print(label, token));
    let Some(page) = page else {
        let mut refused = Response::new(Vec::new());
        *refused.status_mut() = StatusCode::NOT_FOUND;
        return refused;
    };
    let mut response = Response::new(page);
    let headers = response.headers_mut();
    for (name, value) in [
        (header::CONTENT_TYPE, "text/html; charset=utf-8"),
        (header::CACHE_CONTROL, "no-store"),
        (header::CONTENT_SECURITY_POLICY, CSP),
    ] {
        headers.insert(name, header::HeaderValue::from_static(value));
    }
    response
}

/// Opens the window on the document of the job with this token: the dialog
/// comes up when it is loaded. The job ends when the window is gone.
pub fn open(app: &AppHandle, token: &str) -> Result<(), AppError> {
    let opened = build(app, token);
    if opened.is_err() {
        end(app, token);
    }
    opened.map_err(|_| AppError::new("stampa", "Non è stato possibile aprire la stampa."))
}

/// Closes the window that prints, if there is one.
pub fn close(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(PRINT_WINDOW) {
        let _ = window.destroy();
    }
}

fn end(app: &AppHandle, token: &str) {
    if let Some(backend) = app.try_state::<Backend>() {
        backend.end_print(token);
    }
}

fn build(app: &AppHandle, token: &str) -> tauri::Result<()> {
    let url =
        Url::parse(&format!("{SCHEME}://localhost/{token}")).map_err(tauri::Error::InvalidUrl)?;
    let asked = AtomicBool::new(false);
    let window = WebviewWindowBuilder::new(app, PRINT_WINDOW, WebviewUrl::CustomProtocol(url))
        .title("Stampa")
        .inner_size(900.0, 700.0)
        .disable_javascript()
        .on_new_window(|_, _| NewWindowResponse::Deny)
        .on_page_load(move |window, load| {
            let loaded = matches!(load.event(), PageLoadEvent::Finished);
            if loaded && !asked.swap(true, Ordering::Relaxed) && print(&window).is_err() {
                let _ = window.destroy();
            }
        })
        .build()?;
    let app = app.clone();
    let token = token.to_owned();
    window.on_window_event(move |event| {
        if matches!(event, WindowEvent::Destroyed) {
            end(&app, &token);
        }
    });
    Ok(())
}

/// Here the system says when it is done: the window is closed then, or when the
/// dialog is cancelled.
#[cfg(target_os = "linux")]
fn print(window: &WebviewWindow) -> tauri::Result<()> {
    use webkit2gtk::{PrintOperation, PrintOperationExt, PrintOperationResponse};

    let shown = window.clone();
    window.with_webview(move |webview| {
        let operation = PrintOperation::new(&webview.inner());
        let printed = shown.clone();
        // Also after a failure.
        operation.connect_finished(move |_| {
            let _ = printed.destroy();
        });
        let parent = shown.gtk_window().ok();
        if operation.run_dialog(parent.as_ref()) == PrintOperationResponse::Cancel {
            let _ = shown.destroy();
        }
    })
}

/// Here nothing says when the dialog is done with the window, which is left to
/// the user to close: closed too early it would take the dialog with it.
#[cfg(not(target_os = "linux"))]
fn print(window: &WebviewWindow) -> tauri::Result<()> {
    window.print()
}
