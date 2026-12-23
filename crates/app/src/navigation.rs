//! Where the window, and what it contains, can go.

use tauri::plugin::{Builder, TauriPlugin};
use tauri::{Manager, Url, Wry};

use crate::backend::print::PRINT_WINDOW;
use crate::print_window::SCHEME;

/// Refuses to go anywhere but to what each window is of.
pub fn guard() -> TauriPlugin<Wry> {
    Builder::new("navigation")
        .on_navigation(|webview, url| {
            let dev = webview.config().build.dev_url.as_ref();
            allowed_in(webview.label(), url, dev.filter(|_| tauri::is_dev()))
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
    let own = match url.scheme() {
        "tauri" => url.host_str() == Some("localhost"),
        // Windows.
        "http" | "https" => url.host_str() == Some("tauri.localhost"),
        _ => false,
    };
    (own && is_plain(url)) || dev.is_some_and(|dev| url.origin() == dev.origin())
}

/// The same for the window with this label: the one that prints only shows the
/// document that it is given.
pub fn allowed_in(label: &str, url: &Url, dev: Option<&Url>) -> bool {
    match label {
        "main" => allowed(url, dev),
        PRINT_WINDOW => {
            let own = match url.scheme() {
                SCHEME => url.host_str() == Some("localhost"),
                // Windows.
                "http" | "https" => url.host_str() == Some("print.localhost"),
                _ => false,
            };
            own && is_plain(url)
        }
        _ => false,
    }
}

/// Without a user, a password or a port.
fn is_plain(url: &Url) -> bool {
    url.username().is_empty() && url.password().is_none() && url.port().is_none()
}
