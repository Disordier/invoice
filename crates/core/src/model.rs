//! Data read from an invoice.

use std::sync::Arc;

use chrono::NaiveDate;

/// The two public FatturaPA layouts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocFormat {
    Ordinaria,
    Semplificata,
}

/// What an invoice file is wrapped in, or the kind of message that holds some.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Container {
    Xml,
    P7m,
    Tsd,
    Eml,
    Msg,
}

/// Supplier or customer of an invoice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Party {
    /// Company name, or surname followed by first name.
    pub name: String,
    /// Country code followed by the VAT number, e.g. `IT01234567890`.
    pub vat_id: Option<String>,
    pub tax_code: Option<String>,
}

/// One invoice body: a file holding a batch yields one summary per body.
///
/// The texts come from the sender and may be cut short, ending with `…`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvoiceSummary {
    /// Position of the body in the file, starting from 0.
    pub body_index: u32,
    /// Number of bodies in the file; more than 1 means a batch.
    pub body_count: u32,
    pub format: DocFormat,
    /// Document type code, e.g. `TD01`.
    pub doc_type: String,
    pub number: String,
    /// `None` when missing or not a valid date.
    pub date: Option<NaiveDate>,
    /// Shared by all the invoices of a file, like `customer`.
    pub supplier: Arc<Party>,
    pub customer: Arc<Party>,
    /// All `Causale` elements joined with a space.
    pub causale: Option<String>,
    pub attachment_count: u32,
    /// Whether the file carries an XMLDSig signature (`ds:Signature`).
    pub has_xmldsig: bool,
}
