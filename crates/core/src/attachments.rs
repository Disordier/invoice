//! Lists and extracts the files embedded in an invoice. Names and contents come
//! from the sender and are treated as hostile: nothing here touches the disk,
//! and names inside a ZIP are never used.

use std::io::{self, Cursor, Read, Write};

use roxmltree::Node;
use zip::{CompressionMethod, ZipArchive};

use crate::b64;
use crate::parse::{BODY, ParseError, child, children, format_of, parse_document, text_of};
use crate::text::decode;

/// Largest size a compressed attachment may expand to.
const MAX_DECOMPRESSED: u64 = 200 * 1024 * 1024;
/// Longest file name, in characters and in the bytes file systems accept.
const MAX_NAME_CHARS: usize = 150;
const MAX_NAME_BYTES: usize = 255;

const BAD_BASE64: &str = "codifica base64 non valida";
const BAD_ZIP: &str = "archivio ZIP danneggiato o non supportato";
const TOO_LARGE: &str = "il contenuto decompresso supera i 200 MB";

/// An entry of `Allegati`, described without expanding it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttachmentInfo {
    /// Zero-based position within the body.
    pub index: u32,
    /// `NomeAttachment` as written by the sender: not safe as a file name.
    pub name: String,
    pub format: Option<String>,
    pub compression: Option<String>,
    /// Length of the decoded data, still compressed if it was; 0 when the
    /// base64 is broken.
    pub size: u64,
}

/// An extracted attachment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attachment {
    /// Safe to use as the name of a new file.
    pub file_name: String,
    pub bytes: Vec<u8>,
}

/// Why an attachment could not be listed or extracted.
#[derive(Debug, thiserror::Error)]
pub enum AttachmentError {
    /// No such body, or no such attachment in it.
    #[error("allegato non trovato")]
    NotFound,
    #[error("allegato non leggibile: {0}")]
    Decode(String),
    /// Larger than what the caller accepts.
    #[error("l'allegato è troppo grande")]
    TooLarge,
    #[error(transparent)]
    Parse(#[from] ParseError),
}

/// Lists the attachments of one body, both indexes being zero-based.
pub fn list_attachments(
    xml: &[u8],
    body_index: u32,
) -> Result<Vec<AttachmentInfo>, AttachmentError> {
    with_attachments(xml, body_index, |nodes| {
        Ok(nodes
            .iter()
            .zip(0..)
            .map(|(&node, index)| {
                let size = data(node).map_or(0, |bytes| bytes.len() as u64);
                info(node, index, size)
            })
            .collect())
    })
}

/// What [`read_attachment`] would give for an attachment, without holding it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InspectedAttachment {
    /// Zero-based position within the body.
    pub index: u32,
    /// Safe to use as the name of a new file.
    pub file_name: String,
    /// As declared by the sender, unless it is not that of the content.
    pub format: Option<String>,
    /// Length of the content; 0 if it cannot be read.
    pub size: u64,
    /// The first bytes of the content; empty if it cannot be read.
    pub head: Vec<u8>,
}

/// Tells of each attachment of a body what [`read_attachment`] would give, with
/// the first `head_len` bytes of it, to see what it holds. A ZIP is expanded to
/// count its content, which is not kept.
pub fn inspect_attachments(
    xml: &[u8],
    body_index: u32,
    head_len: usize,
) -> Result<Vec<InspectedAttachment>, AttachmentError> {
    inspect_with_limit(xml, body_index, head_len, MAX_DECOMPRESSED)
}

fn inspect_with_limit(
    xml: &[u8],
    body_index: u32,
    head_len: usize,
    limit: u64,
) -> Result<Vec<InspectedAttachment>, AttachmentError> {
    with_attachments(xml, body_index, |nodes| {
        Ok(nodes
            .iter()
            .zip(0..)
            .map(|(&node, index)| inspect(node, index, head_len, limit))
            .collect())
    })
}

fn inspect(node: Node, index: u32, head_len: usize, limit: u64) -> InspectedAttachment {
    let name = field(node, "NomeAttachment").unwrap_or_default();
    let mut format = field(node, "FormatoAttachment");
    let mut file_name = safe_file_name(&name, format.as_deref(), index);
    let mut content = Head {
        first: Vec::new(),
        wanted: head_len,
    };
    let mut size = 0;
    if let Ok(bytes) = data(node) {
        // What a file that is handed over as it is holds.
        let mut as_it_is = false;
        if !zipped(node) {
            as_it_is = true;
        } else {
            match single_file(&bytes, limit, &mut content) {
                Ok(Some(expanded)) => {
                    size = expanded;
                    file_name = expanded_name(&name, format.as_deref(), index);
                    format = format.filter(|format| !format.eq_ignore_ascii_case("zip"));
                }
                Ok(None) => {
                    as_it_is = true;
                    file_name = with_zip_extension(file_name);
                    format = Some("ZIP".into());
                }
                Err(_) => content.first.clear(),
            }
        }
        if as_it_is {
            content.first = bytes[..bytes.len().min(head_len)].to_vec();
            size = bytes.len() as u64;
        }
    }
    InspectedAttachment {
        index,
        file_name,
        format,
        size,
        head: content.first,
    }
}

