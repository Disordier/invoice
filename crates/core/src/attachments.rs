//! Lists and extracts the files embedded in an invoice. Names and contents come
//! from the sender and are treated as hostile: nothing here touches the disk,
//! and names inside a ZIP are never used.

use std::io::{self, Cursor, Read};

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

/// Why the content of an attachment cannot be told.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unavailable {
    /// Neither base64 nor, if it says to be one, a ZIP that can be expanded.
    Broken,
    /// It expands beyond the limit of [`read_attachment`].
    TooLarge,
}

/// What [`read_attachment`] would give for an attachment, without holding it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InspectedAttachment<T> {
    /// Zero-based position within the body.
    pub index: u32,
    /// Safe to use as the name of a new file.
    pub file_name: String,
    /// As declared by the sender, unless it is not that of the content.
    pub format: Option<String>,
    /// Length of the content.
    pub size: Result<u64, Unavailable>,
    /// What the caller saw in the content; `None` if it cannot be read.
    pub seen: Option<T>,
}

/// Tells of each attachment of a body what [`read_attachment`] would give.
/// `look` is given each content to read, as much of it as it needs: a ZIP is
/// expanded as it is read, and nothing of it is kept.
pub fn inspect_attachments<T>(
    xml: &[u8],
    body_index: u32,
    look: impl FnMut(&mut dyn Read) -> T,
) -> Result<Vec<InspectedAttachment<T>>, AttachmentError> {
    inspect_with_limit(xml, body_index, MAX_DECOMPRESSED, look)
}

fn inspect_with_limit<T>(
    xml: &[u8],
    body_index: u32,
    limit: u64,
    mut look: impl FnMut(&mut dyn Read) -> T,
) -> Result<Vec<InspectedAttachment<T>>, AttachmentError> {
    with_attachments(xml, body_index, |nodes| {
        Ok(nodes
            .iter()
            .zip(0..)
            .map(|(&node, index)| inspect(node, index, limit, &mut look))
            .collect())
    })
}

fn inspect<T>(
    node: Node,
    index: u32,
    limit: u64,
    look: &mut impl FnMut(&mut dyn Read) -> T,
) -> InspectedAttachment<T> {
    let name = field(node, "NomeAttachment").unwrap_or_default();
    let format = field(node, "FormatoAttachment");
    let mut found = InspectedAttachment {
        index,
        file_name: safe_file_name(&name, format.as_deref(), index),
        format,
        size: Err(Unavailable::Broken),
        seen: None,
    };
    let Ok(bytes) = data(node) else {
        return found;
    };
    if zipped(node) {
        match with_single_file(&bytes, limit, &mut *look) {
            Ok(Some((seen, length))) => {
                found.file_name = expanded_name(&name, found.format.as_deref(), index);
                found.format = found.format.filter(|f| !f.eq_ignore_ascii_case("zip"));
                found.size = Ok(length);
                found.seen = Some(seen);
                return found;
            }
            // Several files: it is handed over as it is.
            Ok(None) => {
                found.file_name = with_zip_extension(found.file_name);
                found.format = Some("ZIP".into());
            }
            Err(AttachmentError::Decode(reason)) if reason == TOO_LARGE => {
                found.size = Err(Unavailable::TooLarge);
                return found;
            }
            Err(_) => return found,
        }
    }
    found.size = Ok(bytes.len() as u64);
    found.seen = Some(look(&mut bytes.as_slice()));
    found
}

