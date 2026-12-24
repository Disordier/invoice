//! `.msg` messages of Outlook (MS-OXMSG) → the attached files that may be
//! invoices. Only the attachments are read out of the compound file. As for
//! `.eml`, names and contents are treated as hostile: nothing here touches the
//! disk.

use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};

use cfb::CompoundFile;
use encoding_rs::WINDOWS_1252;

use crate::email::{
    EmailError, EmailFile, MAX_DECODED, MAX_MESSAGES_DEEP, PEC_MESSAGE, Reader, eml_files,
    has_extension, is_candidate_name,
};

/// How a compound file begins.
pub(crate) const COMPOUND_FILE: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
/// What the name of the storage of each attachment begins with.
const ATTACHMENT: &str = "__attach_version1.0_#";
/// The bytes of an attached file.
const DATA: &str = "__substg1.0_37010102";
/// The storage of an attachment that is a message.
const EMBEDDED: &str = "__substg1.0_3701000D";
/// The streams that may name an attachment, the preferred first: long then
/// short name, each in UTF-16 then in 8 bits.
const NAMES: [(&str, bool); 4] = [
    ("__substg1.0_3707001F", true),
    ("__substg1.0_3707001E", false),
    ("__substg1.0_3704001F", true),
    ("__substg1.0_3704001E", false),
];
/// Longest stream of a name; far beyond any file name.
const MAX_NAME: u64 = 64 * 1024;

/// [`eml_files`] for a message of Outlook (a compound file, MS-OXMSG), with
/// the same limits, which hold also across the `.eml` messages attached to it.
pub fn msg_files(bytes: &[u8]) -> Result<Vec<EmailFile>, EmailError> {
    msg_files_within(bytes, MAX_DECODED)
}

/// [`msg_files`] with the limit on what is decoded given, for the tests.
#[doc(hidden)]
pub fn msg_files_within(bytes: &[u8], limit: u64) -> Result<Vec<EmailFile>, EmailError> {
    let mut reader = Reader::new(limit);
    if !reader.compound(bytes, 1, false)? {
        return Err(EmailError::Malformed);
    }
    Ok(reader.files)
}

/// The candidates of a message, `.msg` or `.eml`, told apart by how it begins.
pub fn email_files(bytes: &[u8]) -> Result<Vec<EmailFile>, EmailError> {
    if bytes.starts_with(&COMPOUND_FILE) {
        msg_files(bytes)
    } else {
        eml_files(bytes)
    }
}

impl Reader {
    /// Reads a `.msg` message `depth` messages down; `false` if it is not a
    /// compound file that can be opened.
    pub(crate) fn compound(
        &mut self,
        bytes: &[u8],
        depth: usize,
        from_pec: bool,
    ) -> Result<bool, EmailError> {
        let Ok(compound) = CompoundFile::open(Cursor::new(bytes)) else {
            return Ok(false);
        };
        let mut message = Message {
            compound,
            len: bytes.len() as u64,
            reader: self,
        };
        message.walk(Path::new("/"), depth, from_pec)?;
        Ok(true)
    }
}

struct Message<'a> {
    compound: CompoundFile<Cursor<&'a [u8]>>,
    /// Size of the file: no stream in it can be longer.
    len: u64,
    reader: &'a mut Reader,
}

impl Message<'_> {
    /// Reads the message in `storage`, `depth` messages down.
    fn walk(&mut self, storage: &Path, depth: usize, from_pec: bool) -> Result<(), EmailError> {
        if depth > MAX_MESSAGES_DEEP {
            return Err(EmailError::TooDeep);
        }
        let mut attachments = Vec::new();
        for entry in self
            .compound
            .read_storage(storage)
            .map_err(|_| EmailError::Malformed)?
        {
            if entry.is_storage() && entry.name().starts_with(ATTACHMENT) {
                self.reader.count_parts(1)?;
                attachments.push(storage.join(entry.name()));
            }
        }
        for attachment in attachments {
            self.attachment(&attachment, depth, from_pec)?;
        }
        Ok(())
    }

    fn attachment(&mut self, at: &Path, depth: usize, from_pec: bool) -> Result<(), EmailError> {
        let name = self.name(at)?;
        let from_pec_inside = from_pec || name.eq_ignore_ascii_case(PEC_MESSAGE);
        let embedded = at.join(EMBEDDED);
        if self.compound.is_storage(&embedded) {
            return self.walk(&embedded, depth + 1, from_pec_inside);
        }
        let data = at.join(DATA);
        if !self.compound.is_stream(&data) {
            return Ok(());
        }
        if is_candidate_name(&name) {
            let bytes = self.decode(data)?;
            self.reader.add(&name, bytes, from_pec);
            return Ok(());
        }
        let msg = has_extension(&name, &["msg"]);
        let eml = has_extension(&name, &["eml"]);
        if msg || eml {
            let bytes = self.decode(data)?;
            self.reader
                .attached(&bytes, msg, eml, depth, from_pec_inside)?;
        }
        Ok(())
    }

    /// The name of the attachment in `at`, empty if it has none.
    fn name(&mut self, at: &Path) -> Result<String, EmailError> {
        for (stream, wide) in NAMES {
            let path = at.join(stream);
            if !self.compound.is_stream(&path) {
                continue;
            }
            let bytes = self.stream(path, MAX_NAME, EmailError::Malformed)?;
            let name = if wide {
                let units: Vec<u16> = bytes
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|pair| u16::from_le_bytes(*pair))
                    .collect();
                String::from_utf16_lossy(&units)
            } else {
                // The code page is not told: UTF-8 if it is that, else the
                // one of western Europe.
                match std::str::from_utf8(&bytes) {
                    Ok(name) => name.to_owned(),
                    Err(_) => WINDOWS_1252.decode_without_bom_handling(&bytes).0.into(),
                }
            };
            let name = name.trim_end_matches('\0');
            if !name.is_empty() {
                return Ok(name.to_owned());
            }
        }
        Ok(String::new())
    }

    fn decode(&mut self, path: PathBuf) -> Result<Vec<u8>, EmailError> {
        let bytes = self.stream(path, self.reader.left, EmailError::TooLarge)?;
        self.reader.charge(bytes.len() as u64)?;
        Ok(bytes)
    }

    /// The whole stream at `path`, if its declared length is at most `max`.
    fn stream(
        &mut self,
        path: PathBuf,
        max: u64,
        too_long: EmailError,
    ) -> Result<Vec<u8>, EmailError> {
        let stream = self
            .compound
            .open_stream(path)
            .map_err(|_| EmailError::Malformed)?;
        let len = stream.len();
        if len > self.len {
            return Err(EmailError::Malformed);
        }
        if len > max {
            return Err(too_long);
        }
        // Grown as it is read: what is declared may not be there.
        let mut bytes = Vec::new();
        stream
            .take(len)
            .read_to_end(&mut bytes)
            .map_err(|_| EmailError::Malformed)?;
        if bytes.len() as u64 != len {
            return Err(EmailError::Malformed);
        }
        Ok(bytes)
    }
}
