use std::io::{Cursor, Read, Write};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use invoice_core::{
    AttachmentError, AttachmentInfo, ParseError, Unavailable, each_attachment, inspect_attachments,
    is_control_or_bidi, list_attachments, read_attachment, read_attachment_within, safe_file_name,
};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

fn fx(name: &str) -> Vec<u8> {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(path).unwrap()
}

/// An invoice whose only body carries the given `Allegati` content.
fn invoice(allegati: &str) -> Vec<u8> {
    format!(
        "<FatturaElettronica><FatturaElettronicaBody><Allegati>{allegati}</Allegati>\
         </FatturaElettronicaBody></FatturaElettronica>"
    )
    .into_bytes()
}

fn with_data(name: &str, data: &str) -> Vec<u8> {
    invoice(&format!(
        "<NomeAttachment>{name}</NomeAttachment><Attachment>{data}</Attachment>"
    ))
}

fn zipped(name: &str, zip: &[u8]) -> Vec<u8> {
    invoice(&format!(
        "<NomeAttachment>{name}</NomeAttachment>\
         <AlgoritmoCompressione>zip</AlgoritmoCompressione>\
         <Attachment>{}</Attachment>",
        STANDARD.encode(zip)
    ))
}

/// A zip with the given entries; names ending in `/` are directories.
fn zip_of(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, content) in entries {
        if name.ends_with('/') {
            writer.add_directory(*name, options).unwrap();
        } else {
            writer.start_file(*name, options).unwrap();
            writer.write_all(content).unwrap();
        }
    }
    writer.finish().unwrap().into_inner()
}

/// Overwrites a 16-bit field in every local and central header.
fn patch_headers(zip: &mut [u8], local_at: usize, central_at: usize, value: u16) {
    for i in 0..zip.len() - 4 {
        let at = match &zip[i..i + 4] {
            b"PK\x03\x04" => i + local_at,
            b"PK\x01\x02" => i + central_at,
            _ => continue,
        };
        zip[at..at + 2].copy_from_slice(&value.to_le_bytes());
    }
}

fn read_first(xml: &[u8]) -> Result<(String, Vec<u8>), AttachmentError> {
    read_attachment(xml, 0, 0).map(|a| (a.file_name, a.bytes))
}

fn info(index: u32, name: &str, format: Option<&str>, zip: bool, size: u64) -> AttachmentInfo {
    AttachmentInfo {
        index,
        name: name.into(),
        format: format.map(Into::into),
        compression: zip.then(|| "ZIP".into()),
        size,
    }
}

#[test]
fn lists_every_attachment() {
    assert_eq!(
        list_attachments(&fx("allegati.xml"), 0).unwrap(),
        [
            info(0, "nota.txt", None, false, 4),
            info(1, "doc", Some("PDF"), false, 8),
            info(2, "dati.txt", Some("TXT"), true, 129),
            info(3, "../../evil.sh", None, false, 10),
        ]
    );
}

#[test]
fn reads_attachments() {
    let xml = fx("allegati.xml");
    let read = |index| read_attachment(&xml, 0, index).unwrap();
    assert_eq!(read(0).bytes, b"ciao");
    assert_eq!(read(0).file_name, "nota.txt");
    assert_eq!(read(1).file_name, "doc.pdf");
    assert_eq!(read(1).bytes, b"%PDF-1.4");
    assert_eq!(read(2).bytes, b"zippato");
    assert_eq!(read(2).file_name, "dati.txt");
    assert_eq!(read(3).file_name, "evil.sh");
    assert!(matches!(
        read_attachment(&xml, 0, 9),
        Err(AttachmentError::NotFound)
    ));
}

#[test]
fn body_index_is_zero_based() {
    let xml = String::from_utf8(fx("lotto.xml")).unwrap().replacen(
        "</FatturaElettronicaBody>",
        "<Allegati><NomeAttachment>a</NomeAttachment><Attachment>Y2lhbw==</Attachment>\
         </Allegati></FatturaElettronicaBody>",
        1,
    );
    let xml = xml.as_bytes();
    assert_eq!(list_attachments(xml, 0).unwrap().len(), 1);
    assert_eq!(list_attachments(xml, 1).unwrap(), []);
    assert!(matches!(
        list_attachments(xml, 3),
        Err(AttachmentError::NotFound)
    ));
    assert!(matches!(
        read_attachment(xml, 3, 0),
        Err(AttachmentError::NotFound)
    ));
}

