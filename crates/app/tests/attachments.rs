mod common;

use std::fs;
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use invoice_app::backend::InvoiceId;
use serde_json::{Value, json};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use common::{App, FIXTURES, Lab, code};

const PDF: &[u8] = b"%PDF-1.4 prova";
/// The start of a PNG of these dimensions: nothing else of it is read.
fn png(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    bytes.extend(width.to_be_bytes());
    bytes.extend(height.to_be_bytes());
    bytes.extend(b"\x08\x02\0\0\0prova");
    bytes
}

/// The start of a JPEG: `apps` bytes of other segments, then the frame header
/// `frame` (0xC0 baseline, 0xC2 progressive).
fn jpeg(frame: u8, width: u16, height: u16, apps: usize) -> Vec<u8> {
    let mut bytes = b"\xff\xd8".to_vec();
    let mut left = apps;
    while left > 0 {
        let data = left.min(65_000);
        bytes.extend([0xff, 0xe1]);
        bytes.extend((data as u16 + 2).to_be_bytes());
        // What looks like a frame header, as a thumbnail has, is skipped.
        let thumbnail = b"\xff\xc0\0\x11\x08\0\x01\0\x01";
        bytes.extend(thumbnail.iter().cycle().take(data));
        left -= data;
    }
    // A table, and a byte of filling before the marker.
    bytes.extend(b"\xff\xdb\0\x04\0\0\xff");
    bytes.extend([0xff, frame, 0, 17, 8]);
    bytes.extend(height.to_be_bytes());
    bytes.extend(width.to_be_bytes());
    bytes.extend(b"\x03prova");
    bytes
}

/// The header of a bitmap; `height` is negative for one stored from the top.
fn bmp(width: i32, height: i32) -> Vec<u8> {
    let mut bytes = b"BM\x40\0\0\0\0\0\0\0\x36\0\0\0\x28\0\0\0".to_vec();
    bytes.extend(width.to_le_bytes());
    bytes.extend(height.to_le_bytes());
    bytes.extend(b"\x01\0\x18\0prova");
    bytes
}

/// The header of an old bitmap, with dimensions of two bytes.
fn core_bmp(width: u16, height: u16) -> Vec<u8> {
    let mut bytes = b"BM\x40\0\0\0\0\0\0\0\x1a\0\0\0\x0c\0\0\0".to_vec();
    bytes.extend(width.to_le_bytes());
    bytes.extend(height.to_le_bytes());
    bytes.extend(b"\x01\0\x18\0");
    bytes
}

/// One `Allegati` element.
fn attachment(name: &str, algorithm: Option<&str>, data: &[u8]) -> String {
    let algorithm = algorithm.map_or(String::new(), |a| {
        format!("<AlgoritmoCompressione>{a}</AlgoritmoCompressione>")
    });
    format!(
        "<Allegati><NomeAttachment>{name}</NomeAttachment>{algorithm}\
         <Attachment>{}</Attachment></Allegati>",
        STANDARD.encode(data)
    )
}

fn zip_of(name: &str, content: &[u8]) -> Vec<u8> {
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    writer.start_file(name, options).unwrap();
    writer.write_all(content).unwrap();
    writer.finish().unwrap().into_inner()
}

/// A folder with the ordinary invoice carrying these attachments, scanned.
fn open(attachments: &str) -> (Lab, App, InvoiceId) {
    let lab = Lab::empty();
    let xml = fs::read_to_string(Path::new(FIXTURES).join("ordinaria.xml")).unwrap();
    // Without the one that it already has.
    let from = xml.find("<Allegati>").unwrap();
    let to = xml.find("</Allegati>").unwrap() + "</Allegati>".len();
    let xml = format!("{}{attachments}{}", &xml[..from], &xml[to..]);
    fs::write(lab.root().join("con.xml"), xml).unwrap();
    let app = lab.app();
    app.open(&lab.root());
    app.wait_finished();
    let id = app.row("con.xml").id;
    (lab, app, id)
}

fn listed(app: &App, id: &InvoiceId) -> Value {
    json!(app.backend.attachments(id).unwrap())
}

/// A folder of the user, outside the working one.
fn chosen(lab: &Lab) -> PathBuf {
    let folder = lab.temp.path().join("scelta");
    fs::create_dir_all(&folder).unwrap();
    folder
}

