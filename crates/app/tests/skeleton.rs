use std::fs;
use std::io;
use std::panic::catch_unwind;
use std::path::Path;

use invoice_app::backend::{self, AppError, Backend};
use invoice_app::logging::{self, MAX_SIZE};
use invoice_app::navigation::allowed;
use invoice_app::startup::run_guarded;
use invoice_core::pec::{PecError, SecretError};
use invoice_core::{IndexError, RenderError, Store, StoreError};
use tauri::Url;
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
    logging::install_panic_hook(Some(&path));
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
fn the_log_goes_on_when_it_cannot_be_rotated() {
    let data = tempdir().unwrap();
    let path = logging::log_path(data.path());
    // A folder in the place of the old log.
    fs::create_dir_all(path.with_extension("log.1").join("x")).unwrap();
    fs::write(&path, vec![b'x'; MAX_SIZE as usize]).unwrap();
    logging::write_to(&path, "one more line");
    let log = fs::read_to_string(&path).unwrap();
    assert!(log.ends_with(" one more line\n"));
}

#[test]
fn a_run_that_fails_is_reported_without_its_error() {
    let data = tempdir().unwrap();
    let path = logging::log_path(data.path());
    let message = run_guarded(Some(&path), || Err::<(), _>("SEGRETO")).unwrap_err();
    assert!(message.contains(path.to_str().unwrap()), "{message}");
    assert!(!message.contains("SEGRETO"), "{message}");
    let log = fs::read_to_string(&path).unwrap();
    assert!(log.ends_with(" run: error\n"), "{log}");
    assert!(!log.contains("SEGRETO"), "{log}");

    assert!(
        !run_guarded(None, || Err::<(), _>("SEGRETO"))
            .unwrap_err()
            .is_empty()
    );
    assert!(run_guarded(None, || Ok::<_, ()>(())).is_ok());
}

/// The application itself, where it cannot open a window: GTK makes Tauri panic.
#[cfg(target_os = "linux")]
fn run_without_display(data_home: &Path) -> std::process::Output {
    std::process::Command::new(env!("CARGO_BIN_EXE_invoice-app"))
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .env_remove("XDG_RUNTIME_DIR")
        .env("GDK_BACKEND", "x11")
        .env("HOME", data_home)
        .env("XDG_DATA_HOME", data_home)
        .output()
        .unwrap()
}

#[cfg(target_os = "linux")]
#[test]
fn without_a_display_the_user_is_told() {
    let data = tempdir().unwrap();
    let output = run_without_display(data.path());
    assert_eq!(output.status.code(), Some(1));
    let path = logging::log_path(&data.path().join("invoice"));
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains("Fatture si è interrotta"), "{stderr}");
    assert!(stderr.contains(path.to_str().unwrap()), "{stderr}");
    assert!(!stderr.contains("panicked"), "{stderr}");
    let log = fs::read_to_string(&path).unwrap();
    assert!(log.contains(" panic "), "{log}");
    assert!(log.ends_with(" run: error\n"), "{log}");
}

