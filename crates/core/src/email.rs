//! `.eml` messages → the attached files that may be invoices. Names and
//! contents come from the sender and are treated as hostile: nothing here
//! touches the disk. What is found, and the limits, are shared with `.msg`.

use std::collections::HashMap;
use std::collections::hash_map::Entry;

use mail_parser::{MessageParser, MessagePart, MessageRef, PartFlags};
use sha2::{Digest, Sha256};

use crate::attachments::safe_file_name;
use crate::msg::COMPOUND_FILE;

/// Maximum number of messages one inside the other, the outermost included.
pub(crate) const MAX_MESSAGES_DEEP: usize = 5;
/// Maximum number of MIME parts, those of the attached messages included.
const MAX_PARTS: usize = 1000;
/// Largest total of what is decoded. The message of [`EmailError::TooLarge`]
/// states it.
pub(crate) const MAX_DECODED: u64 = 200 * 1024 * 1024;

/// The name a PEC envelope gives to the message it carries.
pub(crate) const PEC_MESSAGE: &str = "postacert.eml";
/// The header that marks a PEC envelope.
const PEC_HEADER: &str = "X-Trasporto";

/// An attached file that may be an invoice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmailFile {
    /// Safe to use as the name of a new file.
    pub name: String,
    pub bytes: Vec<u8>,
    /// Found inside a PEC envelope (`postacert.eml`).
    pub from_pec: bool,
}

/// Why a message could not be read; the messages are user-facing and never
/// carry content of the message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum EmailError {
    #[error("Il messaggio di posta è danneggiato o non leggibile.")]
    Malformed,
    #[error("Il messaggio contiene troppi livelli annidati.")]
    TooDeep,
    #[error("Il messaggio contiene troppe parti.")]
    TooManyParts,
    #[error("Gli allegati del messaggio sono troppo grandi: il massimo è 200 MB.")]
    TooLarge,
}

/// Whether a file name is that of a possible invoice.
pub(crate) fn is_candidate_name(name: &str) -> bool {
    has_extension(name, &["xml", "p7m", "tsd"])
}

/// Whether a file name has the form that the SdI wants for an invoice:
/// `^[A-Za-z]{2}[A-Za-z0-9]{2,28}_[A-Za-z0-9]{1,5}\.(xml|xml\.p7m)$`, with the
/// extension in any case.
pub(crate) fn is_sdi_invoice_name(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    let stem = name.strip_suffix(".p7m").unwrap_or(&name);
    let Some((sender, number)) = stem
        .strip_suffix(".xml")
        .and_then(|stem| stem.split_once('_'))
    else {
        return false;
    };
    let alphanumeric = |text: &str| text.bytes().all(|b| b.is_ascii_alphanumeric());
    alphanumeric(sender)
        && alphanumeric(number)
        && (4..=30).contains(&sender.len())
        && sender.bytes().take(2).all(|b| b.is_ascii_alphabetic())
        && (1..=5).contains(&number.len())
}

/// Whether a file name is that of the metadata with which the SdI delivers the
/// invoice file named `invoice`: its name without the extension, then
/// `_MT_<1-3 characters>.xml`, in any case.
pub(crate) fn is_sdi_metadata_name(name: &str, invoice: &str) -> bool {
    if !is_sdi_invoice_name(invoice) {
        return false;
    }
    let (name, invoice) = (name.to_ascii_lowercase(), invoice.to_ascii_lowercase());
    // The rest has no dots.
    let stem = invoice.split('.').next().unwrap_or_default();
    name.strip_prefix(stem)
        .and_then(|rest| rest.strip_prefix("_mt_"))
        .and_then(|rest| rest.strip_suffix(".xml"))
        .is_some_and(|number| {
            (1..=3).contains(&number.len()) && number.bytes().all(|b| b.is_ascii_alphanumeric())
        })
}

pub(crate) fn has_extension(name: &str, wanted: &[&str]) -> bool {
    name.rsplit_once('.')
        .is_some_and(|(_, found)| wanted.iter().any(|w| found.eq_ignore_ascii_case(w)))
}

/// All the candidates of an RFC 5322 message, also inside the attached
/// messages, in the order in which they appear; the same bytes only once.
///
/// Whether a candidate is an invoice is for the caller to tell, with
/// [`crate::unwrap_file`] and [`crate::parse_summaries`]. The caller reads the
/// message with [`crate::read_invoice_file`], which bounds its size.
pub fn eml_files(bytes: &[u8]) -> Result<Vec<EmailFile>, EmailError> {
    eml_files_within(bytes, MAX_DECODED)
}