fn names(folder: &Path) -> Vec<String> {
    let entries = fs::read_dir(folder).unwrap();
    let mut names: Vec<String> = entries
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn l_anteprima_si_decide_dal_contenuto_e_non_dal_nome() {
    let (png, jpeg, bmp) = (png(2, 3), jpeg(0xc0, 4, 5, 10), bmp(6, 7));
    let (png, jpeg, bmp) = (&png[..], &jpeg[..], &bmp[..]);
    let all = [
        attachment("a.pdf", None, PDF),
        attachment("b.png", None, png),
        attachment("c.jpg", None, jpeg),
        attachment("d.jpeg", None, jpeg),
        attachment("e.bmp", None, bmp),
        attachment("senza estensione", None, png),
        attachment("bugiardo.pdf", None, b"solo testo"),
        attachment(
            "bugiardo.png",
            None,
            b"<svg xmlns='http://www.w3.org/2000/svg'/>",
        ),
        attachment("BM.bmp", None, b"BMW e altre automobili nel testo"),
        attachment("compresso.pdf", Some("ZIP"), &zip_of("x", PDF)),
        attachment("dati.zip", None, &zip_of("x", PDF)),
    ];
    let (_lab, app, id) = open(&all.concat());
    let previews: Vec<Value> = listed(&app, &id)
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["preview"].clone())
        .collect();
    let expected = [
        "pdf", "image", "image", "image", "image", "image", "none", "none", "none", "pdf", "none",
    ];
    assert_eq!(previews, expected.map(Value::from));
}

#[test]
fn l_elenco_dice_nome_formato_e_dimensione() {
    let xml = "<Allegati><NomeAttachment>fatt\u{202e}fdp.exe</NomeAttachment>\
               <FormatoAttachment>PDF</FormatoAttachment><Attachment>JVBERi0xLjQ=</Attachment></Allegati>\
               <Allegati><NomeAttachment>rotto</NomeAttachment><Attachment>%%</Attachment></Allegati>";
    let (_lab, app, id) = open(xml);
    assert_eq!(
        listed(&app, &id),
        json!([
            { "index": 0, "name": "fattfdp.exe", "format": "PDF", "size": 8, "preview": "pdf", "kind": "PDF" },
            { "index": 1, "name": "rotto", "preview": "none", "problem": "Il contenuto non è leggibile." },
        ])
    );
}

#[test]
fn il_contenuto_ha_il_tipo_riconosciuto() {
    let (png, jpeg, bmp) = (png(2, 3), jpeg(0xc0, 4, 5, 10), bmp(6, 7));
    let (png, jpeg, bmp) = (&png[..], &jpeg[..], &bmp[..]);
    let all = [
        attachment("a.txt", None, PDF),
        attachment("b", None, png),
        attachment("c", None, jpeg),
        attachment("d", None, bmp),
        attachment("e.svg", None, b"<svg/>"),
        attachment("f.html", None, b"<!DOCTYPE html><script>1</script>"),
        attachment("compresso.pdf", Some("ZIP"), &zip_of("x", PDF)),
    ];
    let (_lab, app, id) = open(&all.concat());
    let data = |index| app.backend.attachment_data(&id, index).unwrap();
    let other = "application/octet-stream";
    let expected = [
        ("application/pdf", PDF),
        ("image/png", png),
        ("image/jpeg", jpeg),
        ("image/bmp", bmp),
        (other, b"<svg/>"),
        (other, b"<!DOCTYPE html><script>1</script>"),
        ("application/pdf", PDF),
    ];
    for (index, (mime, bytes)) in (0..).zip(expected) {
        let found = data(index);
        assert_eq!((found.mime, &found.bytes[..]), (mime, bytes), "{index}");
    }
    assert_eq!(data(1).name, "b");
}

/// The interface gets the bytes as they are, after a line that tells the rest.
#[test]
fn il_messaggio_ha_una_riga_di_testa_e_poi_i_byte() {
    let (_lab, app, id) = open(&attachment("a\"\nb.pdf", None, PDF));
    let message = app.backend.attachment_data(&id, 0).unwrap().into_message();
    let end = message.iter().position(|&b| b == b'\n').unwrap();
    let head: Value = serde_json::from_slice(&message[..end]).unwrap();
    // The name is one that a file can have.
    assert_eq!(head, json!({ "name": "ab.pdf", "mime": "application/pdf" }));
    assert_eq!(&message[end + 1..], PDF);
}

