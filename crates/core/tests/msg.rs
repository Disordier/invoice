//! Invoice files attached to `.msg` messages. The compound files are synthetic
//! and built here.

use std::io::{Cursor, Write};
use std::time::{Duration, Instant};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use cfb::{CompoundFile, Version};
use invoice_core::{
    EmailError, EmailFile, email_files, eml_files, msg_files, msg_files_within, safe_file_name,
};

const INVOICE: &[u8] = include_bytes!("fixtures/ordinaria.xml");
const SIGNED: &[u8] = include_bytes!("fixtures/ordinaria.xml.p7m");
const RECEIPT: &[u8] = include_bytes!("fixtures/metadati_MT.xml");

const LONG_NAME: &str = "3707001F";
const SHORT_NAME: &str = "3704001F";
const DATA: &str = "__substg1.0_37010102";
const EMBEDDED: &str = "__substg1.0_3701000D";

enum Attachment {
    /// Name streams, by property tag, and the bytes.
    File(Vec<(&'static str, Vec<u8>)>, Vec<u8>),
    /// A message embedded in the message.
    Message(Vec<Attachment>),
    /// An embedded message that has a name.
    NamedMessage(&'static str, Vec<Attachment>),
}

fn utf16(text: &str) -> Vec<u8> {
    text.encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect()
}

fn file(name: &str, bytes: &[u8]) -> Attachment {
    Attachment::File(vec![(LONG_NAME, utf16(name))], bytes.to_vec())
}

fn put(file: &mut CompoundFile<Cursor<Vec<u8>>>, path: &str, bytes: &[u8]) {
    file.create_stream(path).unwrap().write_all(bytes).unwrap();
}

fn fill(out: &mut CompoundFile<Cursor<Vec<u8>>>, storage: &str, attachments: &[Attachment]) {
    put(out, &format!("{storage}/__properties_version1.0"), &[0; 32]);
    for (index, attachment) in attachments.iter().enumerate() {
        let at = format!("{storage}/__attach_version1.0_#{index:08X}");
        out.create_storage(&at).unwrap();
        match attachment {
            Attachment::File(names, bytes) => {
                for (tag, name) in names {
                    put(out, &format!("{at}/__substg1.0_{tag}"), name);
                }
                put(out, &format!("{at}/{DATA}"), bytes);
            }
            Attachment::NamedMessage(name, inner) => {
                put(out, &format!("{at}/__substg1.0_{LONG_NAME}"), &utf16(name));
                let at = format!("{at}/{EMBEDDED}");
                out.create_storage(&at).unwrap();
                fill(out, &at, inner);
            }
            Attachment::Message(inner) => {
                let at = format!("{at}/{EMBEDDED}");
                out.create_storage(&at).unwrap();
                fill(out, &at, inner);
            }
        }
    }
}

/// A message as Outlook saves it, with sectors of 512 bytes.
fn msg(attachments: &[Attachment]) -> Vec<u8> {
    let mut out = CompoundFile::create_with_version(Version::V3, Cursor::new(Vec::new())).unwrap();
    fill(&mut out, "", attachments);
    out.flush().unwrap();
    out.into_inner().into_inner()
}

fn read(bytes: &[u8]) -> Vec<EmailFile> {
    msg_files(bytes).unwrap()
}

fn names_and_pec(files: &[EmailFile]) -> Vec<(&str, bool)> {
    files
        .iter()
        .map(|f| (f.name.as_str(), f.from_pec))
        .collect()
}

#[test]
fn allegato_semplice() {
    let big = [b'a'; 10_000];
    let files = read(&msg(&[
        file("note.pdf", b"%PDF"),
        file("IT01234567890_00001.xml", INVOICE),
        file("grande.xml.p7m", &big),
        file("copia.xml", INVOICE),
    ]));
    assert_eq!(
        names_and_pec(&files),
        [
            ("IT01234567890_00001.xml", false),
            ("grande.xml.p7m", false)
        ]
    );
    assert_eq!(files[0].bytes, INVOICE);
    assert_eq!(files[1].bytes, big);
}

#[test]
fn nome_lungo_e_nome_corto() {
    let both = Attachment::File(
        vec![
            (SHORT_NAME, utf16("FATTUR~1.XML")),
            (LONG_NAME, utf16("fattura città.xml")),
        ],
        b"<a/>".to_vec(),
    );
    let short = Attachment::File(vec![(SHORT_NAME, utf16("CORTO.XML"))], b"<b/>".to_vec());
    // 8-bit strings, in Windows-1252 and in UTF-8, with and without the zero.
    let ansi = Attachment::File(
        vec![("3707001E", b"per\xf2.xml\0".to_vec())],
        b"<c/>".to_vec(),
    );
    let utf8 = Attachment::File(
        vec![("3704001E", "così.xml".as_bytes().to_vec())],
        b"<d/>".to_vec(),
    );
    let empty = Attachment::File(
        vec![(LONG_NAME, utf16("")), (SHORT_NAME, utf16("RIPIEGO.XML"))],
        b"<e/>".to_vec(),
    );
    let unnamed = Attachment::File(Vec::new(), b"<f/>".to_vec());
    let files = read(&msg(&[both, short, ansi, utf8, empty, unnamed]));
    assert_eq!(
        files.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(),
        [
            "fattura città.xml",
            "CORTO.XML",
            "però.xml",
            "così.xml",
            "RIPIEGO.XML"
        ]
    );
}

#[test]
fn nomi_ostili() {
    let long = format!("{}.xml", "a".repeat(300));
    let names = ["../../a.xml", r"C:\x\b.xml", "a\u{202E}lmx.xml", &long];
    let attachments: Vec<_> = names
        .iter()
        .enumerate()
        .map(|(i, name)| file(name, format!("<a n=\"{i}\"/>").as_bytes()))
        .collect();
    let files = read(&msg(&attachments));
    assert_eq!(files.len(), names.len());
    for file in &files {
        let name = &file.name;
        assert!(!name.contains(['/', '\\', ':', '\u{202E}']), "{name}");
        assert!(!name.contains("..") && !name.starts_with('.'), "{name}");
        assert_eq!(*name, safe_file_name(name, None, 0));
    }

    // A name too long to be one is not read at all.
    let huge = format!("{}.xml", "a".repeat(40_000));
    assert_eq!(
        msg_files(&msg(&[file(&huge, b"<a/>")])).err(),
        Some(EmailError::Malformed)
    );
}

#[test]
fn messaggio_incorporato() {
    let inner = Attachment::Message(vec![file("dentro.xml", INVOICE)]);
    let files = read(&msg(&[inner, file("fuori.xml", RECEIPT)]));
    assert_eq!(
        names_and_pec(&files),
        [("dentro.xml", false), ("fuori.xml", false)]
    );
    assert_eq!(files[0].bytes, INVOICE);
}

/// An `.eml` message with one attachment; `boundary` must differ from those of
/// the messages inside.
fn eml_around(boundary: &str, name: &str, content: &str) -> String {
    format!(
        "From: a@example.com\r\nMIME-Version: 1.0\r\n\
         Content-Type: multipart/mixed; boundary={boundary}\r\n\r\n\
         --{boundary}\r\nContent-Type: application/octet-stream\r\n\
         Content-Disposition: attachment; filename=\"{name}\"\r\n\r\n\
         {content}\r\n--{boundary}--\r\n"
    )
}

fn eml(name: &str, content: &str) -> String {
    eml_around("b", name, content)
}

#[test]
fn postacert_in_msg() {
    let postacert = eml("IT01234567890_00002.xml", "<a/>");
    let files = read(&msg(&[
        file("daticert.xml", b"<postacert/>"),
        file("POSTACERT.eml", postacert.as_bytes()),
    ]));
    assert_eq!(
        names_and_pec(&files),
        [("daticert.xml", false), ("IT01234567890_00002.xml", true)]
    );
    assert_eq!(files[1].bytes, b"<a/>");

    // Messages inside the message inside the envelope come from it too.
    let nested = eml(
        "m.eml",
        &eml("a.xml", "<a/>")
            .replace("=b", "=c")
            .replace("--b", "--c"),
    );
    let files = read(&msg(&[file("postacert.eml", nested.as_bytes())]));
    assert_eq!(names_and_pec(&files), [("a.xml", true)]);

    // Another name is not the envelope; an unreadable message hides nothing.
    let files = read(&msg(&[
        file("inoltro.eml", postacert.as_bytes()),
        file("vuoto.eml", b""),
        file("b.xml", b"<b/>"),
    ]));
    assert_eq!(
        names_and_pec(&files),
        [("IT01234567890_00002.xml", false), ("b.xml", false)]
    );
}

#[test]
fn messaggio_incorporato_di_nome_postacert() {
    let files = read(&msg(&[
        Attachment::NamedMessage("postacert.eml", vec![file("dentro.xml", INVOICE)]),
        file("fuori.xml", RECEIPT),
    ]));
    assert_eq!(
        names_and_pec(&files),
        [("dentro.xml", true), ("fuori.xml", false)]
    );
}

/// [`eml_around`] for bytes that have to be encoded.
fn eml_encoded(boundary: &str, name: &str, content: &[u8]) -> String {
    eml_around(boundary, name, &STANDARD.encode(content)).replace(
        "application/octet-stream\r\n",
        "application/octet-stream\r\nContent-Transfer-Encoding: base64\r\n",
    )
}

#[test]
fn msg_allegato_a_eml() {
    let inner = msg(&[file("a.xml", INVOICE)]);
    let text = eml_encoded("b", "Inoltro.MSG", &inner);
    let files = eml_files(text.as_bytes()).unwrap();
    assert_eq!(names_and_pec(&files), [("a.xml", false)]);
    assert_eq!(files[0].bytes, INVOICE);

    // Inside a PEC envelope it comes from the PEC.
    let envelope = eml_encoded("c", "postacert.eml", text.as_bytes()).replace(
        "MIME-Version",
        "X-Trasporto: posta-certificata\r\nMIME-Version",
    );
    let files = eml_files(envelope.as_bytes()).unwrap();
    assert_eq!(names_and_pec(&files), [("a.xml", true)]);
}

#[test]
fn msg_allegato_come_file_a_msg() {
    let inner = msg(&[file("a.xml", INVOICE)]);
    let outer = msg(&[file("inoltro.msg", &inner), file("b.xml", b"<b/>")]);
    assert_eq!(
        names_and_pec(&read(&outer)),
        [("a.xml", false), ("b.xml", false)]
    );
    let envelope = msg(&[file(
        "postacert.eml",
        eml_encoded("b", "i.msg", &inner).as_bytes(),
    )]);
    assert_eq!(names_and_pec(&read(&envelope)), [("a.xml", true)]);

    // What is not a compound file, or cannot be read, hides nothing.
    let outer = msg(&[
        file("testo.msg", b"testo"),
        file("rotto.msg", &inner[..600]),
        file("b.xml", b"<b/>"),
    ]);
    assert_eq!(names_and_pec(&read(&outer)), [("b.xml", false)]);
}

/// `levels` messages one inside the other, `.msg` and `.eml` in turn, each
/// attached as a file; `msg_inside` says which the innermost is.
fn alternating(levels: usize, msg_inside: bool) -> Vec<u8> {
    let mut is_msg = msg_inside;
    let mut bytes = if is_msg {
        msg(&[file("f.xml", INVOICE)])
    } else {
        eml("f.xml", "<a/>").into_bytes()
    };
    for level in 1..levels {
        let name = if is_msg { "m.msg" } else { "m.eml" };
        is_msg = !is_msg;
        bytes = if is_msg {
            msg(&[file(name, &bytes)])
        } else {
            eml_encoded(&format!("a{level}"), name, &bytes).into_bytes()
        };
    }
    bytes
}

#[test]
fn profondita_alternando_i_due_formati() {
    for msg_inside in [false, true] {
        assert_eq!(
            email_files(&alternating(5, msg_inside)).unwrap().len(),
            1,
            "{msg_inside}"
        );
        assert_eq!(
            email_files(&alternating(6, msg_inside)).err(),
            Some(EmailError::TooDeep),
            "{msg_inside}"
        );
    }
}

/// `levels` messages one inside the other, the innermost with an invoice.
fn nested(levels: usize) -> Vec<Attachment> {
    let mut attachments = vec![file("f.xml", INVOICE)];
    for _ in 1..levels {
        attachments = vec![Attachment::Message(attachments)];
    }
    attachments
}

/// `msg_levels` `.msg` messages one inside the other, the innermost with
/// `eml_levels` more of `.eml`.
fn mixed(msg_levels: usize, eml_levels: usize) -> Vec<u8> {
    let mut text = eml("f.xml", "<a/>");
    for level in 1..eml_levels {
        text = eml_around(&format!("e{level}"), "m.eml", &text);
    }
    let mut attachments = vec![file("m.eml", text.as_bytes())];
    for _ in 1..msg_levels {
        attachments = vec![Attachment::Message(attachments)];
    }
    msg(&attachments)
}

fn quickly(bytes: &[u8]) -> Result<Vec<EmailFile>, EmailError> {
    let start = Instant::now();
    let result = msg_files(bytes);
    assert!(start.elapsed() < Duration::from_secs(2));
    result
}

#[test]
fn limiti() {
    assert_eq!(quickly(&msg(&nested(5))).unwrap().len(), 1);
    for levels in [6, 12] {
        assert_eq!(
            quickly(&msg(&nested(levels))).err(),
            Some(EmailError::TooDeep)
        );
    }
    // Counted together with the `.eml` messages inside.
    assert_eq!(quickly(&mixed(2, 3)).unwrap().len(), 1);
    for (msg_levels, eml_levels) in [(2, 4), (5, 1)] {
        assert_eq!(
            quickly(&mixed(msg_levels, eml_levels)).err(),
            Some(EmailError::TooDeep),
            "{msg_levels} {eml_levels}"
        );
    }

    let parts = |count| -> Vec<_> { (0..count).map(|_| file("a.pdf", b"a")).collect() };
    assert!(quickly(&msg(&parts(1000))).is_ok());
    assert_eq!(
        quickly(&msg(&parts(1001))).err(),
        Some(EmailError::TooManyParts)
    );
    let split = [
        Attachment::Message(parts(600)),
        Attachment::Message(parts(600)),
    ];
    assert_eq!(quickly(&msg(&split)).err(), Some(EmailError::TooManyParts));
    // The parts of an `.eml` inside count too.
    let mut most = parts(998);
    most.push(file("m.eml", eml("a.xml", "<a/>").as_bytes()));
    assert_eq!(quickly(&msg(&most)).err(), Some(EmailError::TooManyParts));

    let two = msg(&[file("a.xml", &[b'a'; 600]), file("b.xml", &[b'b'; 600])]);
    assert_eq!(msg_files_within(&two, 1200).unwrap().len(), 2);
    assert_eq!(
        msg_files_within(&two, 1199).err(),
        Some(EmailError::TooLarge)
    );
    // An attached `.eml` counts, and so does what it holds.
    let text = eml("a.xml", &"a".repeat(600));
    let wrapped = msg(&[file("m.eml", text.as_bytes())]);
    let total = text.len() as u64 + 600;
    assert_eq!(msg_files_within(&wrapped, total).unwrap().len(), 1);
    assert_eq!(
        msg_files_within(&wrapped, total - 1).err(),
        Some(EmailError::TooLarge)
    );
}

/// Sets the length that the directory declares for the stream `name`.
fn declare(bytes: &mut [u8], name: &str, len: u64) {
    let name = utf16(name);
    let at = bytes
        .windows(name.len())
        .position(|window| window == name)
        .unwrap();
    bytes[at + 120..at + 128].copy_from_slice(&len.to_le_bytes());
}

fn accepted(bytes: &[u8]) {
    if let Err(error) = msg_files(bytes) {
        // Damage may also fake an excess of something.
        assert!(
            matches!(
                error,
                EmailError::Malformed | EmailError::TooDeep | EmailError::TooLarge
            ),
            "{error:?}"
        );
    }
}

#[test]
fn rotto() {
    for bytes in [&b""[..], b"testo", &[0xd0, 0xcf, 0x11, 0xe0]] {
        assert_eq!(msg_files(bytes).err(), Some(EmailError::Malformed));
    }

    let whole = msg(&[
        file("a.xml", INVOICE),
        Attachment::Message(vec![file("b.xml.p7m", SIGNED)]),
        file("postacert.eml", eml("c.xml", "<a/>").as_bytes()),
    ]);
    assert_eq!(msg_files(&whole).unwrap().len(), 3);
    for end in (0..whole.len()).step_by(211) {
        accepted(&whole[..end]);
    }
    assert_eq!(
        msg_files(&whole[..whole.len() / 2]).err(),
        Some(EmailError::Malformed)
    );

    // Longer than the file, then only longer than what the file holds.
    let one = msg(&[file("a.xml", &[b'a'; 5000])]);
    for len in [
        u64::MAX,
        1 << 31,
        one.len() as u64 + 1,
        one.len() as u64 - 1,
    ] {
        let mut bytes = one.clone();
        declare(&mut bytes, DATA, len);
        assert_eq!(
            msg_files(&bytes).err(),
            Some(EmailError::Malformed),
            "{len}"
        );
    }

    // xorshift, fixed seed: the message damaged at random.
    let mut state = 0x2545_f491_4f6c_dd1d_u64;
    let mut random = move |below: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % below as u64) as usize
    };
    for _ in 0..200 {
        let mut bytes = whole.clone();
        for _ in 0..1 + random(20) {
            let at = random(bytes.len());
            bytes[at] = [0, 1, 2, 5, 0x7f, 0x80, 0xfe, 0xff][random(8)];
        }
        accepted(&bytes);
    }
}

#[test]
fn email_files_sceglie() {
    let outlook = msg(&[file("a.xml", INVOICE)]);
    assert_eq!(
        outlook[..8],
        [0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1]
    );
    assert_eq!(email_files(&outlook).unwrap(), read(&outlook));

    let text = eml("a.xml", "<a/>");
    assert_eq!(
        email_files(text.as_bytes()).unwrap(),
        eml_files(text.as_bytes()).unwrap()
    );
    assert_eq!(
        email_files(&outlook[..100]).err(),
        msg_files(&outlook[..100]).err()
    );
    assert_eq!(email_files(b"").err(), Some(EmailError::Malformed));
}
