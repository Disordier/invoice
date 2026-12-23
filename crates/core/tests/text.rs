//! The ways an invoice can be written on disk: whatever they are, plain and
//! signed files must read the same.

mod common;

use common::tsd::{signed, timestamped};
use invoice_core::{Container, InvoiceSummary, extract_body, parse_summaries, unwrap_file};

fn fx(name: &str) -> Vec<u8> {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(path).unwrap()
}

fn ordinaria() -> String {
    String::from_utf8(fx("ordinaria.xml")).unwrap()
}

/// Unwraps and parses `xml` as a plain file and as the content of an envelope.
fn assert_reads_as(reference: &str, what: &str, xml: &[u8]) {
    let expected: Vec<InvoiceSummary> = parse_summaries(&fx(reference)).unwrap();
    let files = [
        ("a.xml", Container::Xml, xml.to_vec()),
        ("a.xml.p7m", Container::P7m, signed(Some(xml))),
        ("a.xml.tsd", Container::Tsd, timestamped(xml)),
    ];
    for (name, container, bytes) in files {
        let unwrapped = unwrap_file(name, &bytes).unwrap_or_else(|e| panic!("{what}, {name}: {e}"));
        assert_eq!(unwrapped.container, container, "{what}");
        // As it was signed.
        assert_eq!(unwrapped.xml, xml, "{what}");
        let found = parse_summaries(&unwrapped.xml);
        let found = found.unwrap_or_else(|e| panic!("{what}, {name}: {e}"));
        assert_eq!(found, expected, "{what}, {name}");

        // One declaration only, whatever the original looked like.
        let body = String::from_utf8(extract_body(&unwrapped.xml, 0).unwrap()).unwrap();
        assert_eq!(body.matches("<?xml").count(), 1, "{what}");
        assert_eq!(parse_summaries(body.as_bytes()).unwrap(), expected);
    }
}

#[test]
fn spazi_e_nul_intorno() {
    let xml = fx("ordinaria.xml");
    let bom = b"\xEF\xBB\xBF";
    for (before, after) in [
        (&b"\n"[..], &b""[..]),
        (b" \t\r\n", b"\r\n\r\n"),
        (b"", b"\0"),
        (b"", b"\r\n\0\0 \0"),
        (bom, b""),
        (b"\xEF\xBB\xBF\r\n", b"\0"),
    ] {
        let what = format!("{before:?} {after:?}");
        assert_reads_as("ordinaria.xml", &what, &[before, &xml, after].concat());
    }
}

fn utf16(text: &str, unit: fn(u16) -> [u8; 2]) -> Vec<u8> {
    text.encode_utf16().flat_map(unit).collect()
}

#[test]
fn utf_16() {
    let xml = ordinaria().replacen("UTF-8", "UTF-16", 1);
    assert!(xml.contains("UTF-16"));
    let padded = format!("\r\n {xml}\n\0\0");
    for (name, unit) in [
        ("LE", u16::to_le_bytes as fn(u16) -> [u8; 2]),
        ("BE", u16::to_be_bytes),
    ] {
        for text in [&xml, &padded] {
            let plain = utf16(text, unit);
            assert_reads_as("ordinaria.xml", &format!("{name} without BOM"), &plain);
            let with_bom = utf16(&format!("\u{feff}{text}"), unit);
            assert_reads_as("ordinaria.xml", &format!("{name} with BOM"), &with_bom);
            // A single byte added by a tool that knows nothing of the encoding.
            let odd = [&with_bom[..], b"\0"].concat();
            assert_reads_as("ordinaria.xml", &format!("{name} and a NUL"), &odd);
        }
    }
}

#[test]
fn spazi_nella_dichiarazione() {
    let win1252 = fx("win1252.xml");
    let rest = win1252.strip_prefix(b"<?xml ").unwrap();
    for space in ["\t", "\n", "\r\n", "  "] {
        let xml = [b"<?xml", space.as_bytes(), rest].concat();
        assert_reads_as("win1252.xml", &format!("{space:?}"), &xml);
    }
}

#[test]
fn utf_16_illeggibile() {
    // A lone surrogate, an odd byte that is not padding, nothing at all.
    for xml in [
        &b"\xFF\xFE<\0a\0\x00\xD8/\0>\0"[..],
        b"\xFF\xFE<\0a\0/\0>\0x",
        b"\xFF\xFE",
        b"\xFE\xFF\0",
        b"",
        b"\0",
    ] {
        assert!(parse_summaries(xml).is_err(), "{xml:?}");
    }
}
