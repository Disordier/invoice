//! Engine of the FatturaPA e-invoice viewer: all the logic lives here.
//!
//! The library installs no panic hook. An application embedding it must install
//! one (see [`std::panic::set_hook`]): the message of a panic may quote the text
//! of an invoice, and the default hook writes it to the standard error, from
//! where it can reach logs. This applies also to panics that the library
//! catches and turns into errors.

mod attachments;
mod b64;
mod ber;
mod content;
mod doctype;
mod email;
mod index;
mod input;
mod location;
mod model;
mod msg;
mod parse;
pub mod pec;
mod region;
mod render;
mod renderer;
mod sanitize;
mod save;
mod scan;
mod store;
mod text;
mod unwrap;
mod verify;

pub use attachments::{
    Attachment, AttachmentError, AttachmentInfo, InspectedAttachment, Unavailable, each_attachment,
    inspect_attachments, is_control_or_bidi, list_attachments, read_attachment,
    read_attachment_within, safe_file_name,
};
pub use content::{Found, find_content, invoice_files, is_email_name};
pub use doctype::{doc_type_codes, doc_type_label, doc_type_title};
#[doc(hidden)]
pub use email::eml_files_within;
pub use email::{EmailError, EmailFile, eml_files};
pub use index::{Copy, Facet, Filter, Index, IndexError, Row};
pub use input::{ReadError, read_invoice_file};
pub use location::{default_index_path, default_store_path};
pub use model::{Container, DocFormat, InvoiceSummary, Party};
#[doc(hidden)]
pub use msg::msg_files_within;
pub use msg::{email_files, msg_files};
pub use parse::{ParseError, extract_body, parse_summaries};
pub use region::CappedAllocator;
#[doc(hidden)]
pub use render::own_stylesheets;
pub use render::{
    RenderError, View, page_content, render, render_unless, stylesheet_text, validate_stylesheet,
};
pub use renderer::start_renderer_if_asked;
#[cfg(feature = "testing")]
#[doc(hidden)]
pub use renderer::testing as renderer_testing;
pub use save::write_new_file;
pub use scan::{ScanProgress, ScanReport, content_hash, is_invoice, scan, scan_until};
pub use store::{CheckedStylesheet, MAX_STYLESHEET, Store, StoreError, StoredStylesheet};
pub use unwrap::{UnwrapError, Unwrapped, unwrap_file};
pub use verify::{
    Integrity, SIGNATURE_NOTES, SignatureInfo, SignatureKind, SignatureReport, TimestampInfo,
    verify,
};