/// Keeps the first bytes of what is written to it.
struct Head {
    first: Vec<u8>,
    wanted: usize,
}

impl Write for Head {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let room = self.wanted - self.first.len();
        self.first
            .extend_from_slice(&bytes[..bytes.len().min(room)]);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Like [`read_attachment`], refusing what is larger than `limit` bytes before
/// taking it out.
pub fn read_attachment_within(
    xml: &[u8],
    body_index: u32,
    index: u32,
    limit: u64,
) -> Result<Attachment, AttachmentError> {
    with_attachments(xml, body_index, |nodes| {
        let &node = nodes.get(index as usize).ok_or(AttachmentError::NotFound)?;
        if decoded_len(node) > limit {
            return Err(AttachmentError::TooLarge);
        }
        extract(node, index, limit).map_err(|error| match error {
            AttachmentError::Decode(reason) if reason == TOO_LARGE => AttachmentError::TooLarge,
            other => other,
        })
    })
}

/// The length of the data of a valid base64, without decoding it.
fn decoded_len(node: Node) -> u64 {
    let encoded = field(node, "Attachment").unwrap_or_default();
    let digits = encoded
        .bytes()
        .filter(|b| !b.is_ascii_whitespace() && *b != b'=')
        .count();
    digits as u64 * 3 / 4
}

/// Extracts one attachment, expanding it if it is a ZIP holding a single file.
pub fn read_attachment(
    xml: &[u8],
    body_index: u32,
    index: u32,
) -> Result<Attachment, AttachmentError> {
    read_with_limit(xml, body_index, index, MAX_DECOMPRESSED)
}

fn read_with_limit(
    xml: &[u8],
    body_index: u32,
    index: u32,
    limit: u64,
) -> Result<Attachment, AttachmentError> {
    with_attachments(xml, body_index, |nodes| {
        let &node = nodes.get(index as usize).ok_or(AttachmentError::NotFound)?;
        extract(node, index, limit)
    })
}

fn extract(node: Node, index: u32, limit: u64) -> Result<Attachment, AttachmentError> {
    let name = field(node, "NomeAttachment").unwrap_or_default();
    let format = field(node, "FormatoAttachment");
    let format = format.as_deref();
    let file_name = safe_file_name(&name, format, index);
    let bytes = data(node)?;

    if !zipped(node) {
        return Ok(Attachment { file_name, bytes });
    }
    let mut content = Vec::new();
    Ok(match single_file(&bytes, limit, &mut content)? {
        Some(_) => Attachment {
            file_name: expanded_name(&name, format, index),
            bytes: content,
        },
        None => Attachment {
            file_name: with_zip_extension(file_name),
            bytes,
        },
    })
}

fn with_attachments<T>(
    xml: &[u8],
    body_index: u32,
    read: impl FnOnce(&[Node]) -> Result<T, AttachmentError>,
) -> Result<T, AttachmentError> {
    let text = decode(xml)?;
    let doc = parse_document(&text)?;
    format_of(&doc)?;
    let body = children(doc.root_element(), BODY)
        .nth(body_index as usize)
        .ok_or(AttachmentError::NotFound)?;
    let nodes: Vec<_> = children(body, "Allegati").collect();
    read(&nodes)
}

fn info(node: Node, index: u32, size: u64) -> AttachmentInfo {
    AttachmentInfo {
        index,
        name: field(node, "NomeAttachment").unwrap_or_default(),
        format: field(node, "FormatoAttachment"),
        compression: field(node, "AlgoritmoCompressione"),
        size,
    }
}

fn zipped(node: Node) -> bool {
    field(node, "AlgoritmoCompressione")
        .is_some_and(|algorithm| algorithm.eq_ignore_ascii_case("ZIP"))
}

fn field(node: Node, name: &'static str) -> Option<String> {
    text_of(child(node, name))
}

/// The decoded `Attachment` element.
fn data(node: Node) -> Result<Vec<u8>, AttachmentError> {
    let broken = || AttachmentError::Decode(BAD_BASE64.into());
    let encoded = field(node, "Attachment").ok_or_else(broken)?;
    b64::decode(encoded.as_bytes()).ok_or_else(broken)
}

/// Writes to `out` the content of the only file in the ZIP and returns its
/// length, or `None` if the ZIP holds several. Every file must be readable,
/// even when the ZIP is handed over as it is.
fn single_file(
    zip: &[u8],
    limit: u64,
    out: &mut impl Write,
) -> Result<Option<u64>, AttachmentError> {
    let broken = || AttachmentError::Decode(BAD_ZIP.into());
    let mut archive = ZipArchive::new(Cursor::new(zip)).map_err(|_| broken())?;

    let files = files_of(&mut archive)?;

    let first = *files.first().ok_or_else(broken)?;
    if files.len() > 1 {
        return Ok(None);
    }
    // The size in the header is the sender's claim: count what comes out.
    let mut entry = archive
        .by_index(first)
        .map_err(|_| broken())?
        .take(limit + 1);
    let length = io::copy(&mut entry, out).map_err(|_| broken())?;
    if length > limit {
        return Err(AttachmentError::Decode(TOO_LARGE.into()));
    }
    Ok(Some(length))
}

/// The files of a ZIP, which must all be readable.
fn files_of(archive: &mut ZipArchive<Cursor<&[u8]>>) -> Result<Vec<usize>, AttachmentError> {
    let broken = || AttachmentError::Decode(BAD_ZIP.into());
    let mut files = Vec::new();
    for i in 0..archive.len() {
        let entry = archive.by_index_raw(i).map_err(|_| broken())?;
        if !entry.is_file() {
            continue;
        }
        let supported = matches!(
            entry.compression(),
            CompressionMethod::Stored | CompressionMethod::Deflated
        );
        if entry.encrypted() || !supported {
            return Err(broken());
        }
        files.push(i);
    }
    Ok(files)
}

/// Turns the sender's name into one that is safe for a new file on Windows,
/// Linux and macOS. `format` supplies a missing extension.
pub fn safe_file_name(name: &str, format: Option<&str>, index: u32) -> String {
    let mut clean: String = name.chars().filter(|&c| !is_forbidden(c)).collect();
    while clean.contains("..") {
        clean = clean.replace("..", "");
    }
    let extension: String = format
        .unwrap_or_default()
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .take(10)
        .collect::<String>()
        .to_ascii_lowercase();
    let finish = |name: &str| {
        let mut name = name.to_string();
        if extension_at(&name).is_none() && !extension.is_empty() {
            name = format!("{name}.{extension}");
        }
        let capped = cap(&name);
        if is_device_name(&capped) {
            cap(&format!("_{capped}"))
        } else {
            capped
        }
    };

    let named = finish(trim_name(&clean));
    // Checked last, so that no earlier step can leave an empty name or a bare
    // extension.
    if named.is_empty() || named.starts_with('.') {
        finish(&format!("allegato_{index}"))
    } else {
        named
    }
}

/// The name of a file taken out of a ZIP, which must not claim to be one.
fn expanded_name(name: &str, format: Option<&str>, index: u32) -> String {
    let mut plain = safe_file_name(name, None, index);
    while let Some(stem) = without_zip_extension(&plain) {
        plain = safe_file_name(stem, None, index);
    }
    let named = safe_file_name(&plain, format, index);
    // `FormatoAttachment` may itself say ZIP.
    if without_zip_extension(&named).is_some() {
        plain
    } else {
        named
    }
}

fn without_zip_extension(name: &str) -> Option<&str> {
    let (stem, extension) = name.split_at(extension_at(name)?);
    extension.eq_ignore_ascii_case(".zip").then_some(stem)
}

/// Separators, characters Windows refuses, control characters and the
/// bidirectional controls that can disguise an extension.
fn is_forbidden(c: char) -> bool {
    is_control_or_bidi(c) || matches!(c, '/' | '\\' | '<' | '>' | ':' | '"' | '|' | '?' | '*')
}

/// Whether a character changes how the text around it is shown instead of being
/// shown itself: the Unicode control characters (C0, DEL, C1) and the
/// bidirectional marks, embeddings, overrides and isolates. Text written by
/// others must have them removed or replaced before it is displayed.
pub fn is_control_or_bidi(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{61c}'
                | '\u{200e}'
                | '\u{200f}'
                | '\u{202a}'..='\u{202e}'
                | '\u{2066}'..='\u{2069}'
        )
}