#[test]
fn oltre_50_mb_non_si_mostra_ma_si_esporta() {
    const LIMIT: usize = 50 * 1024 * 1024;
    let mut large = vec![b'x'; LIMIT + 1];
    large[..4].copy_from_slice(b"%PDF");
    let all = [
        attachment("grande.pdf", None, &large),
        attachment("bomba.pdf", Some("ZIP"), &zip_of("x", &large)),
    ];
    let (lab, app, id) = open(&all.concat());
    for index in 0..2 {
        let result = app.backend.attachment_data(&id, index).map(|a| a.mime);
        assert_eq!(code(result), "troppo_grande", "{index}");
    }
    let folder = chosen(&lab);
    let report = app
        .backend
        .export_attachments(&id, Some(&[0]), folder.to_str().unwrap())
        .unwrap();
    assert_eq!(report.failed.len(), 0);
    assert_eq!(
        fs::metadata(&report.written[0]).unwrap().len(),
        LIMIT as u64 + 1
    );
}

#[test]
fn l_esportazione_non_sovrascrive() {
    let png = &png(2, 3)[..];
    let all = [
        attachment("nome.pdf", None, PDF),
        attachment("nome.pdf", None, png),
    ];
    let (lab, app, id) = open(&all.concat());
    let folder = chosen(&lab);
    fs::write(folder.join("nome.pdf"), b"dell'utente").unwrap();

    let report = app
        .backend
        .export_attachments(&id, None, folder.to_str().unwrap())
        .unwrap();
    assert_eq!(report.written.len(), 2);
    assert_eq!(report.failed.len(), 0);
    assert_eq!(names(&folder), ["nome (2).pdf", "nome (3).pdf", "nome.pdf"]);
    let read = |name: &str| fs::read(folder.join(name)).unwrap();
    assert_eq!(read("nome.pdf"), b"dell'utente");
    assert_eq!(read("nome (2).pdf"), PDF);
    assert_eq!(read("nome (3).pdf"), png);
}

#[test]
fn elenco_anteprima_ed_esportazione_dicono_la_stessa_cosa() {
    let png = &png(2, 3)[..];
    let two = {
        let options = SimpleFileOptions::default();
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        for name in ["a", "b"] {
            writer.start_file(name, options).unwrap();
            writer.write_all(PDF).unwrap();
        }
        writer.finish().unwrap().into_inner()
    };
    let with_format = |name: &str, format: &str, data: &[u8]| {
        attachment(name, Some("ZIP"), data).replace(
            "<AlgoritmoCompressione>",
            &format!("<FormatoAttachment>{format}</FormatoAttachment><AlgoritmoCompressione>"),
        )
    };
    let all = [
        with_format("fattura", "PDF", &zip_of("x", PDF)),
        with_format("foto.zip", "ZIP", &zip_of("x", png)),
        with_format("due.pdf", "PDF", &two),
    ];
    let (lab, app, id) = open(&all.concat());
    assert_eq!(
        listed(&app, &id),
        json!([
            { "index": 0, "name": "fattura.pdf", "format": "PDF", "size": PDF.len(), "preview": "pdf", "kind": "PDF" },
            { "index": 1, "name": "foto", "size": png.len(), "preview": "image", "kind": "PNG" },
            { "index": 2, "name": "due.zip", "format": "ZIP", "size": two.len(), "preview": "none", "kind": "ZIP" },
        ])
    );
    let folder = chosen(&lab);
    let report = app
        .backend
        .export_attachments(&id, None, folder.to_str().unwrap())
        .unwrap();
    assert_eq!(report.failed.len(), 0);
    for (index, (name, content)) in
        (0..).zip([("fattura.pdf", PDF), ("foto", png), ("due.zip", &two[..])])
    {
        assert_eq!(fs::read(folder.join(name)).unwrap(), content, "{name}");
        let shown = app.backend.attachment_data(&id, index).unwrap();
        assert_eq!((shown.name.as_str(), &shown.bytes[..]), (name, content));
    }
}

#[test]
fn si_esportano_solo_quelli_scelti() {
    let all = [
        attachment("a", None, b"1"),
        attachment("b", None, b"2"),
        attachment("c", None, b"3"),
    ];
    let (lab, app, id) = open(&all.concat());
    let folder = chosen(&lab);
    let report = app
        .backend
        .export_attachments(&id, Some(&[2]), folder.to_str().unwrap())
        .unwrap();
    assert_eq!(report.written, [folder.join("c").to_str().unwrap()]);
    assert_eq!(names(&folder), ["c"]);
}

