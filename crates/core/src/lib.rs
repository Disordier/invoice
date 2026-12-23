//! Engine of the FatturaPA e-invoice viewer: all the logic lives here.

mod ber;
mod doctype;
mod model;
mod parse;
mod unwrap;

pub use doctype::doc_type_label;
pub use model::{Container, DocFormat, InvoiceSummary, Party};
pub use parse::{ParseError, extract_body, parse_summaries};
pub use unwrap::{UnwrapError, Unwrapped, unwrap_file};