#[test]
fn base64_may_be_wrapped_and_unpadded() {
    for data in [
        "\n      Y2lh\r\n\tbw==\n    ",
        "Y2lhbw",
        " Y2 lh\nbw ",
        "Y2lh&#13;\nbw==",
    ] {
        let xml = with_data("a.txt", data);
        assert_eq!(list_attachments(&xml, 0).unwrap()[0].size, 4, "{data:?}");
        assert_eq!(read_first(&xml).unwrap().1, b"ciao", "{data:?}");
    }
}

#[test]
fn broken_base64_is_listed_but_not_read() {
    for xml in [
        with_data("a.txt", "non*base64!"),
        with_data("a.txt", ""),
        invoice("<NomeAttachment>a.txt</NomeAttachment>"),
    ] {
        assert_eq!(list_attachments(&xml, 0).unwrap()[0].size, 0);
        assert!(matches!(read_first(&xml), Err(AttachmentError::Decode(_))));
    }
}

#[test]
fn takes_the_only_file_of_a_zip_skipping_directories() {
    let zip = zip_of(&[("cartella/", b""), ("../../cartella/x.bin", b"dentro")]);
    let (name, bytes) = read_first(&zipped("dati.txt", &zip)).unwrap();
    assert_eq!(
        (name.as_str(), bytes.as_slice()),
        ("dati.txt", &b"dentro"[..])
    );
}

#[test]
fn returns_a_zip_with_several_files_as_it_is() {
    let zip = zip_of(&[("a.txt", b"uno"), ("b.txt", b"due")]);
    for (name, expected) in [
        ("documenti.pdf", "documenti.zip"),
        ("documenti", "documenti.zip"),
        ("Documenti.ZIP", "Documenti.ZIP"),
    ] {
        let (file_name, bytes) = read_first(&zipped(name, &zip)).unwrap();
        assert_eq!(file_name, expected);
        assert_eq!(bytes, zip);
    }
}

#[test]
fn refuses_unusable_zips() {
    let mut encrypted = zip_of(&[("a.txt", b"uno")]);
    patch_headers(&mut encrypted, 6, 8, 1);
    let mut encrypted_pair = zip_of(&[("a.txt", b"uno"), ("b.txt", b"due")]);
    patch_headers(&mut encrypted_pair, 6, 8, 1);
    let mut unsupported = zip_of(&[("a.txt", b"uno")]);
    patch_headers(&mut unsupported, 8, 10, 12); // bzip2
    let no_files = zip_of(&[("vuota/", b"")]);
    let not_a_zip = b"ciao".to_vec();

    for zip in [encrypted, encrypted_pair, unsupported, no_files, not_a_zip] {
        assert!(matches!(
            read_first(&zipped("a.txt", &zip)),
            Err(AttachmentError::Decode(_))
        ));
    }
}

#[test]
fn parse_errors_are_reported() {
    assert!(matches!(
        list_attachments(b"<altro/>", 0),
        Err(AttachmentError::Parse(ParseError::NotAnInvoice))
    ));
    assert!(matches!(
        read_attachment(&fx("xxe.xml"), 0, 0),
        Err(AttachmentError::Parse(ParseError::Forbidden(_)))
    ));
}

#[test]
fn error_messages_do_not_quote_the_file() {
    assert_eq!(
        AttachmentError::NotFound.to_string(),
        "allegato non trovato"
    );
    let error = read_first(&with_data("segreto.txt", "segreto!")).unwrap_err();
    assert_eq!(
        error.to_string(),
        "allegato non leggibile: codifica base64 non valida"
    );
}

#[test]
fn safe_names_pinned_by_the_plan() {
    assert_eq!(safe_file_name("", None, 2), "allegato_2");
    assert_eq!(safe_file_name("a/b\\c:d", None, 0), "abcd");
}

