//! Where the window, and what it contains, can go.

use tauri::plugin::{Builder, TauriPlugin};
use tauri::{Manager, Url, Wry};

/// Refuses to go anywhere but to the interface.
pub fn guard() -> TauriPlugin<Wry> {
    Builder::new("navigation")
        .on_navigation(|webview, url| {
            let dev = webview.config().build.dev_url.as_ref();
            allowed(url, dev.filter(|_| tauri::is_dev()))
        })
        .build()
}

/// Whether `url` is of the interface, or the empty page, or that of the preview.
/// On some systems the frames ask too. `dev` is the development server, if the
/// interface comes from there.
pub fn allowed(url: &Url, dev: Option<&Url>) -> bool {
    if url.scheme() == "about" {
        return ["blank", "srcdoc"].contains(&url.path());
    }
    let plain = url.username().is_empty() && url.password().is_none() && url.port().is_none();
    let own = match url.scheme() {
        "tauri" => url.host_str() == Some("localhost"),
        // Windows.
        "http" | "https" => url.host_str() == Some("tauri.localhost"),
        _ => false,
    };
    (own && plain) || dev.is_some_and(|dev| url.origin() == dev.origin())
}
