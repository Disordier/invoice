//! The commands that the interface can call: each only forwards to [`Backend`].
//!
//! Those on the library can wait for the disk: `async` keeps them off the
//! thread of the window.

use tauri::State;

use crate::backend::{
    AppError, AppInfo, Backend, Facet, FacetKind, Filter, InvoicePage, LibraryState, ScanError,
};

type Result<T> = std::result::Result<T, AppError>;

#[tauri::command]
pub fn app_info(backend: State<'_, Backend>) -> AppInfo {
    backend.app_info()
}

#[tauri::command(async)]
pub fn library_state(backend: State<'_, Backend>) -> LibraryState {
    backend.library_state()
}

#[tauri::command(async)]
pub fn open_folder(backend: State<'_, Backend>, path: &str) -> Result<()> {
    backend.open_folder(path)
}

#[tauri::command(async)]
pub fn start_scan(backend: State<'_, Backend>) -> Result<()> {
    backend.start_scan()
}

#[tauri::command(async)]
pub fn cancel_scan(backend: State<'_, Backend>) {
    backend.cancel_scan();
}

#[tauri::command(async)]
pub fn scan_errors(backend: State<'_, Backend>) -> Result<Vec<ScanError>> {
    backend.scan_errors()
}

#[tauri::command(async)]
pub fn list_invoices(
    backend: State<'_, Backend>,
    filter: Filter,
    offset: u32,
    limit: u32,
) -> Result<InvoicePage> {
    backend.list_invoices(filter, offset, limit)
}

#[tauri::command(async)]
pub fn years(backend: State<'_, Backend>) -> Result<Vec<i32>> {
    backend.years()
}

#[tauri::command(async)]
pub fn months(backend: State<'_, Backend>, year: i32) -> Result<Vec<u32>> {
    backend.months(year)
}

#[tauri::command(async)]
pub fn facets(
    backend: State<'_, Backend>,
    kind: FacetKind,
    filter: Filter,
    search: Option<&str>,
) -> Result<Vec<Facet>> {
    backend.facets(kind, filter, search)
}

#[tauri::command(async)]
pub fn set_flag(backend: State<'_, Backend>, hash: &str, flagged: bool) -> Result<()> {
    backend.set_flag(hash, flagged)
}