/// [`eml_files`] with the limit on what is decoded given, for the tests.
#[doc(hidden)]
pub fn eml_files_within(bytes: &[u8], limit: u64) -> Result<Vec<EmailFile>, EmailError> {
    let mut reader = Reader::new(limit);
    if !reader.message(bytes, 1, false)? {
        return Err(EmailError::Malformed);
    }
    Ok(reader.files)
}

/// What has been found in a message, and how much of the limits it has used.
pub(crate) struct Reader {
    pub(crate) files: Vec<EmailFile>,
    /// Where in `files` each content is, by its hash.
    found: HashMap<[u8; 32], usize>,
    parts: usize,
    /// What may still be decoded.
    pub(crate) left: u64,
}

impl Reader {
    /// `limit` is the largest total of what may be decoded.
    pub(crate) fn new(limit: u64) -> Self {
        Reader {
            files: Vec::new(),
            found: HashMap::new(),
            parts: 0,
            left: limit,
        }
    }

    pub(crate) fn count_parts(&mut self, parts: usize) -> Result<(), EmailError> {
        self.parts += parts;
        if self.parts > MAX_PARTS {
            return Err(EmailError::TooManyParts);
        }
        Ok(())
    }

    /// Takes `len` bytes off what may still be decoded.
    pub(crate) fn charge(&mut self, len: u64) -> Result<(), EmailError> {
        self.left = self.left.checked_sub(len).ok_or(EmailError::TooLarge)?;
        Ok(())
    }

    /// Reads an `.eml` message `depth` messages down; `false` if it is not one.
    pub(crate) fn message(
        &mut self,
        bytes: &[u8],
        depth: usize,
        from_pec: bool,
    ) -> Result<bool, EmailError> {
        // Encoded attached messages are left to us, which count what they
        // decode to. The library opens the others, and recurses in neither.
        let parser = MessageParser::new()
            .max_parts(MAX_PARTS + 1)
            .max_encoded_nesting(0);
        let Some(message) = parser.parse(bytes) else {
            return Ok(false);
        };
        self.count_parts(message.parts().len())?;
        // With the parts within the limit, what was left closed is too deep.
        if message
            .parts()
            .any(|part| part.flags().contains(PartFlags::LIMIT_REACHED))
        {
            return Err(EmailError::TooDeep);
        }
        // Header fields past the limits of the library are skipped, and an
        // attachment named in one of them would be lost.
        if message
            .parts()
            .any(|part| part.flags().contains(PartFlags::HEADER_LIMIT))
        {
            return Err(EmailError::Malformed);
        }
        self.walk(message.root(), depth, from_pec)?;
        Ok(true)
    }

    fn walk(
        &mut self,
        message: MessageRef,
        depth: usize,
        from_pec: bool,
    ) -> Result<(), EmailError> {
        if depth > MAX_MESSAGES_DEEP {
            return Err(EmailError::TooDeep);
        }
        let envelope = message.headers().contains(PEC_HEADER);
        self.part(message.root_part(), depth, from_pec, envelope)
    }

    /// One part of a message; `envelope` tells whether that is a PEC envelope.
    /// The library bounds how deep parts go.
    fn part(
        &mut self,
        part: MessagePart,
        depth: usize,
        from_pec: bool,
        envelope: bool,
    ) -> Result<(), EmailError> {
        if part.is_multipart() {
            for child in part.children() {
                self.part(child, depth, from_pec, envelope)?;
            }
            return Ok(());
        }
        let name = part.attachment_name().unwrap_or_default();
        if is_candidate_name(name) {
            let bytes = self.decode(part)?;
            self.add(name, bytes, from_pec);
            return Ok(());
        }
        let from_pec = from_pec || envelope && name.eq_ignore_ascii_case(PEC_MESSAGE);
        if let Some(attached) = part.nested() {
            return self.walk(attached, depth + 1, from_pec);
        }
        let msg = has_extension(name, &["msg"]);
        let eml = has_extension(name, &["eml"])
            || part.is_content_type("message", "rfc822")
            || part.is_content_type("message", "global");
        if msg || eml {
            let bytes = self.decode(part)?;
            self.attached(&bytes, msg, eml, depth, from_pec)?;
        }
        Ok(())
    }

