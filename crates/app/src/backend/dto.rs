//! The types exchanged with the interface, mirrored in `ui/src/lib/types.ts`.
//! What is `None` is left out: there it is `undefined`.

use invoice_core::pec::{self, Password};
use serde::{Deserialize, Deserializer, Serialize};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub version: String,
    pub log_path: String,
    pub data_path: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryState {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// Why the folder cannot be used, or could not be brought up to date.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder_problem: Option<String>,
    pub scanning: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InvoiceId {
    /// SHA-256 of the invoice file: the attached one, if it is inside a message.
    pub hash: String,
    /// Position of the invoice in the file.
    pub body: u32,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Filter {
    pub year: Option<i32>,
    pub month: Option<u32>,
    pub supplier_id: Option<String>,
    pub customer_id: Option<String>,
    pub flagged: Option<bool>,
    pub text: Option<String>,
}

impl From<Filter> for invoice_core::Filter {
    fn from(filter: Filter) -> Self {
        invoice_core::Filter {
            year: filter.year,
            month: filter.month,
            supplier_id: filter.supplier_id,
            customer_id: filter.customer_id,
            flagged: filter.flagged,
            text: filter.text,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Party {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vat_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tax_code: Option<String>,
}

impl From<&invoice_core::Party> for Party {
    fn from(party: &invoice_core::Party) -> Party {
        Party {
            name: party.name.clone(),
            vat_id: party.vat_id.clone(),
            tax_code: party.tax_code.clone(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    pub id: InvoiceId,
    /// Relative to the working folder, `/` separated; like `file_name`, it can
    /// be empty while a scan is moving things.
    pub path: String,
    /// Of the attached file, if it is inside a message.
    pub file_name: String,
    pub number: String,
    /// YYYY-MM-DD
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
    pub doc_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub doc_type_title: Option<String>,
    pub supplier: Party,
    pub customer: Party,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub causale: Option<String>,
    pub attachments: u32,
    pub body_count: u32,
    pub signed: bool,
    pub timestamped: bool,
    pub from_pec: bool,
    pub flagged: bool,
    /// The name of the message that the file is attached to, which is then the
    /// file at `path`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inside_email: Option<String>,
}

impl From<invoice_core::Row> for Row {
    fn from(row: invoice_core::Row) -> Row {
        let summary = row.summary;
        let title = invoice_core::doc_type_title(&summary.doc_type);
        let on_disk = file_name(&row.path);
        let (file_name, inside_email) = match row.member_name {
            Some(attached) => (attached, Some(on_disk)),
            None => (on_disk, None),
        };
        Row {
            id: InvoiceId {
                hash: row.content_hash,
                body: summary.body_index,
            },
            path: row.path.to_string_lossy().into_owned(),
            file_name,
            number: summary.number,
            date: summary.date.map(|date| date.to_string()),
            doc_type_title: title.map(str::to_owned),
            doc_type: summary.doc_type,
            supplier: summary.supplier.as_ref().into(),
            customer: summary.customer.as_ref().into(),
            causale: summary.causale,
            attachments: summary.attachment_count,
            body_count: summary.body_count,
            signed: row.signed,
            timestamped: row.timestamped,
            from_pec: row.from_pec,
            flagged: row.flagged,
            inside_email,
        }
    }
}

/// The last part of a path of the index.
pub(super) fn file_name(path: &std::path::Path) -> String {
    let name = path.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InvoicePage {
    /// Invoices selected by the filter, in all the pages.
    pub total: u64,
    pub rows: Vec<Row>,
}

/// A month of a year, 1 to 12, and its invoices.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonthCount {
    pub month: u32,
    pub count: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FacetKind {
    Supplier,
    Customer,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Facet {
    pub id: String,
    pub label: String,
    pub count: u64,
}

impl From<invoice_core::Facet> for Facet {
    fn from(facet: invoice_core::Facet) -> Facet {
        Facet {
            id: facet.id,
            label: facet.label,
            count: facet.count,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanError {
    /// Relative to the working folder, `/` separated.
    pub path: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanProgress {
    pub done: u64,
    pub total: u64,
}

/// What a scan did, in numbers of files.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanReport {
    pub added: u64,
    pub updated: u64,
    pub removed: u64,
    pub unchanged: u64,
    pub not_invoices: u64,
    /// What is not imported when the scan ends, not only what it read.
    pub errors: u64,
    pub interrupted: bool,
}

impl From<invoice_core::ScanReport> for ScanReport {
    fn from(report: invoice_core::ScanReport) -> ScanReport {
        ScanReport {
            added: report.added,
            updated: report.updated,
            removed: report.removed,
            unchanged: report.unchanged,
            not_invoices: report.skipped_not_invoice,
            errors: report.errors.len() as u64,
            interrupted: report.interrupted,
        }
    }
}

/// How to show an invoice. As a setting, it is kept as JSON.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ViewRef {
    Semplificata,
    Completa,
    /// With an imported stylesheet.
    Custom {
        id: i64,
    },
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Stylesheet {
    pub id: i64,
    pub name: String,
}

/// What the file says of who signed it. The names are only declared.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Signature {
    pub kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subject: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub issuer: Option<String>,
    /// In UTC, as `YYYY-MM-DDTHH:MM:SSZ`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signing_time: Option<String>,
    /// `valida`, `non valida` or `non verificata`.
    pub result: &'static str,
    /// Why it was not verified.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// Never verified.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Timestamp {
    /// In UTC, as `YYYY-MM-DDTHH:MM:SSZ`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub time: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub policy: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Signatures {
    pub signatures: Vec<Signature>,
    pub timestamps: Vec<Timestamp>,
    /// What the outcome of a signature does not mean.
    pub notes: Vec<&'static str>,
}

/// What the backend tells without being asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    ScanProgress { done: u64, total: u64 },
    ScanFinished(ScanReport),
    LibraryChanged,
    PecProgress(PecProgress),
    PecFinished(Vec<PecResult>),
}

/// A PEC mailbox. The password never goes to the interface.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Mailbox {
    pub id: i64,
    pub name: String,
    pub host: String,
    pub port: u16,
    pub user: String,
    /// The IMAP folder.
    pub folder: String,
    pub active: bool,
    /// `false` also if the keychain does not say.
    pub has_password: bool,
}

impl Mailbox {
    pub(super) fn new(mailbox: pec::Mailbox, has_password: bool) -> Mailbox {
        Mailbox {
            id: mailbox.id,
            name: mailbox.name,
            host: mailbox.host,
            port: mailbox.port,
            user: mailbox.user,
            folder: mailbox.folder,
            active: mailbox.active,
            has_password,
        }
    }
}

/// A mailbox to be added, changed or tried. Without `Debug`: it is not to be
/// printed.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MailboxInput {
    /// `None` for a new one.
    pub id: Option<i64>,
    pub name: String,
    pub host: String,
    /// Any number, so that a wrong one is refused as the other fields are.
    pub port: i64,
    pub user: String,
    pub folder: String,
    pub active: bool,
    /// `None`, or empty, to leave the one that there is.
    #[serde(default, deserialize_with = "password")]
    pub password: Option<Password>,
}

fn password<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Password>, D::Error> {
    let password = Option::<String>::deserialize(deserializer)?;
    Ok(password.map(Password::new))
}

/// What there is to know of mailboxes that were removed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Removal {
    /// That a password may still be in the keychain, in Italian.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
}

/// What the server said of a mailbox that was tried.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MailboxTest {
    /// In the IMAP folder, invoices or not.
    pub messages: u32,
}

/// In numbers of messages, invoices or not.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PecProgress {
    pub mailbox_id: i64,
    pub done: u64,
    pub total: u64,
}

/// What the download of a mailbox did.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PecResult {
    pub mailbox_id: i64,
    pub name: String,
    /// New invoices. If there is a problem this and the other numbers are zero,
    /// though something may have been downloaded before it.
    pub saved: u64,
    /// Invoices that were in the working folder already.
    pub already_there: u64,
    /// Messages.
    pub skipped: u64,
    pub interrupted: bool,
    /// Why it failed, in Italian.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PecState {
    pub fetching: bool,
    /// Of the last download that ended.
    pub last_results: Vec<PecResult>,
}

/// What the interface can show of an attachment, decided from its content.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum AttachmentPreview {
    Image,
    Pdf,
    None,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Attachment {
    pub index: u32,
    /// The name that an export gives to its file, unless it is taken.
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    /// Bytes of the content, expanded if it was compressed; left out if it cannot
    /// be read.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    pub preview: AttachmentPreview,
    /// What the content is, if it is one of the kinds that are recognised.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<&'static str>,
    /// Why it cannot be shown, in Italian.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem: Option<&'static str>,
}

/// The content of an attachment, to be shown: expanded if it was compressed.
#[derive(Debug, Clone)]
pub struct AttachmentData {
    /// Safe to use as the name of a file.
    pub name: String,
    /// Recognised from the content.
    pub mime: &'static str,
    pub bytes: Vec<u8>,
}

impl AttachmentData {
    /// The answer to the interface: a line of JSON with the name and the type,
    /// then the bytes as they are.
    pub fn into_message(self) -> Vec<u8> {
        // JSON has no line breaks but those that are written as `\n`.
        let head = serde_json::json!({ "name": self.name, "mime": self.mime });
        let mut message = format!("{head}\n").into_bytes();
        message.extend_from_slice(&self.bytes);
        message
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PrintReport {
    /// The invoices that are not in the document, as they could not be prepared.
    pub left_out: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentExport {
    /// The paths of the new files.
    pub written: Vec<String>,
    pub failed: Vec<FailedAttachment>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FailedAttachment {
    pub index: u32,
    pub name: String,
    /// In Italian.
    pub message: String,
}

/// What deleting these invoices would take away.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileCount {
    /// Those that would be moved to the trash, copies included.
    pub files: u64,
    /// All those of these files, chosen or not: `also_gone` too.
    pub invoices: u64,
    /// How many of them are in more than one of the files.
    pub copied: u64,
    /// How many of the files are email messages.
    pub emails: u64,
    /// How many of the invoices were not chosen, and go because they are in one
    /// of those messages and in no other file. An attachment that is named as an
    /// invoice but cannot be read goes with its message without being counted:
    /// how many invoices it holds is not known.
    pub also_gone: u64,
    /// The hashes whose files are not there any more: deleting takes their
    /// invoices off the list.
    pub gone: Vec<String>,
    /// The hashes of which nothing can be moved: they stay.
    pub stuck: Vec<String>,
}

/// The numbers of a [`FileCount`] that the user was shown and confirmed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Confirmation {
    pub files: u64,
    pub invoices: u64,
    pub also_gone: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeleteReport {
    /// Files moved to the trash.
    pub trashed: u64,
    /// The hashes whose invoices are not in the list any more.
    pub removed: Vec<String>,
    /// Files that stay where they are.
    pub failed: u64,
    /// Why, in Italian, each reason once. No names.
    pub reasons: Vec<String>,
}