/// Windows silently drops trailing dots and spaces; a leading dot would hide
/// the file.
fn trim_name(name: &str) -> &str {
    name.trim_matches(|c: char| c == '.' || c.is_whitespace())
}

/// Position of the dot that starts the extension, if the name has one.
pub(crate) fn extension_at(name: &str) -> Option<usize> {
    let (stem, extension) = name.rsplit_once('.')?;
    let plausible = (1..=10).contains(&extension.chars().count())
        && extension.chars().all(char::is_alphanumeric);
    (!stem.is_empty() && plausible).then_some(stem.len())
}

/// Shortens the stem of a name that is too long, keeping the extension.
fn cap(name: &str) -> String {
    let (stem, extension) = name.split_at(extension_at(name).unwrap_or(name.len()));
    fit(stem, extension)
}

/// `stem` followed by `tail`, shortening the stem as needed for the whole to be
/// a name that file systems accept.
pub(crate) fn fit(stem: &str, tail: &str) -> String {
    let whole = format!("{stem}{tail}");
    if whole.chars().count() <= MAX_NAME_CHARS && whole.len() <= MAX_NAME_BYTES {
        return whole;
    }
    let room = MAX_NAME_CHARS.saturating_sub(tail.chars().count());
    let end = stem
        .char_indices()
        .map(|(at, c)| at + c.len_utf8())
        .take(room)
        .take_while(|&end| end + tail.len() <= MAX_NAME_BYTES)
        .last()
        .unwrap_or(0);
    format!("{}{tail}", trim_name(&stem[..end]))
}