#[test]
fn safe_names_drop_dangerous_characters() {
    assert_eq!(safe_file_name("../../evil.sh", None, 0), "evil.sh");
    assert_eq!(safe_file_name("a<b>c\"d|e?f*g", None, 0), "abcdefg");
    assert_eq!(
        safe_file_name("a\0b\nc\u{1b}d\u{7f}e\u{85}f", None, 0),
        "abcdef"
    );
    assert_eq!(
        safe_file_name("fattura\u{202e}fdp.exe", None, 0),
        "fatturafdp.exe"
    );
    assert_eq!(safe_file_name("a....b", None, 0), "ab");
    for empty in [".", "..", "...", " . . ", "/\\", "\n"] {
        assert_eq!(safe_file_name(empty, None, 7), "allegato_7", "{empty:?}");
    }
}

#[test]
fn safe_names_strip_trailing_dots_and_spaces() {
    assert_eq!(safe_file_name("nota.txt. . ", None, 0), "nota.txt");
}

#[test]
fn safe_names_add_the_format_when_there_is_no_extension() {
    assert_eq!(safe_file_name("doc", Some("PDF"), 0), "doc.pdf");
    assert_eq!(safe_file_name("doc.txt", Some("PDF"), 0), "doc.txt");
    assert_eq!(
        safe_file_name("Fattura n. 5", Some("PDF"), 0),
        "Fattura n. 5.pdf"
    );
    assert_eq!(safe_file_name("", Some("XML"), 3), "allegato_3.xml");
    assert_eq!(safe_file_name("doc", Some("../.p d/f. "), 0), "doc.pdf");
    assert_eq!(safe_file_name("doc", Some("..."), 0), "doc");
}

#[test]
fn safe_names_neutralise_windows_devices() {
    for name in [
        "CON",
        "prn",
        "Aux.txt",
        "nul.tar.gz",
        "COM1",
        "com9.pdf",
        "LPT1",
        "lpt9 .x",
    ] {
        assert_eq!(safe_file_name(name, None, 0), format!("_{name}"));
    }
    assert_eq!(safe_file_name("CON.", None, 0), "_CON");
    assert_eq!(safe_file_name("con", Some("PDF"), 0), "_con.pdf");
    for name in ["CONTO.pdf", "COM0", "COM10", "LPT", "nullo"] {
        assert_eq!(safe_file_name(name, None, 0), name);
    }
}

#[test]
fn safe_names_are_capped_keeping_the_extension() {
    let long = safe_file_name(&format!("{}.pdf", "a".repeat(300)), None, 0);
    assert_eq!(long, format!("{}.pdf", "a".repeat(146)));
    assert_eq!(safe_file_name(&"b".repeat(300), None, 0), "b".repeat(150));
    // Truncation must not leave a trailing dot or uncover a device name.
    let dotted = format!("{}.{}", "c".repeat(149), "d ".repeat(20));
    assert_eq!(safe_file_name(&dotted, None, 0), "c".repeat(149));
    // Spaces alone would become one.
    let device = format!("CON{} x", " .".repeat(100));
    assert_eq!(safe_file_name(&device, None, 0), "_CON");
    // File systems also limit the length in bytes.
    let wide = safe_file_name(&format!("{}.pdf", "€".repeat(300)), None, 0);
    assert!(
        wide.len() <= 255 && wide.ends_with("€.pdf"),
        "{}",
        wide.len()
    );
}

#[test]
fn safe_names_keep_non_ascii_letters() {
    assert_eq!(safe_file_name("Però.pdf", None, 0), "Però.pdf");
}

#[test]
fn a_capped_name_survives_a_multi_file_zip() {
    let zip = zip_of(&[("a", b"1"), ("b", b"2")]);
    let (name, _) = read_first(&zipped(&"a".repeat(300), &zip)).unwrap();
    assert_eq!(name, format!("{}.zip", "a".repeat(146)));
}

