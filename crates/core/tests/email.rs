//! Invoice files attached to `.eml` messages. The messages are synthetic and
//! built here.

use std::time::{Duration, Instant};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use invoice_core::{EmailError, EmailFile, eml_files, eml_files_within, safe_file_name};

const INVOICE: &[u8] = include_bytes!("fixtures/ordinaria.xml");
const SIGNED: &[u8] = include_bytes!("fixtures/ordinaria.xml.p7m");
const RECEIPT: &[u8] = include_bytes!("fixtures/metadati_MT.xml");

/// A base64 body, in lines as mail programs write them.
fn base64(bytes: &[u8]) -> String {
    let encoded = STANDARD.encode(bytes);
    let lines: Vec<_> = encoded
        .as_bytes()
        .chunks(76)
        .map(|line| std::str::from_utf8(line).unwrap())
        .collect();
    lines.join("\r\n")
}

/// A part with the given header lines.
fn part(headers: &str, body: &str) -> String {
    format!("{headers}\r\n\r\n{body}")
}

fn attachment(name: &str, bytes: &[u8]) -> String {
    part(
        &format!(
            "Content-Type: application/octet-stream\r\n\
             Content-Disposition: attachment; filename=\"{name}\"\r\n\
             Content-Transfer-Encoding: base64"
        ),
        &base64(bytes),
    )
}

/// A `multipart/mixed` message; `boundary` must differ from the nested ones.
fn message(headers: &str, boundary: &str, parts: &[String]) -> String {
    let mut text = format!(
        "From: a@example.com\r\nSubject: prova\r\nMIME-Version: 1.0\r\n{headers}\
         Content-Type: multipart/mixed; boundary=\"{boundary}\"\r\n\r\n"
    );
    for part in parts {
        text.push_str(&format!("--{boundary}\r\n{part}\r\n"));
    }
    text.push_str(&format!("--{boundary}--\r\n"));
    text
}

/// A message attached to another.
fn attached_message(name: &str, inner: &str) -> String {
    part(
        &format!(
            "Content-Type: message/rfc822; name=\"{name}\"\r\n\
             Content-Disposition: attachment; filename=\"{name}\""
        ),
        inner,
    )
}

fn read(text: &str) -> Vec<EmailFile> {
    eml_files(text.as_bytes()).unwrap()
}

fn names_and_pec(files: &[EmailFile]) -> Vec<(&str, bool)> {
    files
        .iter()
        .map(|f| (f.name.as_str(), f.from_pec))
        .collect()
}

#[test]
fn allegato_semplice() {
    let text = message(
        "",
        "x",
        &[
            part("Content-Type: text/plain", "In allegato la fattura."),
            attachment("IT01234567890_00001.xml", INVOICE),
        ],
    );
    let files = read(&text);
    assert_eq!(names_and_pec(&files), [("IT01234567890_00001.xml", false)]);
    assert_eq!(files[0].bytes, INVOICE);
}

fn pec_content() -> String {
    message(
        "",
        "inner",
        &[
            attachment("IT01234567890_00002.xml.p7m", SIGNED),
            attachment("IT01234567890_00002_MT_001.xml", RECEIPT),
        ],
    )
}

fn envelope(headers: &str, postacert: String) -> String {
    message(
        headers,
        "outer",
        &[
            attachment("daticert.xml", b"<postacert/>"),
            postacert,
            attachment("smime.p7s", b"firma"),
        ],
    )
}

const PEC_EXPECTED: [(&str, bool); 3] = [
    ("daticert.xml", false),
    ("IT01234567890_00002.xml.p7m", true),
    ("IT01234567890_00002_MT_001.xml", true),
];

#[test]
fn busta_pec() {
    let text = envelope(
        "X-Trasporto: posta-certificata\r\n",
        attached_message("postacert.eml", &pec_content()),
    );
    let files = read(&text);
    assert_eq!(names_and_pec(&files), PEC_EXPECTED);
    assert_eq!(files[1].bytes, SIGNED);
    assert_eq!(files[2].bytes, RECEIPT);
}

/// The same envelope with `postacert.eml` sent as an encoded file.
#[test]
fn busta_pec_con_postacert_codificato() {
    let postacert = attachment("postacert.eml", pec_content().as_bytes());
    let files = read(&envelope(
        "X-Trasporto: posta-certificata\r\n",
        postacert.clone(),
    ));
    assert_eq!(names_and_pec(&files), PEC_EXPECTED);
    assert_eq!(files[1].bytes, SIGNED);

    let declared = postacert.replace("application/octet-stream", "message/rfc822");
    let files = read(&envelope("X-Trasporto: posta-certificata\r\n", declared));
    assert_eq!(names_and_pec(&files), PEC_EXPECTED);
}

