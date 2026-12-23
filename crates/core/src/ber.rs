//! BER → DER, as far as CMS envelopes need it: streaming signers write
//! indefinite lengths and split `OCTET STRING`s into chunks, which the DER
//! decoder refuses.

use chrono::{DateTime, NaiveDateTime, Utc};
use der::asn1::ObjectIdentifier;

/// Maximum depth of constructed elements one inside the other; CMS envelopes,
/// with their certificates and timestamps, stay well below.
const MAX_DEPTH: usize = 64;

const OCTET_STRING: u8 = 0x04;
const CONSTRUCTED: u8 = 0x20;
const INDEFINITE: u8 = 0x80;
const END_OF_CONTENTS: &[u8] = &[0, 0];

/// Rewrites the single element held by `input` with definite lengths and
/// primitive `OCTET STRING`s. DER input comes out unchanged.
///
/// `None` if `input` is truncated, malformed, nested too deeply or followed by
/// other data.
pub(crate) fn to_der(input: &[u8]) -> Option<Vec<u8>> {
    let (output, rest) = first_to_der(input)?;
    rest.is_empty().then_some(output)
}

/// Like [`to_der`] for the first element of `input`, returned with whatever
/// follows it: the caller decides what to make of that.
pub(crate) fn first_to_der(input: &[u8]) -> Option<(Vec<u8>, &[u8])> {
    let mut output = Vec::with_capacity(input.len());
    let rest = copy_element(input, 0, &mut output)?;
    Some((output, rest))
}

/// Appends the first element of `input` to `output`, returning what follows it.
fn copy_element<'a>(input: &'a [u8], depth: usize, output: &mut Vec<u8>) -> Option<&'a [u8]> {
    let (tag, rest) = input.split_at(tag_size(input)?);
    let (&first_length, rest) = rest.split_first()?;

    if tag[0] & CONSTRUCTED == 0 {
        let (content, rest) = split_content(first_length, rest)?;
        push_element(tag, content, output);
        return Some(rest);
    }
    if depth == MAX_DEPTH {
        return None;
    }

    let octets = tag == [CONSTRUCTED | OCTET_STRING];
    let mut content = Vec::new();
    let mut copy_child = |child: &'a [u8]| {
        if !octets {
            return copy_element(child, depth + 1, &mut content);
        }
        // A chunk, possibly chunked itself: only its content is kept.
        let mut chunk = Vec::new();
        let rest = copy_element(child, depth + 1, &mut chunk)?;
        if chunk.first() != Some(&OCTET_STRING) {
            return None;
        }
        let (&length, body) = chunk[1..].split_first()?;
        content.extend_from_slice(split_content(length, body)?.0);
        Some(rest)
    };

    let rest = if first_length == INDEFINITE {
        let mut children = rest;
        loop {
            if let Some(after) = children.strip_prefix(END_OF_CONTENTS) {
                break after;
            }
            children = copy_child(children)?;
        }
    } else {
        let (mut children, rest) = split_content(first_length, rest)?;
        while !children.is_empty() {
            children = copy_child(children)?;
        }
        rest
    };

    if octets {
        push_element(&[OCTET_STRING], &content, output);
    } else {
        push_element(tag, &content, output);
    }
    Some(rest)
}

/// Number of bytes of the tag at the start of `input`.
fn tag_size(input: &[u8]) -> Option<usize> {
    if input.first()? & 0x1F != 0x1F {
        return Some(1);
    }
    // High tag number: the last byte has the top bit clear.
    let last = input[1..].iter().position(|byte| byte & 0x80 == 0)?;
    Some(last + 2)
}

/// Splits `input`, which follows the first length byte of a definite length,
/// into the content and what follows it.
fn split_content(first_length: u8, input: &[u8]) -> Option<(&[u8], &[u8])> {
    let (length, input) = match first_length {
        0..INDEFINITE => (usize::from(first_length), input),
        INDEFINITE => return None,
        _ => {
            let (bytes, input) = input.split_at_checked(usize::from(first_length & 0x7F))?;
            let length = bytes.iter().try_fold(0usize, |length, &byte| {
                length.checked_mul(256)?.checked_add(usize::from(byte))
            })?;
            (length, input)
        }
    };
    input.split_at_checked(length)
}

/// One element of a definite-length encoding.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Element<'a> {
    /// First byte of the tag, which is the whole of it for numbers below 31.
    pub(crate) tag: u8,
    pub(crate) content: &'a [u8],
    /// The element as encoded, tag and length included.
    pub(crate) raw: &'a [u8],
}

