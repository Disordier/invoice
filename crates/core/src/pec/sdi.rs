//! What the SdI (the Italian exchange system) sends to a PEC mailbox: which
//! messages are PEC envelopes, and which of the files inside are an invoice and
//! its metadata. The rules are in docs/decisions/email-e-pec.md.

use crate::email::{EmailError, EmailFile, eml_files, is_sdi_invoice_name, is_sdi_metadata_name};
use crate::scan::is_invoice;

/// The header of a PEC envelope, and its value when the message inside is
/// certified.
pub(super) const ENVELOPE_HEADER: &str = "X-Trasporto";
const CERTIFIED: &str = "posta-certificata";

/// The invoices delivered by a message.
pub(super) struct Delivery {
    pub invoices: Vec<Invoice>,
    /// Whether a file named as an invoice cannot be read as one.
    pub unreadable: bool,
}

pub(super) struct Invoice {
    pub file: EmailFile,
    pub metadata: Option<EmailFile>,
}

/// Whether these header lines say that the message is a PEC envelope.
pub(super) fn is_envelope(header: &[u8]) -> bool {
    let header = String::from_utf8_lossy(header);
    // A long line goes on in the next, which starts with a space.
    let unfolded = header.replace("\r\n ", " ").replace("\r\n\t", " ");
    unfolded.lines().any(|line| {
        line.split_once(':').is_some_and(|(name, value)| {
            name.trim().eq_ignore_ascii_case(ENVELOPE_HEADER)
                && value.trim().eq_ignore_ascii_case(CERTIFIED)
        })
    })
}

/// Finds the invoices inside a PEC envelope. Receipts and notifications of the
/// SdI have none.
pub(super) fn delivery(message: &[u8]) -> Result<Delivery, EmailError> {
    let mut files = eml_files(message)?;
    files.retain(|file| file.from_pec);
    let (named, mut others): (Vec<_>, Vec<_>) = files
        .into_iter()
        .partition(|file| is_sdi_invoice_name(&file.name));
    let mut delivery = Delivery {
        invoices: Vec::new(),
        unreadable: false,
    };
    for file in named {
        if !is_invoice(&file.name, &file.bytes) {
            delivery.unreadable = true;
            continue;
        }
        let metadata = others
            .iter()
            .position(|other| is_sdi_metadata_name(&other.name, &file.name))
            .map(|position| others.remove(position));
        delivery.invoices.push(Invoice { file, metadata });
    }
    Ok(delivery)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_header_of_an_envelope() {
        for header in [
            "X-Trasporto: posta-certificata\r\n\r\n",
            "x-trasporto:POSTA-CERTIFICATA",
            "X-Trasporto:\r\n posta-certificata\r\n\r\n",
        ] {
            assert!(is_envelope(header.as_bytes()), "{header:?}");
        }
        for header in [
            "",
            "\r\n",
            "X-Trasporto: errore\r\n\r\n",
            "X-Trasporto: posta-certificata-no\r\n",
            "X-Ricevuta: posta-certificata\r\n\r\n",
        ] {
            assert!(!is_envelope(header.as_bytes()), "{header:?}");
        }
    }
}