#[test]
fn senza_busta_non_viene_dalla_pec() {
    // No `X-Trasporto`, then a message with another name.
    let plain = envelope("", attached_message("postacert.eml", &pec_content()));
    assert!(read(&plain).iter().all(|f| !f.from_pec));
    let other = envelope(
        "X-Trasporto: posta-certificata\r\n",
        attached_message("inoltro.eml", &pec_content()),
    );
    let files = read(&other);
    assert_eq!(files.len(), 3);
    assert!(files.iter().all(|f| !f.from_pec));
}

#[test]
fn quoted_printable_e_nomi_codificati() {
    // "fattura città.xml" and "però.XML".
    let encoded_word = format!("=?UTF-8?B?{}?=", STANDARD.encode("fattura città.xml"));
    let text = message(
        "",
        "x",
        &[
            part(
                &format!(
                    "Content-Type: application/xml; name=\"{encoded_word}\"\r\n\
                     Content-Transfer-Encoding: quoted-printable"
                ),
                "<a x=3D\"1\">citt=C3=A0 molto =\r\nlunga</a>",
            ),
            part(
                "Content-Type: application/xml\r\n\
                 Content-Disposition: attachment; filename*=UTF-8''per%C3%B2.XML",
                "<b/>",
            ),
        ],
    );
    let files = read(&text);
    assert_eq!(
        names_and_pec(&files),
        [("fattura città.xml", false), ("però.XML", false)]
    );
    assert_eq!(
        files[0].bytes,
        "<a x=\"1\">città molto lunga</a>".as_bytes()
    );
    assert_eq!(files[1].bytes, b"<b/>");
}

/// A message that is nothing but the attachment.
#[test]
fn messaggio_di_una_sola_parte() {
    let text = format!("From: a@example.com\r\n{}", attachment("sola.xml", INVOICE));
    assert_eq!(names_and_pec(&read(&text)), [("sola.xml", false)]);
}

#[test]
fn nomi_ostili() {
    let long = format!("{}.xml", "a".repeat(300));
    let names = [
        "../../a.xml",
        r"C:\\x\\b.xml",
        "a\u{202E}lmx.xml",
        &long,
        ".xml",
    ];
    let parts: Vec<_> = names
        .iter()
        .enumerate()
        .map(|(i, name)| attachment(name, format!("<a n=\"{i}\"/>").as_bytes()))
        .collect();
    let files = read(&message("", "x", &parts));
    assert_eq!(files.len(), names.len());
    for file in &files {
        let name = &file.name;
        assert!(!name.contains(['/', '\\', ':', '\u{202E}']), "{name}");
        assert!(!name.contains("..") && !name.starts_with('.'), "{name}");
        assert!(!name.chars().any(char::is_control), "{name}");
        assert!(name.ends_with(".xml"), "{name}");
        assert_eq!(*name, safe_file_name(name, None, 0));
    }
    assert_eq!(files[3].name, safe_file_name(&long, None, 0));
    assert!(files[3].name.len() < long.len());
}

/// `levels` messages one inside the other, the innermost with an invoice.
fn nested(levels: usize, encoded: bool) -> String {
    let mut text = message("", "b1", &[attachment("f.xml", INVOICE)]);
    for level in 2..=levels {
        let inner = if encoded {
            attachment("m.eml", text.as_bytes())
        } else {
            attached_message("m.eml", &text)
        };
        text = message("", &format!("b{level}"), &[inner]);
    }
    text
}

fn quickly(text: &str, limit: Option<u64>) -> Result<Vec<EmailFile>, EmailError> {
    let start = Instant::now();
    let result = match limit {
        Some(limit) => eml_files_within(text.as_bytes(), limit),
        None => eml_files(text.as_bytes()),
    };
    assert!(start.elapsed() < Duration::from_secs(2));
    result
}