/// Splits what a constructed element holds into its children, without looking
/// inside them. `None` if it is not a sequence of definite-length elements.
pub(crate) fn elements(mut input: &[u8]) -> Option<Vec<Element<'_>>> {
    let mut found = Vec::new();
    while !input.is_empty() {
        let (tag, rest) = input.split_at(tag_size(input)?);
        let (&first_length, rest) = rest.split_first()?;
        let (content, rest) = split_content(first_length, rest)?;
        found.push(Element {
            tag: tag[0],
            content,
            raw: &input[..input.len() - rest.len()],
        });
        input = rest;
    }
    Some(found)
}

/// Appends an element with its length in the shortest form, as DER requires.
pub(crate) fn push_element(tag: &[u8], content: &[u8], output: &mut Vec<u8>) {
    output.extend_from_slice(tag);
    let length = content.len();
    if length < usize::from(INDEFINITE) {
        output.push(length as u8);
    } else {
        let bytes = length.to_be_bytes();
        let bytes = &bytes[length.leading_zeros() as usize / 8..];
        output.push(INDEFINITE | bytes.len() as u8);
        output.extend_from_slice(bytes);
    }
    output.extend_from_slice(content);
}

/// First byte of the tags met in CMS structures and certificates.
pub(crate) mod tag {
    pub const INTEGER: u8 = 0x02;
    pub const OCTET_STRING: u8 = 0x04;
    pub const OID: u8 = 0x06;
    pub const T61_STRING: u8 = 0x14;
    pub const UTC_TIME: u8 = 0x17;
    pub const GENERALIZED_TIME: u8 = 0x18;
    pub const BMP_STRING: u8 = 0x1E;
    pub const SEQUENCE: u8 = 0x30;
    pub const SET: u8 = 0x31;
    /// `[0]`, primitive.
    pub const CONTEXT_0_PRIMITIVE: u8 = 0x80;
    /// `[0]` to `[4]`, constructed.
    pub const CONTEXT_0: u8 = 0xA0;
    pub const CONTEXT_1: u8 = 0xA1;
    pub const CONTEXT_2: u8 = 0xA2;
    pub const CONTEXT_3: u8 = 0xA3;
    pub const CONTEXT_4: u8 = 0xA4;
}

pub(crate) fn expect(element: Option<Element>, tag: u8) -> Option<Element> {
    element.filter(|element| element.tag == tag)
}

pub(crate) fn children_of(element: Element<'_>, tag: u8) -> Option<Vec<Element<'_>>> {
    elements(expect(Some(element), tag)?.content)
}

pub(crate) fn only_child(element: Element<'_>) -> Option<Element<'_>> {
    single(&elements(element.content)?)
}

pub(crate) fn single<'a>(elements: &[Element<'a>]) -> Option<Element<'a>> {
    match elements {
        [element] => Some(*element),
        _ => None,
    }
}

pub(crate) fn read_oid(element: &Element) -> Option<ObjectIdentifier> {
    let element = expect(Some(*element), tag::OID)?;
    ObjectIdentifier::from_bytes(element.content).ok()
}

/// An `INTEGER` between 0 and 32767, enough for lengths and versions.
pub(crate) fn read_small_integer(element: Element) -> Option<usize> {
    match *expect(Some(element), tag::INTEGER)?.content {
        [low @ 0..0x80] => Some(usize::from(low)),
        [high @ 0..0x80, low] => Some(usize::from(high) << 8 | usize::from(low)),
        _ => None,
    }
}