#[test]
fn safe_names_never_lose_the_stem() {
    let dots = ". ".repeat(100) + "x";
    assert_eq!(safe_file_name(&dots, None, 0), "x");
    assert_eq!(safe_file_name(&dots, Some("pdf"), 0), "x.pdf");
    assert_eq!(safe_file_name(".bashrc", None, 0), "bashrc");
    assert_eq!(safe_file_name(" . .profile", None, 0), "profile");
    assert_eq!(safe_file_name("...", None, 4), "allegato_4");
    assert_eq!(safe_file_name("...", Some("pdf"), 4), "allegato_4.pdf");
}

/// Names built from hostile fragments by a fixed-seed xorshift generator.
#[test]
fn safe_names_hold_their_guarantees_on_hostile_input() {
    const FRAGMENTS: [&str; 24] = [
        ".", "..", " ", "\t", "\u{a0}", "/", "\\", ":", "*", "\0", "\n", "\u{85}", "\u{202e}",
        "CON", "nul", "com1", "LPT9", "zip", "a", "pdf", "è", "€", "😀", "_",
    ];
    let mut state: u64 = 0x2545_f491_4f6c_dd1d;
    let mut next = move |bound: u64| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state % bound
    };
    let formats = [None, Some("pdf"), Some("..."), Some("../X M L"), Some("")];

    for round in 0..600 {
        let mut name = String::new();
        for _ in 0..next(12) {
            let fragment = FRAGMENTS[next(FRAGMENTS.len() as u64) as usize];
            let times = if next(5) == 0 { next(200) + 1 } else { 1 };
            name.push_str(&fragment.repeat(times as usize));
        }
        let format = formats[next(formats.len() as u64) as usize];
        let result = safe_file_name(&name, format, round);
        let context = format!("{name:?} {format:?} -> {result:?}");

        assert!(
            !result.is_empty() && result != "." && result != "..",
            "{context}"
        );
        assert!(!result.contains(['/', '\\']), "{context}");
        assert!(!result.chars().any(char::is_control), "{context}");
        // A leading dot would mean a hidden file with nothing but an extension.
        assert!(!result.starts_with('.'), "{context}");
        assert!(!result.ends_with(['.', ' ']), "{context}");
        assert!(
            result.chars().count() <= 150 && result.len() <= 255,
            "{context}"
        );
    }
}

fn named_zip(name: &str, format: Option<&str>, files: &[(&str, &[u8])]) -> String {
    let format = format.map_or(String::new(), |f| {
        format!("<FormatoAttachment>{f}</FormatoAttachment>")
    });
    let xml = invoice(&format!(
        "<NomeAttachment>{name}</NomeAttachment>\
         <AlgoritmoCompressione>ZIP</AlgoritmoCompressione>{format}\
         <Attachment>{}</Attachment>",
        STANDARD.encode(zip_of(files))
    ));
    read_first(&xml).unwrap().0
}

#[test]
fn an_expanded_file_is_not_named_like_a_zip() {
    let one: &[(&str, &[u8])] = &[("dentro", b"1")];
    assert_eq!(named_zip("x.zip", Some("PDF"), one), "x.pdf");
    assert_eq!(named_zip("x.pdf.zip", None, one), "x.pdf");
    assert_eq!(named_zip("x.pdf.zip", Some("PDF"), one), "x.pdf");
    assert_eq!(named_zip("x.zip", None, one), "x");
    assert_eq!(named_zip("x.ZIP.Zip", None, one), "x");
    assert_eq!(named_zip("x.zip", Some("ZIP"), one), "x");
    assert_eq!(named_zip("x", Some("zip"), one), "x");
    assert_eq!(named_zip("CON.zip", None, one), "_CON");
    // Truncation can uncover a `.zip` in the middle of a long name.
    let long = format!("{}.zip and more", "a".repeat(146));
    assert_eq!(named_zip(&long, None, one), "a".repeat(146));
}

#[test]
fn a_returned_zip_is_named_like_one() {
    let two: &[(&str, &[u8])] = &[("a", b"1"), ("b", b"2")];
    assert_eq!(named_zip("x", None, two), "x.zip");
    assert_eq!(named_zip("x.zip", None, two), "x.zip");
    assert_eq!(named_zip("x.zip", Some("ZIP"), two), "x.zip");
}

