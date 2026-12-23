//! What is shown of one invoice: its page and its signatures.

use chrono::{DateTime, SecondsFormat, Utc};
use invoice_core::{
    Integrity, SIGNATURE_NOTES, SignatureInfo, SignatureKind, TimestampInfo, View,
    is_control_or_bidi, render, unwrap_file, verify,
};

use super::dto::{InvoiceId, Signature, Signatures, Timestamp, ViewRef};
use super::{AppError, Backend};

/// Goes at the start of each page. The page can hold scripts and addresses, of
/// the invoice or of an imported stylesheet: what stops them is the sandbox of
/// the frame and the policy of the application. This is one more barrier, and
/// the only one where the page is alone. The links ask for a new window, which
/// the sandbox and the configuration of the application refuse, instead of
/// taking the place of the invoice.
const PROLOGUE: &str = "<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; \
     style-src 'unsafe-inline'; img-src data:; form-action 'none'; base-uri 'none'\">\
     <base target=\"_blank\">";

impl Backend {
    /// The page of an invoice, only to be shown in a frame without scripts. No
    /// lock is held during the transformation, which can take seconds.
    pub fn render_invoice(&self, id: &InvoiceId, view: &ViewRef) -> Result<String, AppError> {
        let view = self.view(view)?;
        let source = self.session()?.source(&id.hash)?;
        let xml = unwrap_file(&source.file_name, &source.bytes)?.xml;
        let page = render(&xml, Some(id.body), &view)?;
        Ok(with_prologue(&page))
    }

    fn view(&self, view: &ViewRef) -> Result<View, AppError> {
        Ok(match view {
            ViewRef::Semplificata => View::Semplificata,
            ViewRef::Completa => View::Completa,
            ViewRef::Custom { id } => {
                let text = self.store().stylesheet(*id)?;
                View::Custom(text.ok_or_else(|| {
                    AppError::new("foglio_assente", "Il foglio di stile non c'è più.")
                })?)
            }
        })
    }

    /// The signatures and the timestamps of a file.
    pub fn signatures(&self, hash: &str) -> Result<Signatures, AppError> {
        let source = self.session()?.source(hash)?;
        // Given the file as it is: the signatures are in what unwrapping discards.
        let report = verify(&source.file_name, &source.bytes)?;
        let signed = !report.signatures.is_empty();
        Ok(Signatures {
            signatures: report.signatures.iter().map(Into::into).collect(),
            timestamps: report.timestamps.iter().map(Into::into).collect(),
            notes: if signed {
                SIGNATURE_NOTES.to_vec()
            } else {
                Vec::new()
            },
        })
    }
}

/// Puts [`PROLOGUE`] where it is in force from the first element, but after the
/// document type, without which the page would be laid out in another way.
fn with_prologue(page: &str) -> String {
    let start = page.trim_start();
    let doctype = start
        .get(..9)
        .is_some_and(|text| text.eq_ignore_ascii_case("<!doctype"));
    // A browser too ends it at the first `>`, also between quotes.
    let end = if doctype {
        start.find('>').map_or(0, |at| at + 1)
    } else {
        0
    };
    let (doctype, rest) = start.split_at(end);
    format!("{doctype}{PROLOGUE}{rest}")
}

impl From<&SignatureInfo> for Signature {
    fn from(signature: &SignatureInfo) -> Signature {
        Signature {
            kind: match signature.kind {
                SignatureKind::Cades => "CAdES",
                SignatureKind::Xades => "XAdES",
            },
            subject: Some(clean(&signature.subject)),
            issuer: Some(clean(&signature.issuer)),
            signing_time: signature.signing_time.map(time),
            result: match signature.integrity {
                Integrity::Valid => "valida",
                Integrity::Invalid => "non valida",
                Integrity::NotVerified(_) => "non verificata",
            },
            reason: match &signature.integrity {
                Integrity::NotVerified(reason) => Some(clean(reason)),
                _ => None,
            },
        }
    }
}

impl From<&TimestampInfo> for Timestamp {
    fn from(timestamp: &TimestampInfo) -> Timestamp {
        Timestamp {
            time: Some(time(timestamp.time)),
            policy: Some(clean(&timestamp.policy_oid)),
        }
    }
}

fn time(time: DateTime<Utc>) -> String {
    time.to_rfc3339_opts(SecondsFormat::Secs, true)
}

/// A name in a certificate can hold characters that make it look like another.
fn clean(text: &str) -> String {
    text.replace(is_control_or_bidi, "?")
}
