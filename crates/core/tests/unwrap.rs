mod common;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use common::tsd::{signed, timestamped};
use invoice_core::{Container, UnwrapError, Unwrapped, unwrap_file};

fn fx(name: &str) -> Vec<u8> {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(path).unwrap()
}

/// Asserts that `u` is `ordinaria.xml` extracted from a signed, not
/// timestamped, `.p7m`.
fn assert_signed_ordinaria(u: Unwrapped) {
    assert_eq!(u.container, Container::P7m);
    assert!(u.signed && !u.timestamped);
    assert_eq!(u.xml, fx("ordinaria.xml"));
}

fn nested(levels: usize) -> Vec<u8> {
    (0..levels).fold(b"<a/>".to_vec(), |inner, _| signed(Some(&inner)))
}

#[test]
fn xml_semplice() {
    let u = unwrap_file("a.xml", &fx("ordinaria.xml")).unwrap();
    assert_eq!(u.container, Container::Xml);
    assert!(!u.signed && !u.timestamped);
    assert_eq!(u.xml, fx("ordinaria.xml"));
}

#[test]
fn xml_con_bom_e_spazi() {
    let bytes = b"\xEF\xBB\xBF \r\n<a/>";
    let u = unwrap_file("a.xml", bytes).unwrap();
    assert_eq!(u.container, Container::Xml);
    assert_eq!(u.xml, bytes);
}

#[test]
fn p7m_der() {
    assert_signed_ordinaria(unwrap_file("a.xml.p7m", &fx("ordinaria.xml.p7m")).unwrap());
}

#[test]
fn p7m_base64() {
    assert_signed_ordinaria(unwrap_file("a.xml.p7m", &fx("ordinaria_b64.xml.p7m")).unwrap());
}

#[test]
fn p7m_pem() {
    let body = String::from_utf8(fx("ordinaria_b64.xml.p7m")).unwrap();
    let pem = format!("-----BEGIN PKCS7-----\r\n{body}-----END PKCS7-----\r\n");
    assert_signed_ordinaria(unwrap_file("a.xml.p7m", pem.as_bytes()).unwrap());
}

#[test]
fn p7m_doppio() {
    let bytes = fx("ordinaria_doppia.xml.p7m.p7m");
    assert_signed_ordinaria(unwrap_file("a.xml.p7m.p7m", &bytes).unwrap());
}

#[test]
fn p7m_con_base64_dentro() {
    let bytes = signed(Some(&fx("ordinaria_b64.xml.p7m")));
    assert_signed_ordinaria(unwrap_file("a.xml.p7m.p7m", &bytes).unwrap());
}

#[test]
fn tsd() {
    let bytes = timestamped(&fx("ordinaria.xml.p7m"));
    let u = unwrap_file("a.xml.p7m.tsd", &bytes).unwrap();
    assert_eq!(u.container, Container::Tsd);
    assert!(u.signed && u.timestamped);
    assert_eq!(u.xml, fx("ordinaria.xml"));
}

#[test]
fn tsd_di_xml_non_firmato() {
    let u = unwrap_file("a.xml.tsd", &timestamped(b"<a/>")).unwrap();
    assert!(!u.signed && u.timestamped);
    assert_eq!(u.xml, b"<a/>");
}

#[test]
fn estensione_sbagliata() {
    assert_signed_ordinaria(unwrap_file("a.xml", &fx("ordinaria.xml.p7m")).unwrap());
}

#[test]
fn spazzatura() {
    let result = unwrap_file("a.p7m", b"\x30\x03\x02\x01");
    assert!(matches!(result, Err(UnwrapError::Malformed(_))));
}

#[test]
fn contenuto_sconosciuto() {
    for bytes in [&b""[..], b"%PDF-1.7", b"AAAA"] {
        let result = unwrap_file("a.xml", bytes);
        assert!(matches!(result, Err(UnwrapError::Unsupported(_))));
    }
}

#[test]
fn p7m_illeggibile_in_base64_troncato() {
    let bytes = fx("ordinaria_b64.xml.p7m");
    let result = unwrap_file("A.XML.P7M", &bytes[..101]);
    assert!(matches!(result, Err(UnwrapError::Malformed(_))));
    let result = unwrap_file("a.xml.p7m", STANDARD.encode(b"\x30\x03\x02\x01").as_bytes());
    assert!(matches!(result, Err(UnwrapError::Malformed(_))));
}