#[test]
fn the_less_known_device_names_of_windows_are_escaped() {
    for name in ["CONIN$", "conout$.txt", "COM¹", "com².log", "LPT³.pdf"] {
        assert_eq!(safe_file_name(name, None, 0), format!("_{name}"));
    }
    assert_eq!(safe_file_name("CONIN$ . .", None, 0), "_CONIN$");
    for name in ["CONIN.pdf", "COM⁴", "LPT¹0"] {
        assert_eq!(safe_file_name(name, None, 0), name);
    }
}

/// The first `len` bytes of what is looked at.
fn first(len: u64) -> impl FnMut(&mut dyn Read) -> Vec<u8> {
    move |content| {
        let mut head = Vec::new();
        // What cannot be read is told by who asked to look.
        let _ = content.take(len).read_to_end(&mut head);
        head
    }
}

#[test]
fn inspecting_tells_what_reading_would_give() {
    let zip = zip_of(&[("x", b"%PDF-1.4 rest")]);
    let two = zip_of(&[("a.pdf", b"%PDF-1.4"), ("b.pdf", b"%PDF-1.4")]);
    let xml = invoice_of(&[
        ("uno", None, b"%PDF-1.7 rest"),
        ("due.pdf", Some("ZIP"), &zip),
        ("tre.zip", Some("ZIP"), &zip),
        ("quattro.pdf", Some("ZIP"), &two),
        ("corto", None, b"ab"),
    ]);
    // Read in part or all: the size is that of the whole content.
    for len in [5, u64::MAX] {
        let found = inspect_attachments(&xml, 0, first(len)).unwrap();
        assert_eq!(found.len(), 5);
        for (index, seen) in (0..).zip(&found) {
            let read = read_attachment(&xml, 0, index).unwrap();
            let start = read.bytes.len().min(len.try_into().unwrap_or(usize::MAX));
            assert_eq!(seen.index, index);
            assert_eq!(seen.file_name, read.file_name, "{index}");
            assert_eq!(seen.size, Ok(read.bytes.len() as u64), "{index}");
            assert_eq!(seen.seen.as_deref(), Some(&read.bytes[..start]), "{index}");
        }
    }
}

#[test]
fn the_format_told_is_that_of_what_reading_would_give() {
    let zip = zip_of(&[("x", b"ciao")]);
    let two = zip_of(&[("a", b"1"), ("b", b"2")]);
    let with_format = |algorithm: &str, format: &str, data: &[u8]| {
        let xml = invoice(&format!(
            "<NomeAttachment>n</NomeAttachment><FormatoAttachment>{format}</FormatoAttachment>\
             <AlgoritmoCompressione>{algorithm}</AlgoritmoCompressione>\
             <Attachment>{}</Attachment>",
            STANDARD.encode(data)
        ));
        inspect_attachments(&xml, 0, first(0))
            .unwrap()
            .remove(0)
            .format
    };
    assert_eq!(with_format("ZIP", "PDF", &zip).as_deref(), Some("PDF"));
    // The format of the envelope is not that of its content.
    assert_eq!(with_format("ZIP", "zip", &zip), None);
    assert_eq!(with_format("ZIP", "PDF", &two).as_deref(), Some("ZIP"));
    assert_eq!(with_format("RAR", "PDF", b"x").as_deref(), Some("PDF"));
}

#[test]
fn inspecting_what_cannot_be_read_says_so() {
    // The last byte of the data is changed: it is found only at its end.
    let mut damaged = zip_of(&[("x", &[b'a'; 5000])]);
    let crc = damaged.windows(4).position(|w| w == b"PK\x01\x02").unwrap() + 16;
    damaged[crc] ^= 1;
    damaged[14] ^= 1;
    let xml = invoice_of(&[
        ("rotto.pdf", Some("ZIP"), b"not a zip"),
        ("guasto", Some("ZIP"), &damaged),
    ]);
    for found in inspect_attachments(&xml, 0, first(u64::MAX - 1))
        .into_iter()
        .flatten()
    {
        assert_eq!(found.size, Err(Unavailable::Broken), "{}", found.file_name);
        assert_eq!(found.seen, None);
    }
    let base64 = invoice("<NomeAttachment>x</NomeAttachment><Attachment>%</Attachment>");
    let found = inspect_attachments(&base64, 0, first(1)).unwrap().remove(0);
    assert_eq!(
        (found.file_name.as_str(), found.size),
        ("x", Err(Unavailable::Broken))
    );
}