/// The panic hook must be there before the folder of the log is known.
#[cfg(target_os = "linux")]
#[test]
fn without_a_data_folder_a_panic_message_is_not_shown() {
    let data = tempdir().unwrap();
    let file = data.path().join("file");
    fs::write(&file, "").unwrap();
    let output = run_without_display(&file);
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains("Fatture si è interrotta"), "{stderr}");
    assert!(stderr.contains("panic "), "{stderr}");
    assert!(!stderr.contains("panicked"), "{stderr}");
    assert!(
        !stderr.contains("GTK") && !stderr.contains("gtk backend"),
        "{stderr}"
    );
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
        (AppError::from(StoreError::TooLarge), "foglio_troppo_grande"),
        (
            AppError::from(StoreError::Invalid(RenderError::TooLarge)),
            "foglio_non_valido",
        ),
        (AppError::from(RenderError::TooSlow), "trasformazione"),
        (AppError::from(StoreError::NotAStore), "impostazioni"),
        (
            AppError::from(StoreError::DuplicateMailbox("a".into())),
            "casella_doppia",
        ),
        (
            AppError::from(StoreError::InvalidMailbox("a")),
            "casella_non_valida",
        ),
        (AppError::from(StoreError::NoSuchMailbox), "casella_assente"),
        (AppError::from(PecError::Connection), "pec_connessione"),
        (AppError::from(PecError::Certificate), "pec_certificato"),
        (AppError::from(PecError::Login), "pec_accesso"),
        (AppError::from(PecError::Unavailable), "pec_non_disponibile"),
        (AppError::from(PecError::Folder), "pec_cartella"),
        (
            AppError::from(PecError::DownloadFolder),
            "pec_cartella_di_lavoro",
        ),
        (
            AppError::from(PecError::Keychain(SecretError::Refused)),
            "pec_portachiavi",
        ),
        (AppError::from(PecError::Protocol), "pec"),
        (
            AppError::from(PecError::Store(StoreError::NotAStore)),
            "pec",
        ),
        (AppError::from(PecError::Index(IndexError::InUse)), "pec"),
        (
            AppError::from(PecError::Io(io::Error::other("SEGRETO"))),
            "pec",
        ),
    ] {
        let json = serde_json::to_value(&error).unwrap();
        assert_eq!(json["code"], code);
        let message = json["message"].as_str().unwrap();
        assert!(!message.is_empty() && !message.contains("SEGRETO"));
        assert!(
            message.ends_with('.') && !message.ends_with(".."),
            "{message}"
        );
    }
}

#[test]
fn the_releases_address_is_the_agreed_one() {
    assert_eq!(
        backend::RELEASES_URL,
        "https://github.com/Disordier/invoice/releases"
    );
}

#[test]
fn the_releases_page_is_the_only_thing_opened() {
    let mut opened = Vec::new();
    backend::open_releases(|url| {
        opened.push(url.to_owned());
        Ok::<_, ()>(())
    })
    .unwrap();
    assert_eq!(opened, [backend::RELEASES_URL]);

    let error = backend::open_releases(|_| Err("SEGRETO")).unwrap_err();
    assert_eq!(error.code, "browser");
    assert_eq!(error.message, "Non è stato possibile aprire il browser.");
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

/// Only the setting: that Tauri obeys it cannot be seen without a display. A
/// sandboxed frame does not stop a click with Ctrl or with the middle button.
#[test]
fn the_configuration_denies_new_windows() {
    let config: serde_json::Value =
        serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
    let windows = config["app"]["windows"].as_array().unwrap();
    assert_eq!(windows.len(), 1);
    assert_eq!(windows[0]["onNewWindow"]["action"], "deny");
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

#[test]
fn the_window_goes_nowhere_else() {
    let dev = Url::parse("http://localhost:5173").unwrap();
    let check = |url: &str, dev: Option<&Url>| allowed(&Url::parse(url).unwrap(), dev);
    for url in [
        "tauri://localhost",
        "tauri://localhost/index.html?x#y",
        "http://tauri.localhost/",
        "https://tauri.localhost/index.html",
        "about:blank",
        "about:srcdoc",
        "about:srcdoc#riga",
    ] {
        assert!(check(url, None), "{url}");
        assert!(check(url, Some(&dev)), "{url}");
    }
    for url in [
        "http://evil.test/",
        "https://evil.test/",
        "http://127.0.0.1:9/",
        "http://localhost/",
        "http://localhost:5174/",
        "https://localhost:5173/",
        "http://tauri.localhost:81/",
        "http://tauri.localhost.evil.test/",
        "http://tauri.localhost@evil.test/",
        "http://x@tauri.localhost/",
        "tauri://evil.test/",
        "ftp://tauri.localhost/",
        "file:///etc/passwd",
        "data:text/html,x",
        "javascript:alert(1)",
        "blob:http://tauri.localhost/x",
        "about:config",
    ] {
        assert!(!check(url, None), "{url}");
        assert!(!check(url, Some(&dev)), "{url}");
    }
    assert!(check("http://localhost:5173/src/main.ts", Some(&dev)));
    assert!(!check("http://localhost:5173/", None));
}