/// Extracts the wanted attachments of a body one after the other, reading the
/// invoice once, and returns how many it has. One that cannot be extracted comes
/// with the name under which it is inspected, and does not stop the others.
pub fn each_attachment(
    xml: &[u8],
    body_index: u32,
    wanted: impl Fn(u32) -> bool,
    mut each: impl FnMut(u32, Result<Attachment, (String, AttachmentError)>),
) -> Result<u32, AttachmentError> {
    with_attachments(xml, body_index, |nodes| {
        for (&node, index) in nodes.iter().zip(0..) {
            if !wanted(index) {
                continue;
            }
            let extracted = extract(node, index, MAX_DECOMPRESSED).map_err(|error| {
                let name = field(node, "NomeAttachment").unwrap_or_default();
                let format = field(node, "FormatoAttachment");
                (safe_file_name(&name, format.as_deref(), index), error)
            });
            each(index, extracted);
        }
        Ok(nodes.len() as u32)
    })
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
    Ok(match single_file(&bytes, limit)? {
        Some(content) => Attachment {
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

/// The content of the only file in the ZIP, or `None` if it holds several.
/// Every file must be readable, even when the ZIP is handed over as it is.
fn single_file(zip: &[u8], limit: u64) -> Result<Option<Vec<u8>>, AttachmentError> {
    single_file_by(zip, limit, |content, bytes| content.read_to_end(bytes))
}

/// [`single_file`] with the reading of the content given, for the tests.
fn single_file_by(
    zip: &[u8],
    limit: u64,
    read: impl FnOnce(&mut dyn Read, &mut Vec<u8>) -> io::Result<usize>,
) -> Result<Option<Vec<u8>>, AttachmentError> {
    let whole = with_single_file(zip, limit, |content| {
        let mut bytes = Vec::new();
        read(content, &mut bytes).map(|_| bytes)
    })?;
    match whole {
        None => Ok(None),
        Some((Ok(bytes), _)) => Ok(Some(bytes)),
        Some((Err(_), _)) => Err(AttachmentError::Decode(BAD_ZIP.into())),
    }
}

/// Like [`single_file`], giving the content to `read` as it comes out. Returns
/// what `read` made of it, and its length.
fn with_single_file<T>(
    zip: &[u8],
    limit: u64,
    read: impl FnOnce(&mut dyn Read) -> T,
) -> Result<Option<(T, u64)>, AttachmentError> {
    let broken = || AttachmentError::Decode(BAD_ZIP.into());
    let mut archive = ZipArchive::new(Cursor::new(zip)).map_err(|_| broken())?;
    let files = files_of(&mut archive)?;

    let first = *files.first().ok_or_else(broken)?;
    if files.len() > 1 {
        return Ok(None);
    }
    // The size in the header is the sender's claim: count what comes out.
    let entry = archive.by_index(first).map_err(|_| broken())?;
    let mut content = Counted {
        inner: entry.take(limit + 1),
        count: 0,
        failed: false,
    };
    let made = read(&mut content);
    // The rest, which `read` did not need.
    let rest = io::copy(&mut content, &mut io::sink());
    if rest.is_err() || content.failed {
        return Err(broken());
    }
    if content.count > limit {
        return Err(AttachmentError::Decode(TOO_LARGE.into()));
    }
    Ok(Some((made, content.count)))
}

/// Counts what is read, and remembers a failure that the reader may not tell.
struct Counted<R> {
    inner: R,
    count: u64,
    failed: bool,
}

impl<R: Read> Read for Counted<R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let result = self.inner.read(buffer);
        match &result {
            Ok(length) => self.count += *length as u64,
            Err(error) => self.failed |= error.kind() != io::ErrorKind::Interrupted,
        }
        result
    }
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
    let mut clean: String = seen(name).chars().filter(|&c| !is_forbidden(c)).collect();
    while clean.contains("..") {
        clean = clean.replace("..", "");
    }
    // A long run of them would push the end of a name out of sight.
    let clean = one_space(&clean);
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

/// Each run of white space becomes one space.
fn one_space(text: &str) -> String {
    let mut single = String::with_capacity(text.len());
    for c in text.chars() {
        if !c.is_whitespace() {
            single.push(c);
        } else if !single.ends_with(' ') {
            single.push(' ');
        }
    }
    single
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

/// `name` as it can be seen: every kind of space is a plain one, and what is not
/// seen is gone. Two names that look the same are then the same.
pub(crate) fn seen(name: &str) -> String {
    name.chars()
        .map(|c| match c {
            // The last one is a letter that shows nothing.
            '\u{2000}'..='\u{200a}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{3164}' => ' ',
            _ => c,
        })
        .filter(|&c| !is_control_or_bidi(c))
        .collect()
}

/// Separators, characters Windows refuses, control characters and the
/// bidirectional controls that can disguise an extension.
fn is_forbidden(c: char) -> bool {
    is_control_or_bidi(c) || matches!(c, '/' | '\\' | '<' | '>' | ':' | '"' | '|' | '?' | '*')
}

/// Whether a character changes how the text around it is shown instead of being
/// shown itself, or is not seen at all: the Unicode control characters (C0, DEL,
/// C1), the bidirectional marks, embeddings, overrides and isolates, the
/// characters of no width, the soft hyphen, the tags and the separators of
/// lines and paragraphs. Text
/// written by others must have them removed or replaced before it is displayed.
pub fn is_control_or_bidi(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{ad}'
                | '\u{61c}'
                | '\u{200b}'..='\u{200f}'
                | '\u{2028}'..='\u{202f}'
                | '\u{2060}'..='\u{2069}'
                | '\u{feff}'
                | '\u{e0000}'..='\u{e007f}'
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

    /// Also a failure that is not of the ZIP, such as no memory for the
    /// content: what was read so far must not pass for the file.
    #[test]
    fn a_content_that_is_not_read_to_the_end_is_an_error() {
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        writer
            .start_file("a", SimpleFileOptions::default())
            .unwrap();
        writer.write_all(b"contenuto").unwrap();
        let zip = writer.finish().unwrap().into_inner();
        let result = single_file_by(&zip, 100, |content, bytes| {
            content.take(3).read_to_end(bytes)?;
            Err(io::ErrorKind::OutOfMemory.into())
        });
        assert!(result.is_err(), "{result:?}");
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
            let found = inspect_with_limit(&xml, 0, limit, |_: &mut dyn Read| ());
            found.unwrap().remove(0).size
        };
        assert_eq!(size(1000), Ok(1000));
        assert_eq!(size(999), Err(Unavailable::TooLarge));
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