#[test]
fn un_nome_ostile_resta_nella_cartella_scelta() {
    let all = [
        attachment("..\\..\\x.exe", None, b"1"),
        attachment("../../../etc/passwd", None, b"2"),
        attachment("con\u{1}\ttrollo\u{202e}.txt", None, b"3"),
        attachment("NUL", None, b"4"),
        attachment("CONIN$", None, b"5"),
        attachment("punti e spazi. . ", None, b"6"),
        attachment("..", None, b"7"),
    ];
    // The control character U+0001 is not allowed in XML 1.0.
    let all = all.concat().replace('\u{1}', "");
    let (lab, app, id) = open(&all);
    let folder = chosen(&lab);
    let report = app
        .backend
        .export_attachments(&id, None, folder.to_str().unwrap())
        .unwrap();
    assert_eq!(report.failed.len(), 0);
    assert_eq!(
        names(&folder),
        [
            "_CONIN$",
            "_NUL",
            "allegato_6",
            "controllo.txt",
            "etcpasswd",
            "punti e spazi",
            "x.exe"
        ]
    );
    assert_eq!(names(lab.temp.path()), ["dati", "fatture", "scelta"]);
}

#[test]
fn quelli_che_non_si_possono_estrarre_sono_detti_e_gli_altri_scritti() {
    let bomb = zip_of("x", &vec![0; 200 * 1024 * 1024 + 1]);
    let all = [
        "<Allegati><NomeAttachment>rotto</NomeAttachment><Attachment>%%</Attachment></Allegati>"
            .to_string(),
        attachment("finto.pdf", Some("ZIP"), b"non e uno zip"),
        attachment("bomba", Some("ZIP"), &bomb),
        attachment("buono", None, b"1"),
    ];
    let (lab, app, id) = open(&all.concat());
    let folder = chosen(&lab);
    let report = app
        .backend
        .export_attachments(&id, Some(&[0, 1, 2, 3, 9]), folder.to_str().unwrap())
        .unwrap();
    assert_eq!(names(&folder), ["buono"]);
    assert_eq!(report.written.len(), 1);
    let unreadable = "Il contenuto dell'allegato non è leggibile o è troppo grande.";
    assert_eq!(
        json!(report.failed),
        json!([
            { "index": 0, "name": "rotto", "message": unreadable },
            { "index": 1, "name": "finto.pdf", "message": unreadable },
            { "index": 2, "name": "bomba", "message": unreadable },
            { "index": 9, "name": "", "message": "L'allegato non esiste." },
        ])
    );
}

#[test]
fn la_cartella_scelta_deve_esserci() {
    let (lab, app, id) = open(&attachment("a", None, b"1"));
    let gone = lab.temp.path().join("non-c-e");
    for folder in [gone.to_str().unwrap(), "relativa", ""] {
        let result = app.backend.export_attachments(&id, None, folder);
        assert_eq!(code(result.map(|r| r.written)), "cartella", "{folder}");
    }
    assert!(!gone.exists());
}

#[test]
fn una_fattura_sparita_o_cambiata_da_un_errore() {
    let (lab, app, id) = open(&attachment("a", None, b"1"));
    let folder = chosen(&lab);
    let check = || {
        let folder = folder.to_str().unwrap();
        [
            code(app.backend.attachments(&id).map(|_| ())),
            code(app.backend.attachment_data(&id, 0).map(|_| ())),
            code(
                app.backend
                    .export_attachments(&id, None, folder)
                    .map(|_| ()),
            ),
        ]
    };
    fs::write(lab.root().join("con.xml"), "altro").unwrap();
    assert_eq!(check(), ["file_assente"; 3]);
    fs::remove_file(lab.root().join("con.xml")).unwrap();
    assert_eq!(check(), ["file_assente"; 3]);
    assert_eq!(names(&folder), Vec::<String>::new());
}

#[test]
fn un_allegato_che_non_c_e() {
    let (_lab, app, id) = open(&attachment("a", None, b"1"));
    let result = app.backend.attachment_data(&id, 3).map(|a| a.mime);
    assert_eq!(code(result), "allegato_assente");
}