/// `UTCTime` or `GeneralizedTime`, in UTC and with the seconds as the standards
/// for CMS and timestamps require; the latter may carry a fraction.
pub(crate) fn read_time(element: Element) -> Option<DateTime<Utc>> {
    let text = std::str::from_utf8(element.content).ok()?;
    let text = text.strip_suffix('Z')?;
    let text = match element.tag {
        tag::GENERALIZED_TIME => text.to_owned(),
        // RFC 5652 §11.3: two-digit years from 50 on belong to the 1900s.
        tag::UTC_TIME if text >= "50" => format!("19{text}"),
        tag::UTC_TIME => format!("20{text}"),
        _ => return None,
    };
    let seconds = text.split('.').next()?;
    if seconds.len() != 14 || !seconds.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let time = NaiveDateTime::parse_from_str(&text, "%Y%m%d%H%M%S%.f").ok()?;
    Some(time.and_utc())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn der_passes_through_unchanged() {
        let p7m = include_bytes!("../tests/fixtures/ordinaria.xml.p7m");
        assert_eq!(to_der(p7m).as_deref(), Some(&p7m[..]));
    }

    #[test]
    fn nested_indefinite_lengths_become_definite() {
        let ber = [0x30, 0x80, 0xA0, 0x80, 0x02, 0x01, 0x05, 0, 0, 0, 0];
        let der = [0x30, 0x05, 0xA0, 0x03, 0x02, 0x01, 0x05];
        assert_eq!(to_der(&ber).as_deref(), Some(&der[..]));
    }

    #[test]
    fn chunked_octet_string_is_reassembled() {
        // Two chunks, the second one itself chunked.
        let ber = [
            0x24, 0x80, 0x04, 0x02, b'a', b'b', 0x24, 0x80, 0x04, 0x01, b'c', 0, 0, 0, 0,
        ];
        let der = [0x04, 0x03, b'a', b'b', b'c'];
        assert_eq!(to_der(&ber).as_deref(), Some(&der[..]));
    }

    #[test]
    fn long_content_gets_a_long_form_length() {
        let mut ber = vec![0x24, 0x80];
        for _ in 0..3 {
            ber.extend([0x04, 0x64]);
            ber.extend([b'x'; 100]);
        }
        ber.extend([0, 0]);
        let mut der = vec![0x04, 0x82, 0x01, 0x2C];
        der.extend([b'x'; 300]);
        assert_eq!(to_der(&ber), Some(der));
    }

    #[test]
    fn missing_end_of_contents_is_an_error() {
        assert_eq!(to_der(&[0x30, 0x80, 0x02, 0x01, 0x05]), None);
        assert_eq!(to_der(&[0x30, 0x80, 0x02, 0x01, 0x05, 0]), None);
    }

    #[test]
    fn invalid_input_is_an_error() {
        let cases: [&[u8]; 7] = [
            &[],
            // Length past the end of the input.
            &[0x04, 0x05, b'a'],
            &[0x04, 0x88, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF],
            // Indefinite length on a primitive element.
            &[0x04, 0x80, 0, 0],
            // Something else than an octet string among the chunks.
            &[0x24, 0x80, 0x02, 0x01, 0x05, 0, 0],
            // Data after the element.
            &[0x02, 0x01, 0x05, 0x00],
            // Truncated multi-byte tag.
            &[0x1F, 0x81],
        ];
        for case in cases {
            assert_eq!(to_der(case), None, "{case:02x?}");
        }
    }

    #[test]
    fn nesting_is_bounded() {
        let nested = |levels| [[0x30, 0x80].repeat(levels), [0, 0].repeat(levels)].concat();
        assert!(to_der(&nested(MAX_DEPTH)).is_some());
        assert_eq!(to_der(&nested(MAX_DEPTH + 1)), None);
    }

    fn time(tag: u8, text: &str) -> Option<String> {
        let content = text.as_bytes();
        let time = read_time(Element {
            tag,
            content,
            raw: content,
        })?;
        Some(time.to_rfc3339())
    }

    #[test]
    fn times() {
        let cases = [
            (tag::UTC_TIME, "260316100000Z", "2026-03-16T10:00:00+00:00"),
            (tag::UTC_TIME, "491231235959Z", "2049-12-31T23:59:59+00:00"),
            (tag::UTC_TIME, "500101000000Z", "1950-01-01T00:00:00+00:00"),
            (
                tag::GENERALIZED_TIME,
                "20260316100000Z",
                "2026-03-16T10:00:00+00:00",
            ),
            (
                tag::GENERALIZED_TIME,
                "20260316100000.25Z",
                "2026-03-16T10:00:00.250+00:00",
            ),
        ];
        for (tag, text, expected) in cases {
            assert_eq!(time(tag, text).as_deref(), Some(expected), "{text}");
        }
    }

    #[test]
    fn unreadable_times() {
        let cases = [
            (tag::UTC_TIME, ""),
            (tag::UTC_TIME, "Z"),
            // No seconds, no time zone, a month that does not exist.
            (tag::UTC_TIME, "2603161000Z"),
            (tag::UTC_TIME, "260316100000"),
            (tag::UTC_TIME, "261316100000Z"),
            (tag::UTC_TIME, "26031610000\u{e0}Z"),
            (tag::GENERALIZED_TIME, "+0260316100000Z"),
            (tag::GENERALIZED_TIME, "20260316100000.Z"),
            (tag::OCTET_STRING, "260316100000Z"),
        ];
        for (tag, text) in cases {
            assert_eq!(time(tag, text), None, "{text}");
        }
    }
}
