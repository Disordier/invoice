//! The text of an XML file, whatever its encoding and whatever the tools it
//! went through added around it.

use std::borrow::Cow;

use encoding_rs::{Encoding, UTF_8, UTF_16BE, UTF_16LE};

use crate::parse::ParseError;

/// A file without the byte order mark, the white space around the document and
/// the NUL bytes at its end.
struct Normalised<'a> {
    /// `None` when it is up to the XML declaration.
    encoding: Option<&'static Encoding>,
    bytes: &'a [u8],
}

/// The one place that decides where the document is: to be used both to
/// recognise XML and to read it.
fn normalise(data: &[u8]) -> Normalised<'_> {
    let (encoding, data) = match Encoding::for_bom(data) {
        Some((encoding, bom_length)) => (Some(encoding), &data[bom_length..]),
        None => (utf_16_without_bom(data), data),
    };
    let bytes = match encoding.and_then(utf_16_unit) {
        Some(unit) => trim_utf_16(data, unit),
        None => without_padding(data).trim_ascii_start(),
    };
    Normalised { encoding, bytes }
}

/// Whether the data looks like XML, as opposed to an envelope or anything else.
pub(crate) fn is_xml(data: &[u8]) -> bool {
    let Normalised { encoding, bytes } = normalise(data);
    match encoding.and_then(utf_16_unit) {
        Some(unit) => units(bytes, unit).next() == Some(u16::from(b'<')),
        None => bytes.starts_with(b"<"),
    }
}

/// Decodes according to the BOM or, failing that, the XML declaration, which
/// comes out starting with `<?xml` and a space.
pub(crate) fn decode(data: &[u8]) -> Result<Cow<'_, str>, ParseError> {
    let Normalised { encoding, bytes } = normalise(data);
    let encoding = match encoding {
        Some(encoding) => encoding,
        None => declared_encoding(bytes)?,
    };
    let mut text = encoding
        .decode_without_bom_handling_and_without_replacement(bytes)
        .ok_or_else(|| {
            ParseError::Malformed(format!("caratteri non validi per {}", encoding.name()))
        })?;
    // Any white space is allowed there, but the parser knows only this one.
    let space = "<?xml".len();
    if declaration(text.as_bytes()).is_some() && text.as_bytes()[space] != b' ' {
        text.to_mut().replace_range(space..=space, " ");
    }
    Ok(text)
}

/// How many line breaks of a file [`decode`] and a new XML declaration take
/// away from before the document: those before it and those inside its
/// declaration.
pub(crate) fn lines_lost(data: &[u8]) -> usize {
    let Normalised { encoding, bytes } = normalise(data);
    let after_bom = Encoding::for_bom(data).map_or(data, |(_, length)| &data[length..]);
    let unit = encoding.and_then(utf_16_unit);
    let all: Vec<u16> = match unit {
        Some(unit) => units(after_bom, unit).collect(),
        None => after_bom.iter().map(|&b| b.into()).collect(),
    };
    let start = all.iter().take_while(|&&u| is_space(u)).count();
    let declared = match unit {
        Some(unit) => {
            let ascii = units(bytes, unit).map(|u| u8::try_from(u).unwrap_or(b'?'));
            declaration(&ascii.take(200).collect::<Vec<_>>()).is_some()
        }
        None => declaration(bytes).is_some(),
    };
    let end = if declared {
        let length = all[start..].iter().position(|&u| u == u16::from(b'>'));
        start + length.map_or(0, |last| last + 1)
    } else {
        start
    };
    all[..end]
        .iter()
        .filter(|&&u| u == u16::from(b'\n'))
        .count()
}

/// `data` without the white space and NUL bytes at its end, which mail and
/// download tools may add to a file.
pub(crate) fn without_padding(data: &[u8]) -> &[u8] {
    let end = data.iter().rposition(|&b| !is_padding(b.into()));
    &data[..end.map_or(0, |last| last + 1)]
}

fn is_padding(unit: u16) -> bool {
    unit == 0 || is_space(unit)
}

fn is_space(unit: u16) -> bool {
    u8::try_from(unit).is_ok_and(|b| b.is_ascii_whitespace())
}

/// How to read two bytes of an encoding, if it is a form of UTF-16.
type Unit = fn([u8; 2]) -> u16;

fn utf_16_unit(encoding: &'static Encoding) -> Option<Unit> {
    if encoding == UTF_16LE {
        Some(u16::from_le_bytes)
    } else if encoding == UTF_16BE {
        Some(u16::from_be_bytes)
    } else {
        None
    }
}

/// Complete units only: an odd last byte is left out.
fn units(data: &[u8], unit: Unit) -> impl DoubleEndedIterator<Item = u16> + ExactSizeIterator {
    data.as_chunks().0.iter().map(move |&pair| unit(pair))
}

/// Recognised by the `<?` that starts the declaration, which is mandatory for
/// UTF-16 without a BOM.
fn utf_16_without_bom(data: &[u8]) -> Option<&'static Encoding> {
    [UTF_16LE, UTF_16BE].into_iter().find(|encoding| {
        utf_16_unit(encoding).is_some_and(|unit| {
            let start = units(data, unit).skip_while(|&u| is_space(u)).take(2);
            start.eq(b"<?".map(u16::from))
        })
    })
}

fn trim_utf_16(data: &[u8], unit: Unit) -> &[u8] {
    let data = match data {
        [whole @ .., last] if whole.len() % 2 == 0 && is_padding((*last).into()) => whole,
        _ => data,
    };
    let start = units(data, unit).take_while(|&u| is_space(u)).count();
    let data = &data[2 * start..];
    if data.len() % 2 != 0 {
        // Not UTF-16 after all: decoding says so.
        return data;
    }
    let padding = units(data, unit).rev().take_while(|&u| is_padding(u));
    &data[..data.len() - 2 * padding.count()]
}

fn declared_encoding(xml: &[u8]) -> Result<&'static Encoding, ParseError> {
    let Some(label) = encoding_label(xml) else {
        return Ok(UTF_8);
    };
    // Not a registered name, but some programs write it.
    let label = if label.eq_ignore_ascii_case(b"iso-latin-1") {
        b"latin1"
    } else {
        label
    };
    Encoding::for_label(label)
        .ok_or_else(|| ParseError::Malformed("codifica non supportata".into()))
}

/// What follows `<?xml` and one white space, if the document starts with them;
/// `<?xml-stylesheet` is something else.
fn declaration(xml: &[u8]) -> Option<&[u8]> {
    let (space, rest) = xml.strip_prefix(b"<?xml")?.split_first()?;
    space.is_ascii_whitespace().then_some(rest)
}

/// The value of `encoding="…"` in the XML declaration, if any.
fn encoding_label(xml: &[u8]) -> Option<&[u8]> {
    let declaration = declaration(xml)?;
    let end = declaration.iter().position(|&b| b == b'>')?;
    let declaration = &declaration[..end];
    let key = b"encoding";
    let at = declaration.windows(key.len()).position(|w| w == key)?;
    let value = declaration[at + key.len()..]
        .trim_ascii_start()
        .strip_prefix(b"=")?
        .trim_ascii_start();
    let (&quote, value) = value.split_first()?;
    value.split(|&b| b == quote).next()
}
