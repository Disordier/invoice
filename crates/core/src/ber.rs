//! BER → DER, as far as CMS envelopes need it: streaming signers write
//! indefinite lengths and split `OCTET STRING`s into chunks, which the DER
//! decoder refuses.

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
    let mut output = Vec::with_capacity(input.len());
    let rest = copy_element(input, 0, &mut output)?;
    rest.is_empty().then_some(output)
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
}