    /// Opens an attached file that is a message, `depth` messages down: a
    /// `.msg` by its name (`msg`) and how it begins, or an `.eml` (`eml`). One
    /// that cannot be read does not hide the rest.
    pub(crate) fn attached(
        &mut self,
        bytes: &[u8],
        msg: bool,
        eml: bool,
        depth: usize,
        from_pec: bool,
    ) -> Result<(), EmailError> {
        let compound = msg && bytes.starts_with(&COMPOUND_FILE);
        if !compound && !eml {
            return Ok(());
        }
        if depth >= MAX_MESSAGES_DEEP {
            return Err(EmailError::TooDeep);
        }
        if compound {
            self.compound(bytes, depth + 1, from_pec)?;
        } else {
            self.message(bytes, depth + 1, from_pec)?;
        }
        Ok(())
    }

    fn decode(&mut self, part: MessagePart) -> Result<Vec<u8>, EmailError> {
        self.charge(part.decoded_len() as u64)?;
        Ok(part.decoded().into_owned())
    }

    pub(crate) fn add(&mut self, name: &str, bytes: Vec<u8>, from_pec: bool) {
        match self.found.entry(Sha256::digest(&bytes).into()) {
            Entry::Occupied(at) => self.files[*at.get()].from_pec |= from_pec,
            Entry::Vacant(free) => {
                // The extension is given back to a name that is nothing else,
                // as `.xml`.
                let extension = name.rsplit_once('.').map(|(_, extension)| extension);
                let index = self.files.len();
                free.insert(index);
                self.files.push(EmailFile {
                    name: safe_file_name(name, extension, index as u32),
                    bytes,
                    from_pec,
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_public_limits() {
        assert_eq!(
            (MAX_MESSAGES_DEEP, MAX_PARTS, MAX_DECODED),
            (5, 1000, 200 * 1024 * 1024)
        );
    }

    #[test]
    fn candidate_names() {
        for name in ["a.xml", "A.XML", "a.xml.p7m", "a.P7M", "a.tsd", ".xml"] {
            assert!(is_candidate_name(name), "{name}");
        }
        for name in ["", "xml", "a.pdf", "a.xml.zip", "a.p7s", "a.eml"] {
            assert!(!is_candidate_name(name), "{name}");
        }
    }

    #[test]
    fn sdi_invoice_names() {
        let longest = format!("IT{}_00001.xml", "A".repeat(28));
        for name in [
            "IT01234567890_00001.xml",
            "it01234567890_0a1.XML.P7M",
            "IT01_1.xml.p7m",
            &longest,
        ] {
            assert!(is_sdi_invoice_name(name), "{name}");
        }
        let too_long = format!("IT{}_00001.xml", "A".repeat(29));
        for name in [
            "",
            "fattura.xml",
            "daticert.xml",
            "smime.p7m",
            "IT01234567890_00001_MT_001.xml",
            "IT01234567890_00001",
            "IT01234567890_00001.p7m",
            "IT01234567890_00001.xml.tsd",
            "IT01234567890_00001.xml.p7m.p7m",
            "IT01234567890_000001.xml",
            "IT01234567890_.xml",
            "IT0_00001.xml",
            "I101234567890_00001.xml",
            "IT0123456789à_00001.xml",
            "è01_1.xml",
            " IT01234567890_00001.xml",
            &too_long,
        ] {
            assert!(!is_sdi_invoice_name(name), "{name}");
        }
    }

    #[test]
    fn sdi_metadata_names() {
        let of = |name| is_sdi_metadata_name(name, "IT01234567890_0000a.xml.p7m");
        for name in [
            "IT01234567890_0000a_MT_001.xml",
            "IT01234567890_0000a_MT_1.xml",
            "it01234567890_0000A_mt_0a1.XML",
        ] {
            assert!(of(name), "{name}");
        }
        for name in [
            "",
            "IT01234567890_0000a.xml",
            "IT01234567890_0000b_MT_001.xml",
            "IT01234567890_0000a_RC_001.xml",
            "IT01234567890_0000a_MT_.xml",
            "IT01234567890_0000a_MT_0001.xml",
            "IT01234567890_0000a_MT_0-1.xml",
            "IT01234567890_0000a_MT_001.xml.p7m",
            "IT01234567890_0000a_MT_001",
            "xIT01234567890_0000a_MT_001.xml",
        ] {
            assert!(!of(name), "{name}");
        }
        assert!(is_sdi_metadata_name("IT01_1_MT_1.xml", "IT01_1.XML"));
        assert!(!is_sdi_metadata_name("fattura_MT_1.xml", "fattura.xml"));
    }
}