#[test]
fn each_attachment_is_extracted_as_by_itself() {
    let zip = zip_of(&[("x", b"%PDF-1.4")]);
    let xml = invoice_of(&[
        ("uno", None, b"1"),
        ("salta", None, b"2"),
        ("rotto.pdf", Some("ZIP"), b"not a zip"),
        ("foto.zip", Some("ZIP"), &zip),
    ]);
    let mut seen = Vec::new();
    let count = each_attachment(
        &xml,
        0,
        |index| index != 1,
        |index, result| {
            seen.push((index, result.map_err(|(name, _)| name)));
        },
    )
    .unwrap();
    assert_eq!(count, 4);
    let read = |index| Ok(read_attachment(&xml, 0, index).unwrap());
    assert_eq!(
        seen,
        [
            (0, read(0)),
            (2, Err("rotto.pdf".to_string())),
            (3, read(3))
        ]
    );
}

#[test]
fn zero_width_characters_and_runs_of_spaces_leave_a_name() {
    let name = "fat\u{200b}tura\u{2028}.pdf \u{a0}  \u{3000} \u{2060}\u{feff}\u{200d}.exe";
    assert_eq!(safe_file_name(name, None, 0), "fattura.pdf .exe");
    for c in [
        '\u{200b}', '\u{200c}', '\u{2029}', '\u{202f}', '\u{2061}', '\u{2069}', '\u{feff}',
    ] {
        assert!(is_control_or_bidi(c), "{c:?}");
    }
    assert!(!is_control_or_bidi(' '));
}

#[test]
fn reading_within_a_limit_refuses_what_is_larger() {
    let zip = zip_of(&[("a", &[0; 1000])]);
    let two = zip_of(&[("a", &[1; 10]), ("b", &[2; 10])]);
    let xml = invoice_of(&[
        ("plain", None, &[7; 1000]),
        ("zipped", Some("ZIP"), &zip),
        ("many", Some("ZIP"), &two),
    ]);
    let size = |index, limit| read_attachment_within(&xml, 0, index, limit).map(|a| a.bytes.len());
    for index in [0, 1] {
        assert_eq!(size(index, 1000).unwrap(), 1000);
        assert!(matches!(size(index, 999), Err(AttachmentError::TooLarge)));
    }
    assert_eq!(size(2, two.len() as u64).unwrap(), two.len());
    assert!(matches!(
        size(2, two.len() as u64 - 1),
        Err(AttachmentError::TooLarge)
    ));
    assert!(matches!(size(3, 1000), Err(AttachmentError::NotFound)));
}

/// An invoice with these attachments: name, algorithm and content.
fn invoice_of(attachments: &[(&str, Option<&str>, &[u8])]) -> Vec<u8> {
    let all: Vec<String> = attachments
        .iter()
        .map(|(name, algorithm, data)| {
            let algorithm = algorithm.map_or(String::new(), |a| {
                format!("<AlgoritmoCompressione>{a}</AlgoritmoCompressione>")
            });
            format!(
                "<NomeAttachment>{name}</NomeAttachment>{algorithm}<Attachment>{}</Attachment>",
                STANDARD.encode(data)
            )
        })
        .collect();
    invoice(&all.join("</Allegati><Allegati>"))
}

#[test]
fn nomi_con_spazi_insoliti_o_caratteri_invisibili() {
    let name = |name: &str| safe_file_name(name, None, 0);
    for space in [
        '\u{202f}', '\u{2000}', '\u{200a}', '\u{205f}', '\u{3000}', '\u{3164}',
    ] {
        assert_eq!(name(&format!("a{space}b.pdf")), "a b.pdf", "{space:?}");
    }
    assert_eq!(
        name("fat\u{ad}tura\u{e0001}\u{e0041}\u{e007f}.p\u{ad}df"),
        "fattura.pdf"
    );
}