#[test]
fn altro_documento_dentro() {
    let twice = signed(Some(&fx("contratto.pdf.p7m")));
    for (name, bytes) in [
        ("contratto.pdf.p7m", fx("contratto.pdf.p7m")),
        ("x.p7m", fx("contratto.pdf.p7m")),
        ("contratto.pdf.p7m.p7m", twice),
        ("a.pdf.tsd", timestamped(b"%PDF-1.7 segreto")),
        ("a.docx.p7m", signed(Some(b"PK\x03\x04 segreto"))),
        (
            "a.doc.p7m",
            signed(Some(b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1")),
        ),
        ("a.jpg.p7m", signed(Some(b"\xFF\xD8\xFF\xE0"))),
    ] {
        let error = unwrap_file(name, &bytes).unwrap_err();
        assert_eq!(error, UnwrapError::NotAnInvoice, "{name}");
        assert_eq!(
            error.to_string(),
            "Il file non contiene una fattura in formato XML."
        );
    }
}

/// Not being XML does not prove that a file is not an invoice: it may be one
/// that was damaged.
#[test]
fn contenuto_firmato_non_riconosciuto() {
    let pdf = b"%PDF-1.7 segreto";
    let inner = &fx("ordinaria_b64.xml.p7m")[1..];
    for (name, content) in [
        // The name says it is an invoice, the content does not.
        ("x.xml.p7m", &pdf[..]),
        ("X.XML.P7M", pdf),
        ("x.xml.p7m.p7m", pdf),
        ("x.p7m", b"\0\0\0\0"),
        ("x.pdf.p7m", b"non so"),
        ("x.p7m", b""),
        ("x.p7m", b"P"),
        ("a.xml.p7m.p7m", inner),
        ("in.p7m", inner),
    ] {
        let result = unwrap_file(name, &signed(Some(content)));
        assert!(
            matches!(result, Err(UnwrapError::Malformed(_))),
            "{name} {content:?}: {result:?}"
        );
    }
}

#[test]
fn firma_separata() {
    let result = unwrap_file("a.p7m", &signed(None));
    let Err(error @ UnwrapError::Unsupported(_)) = result else {
        panic!("expected Unsupported, got {result:?}");
    };
    assert_eq!(
        error.to_string(),
        "La firma non include il documento: è un file di firma separata."
    );
}

#[test]
fn annidamento_massimo_cinque_livelli() {
    assert_eq!(unwrap_file("a.p7m", &nested(5)).unwrap().xml, b"<a/>");
    let result = unwrap_file("a.p7m", &nested(6));
    assert!(matches!(result, Err(UnwrapError::Unsupported(_))));
}

#[test]
fn p7m_ber() {
    let bytes = fx("ordinaria_ber.xml.p7m");
    // The fixture must really use indefinite lengths and a chunked content.
    assert!(bytes.starts_with(&[0x30, 0x80]));
    assert!(bytes.windows(2).any(|w| w == [0x24, 0x80]));
    assert_signed_ordinaria(unwrap_file("a.xml.p7m", &bytes).unwrap());
}

#[test]
fn p7m_ber_troncato() {
    let bytes = fx("ordinaria_ber.xml.p7m");
    let middle = bytes.windows(8).position(|w| w == b"ALFA SRL").unwrap();
    let result = unwrap_file("a.xml.p7m", &bytes[..middle]);
    assert!(matches!(result, Err(UnwrapError::Malformed(_))));
    for end in 0..bytes.len() {
        assert!(unwrap_file("a.xml.p7m", &bytes[..end]).is_err(), "{end}");
    }
}

#[test]
fn p7m_annidamento_ber_ostile() {
    let bytes = [0x30, 0x80].repeat(1_000_000);
    let result = unwrap_file("a.p7m", &bytes);
    assert!(matches!(result, Err(UnwrapError::Malformed(_))));
}

/// Bytes that mail and download tools add at the end of a file.
const TAILS: [&[u8]; 4] = [b"\r\n", &[0; 16], b" \t\r\n\n\0\r\n ", b"\n"];

fn followed_by(bytes: Vec<u8>, tail: &[u8]) -> Vec<u8> {
    [bytes, tail.to_vec()].concat()
}

#[test]
fn p7m_seguito_da_spazi_o_nul() {
    for name in [
        "ordinaria.xml.p7m",
        "ordinaria_ber.xml.p7m",
        "ordinaria_doppia.xml.p7m.p7m",
        "ordinaria_b64.xml.p7m",
    ] {
        for tail in TAILS {
            let bytes = followed_by(fx(name), tail);
            assert_signed_ordinaria(unwrap_file(name, &bytes).unwrap());
        }
    }
}

#[test]
fn buste_interne_seguite_da_spazi() {
    let inner = followed_by(fx("ordinaria.xml.p7m"), b"\r\n");
    let u = unwrap_file("a.xml.p7m.p7m", &signed(Some(&inner))).unwrap();
    assert_signed_ordinaria(u);
    let u = unwrap_file("a.tsd", &followed_by(timestamped(&inner), b"\n")).unwrap();
    assert_eq!(u.xml, fx("ordinaria.xml"));
}

#[test]
fn p7m_seguito_da_altro() {
    for tail in [&b"\r\nX"[..], b"X", b"\0\x01", b"\xA0"] {
        let result = unwrap_file("a.xml.p7m", &followed_by(fx("ordinaria.xml.p7m"), tail));
        assert!(matches!(result, Err(UnwrapError::Malformed(_))), "{tail:?}");
    }
}

#[test]
fn p7m_base64_come_lo_scrivono_i_vari_programmi() {
    // A length that needs padding: one or two NULs after the envelope at most.
    let mut bytes = fx("ordinaria.xml.p7m");
    while bytes.len() % 3 != 1 {
        bytes.push(0);
    }
    let whole = STANDARD.encode(&bytes);
    assert!(whole.ends_with("=="));
    let bare = whole.trim_end_matches('=');
    let lines = |text: &str, end: &str| {
        let lines: Vec<_> = text.as_bytes().chunks(64).collect();
        lines.join(end.as_bytes())
    };
    for text in [
        bare.as_bytes().to_vec(),
        lines(&whole, "\r\n"),
        lines(bare, "\r\n"),
        lines(bare, " \t\n"),
    ] {
        assert_signed_ordinaria(unwrap_file("a.xml.p7m", &text).unwrap());
    }

    for garbage in ["-", "%", "\u{e0}", "\0"] {
        let text = format!("{}{garbage}{}", &whole[..100], &whole[100..]);
        let result = unwrap_file("a.xml.p7m", text.as_bytes());
        assert!(
            matches!(result, Err(UnwrapError::Malformed(_))),
            "{garbage:?}"
        );
    }
}
