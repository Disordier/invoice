//! The commands that the interface can call: each only forwards to [`Backend`].
//!
//! Those on the library can wait for the disk: `async` keeps them off the
//! thread of the window. Those that can take seconds have a thread for
//! themselves, or a few of them would keep all the others waiting.

use std::collections::BTreeMap;

use tauri::ipc::Response;
use tauri::{AppHandle, Manager, State};

use crate::backend::{
    self, AppError, AppInfo, Attachment, AttachmentExport, Backend, Confirmation, DeleteReport,
    Facet, FacetKind, FileCount, Filter, InvoiceId, InvoicePage, LibraryState, Mailbox,
    MailboxInput, MailboxTest, MonthCount, PecState, PrintReport, Removal, ScanError, Signatures,
    Stylesheet, ViewRef,
};
use crate::print_window;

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
pub fn years(backend: State<'_, Backend>, filter: Filter) -> Result<Vec<i32>> {
    backend.years(filter)
}

#[tauri::command(async)]
pub fn months(backend: State<'_, Backend>, filter: Filter) -> Result<Vec<MonthCount>> {
    backend.months(filter)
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

#[tauri::command]
pub async fn render_invoice(
    app: AppHandle,
    id: InvoiceId,
    view: ViewRef,
    asked: u64,
) -> Result<String> {
    apart(app, move |backend| backend.preview(asked, &id, &view)).await
}

#[tauri::command]
pub async fn signatures(app: AppHandle, hash: String) -> Result<Signatures> {
    apart(app, move |backend| backend.signatures(&hash)).await
}

#[tauri::command]
pub async fn attachments(app: AppHandle, id: InvoiceId) -> Result<Vec<Attachment>> {
    apart(app, move |backend| backend.attachments(&id)).await
}

/// Raw bytes rather than JSON, which would take several times as much.
#[tauri::command]
pub async fn attachment_data(app: AppHandle, id: InvoiceId, index: u32) -> Result<Response> {
    let data = apart(app, move |backend| backend.attachment_data(&id, index)).await?;
    Ok(Response::new(data.into_message()))
}

#[tauri::command]
pub async fn export_attachments(
    app: AppHandle,
    id: InvoiceId,
    indexes: Option<Vec<u32>>,
    folder: String,
) -> Result<AttachmentExport> {
    apart(app, move |backend| {
        backend.export_attachments(&id, indexes.as_deref(), &folder)
    })
    .await
}

#[tauri::command]
pub fn html_name(file_name: &str) -> String {
    backend::html_name(file_name)
}

#[tauri::command]
pub async fn export_html(app: AppHandle, id: InvoiceId, view: ViewRef, path: String) -> Result<()> {
    apart(app, move |backend| backend.export_html(&id, &view, &path)).await
}

/// Builds the document off the thread of the window, then shows it in the one
/// that prints.
#[tauri::command]
pub async fn print_invoices(
    app: AppHandle,
    ids: Vec<InvoiceId>,
    view: ViewRef,
) -> Result<PrintReport> {
    let job = apart(app.clone(), move |backend| {
        backend.prepare_print(&ids, &view)
    })
    .await?;
    print_window::open(&app, &job.token)?;
    Ok(PrintReport {
        left_out: job.left_out,
    })
}

/// The plugin selects the file in the file manager: it does not open it.
#[tauri::command]
pub async fn reveal(app: AppHandle, hash: String) -> Result<()> {
    apart(app, move |backend| {
        backend.reveal(&hash, |path| tauri_plugin_opener::reveal_item_in_dir(path))
    })
    .await
}

/// No argument: the interface cannot have any other address opened.
#[tauri::command(async)]
pub fn open_releases() -> Result<()> {
    backend::open_releases(|url| tauri_plugin_opener::open_url(url, None::<&str>))
}

#[tauri::command]
pub async fn count_files(app: AppHandle, hashes: Vec<String>) -> Result<FileCount> {
    apart(app, move |backend| backend.count_files(&hashes)).await
}

#[tauri::command]
pub async fn delete_invoices(
    app: AppHandle,
    hashes: Vec<String>,
    confirmed: Confirmation,
) -> Result<DeleteReport> {
    apart(app, move |backend| {
        backend.delete_invoices(&hashes, confirmed)
    })
    .await
}

#[tauri::command(async)]
pub fn stylesheets(backend: State<'_, Backend>) -> Result<Vec<Stylesheet>> {
    backend.stylesheets()
}

/// On a thread of its own: the file can be on a slow disk.
#[tauri::command]
pub async fn import_stylesheet(app: AppHandle, path: String) -> Result<Stylesheet> {
    apart(app, move |backend| backend.import_stylesheet(&path)).await
}

#[tauri::command(async)]
pub fn remove_stylesheet(backend: State<'_, Backend>, id: i64) -> Result<()> {
    backend.remove_stylesheet(id)
}

#[tauri::command]
pub async fn reset_settings(app: AppHandle) -> Result<Removal> {
    apart(app, |backend| backend.reset_settings()).await
}

#[tauri::command(async)]
pub fn get_settings(backend: State<'_, Backend>) -> Result<BTreeMap<String, String>> {
    backend.get_settings()
}

#[tauri::command(async)]
pub fn set_setting(backend: State<'_, Backend>, key: &str, value: &str) -> Result<()> {
    backend.set_setting(key, value)
}

// The keychain can ask the user something before it answers: whatever uses it, or
// can wait for who does, has a thread for itself.

#[tauri::command]
pub async fn mailboxes(app: AppHandle) -> Result<Vec<Mailbox>> {
    apart(app, |backend| backend.mailboxes()).await
}

#[tauri::command]
pub async fn save_mailbox(app: AppHandle, mailbox: MailboxInput) -> Result<Mailbox> {
    apart(app, move |backend| backend.save_mailbox(mailbox)).await
}

#[tauri::command]
pub async fn delete_mailbox(app: AppHandle, id: i64) -> Result<Removal> {
    apart(app, move |backend| backend.delete_mailbox(id)).await
}

#[tauri::command]
pub async fn test_mailbox(app: AppHandle, mailbox: MailboxInput) -> Result<MailboxTest> {
    apart(app, move |backend| backend.test_mailbox(mailbox)).await
}

#[tauri::command(async)]
pub fn pec_state(backend: State<'_, Backend>) -> PecState {
    backend.pec_state()
}

#[tauri::command]
pub async fn fetch_pec(app: AppHandle, mailbox_id: Option<i64>) -> Result<()> {
    apart(app, move |backend| backend.fetch_pec(mailbox_id)).await
}

#[tauri::command(async)]
pub fn cancel_fetch(backend: State<'_, Backend>) {
    backend.cancel_fetch();
}

#[tauri::command]
pub async fn refetch_all(app: AppHandle, mailbox_id: i64) -> Result<()> {
    apart(app, move |backend| backend.refetch_all(mailbox_id)).await
}

/// Does a long work on a thread where it can wait.
async fn apart<T: Send + 'static>(
    app: AppHandle,
    work: impl FnOnce(&Backend) -> Result<T> + Send + 'static,
) -> Result<T> {
    tauri::async_runtime::spawn_blocking(move || work(&app.state::<Backend>()))
        .await
        // It panicked.
        .unwrap_or_else(|_| Err(AppError::new("interno", "Errore interno imprevisto.")))
}