#[test]
fn il_tipo_riconosciuto_e_detto_anche_se_non_si_mostra() {
    let all = [
        attachment("fattura.pdf", None, b"MZ\x90\0\x03\0\0\0programma"),
        attachment("a", None, b"\x7fELF\x02\x01\x01\0"),
        attachment("b.pdf", None, &zip_of("x", PDF)),
        attachment("c.txt", None, b"MZ e altre sigle"),
    ];
    let (_lab, app, id) = open(&all.concat());
    let kinds: Vec<Value> = listed(&app, &id)
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["kind"].clone())
        .collect();
    assert_eq!(json!(kinds), json!(["programma", "programma", "ZIP", null]));
}

#[test]
fn le_immagini_troppo_grandi_o_illeggibili_non_si_mostrano_ma_si_esportano() {
    const LARGE: &str = "Immagine troppo grande per l'anteprima.";
    const UNKNOWN: &str = "Le dimensioni dell'immagine non si possono leggere.";
    let shown = [
        png(10_000, 10_000),
        jpeg(0xc0, 10_000, 10_000, 0),
        jpeg(0xc2, 30, 40, 200_000),
        bmp(10_000, -10_000),
        core_bmp(100, 100),
    ];
    let large = [
        png(10_001, 10_000),
        png(16_000, 16_000),
        png(u32::MAX, u32::MAX),
        jpeg(0xc0, 16_000, 16_000, 0),
        jpeg(0xc2, 16_000, 16_000, 200_000),
        bmp(16_000, 16_000),
        bmp(16_000, -16_000),
        bmp(i32::MAX, i32::MIN),
        core_bmp(u16::MAX, u16::MAX),
    ];
    let unknown = [
        b"\x89PNG\r\n\x1a\nprova".to_vec(),
        png(0, 10),
        b"\x89PNG\r\n\x1a\n\0\0\0\x0dIDAT\0\0\0\x01\0\0\0\x01".to_vec(),
        b"\xff\xd8\xff\xd9".to_vec(),
        b"\xff\xd8\xff\xe0\0\x40short".to_vec(),
        // Height told only after the image.
        jpeg(0xc0, 10, 0, 0),
        bmp(-10, 10),
    ];
    let images: Vec<&Vec<u8>> = shown.iter().chain(&large).chain(&unknown).collect();
    let mut all: Vec<String> = images
        .iter()
        .map(|bytes| attachment("foto", None, bytes))
        .collect();
    all.push(attachment("zip.png", Some("ZIP"), &zip_of("x", &large[1])));
    let (lab, app, id) = open(&all.concat());
    let list = listed(&app, &id);

    let expected = shown
        .iter()
        .map(|_| None)
        .chain(large.iter().map(|_| Some(LARGE)))
        .chain(unknown.iter().map(|_| Some(UNKNOWN)))
        .chain([Some(LARGE)]);
    for (index, problem) in (0..).zip(expected) {
        let listed = &list[index as usize];
        let preview = if problem.is_some() { "none" } else { "image" };
        assert_eq!(listed["preview"], preview, "{index}");
        assert_eq!(listed["problem"].as_str(), problem, "{index}");
        assert!(listed["size"].is_u64(), "{index}");
        // Whatever the interface asks.
        let data = app.backend.attachment_data(&id, index);
        match problem {
            None => assert!(data.is_ok(), "{index}"),
            Some(problem) => assert_eq!(data.unwrap_err().message, problem, "{index}"),
        }
    }
    let folder = chosen(&lab);
    let report = app
        .backend
        .export_attachments(&id, None, folder.to_str().unwrap())
        .unwrap();
    assert_eq!(report.written.len(), images.len() + 1);
}

#[cfg(unix)]
#[test]
fn un_file_non_scritto_ha_il_nome_dell_elenco() {
    use std::os::unix::fs::PermissionsExt;

    let xml = attachment("foto.zip", Some("ZIP"), &zip_of("x", PDF));
    let (lab, app, id) = open(&xml);
    assert_eq!(listed(&app, &id)[0]["name"], "foto");
    let folder = chosen(&lab);
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o500)).unwrap();
    let report = app
        .backend
        .export_attachments(&id, None, folder.to_str().unwrap());
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(
        json!(report.unwrap().failed),
        json!([{ "index": 0, "name": "foto", "message": "Impossibile scrivere il file." }])
    );
}
