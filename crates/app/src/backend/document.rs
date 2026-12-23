//! What is shown of one invoice: its page, its signatures and its attachments.

use std::path::Path;

use chrono::{DateTime, SecondsFormat, Utc};
use invoice_core::{
    Integrity, SIGNATURE_NOTES, SignatureInfo, SignatureKind, TimestampInfo, View,
    inspect_attachments, is_control_or_bidi, read_attachment_within, render, safe_file_name,
    stored_attachments, unwrap_file, verify, write_new_file,
};

use super::dto::{
    Attachment, AttachmentData, AttachmentExport, AttachmentPreview, FailedAttachment, InvoiceId,
    Signature, Signatures, Timestamp, ViewRef,
};
use super::{AppError, Backend};

/// Goes at the start of each page. Each layer does its own part, and none does
/// it all:
///
/// - the engine leaves in the page of an imported stylesheet only what is known
///   to be harmless. It is the only thing that stops the requests that a browser
///   makes whatever the policy, as those of `<link rel="prerender">`;
/// - the sandbox of the frame runs no script, sends no form, and does not let the
///   page take the place of the application. It does not stop its requests, nor a
///   click with Ctrl on a link, which asks for a new window: the window refuses it;
/// - this policy, like that of the application, denies images, styles and frames
///   from an address. It is of use to the own views, where nothing asks for them,
///   if one day something did, and where the page is alone. The engine puts one
///   in the other pages by itself.
///
/// The links left are those to a point of the page itself. In the frame they
/// would take the interface in place of the invoice, because the address of the
/// page is that of the interface: they ask for a window instead, and get none.
const PROLOGUE: &str = "<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; \
     style-src 'unsafe-inline'; img-src data:; form-action 'none'; base-uri 'none'\">\
     <base target=\"_blank\">";

/// The largest attachment that the interface is given to show.
const MAX_SHOWN: u64 = 50 * 1024 * 1024;

/// How much of an attachment tells what it is.
const HEAD: usize = 18;

impl Backend {
    /// The page of an invoice, only to be shown in a frame without scripts. No
    /// lock is held during the transformation, which can take seconds.
    pub fn render_invoice(&self, id: &InvoiceId, view: &ViewRef) -> Result<String, AppError> {
        let view = self.view(view)?;
        let xml = self.xml(&id.hash)?;
        let page = render(&xml, Some(id.body), &view)?;
        Ok(with_prologue(&page))
    }

    /// The XML of an invoice file, read and checked against its hash. No lock
    /// is held while it is unwrapped.
    fn xml(&self, hash: &str) -> Result<Vec<u8>, AppError> {
        let source = self.session()?.source(hash)?;
        Ok(unwrap_file(&source.file_name, &source.bytes)?.xml)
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

    /// The files embedded in an invoice. Their names and contents come from
    /// the sender.
    pub fn attachments(&self, id: &InvoiceId) -> Result<Vec<Attachment>, AppError> {
        let found = inspect_attachments(&self.xml(&id.hash)?, id.body, HEAD)?;
        Ok(found
            .into_iter()
            .map(|attachment| {
                let info = attachment.info;
                let format = info.format.map(|format| clean(&format));
                let mut name = clean(&info.name);
                if name.is_empty() {
                    name = safe_file_name("", format.as_deref(), info.index);
                }
                Attachment {
                    index: info.index,
                    name,
                    format,
                    size: info.size,
                    preview: match recognised(&attachment.head) {
                        Some("application/pdf") => AttachmentPreview::Pdf,
                        Some(_) => AttachmentPreview::Image,
                        None => AttachmentPreview::None,
                    },
                }
            })
            .collect())
    }

    /// The content of one attachment, to be shown.
    pub fn attachment_data(&self, id: &InvoiceId, index: u32) -> Result<AttachmentData, AppError> {
        let xml = self.xml(&id.hash)?;
        let attachment = read_attachment_within(&xml, id.body, index, MAX_SHOWN)?;
        Ok(AttachmentData {
            name: attachment.file_name,
            mime: recognised(&attachment.bytes).unwrap_or("application/octet-stream"),
            bytes: attachment.bytes,
        })
    }

    /// Writes new files in `folder`, which the user chose: all the attachments
    /// or those of `indexes`, as they are stored in the invoice.
    pub fn export_attachments(
        &self,
        id: &InvoiceId,
        indexes: Option<&[u32]>,
        folder: &str,
    ) -> Result<AttachmentExport, AppError> {
        let folder = Path::new(folder);
        if !folder.is_absolute() || !folder.is_dir() {
            return Err(AppError::new("cartella", "La cartella scelta non c'è più."));
        }
        let xml = self.xml(&id.hash)?;
        let stored = stored_attachments(&xml, id.body)?;
        let listed = inspect_attachments(&xml, id.body, 0)?;

        let mut report = AttachmentExport {
            written: Vec::new(),
            failed: Vec::new(),
        };
        let wanted = |index: u32| indexes.is_none_or(|wanted| wanted.contains(&index));
        for ((attachment, listed), index) in stored.into_iter().zip(&listed).zip(0..) {
            if !wanted(index) {
                continue;
            }
            let written = match attachment {
                Ok(attachment) => write_new_file(folder, &attachment.file_name, &attachment.bytes)
                    .map_err(|_| "Impossibile scrivere il file."),
                Err(_) => Err("Il contenuto dell'allegato non è leggibile."),
            };
            match written {
                Ok(path) => report.written.push(path.to_string_lossy().into_owned()),
                Err(message) => report.failed.push(FailedAttachment {
                    index,
                    name: clean(&listed.info.name),
                    message: message.into(),
                }),
            }
        }
        let missing = indexes.unwrap_or_default().iter();
        for &index in missing.filter(|&&index| index as usize >= listed.len()) {
            report.failed.push(FailedAttachment {
                index,
                name: String::new(),
                message: "L'allegato non esiste.".into(),
            });
        }
        Ok(report)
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

/// The type of what can be shown, told by its first bytes: the name and the
/// declared format are the sender's claim.
fn recognised(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"%PDF") {
        Some("application/pdf")
    } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        Some("image/jpeg")
    // Two letters would be little: the reserved bytes of its header are zero.
    } else if bytes.starts_with(b"BM") && bytes.len() >= HEAD && bytes[6..10] == [0; 4] {
        Some("image/bmp")
    } else {
        None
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