#[test]
fn limiti() {
    for encoded in [false, true] {
        assert_eq!(quickly(&nested(5, encoded), None).unwrap().len(), 1);
        // Each encoded level adds a third to the size.
        for levels in [6, 12] {
            assert_eq!(
                quickly(&nested(levels, encoded), None).err(),
                Some(EmailError::TooDeep),
                "{levels} {encoded}"
            );
        }
    }

    // Multiparts inside multiparts, beyond what is opened.
    let mut deep = attachment("f.xml", INVOICE);
    for level in 0..100 {
        deep = part(
            &format!("Content-Type: multipart/mixed; boundary=\"d{level}\""),
            &format!("--d{level}\r\n{deep}\r\n--d{level}--"),
        );
    }
    assert_eq!(quickly(&deep, None).err(), Some(EmailError::TooDeep));

    // The root is a part too.
    let parts = |count| vec![part("Content-Type: text/plain", "a"); count];
    assert!(quickly(&message("", "x", &parts(999)), None).is_ok());
    for count in [1000, 20_000] {
        assert_eq!(
            quickly(&message("", "x", &parts(count)), None).err(),
            Some(EmailError::TooManyParts)
        );
    }
    // Counted across the attached messages.
    let half = message("", "y", &parts(600));
    let inner = [
        attached_message("a.eml", &half),
        attachment("b.eml", half.as_bytes()),
    ];
    assert_eq!(
        quickly(&message("", "x", &inner), None).err(),
        Some(EmailError::TooManyParts)
    );

    let two = message(
        "",
        "x",
        &[
            attachment("a.xml", &[b'a'; 600]),
            attachment("b.xml", &[b'b'; 600]),
        ],
    );
    assert_eq!(quickly(&two, Some(1200)).unwrap().len(), 2);
    assert_eq!(quickly(&two, Some(1199)).err(), Some(EmailError::TooLarge));
    // Also an attached message that has to be decoded counts.
    let wrapped = message("", "y", &[attachment("m.eml", two.as_bytes())]);
    assert_eq!(
        quickly(&wrapped, Some(1200)).err(),
        Some(EmailError::TooLarge)
    );
}

fn accepted(bytes: &[u8]) -> usize {
    match eml_files(bytes) {
        Ok(files) => files.len(),
        Err(error) => {
            assert_eq!(error, EmailError::Malformed);
            0
        }
    }
}

#[test]
fn rotto() {
    assert_eq!(eml_files(b"").err(), Some(EmailError::Malformed));
    assert_eq!(accepted(b"From: a@example.com\r\nSubject: x\r\n"), 0);

    let whole = message("", "x", &[attachment("f.xml", INVOICE)]);
    // Base64 cut in the middle, and the boundary never closed.
    assert_eq!(accepted(&whole.as_bytes()[..whole.len() / 2]), 1);
    let open = whole.replace("--x--\r\n", "");
    assert_eq!(accepted(open.as_bytes()), 1);
    for end in (0..whole.len()).step_by(37) {
        accepted(&whole.as_bytes()[..end]);
    }

    // xorshift, fixed seed: random bytes, then a real message damaged at random.
    let mut state = 0x2545_f491_4f6c_dd1d_u64;
    let mut random = move |below: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % below as u64) as usize
    };
    for case in 0..200 {
        let bytes: Vec<u8> = if case % 2 == 0 {
            (0..random(4000)).map(|_| random(256) as u8).collect()
        } else {
            let mut bytes = nested(3, case % 4 == 1).into_bytes();
            for _ in 0..1 + random(20) {
                let at = random(bytes.len());
                bytes[at] = b"\r\n-=?*;:\"\0\xff "[random(12)];
            }
            bytes
        };
        accepted(&bytes);
    }
}

/// The library skips the header fields past its limits: an attachment named in
/// one of them would be lost without a word.
#[test]
fn intestazioni_oltre_i_limiti() {
    let padding = format!("X-Riempitivo: {}\r\n", "a".repeat(1 << 20));
    let hidden = format!("{padding}{}", attachment("f.xml", INVOICE));
    let outer = message("", "x", std::slice::from_ref(&hidden));
    let inner = [
        attached_message("m.eml", &outer),
        attachment("m.eml", outer.as_bytes()),
    ];
    for text in [
        outer.clone(),
        message("", "y", &inner[..1]),
        message("", "y", &inner[1..]),
    ] {
        assert_eq!(quickly(&text, None).err(), Some(EmailError::Malformed));
    }
}

#[test]
fn stessi_byte_una_volta() {
    let text = message(
        "",
        "x",
        &[
            attachment("a.xml", INVOICE),
            attachment("copia.xml", INVOICE),
        ],
    );
    assert_eq!(names_and_pec(&read(&text)), [("a.xml", false)]);

    // Seen again inside the envelope: it does come from the PEC.
    let inner = message("", "y", &[attachment("b.xml", INVOICE)]);
    let text = message(
        "X-Trasporto: posta-certificata\r\n",
        "x",
        &[
            attachment("a.xml", INVOICE),
            attached_message("postacert.eml", &inner),
        ],
    );
    assert_eq!(names_and_pec(&read(&text)), [("a.xml", true)]);
}

#[test]
fn errori_in_italiano() {
    assert_eq!(
        EmailError::TooManyParts.to_string(),
        "Il messaggio contiene troppe parti."
    );
}
