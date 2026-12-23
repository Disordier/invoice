//! What the user is told when the application itself fails, which happens above
//! all when the window cannot be opened.

use std::io::{self, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;

use crate::logging::write_to;

/// Runs the application. When it fails, also by a panic, logs that it did and
/// returns the message for the user. The error is in neither: it may hold
/// anything. Of a panic, the hook has already logged the place.
pub fn run_guarded<T, E>(
    log: Option<&Path>,
    run: impl FnOnce() -> Result<T, E>,
) -> Result<T, String> {
    if let Ok(Ok(value)) = catch_unwind(AssertUnwindSafe(run)) {
        return Ok(value);
    }
    let mut message = "Fatture si è interrotta per un errore imprevisto.".to_owned();
    if let Some(log) = log {
        write_to(log, "run: error");
        message.push_str(&format!("\nIl registro è nel file {}", log.display()));
    }
    Err(message)
}

/// Shows the message without any window of the application.
pub fn show_error(message: &str) {
    // Nobody may be listening: `eprintln!` would panic.
    let _ = writeln!(io::stderr(), "{message}");
    #[cfg(windows)]
    message_box(message);
}

/// On Windows the application has no console. The dialogs of Tauri need it to be
/// running.
#[cfg(windows)]
fn message_box(message: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};

    let wide = |text: &str| -> Vec<u16> { text.encode_utf16().chain([0]).collect() };
    let (text, title) = (wide(message), wide("Fatture"));
    // SAFETY: both texts end with a zero and outlive the call; a null window
    // means that the box has no owner.
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}
