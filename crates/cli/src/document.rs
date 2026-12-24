//! Reads the file named on the command line.

use std::path::Path;

use invoice_core::{
    EmailFile, ParseError, ReadError, UnwrapError, invoice_files, is_email_name, parse_summaries,
    read_invoice_file, unwrap_file,
};

use crate::Failure;
use crate::terminal::{clean, warn};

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

/// An invoice chosen by its number.
pub struct Invoice {
    /// The file that holds it: the one on the command line, or one attached to
    /// it if that is a message.
    pub file: EmailFile,
    /// The content of that file without envelopes.
    pub xml: Vec<u8>,
    /// Its position there.
    pub body: u32,
}

/// The files that may hold invoices in the one at `path`: itself, or those
/// attached to it if it is a message.
pub fn files(path: &Path) -> Result<Vec<EmailFile>, Failure> {
    invoice_files(&name(path), read(path)?).map_err(|e| Failure::runtime(e.to_string()))
}

/// The invoice with this number, counted from 1 through all the files of a
/// message. Of these, those that cannot be read are told and left out.
pub fn invoice(path: &Path, number: u32) -> Result<Invoice, Failure> {
    let is_message = is_email_name(&name(path));
    let mut found = None;
    let mut count = 0;
    for file in files(path)? {
        let (xml, bodies) = match open(&file) {
            Ok(opened) => opened,
            Err(problem) if !is_message => return Err(Failure::runtime(problem.message)),
            Err(problem) => {
                if !problem.not_an_invoice {
                    warn_unreadable(&file, &problem);
                }
                continue;
            }
        };
        let body = number.checked_sub(count + 1).filter(|body| *body < bodies);
        if let Some(body) = body {
            found = Some((file, xml, body));
        }
        count += bodies;
    }
    if is_message && count == 0 {
        return Err(no_invoices());
    }
    let Some((file, xml, body)) = found else {
        return Err(Failure::runtime(format!(
            "La fattura {number} non esiste: il file ne contiene {count}, numerate da 1."
        )));
    };
    Ok(Invoice { file, xml, body })
}

pub fn no_invoices() -> Failure {
    Failure::runtime("Il messaggio non contiene fatture leggibili.")
}

/// Tells of a file attached to a message.
pub fn warn_unreadable(file: &EmailFile, problem: &Problem) {
    let (name, message) = (&file.name, &problem.message);
    warn(&clean(&format!("Allegato «{name}»: {message}")));
}

/// Why a file has no invoices to give.
pub struct Problem {
    /// It is readable, and something else.
    pub not_an_invoice: bool,
    pub message: String,
}

/// The XML of a plain, signed or timestamped file, and how many invoices it holds.
pub fn open(file: &EmailFile) -> Result<(Vec<u8>, u32), Problem> {
    let xml = unwrap_file(&file.name, &file.bytes)
        .map_err(|error| Problem {
            not_an_invoice: matches!(error, UnwrapError::NotAnInvoice),
            message: error.to_string(),
        })?
        .xml;
    let invoices = parse_summaries(&xml).map_err(|error| Problem {
        not_an_invoice: matches!(error, ParseError::NotAnInvoice),
        message: error.to_string(),
    })?;
    Ok((xml, invoices.len() as u32))
}
