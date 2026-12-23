//! Engine of the FatturaPA e-invoice viewer: all the logic lives here.

mod doctype;
mod model;
mod parse;

pub use doctype::doc_type_label;
pub use model::{DocFormat, InvoiceSummary, Party};
pub use parse::{ParseError, extract_body, parse_summaries};
