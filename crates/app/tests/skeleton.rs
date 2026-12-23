use std::fs;
use std::io;
use std::panic::catch_unwind;
use std::path::Path;

use invoice_app::backend::{AppError, Backend};
use invoice_app::logging::{self, MAX_SIZE};
use invoice_core::{IndexError, Store, StoreError};
use tempfile::tempdir;

fn backend_in(folder: &Path) -> Backend {
    Backend::new(Store::open(&folder.join("app.sqlite")).unwrap())
}

#[test]
fn backend_can_be_shared_between_threads() {
    fn shared<T: Send + Sync + 'static>() {}
    shared::<Backend>();
}

#[test]
fn app_info() {
    let data = tempdir().unwrap();
    let info = backend_in(data.path()).app_info();
    assert_eq!(info.version, env!("CARGO_PKG_VERSION"));
    assert_eq!(Path::new(&info.data_path), data.path());
    assert_eq!(Path::new(&info.log_path).parent(), Some(data.path()));

    let json = serde_json::to_value(&info).unwrap();
    let mut keys: Vec<_> = json.as_object().unwrap().keys().collect();
    keys.sort();
    assert_eq!(keys, ["dataPath", "logPath", "version"]);
}

/// The only test that touches the panic hook, which is of the whole process.
#[test]
fn panic_hook_non_riporta_il_messaggio() {
    let data = tempdir().unwrap();
    let path = logging::log_path(data.path());
    logging::install_panic_hook(&path);
    assert!(catch_unwind(|| panic!("SEGRETO")).is_err());
    let formatted = String::from("SEGRETO");
    assert!(catch_unwind(|| panic!("fattura {formatted}")).is_err());

    let log = fs::read_to_string(&path).unwrap();
    assert!(log.contains("panic"), "{log}");
    assert!(log.contains("skeleton.rs:"), "{log}");
    assert!(!log.contains("SEGRETO"), "{log}");
    assert_eq!(log.lines().count(), 2, "{log}");
}

#[test]
fn the_log_is_rotated() {
    let data = tempdir().unwrap();
    let path = logging::log_path(data.path());
    let old = path.with_extension("log.1");

    fs::write(&path, vec![b'x'; MAX_SIZE as usize - 10]).unwrap();
    fs::write(&old, "older").unwrap();
    logging::write_to(&path, "one more line");

    assert_eq!(fs::metadata(&old).unwrap().len(), MAX_SIZE - 10);
    let log = fs::read_to_string(&path).unwrap();
    assert!(log.ends_with(" one more line\n"), "{log}");
    logging::write_to(&path, "and\nanother");
    let log = fs::read_to_string(&path).unwrap();
    assert_eq!(log.lines().count(), 2, "{log}");
}

#[test]
fn errors_have_a_code_and_a_message_for_the_user() {
    let refused = io::Error::new(io::ErrorKind::PermissionDenied, "SEGRETO");
    let other_folder = IndexError::OtherFolder {
        folder: "SEGRETO".into(),
    };
    for (error, code) in [
        (AppError::from(refused), "file"),
        (AppError::from(other_folder), "altra_cartella"),
        (AppError::from(IndexError::NotAnIndex), "indice"),
        (AppError::from(StoreError::TooLarge), "foglio"),
        (AppError::from(StoreError::NotAStore), "impostazioni"),
    ] {
        let json = serde_json::to_value(&error).unwrap();
        assert_eq!(json["code"], code);
        let message = json["message"].as_str().unwrap();
        assert!(!message.is_empty() && !message.contains("SEGRETO"));
    }
}

#[test]
fn content_security_policy() {
    let config: serde_json::Value =
        serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
    assert_eq!(
        config["app"]["security"]["csp"],
        "default-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; \
         worker-src 'self' blob:; connect-src ipc: http://ipc.localhost; frame-src 'self'; \
         object-src 'none'"
    );
}

#[test]
fn the_window_has_only_the_expected_permissions() {
    let capability: serde_json::Value =
        serde_json::from_str(include_str!("../capabilities/default.json")).unwrap();
    assert_eq!(
        capability["permissions"],
        serde_json::json!(["core:default", "dialog:allow-open", "dialog:allow-save"])
    );
}