/// Windows reserves these names whatever the extension.
fn is_device_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default();
    let stem = stem.trim_end().to_ascii_uppercase();
    if matches!(stem.as_str(), "CONIN$" | "CONOUT$") {
        return true;
    }
    match stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"))
    {
        // The superscript digits count as digits.
        Some(port) => matches!(
            port,
            "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
        ),
        None => matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL"),
    }
}

fn with_zip_extension(name: String) -> String {
    if without_zip_extension(&name).is_some() {
        return name;
    }
    let stem = &name[..extension_at(&name).unwrap_or(name.len())];
    cap(&format!("{stem}.zip"))
}

#[cfg(test)]
mod tests {
    use std::io::{Cursor, Write};

    use base64::Engine;
    use base64::engine::general_purpose::STANDARD;
    use zip::write::SimpleFileOptions;
    use zip::{CompressionMethod, ZipWriter};

    use super::*;

    /// A zip holding `length` zero bytes, wrapped in an invoice.
    fn zeros(length: usize, declared: Option<u32>) -> Vec<u8> {
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        writer.start_file("zeri", options).unwrap();
        writer.write_all(&vec![0; length]).unwrap();
        let mut zip = writer.finish().unwrap().into_inner();
        if let Some(declared) = declared {
            for i in 0..zip.len() - 4 {
                let at = match &zip[i..i + 4] {
                    b"PK\x03\x04" => i + 22,
                    b"PK\x01\x02" => i + 24,
                    _ => continue,
                };
                zip[at..at + 4].copy_from_slice(&declared.to_le_bytes());
            }
        }
        format!(
            "<FatturaElettronica><FatturaElettronicaBody><Allegati>\
             <NomeAttachment>zeri</NomeAttachment>\
             <AlgoritmoCompressione>ZIP</AlgoritmoCompressione>\
             <Attachment>{}</Attachment>\
             </Allegati></FatturaElettronicaBody></FatturaElettronica>",
            STANDARD.encode(zip)
        )
        .into_bytes()
    }

    fn too_large(result: Result<Attachment, AttachmentError>) -> bool {
        matches!(result, Err(AttachmentError::Decode(reason)) if reason == TOO_LARGE)
    }

    #[test]
    fn the_public_limit_is_200_mb() {
        assert_eq!(MAX_DECOMPRESSED, 200 * 1024 * 1024);
    }

    #[test]
    fn expands_up_to_the_limit_and_not_beyond() {
        let xml = zeros(1000, None);
        assert_eq!(read_with_limit(&xml, 0, 0, 1000).unwrap().bytes.len(), 1000);
        assert!(too_large(read_with_limit(&xml, 0, 0, 999)));
    }

    #[test]
    fn inspects_up_to_the_limit_and_not_beyond() {
        let xml = zeros(1000, None);
        let size = |limit| {
            inspect_with_limit(&xml, 0, 4, limit)
                .unwrap()
                .remove(0)
                .size
        };
        assert_eq!(size(1000), 1000);
        assert_eq!(size(999), 0);
    }

    #[test]
    fn stops_a_bomb_while_inflating() {
        let xml = zeros(8 * 1024 * 1024, None);
        assert!(xml.len() < 100 * 1024);
        assert!(too_large(read_with_limit(&xml, 0, 0, 1024)));
    }

    #[test]
    fn never_trusts_the_declared_size() {
        // Understated: refused, nothing is handed over.
        assert!(matches!(
            read_with_limit(&zeros(100_000, Some(10)), 0, 0, 1024),
            Err(AttachmentError::Decode(_))
        ));
        // Overstated: content within the limit is not refused for its header.
        let xml = zeros(10, Some(u32::MAX - 1));
        assert_eq!(read_with_limit(&xml, 0, 0, 1024).unwrap().bytes.len(), 10);
    }
}
