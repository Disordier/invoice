//! The window that prints can do nothing but show its document.
//!
//! The window itself, and its dialog, need a display: here are what confines it
//! and what it is given.

mod common;

use common::Lab;
use invoice_app::backend::{Backend, InvoiceId, ViewRef};
use invoice_app::navigation::allowed_in;
use invoice_app::only_main;
use invoice_app::print_window::{gone, response};
use tauri::Url;
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{INVOKE_KEY, get_ipc_response, mock_builder, mock_context, noop_assets};
use tauri::webview::InvokeRequest;

#[test]
fn each_window_goes_only_where_it_is_of() {
    let check = |label: &str, url: &str| allowed_in(label, &Url::parse(url).unwrap(), None);
    let print = [
        "print://localhost/0123",
        // Windows.
        "http://print.localhost/0123",
        "https://print.localhost/0123",
    ];
    for url in print {
        assert!(check("print", url), "{url}");
        assert!(!check("main", url), "{url}");
        assert!(!check("other", url), "{url}");
    }
    for url in [
        "tauri://localhost/index.html",
        "http://tauri.localhost/",
        "about:blank",
        "about:srcdoc",
        "http://evil.test/",
        "print://evil.test/0123",
        "print://localhost:8080/0123",
        "http://user@print.localhost/0123",
        "http://print.localhost.evil.test/0123",
        "data:text/html,a",
        "file:///etc/passwd",
    ] {
        assert!(!check("print", url), "{url}");
    }
    assert!(check("main", "tauri://localhost/index.html"));
    assert!(!check("other", "tauri://localhost/index.html"));
}

#[tauri::command]
fn ping() -> u8 {
    1
}

/// Tauri asks no capability for the commands of the application: without a
/// check of ours, any page of its own protocols could call them.
#[test]
fn only_the_window_of_the_interface_can_call_commands() {
    let app = mock_builder()
        .invoke_handler(only_main(tauri::generate_handler![ping]))
        .build(mock_context(noop_assets()))
        .unwrap();
    let call = |label: &str| {
        let window = tauri::WebviewWindowBuilder::new(&app, label, Default::default())
            .build()
            .unwrap();
        let request = InvokeRequest {
            cmd: "ping".into(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            // The origin of the interface: from any other the command is
            // refused before `only_main` is asked.
            url: if cfg!(any(windows, target_os = "android")) {
                "http://tauri.localhost"
            } else {
                "tauri://localhost"
            }
            .parse()
            .unwrap(),
            body: InvokeBody::default(),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.to_string(),
        };
        get_ipc_response(&window, request).map(|body| body.deserialize::<u8>().unwrap())
    };
    assert_eq!(call("main"), Ok(1));
    assert!(call("print").is_err());
    assert!(call("other").is_err());
}

/// What a plugin lets do is said by the capabilities: none is for this window.
#[test]
fn no_capability_is_given_to_the_print_window() {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    for entry in std::fs::read_dir(folder.join("capabilities")).unwrap() {
        let text = std::fs::read_to_string(entry.unwrap().path()).unwrap();
        let capability: serde_json::Value = serde_json::from_str(&text).unwrap();
        // No pattern, that could match the label of another window.
        assert_eq!(capability["windows"], serde_json::json!(["main"]));
        assert!(capability["webviews"].is_null());
    }
    let config: serde_json::Value =
        serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
    assert!(config["app"]["security"]["capabilities"].is_null());
}

#[test]
fn the_document_is_handed_over_once_and_to_the_print_window_only() {
    let lab = Lab::with_fixtures();
    let app = lab.app();
    app.open(&lab.root());
    app.wait_finished();
    let row = app.row("ordinaria.xml").id;
    let id = InvoiceId { body: 0, ..row };
    let backend: &Backend = &app.backend;
    let job = backend
        .prepare_print(&[id], &ViewRef::Semplificata)
        .unwrap();
    let path = format!("/{}", job.token);

    for (label, path) in [("main", path.as_str()), ("print", "/0"), ("print", "/")] {
        let refused = response(Some(backend), label, path);
        assert_eq!(refused.status(), 404, "{label} {path}");
        assert!(refused.body().is_empty());
    }
    assert_eq!(response(None, "print", &path).status(), 404);

    let served = response(Some(backend), "print", &path);
    assert_eq!(served.status(), 200);
    assert_eq!(served.headers()["content-type"], "text/html; charset=utf-8");
    assert_eq!(served.headers()["cache-control"], "no-store");
    assert_eq!(served.headers()["x-content-type-options"], "nosniff");
    assert_eq!(
        served.headers()["content-security-policy"],
        "default-src 'none'; style-src 'unsafe-inline'; img-src data:"
    );
    assert!(served.body().starts_with(b"<!DOCTYPE html>"));
    assert_eq!(response(Some(backend), "print", &path).status(), 404);
}

/// The app listens for the end of every window before there is any: a listener
/// put on the window once it is made could miss it.
#[test]
fn the_job_is_over_when_the_window_that_prints_is_gone() {
    let lab = Lab::with_fixtures();
    let app = lab.app();
    app.open(&lab.root());
    app.wait_finished();
    let row = app.row("ordinaria.xml").id;
    let ids = [InvoiceId { body: 0, ..row }];
    let backend: &Backend = &app.backend;
    let view = ViewRef::Semplificata;
    backend.prepare_print(&ids, &view).unwrap();
    gone(Some(backend), "main");
    assert!(backend.prepare_print(&ids, &view).is_err());
    gone(Some(backend), "print");
    assert!(backend.prepare_print(&ids, &view).is_ok());
}
