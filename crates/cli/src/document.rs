//! Reads the file named on the command line.

use std::path::Path;

use invoice_core::{ReadError, parse_summaries, read_invoice_file, unwrap_file};

use crate::Failure;

pub fn read(path: &Path) -> Result<Vec<u8>, Failure> {
    read_invoice_file(path).map_err(|error| match error {
        ReadError::Io(_) => {
            Failure::runtime(format!("Impossibile leggere il file «{}».", path.display()))
        }
        ReadError::TooLarge => Failure::runtime(error.to_string()),
    })
}

/// The name that `invoice_core` uses to recognise a damaged envelope.
pub fn name(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

/// The XML of a plain, signed or timestamped invoice.
pub fn xml(path: &Path) -> Result<Vec<u8>, Failure> {
    let bytes = read(path)?;
    let unwrapped =
        unwrap_file(&name(path), &bytes).map_err(|e| Failure::runtime(e.to_string()))?;
    Ok(unwrapped.xml)
}

/// Turns the number of an invoice, counted from 1, into its position.
pub fn body_index(xml: &[u8], body: u32) -> Result<u32, Failure> {
    let count = parse_summaries(xml)
        .map_err(|e| Failure::runtime(e.to_string()))?
        .len();
    match body.checked_sub(1) {
        Some(index) if (index as usize) < count => Ok(index),
        _ => Err(Failure::runtime(format!(
            "La fattura {body} non esiste: il file ne contiene {count}, numerate da 1."
        ))),
    }
}
