//! The commands that the interface can call: each only forwards to [`Backend`].

use tauri::State;

use crate::backend::{AppInfo, Backend};

#[tauri::command]
pub fn app_info(backend: State<'_, Backend>) -> AppInfo {
    backend.app_info()
}
