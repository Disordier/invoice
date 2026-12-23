use chrono::NaiveDate;
use invoice_core::{DocFormat, ParseError, doc_type_label, extract_body, parse_summaries};

fn fx(name: &str) -> Vec<u8> {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(path).unwrap()
}

/// `ordinaria.xml` as text, with one substring replaced.
fn ordinaria_with(from: &str, to: &str) -> Vec<u8> {
    let text = String::from_utf8(fx("ordinaria.xml")).unwrap();
    assert!(text.contains(from), "fixture does not contain {from}");
    text.replace(from, to).into_bytes()
}

#[test]
fn ordinaria() {
    let v = parse_summaries(&fx("ordinaria.xml")).unwrap();
    assert_eq!(v.len(), 1);
    let s = &v[0];
    assert_eq!((s.body_index, s.body_count), (0, 1));
    assert!(matches!(s.format, DocFormat::Ordinaria));
    assert_eq!(s.doc_type, "TD01");
    assert_eq!(s.number, "42/A");
    assert_eq!(s.date, NaiveDate::from_ymd_opt(2026, 3, 15));
    assert_eq!(s.supplier.name, "ALFA SRL");
    assert_eq!(s.supplier.vat_id.as_deref(), Some("IT01234567890"));
    assert_eq!(s.customer.name, "ROSSI MARIO");
    assert_eq!(s.customer.tax_code.as_deref(), Some("RSSMRA80A01H501U"));
    assert_eq!(s.causale.as_deref(), Some("Prima Seconda"));
    assert_eq!(s.attachment_count, 1);
    assert!(!s.has_xmldsig);
}

#[test]
fn semplificata() {
    let v = parse_summaries(&fx("semplificata.xml")).unwrap();
    assert_eq!(v.len(), 1);
    let s = &v[0];
    assert!(matches!(s.format, DocFormat::Semplificata));
    assert_eq!(s.doc_type, "TD07");
    assert_eq!(s.number, "7");
    assert_eq!(s.date, NaiveDate::from_ymd_opt(2026, 4, 1));
    assert_eq!(s.supplier.name, "ALFA SRL");
    assert_eq!(s.supplier.vat_id.as_deref(), Some("IT01234567890"));
    assert_eq!(s.customer.name, "ROSSI MARIO");
    assert_eq!(s.customer.tax_code.as_deref(), Some("RSSMRA80A01H501U"));
    assert_eq!(s.customer.vat_id, None);
    assert_eq!(s.causale, None);
    assert_eq!(s.attachment_count, 0);
}

#[test]
fn lotto() {
    let v = parse_summaries(&fx("lotto.xml")).unwrap();
    assert_eq!(v.len(), 3);
    for (i, s) in v.iter().enumerate() {
        assert_eq!((s.body_index, s.body_count), (i as u32, 3));
        assert_eq!(s.number, (i + 1).to_string());
        assert_eq!(s.supplier.name, "ALFA SRL");
    }
}

#[test]
fn prefisso() {
    assert_eq!(
        parse_summaries(&fx("prefisso_ns2.xml")).unwrap(),
        parse_summaries(&fx("ordinaria.xml")).unwrap()
    );
}

#[test]
fn senza_prefisso() {
    let text = String::from_utf8(fx("ordinaria.xml")).unwrap();
    let text = text
        .replace("p:FatturaElettronica", "FatturaElettronica")
        .replace("xmlns:p=", "xmlns=");
    assert_eq!(parse_summaries(text.as_bytes()).unwrap()[0].number, "42/A");
}

#[test]
fn win1252() {
    let v = parse_summaries(&fx("win1252.xml")).unwrap();
    assert_eq!(v[0].supplier.name, "SOCIETÀ È SRL");
}

#[test]
fn iso_8859_1() {
    let mut xml = br#"<?xml version="1.0" encoding="ISO-8859-1"?><FatturaElettronica><FatturaElettronicaBody><DatiGenerali><DatiGeneraliDocumento><Numero>N"#.to_vec();
    xml.push(0xB0); // degree sign
    xml.extend_from_slice(
        b"1</Numero></DatiGeneraliDocumento></DatiGenerali></FatturaElettronicaBody></FatturaElettronica>",
    );
    assert_eq!(parse_summaries(&xml).unwrap()[0].number, "N°1");
}

#[test]
fn bom() {
    let mut xml = vec![0xEF, 0xBB, 0xBF];
    xml.extend(fx("ordinaria.xml"));
    assert_eq!(parse_summaries(&xml).unwrap()[0].number, "42/A");
}

#[test]
fn non_fattura() {
    assert!(matches!(
        parse_summaries(&fx("metadati_MT.xml")),
        Err(ParseError::NotAnInvoice)
    ));
}

#[test]
fn xxe() {
    assert!(matches!(
        parse_summaries(&fx("xxe.xml")),
        Err(ParseError::Forbidden(_))
    ));
    assert!(matches!(
        extract_body(&fx("xxe.xml"), 0),
        Err(ParseError::Forbidden(_))
    ));
}

#[test]
fn malformato() {
    assert!(matches!(
        parse_summaries(b"<FatturaElettronica><x>"),
        Err(ParseError::Malformed(_))
    ));
}

#[test]
fn messaggio_senza_contenuto_del_file() {
    let xml = ordinaria_with("ALFA SRL", "ALFA &Segreto; SRL");
    let message = parse_summaries(&xml).unwrap_err().to_string();
    assert_eq!(
        message,
        "fattura non leggibile: XML non valido alla riga 20, colonna 31"
    );
}

#[test]
fn codifica_non_valida() {
    // Latin-1 bytes in a document that claims to be UTF-8.
    let mut xml = fx("win1252.xml");
    let label = b"windows-1252";
    let start = xml.windows(label.len()).position(|w| w == label).unwrap();
    xml.splice(start..start + label.len(), *b"UTF-8");
    assert!(matches!(
        parse_summaries(&xml),
        Err(ParseError::Malformed(_))
    ));
}

#[test]
fn senza_body() {
    assert!(matches!(
        parse_summaries(b"<FatturaElettronica/>"),
        Err(ParseError::Malformed(_))
    ));
}

#[test]
fn data_invalida() {
    let v = parse_summaries(&ordinaria_with("2026-03-15", "2026-13-40")).unwrap();
    assert_eq!(v.len(), 1);
    assert_eq!(v[0].date, None);
}

#[test]
fn data_con_fuso_orario() {
    let v = parse_summaries(&ordinaria_with("2026-03-15", "2026-03-15+01:00")).unwrap();
    assert_eq!(v[0].date, NaiveDate::from_ymd_opt(2026, 3, 15));
}

#[test]
fn rappresentante_fiscale_non_sostituisce_il_cessionario() {
    let xml = ordinaria_with(
        "<CessionarioCommittente>",
        "<CessionarioCommittente><RappresentanteFiscale><Denominazione>BETA</Denominazione></RappresentanteFiscale>",
    );
    assert_eq!(
        parse_summaries(&xml).unwrap()[0].customer.name,
        "ROSSI MARIO"
    );
}

#[test]
fn firma_xmldsig() {
    let xml = ordinaria_with(
        "</p:FatturaElettronica>",
        "<ds:Signature><ds:SignedInfo/></ds:Signature></p:FatturaElettronica>",
    );
    assert!(parse_summaries(&xml).unwrap()[0].has_xmldsig);
}

#[test]
fn extract() {
    let one = extract_body(&fx("lotto.xml"), 1).unwrap();
    let v = parse_summaries(&one).unwrap();
    assert_eq!((v.len(), v[0].number.as_str()), (1, "2"));
    assert_eq!(v[0].supplier.name, "ALFA SRL");
}

#[test]
fn extract_converte_in_utf8() {
    let one = extract_body(&fx("win1252.xml"), 0).unwrap();
    let text = std::str::from_utf8(&one).unwrap();
    assert!(text.starts_with(r#"<?xml version="1.0" encoding="UTF-8"?>"#));
    assert_eq!(text.matches("<?xml ").count(), 1);
    assert!(text.contains("SOCIETÀ È SRL"));
}

#[test]
fn extract_indice_inesistente() {
    assert!(matches!(
        extract_body(&fx("lotto.xml"), 3),
        Err(ParseError::Malformed(_))
    ));
}

#[test]
fn labels() {
    assert_eq!(doc_type_label("TD01"), Some("Fattura"));
    assert_eq!(doc_type_label("TD04"), Some("Nota di credito"));
    assert_eq!(
        doc_type_label("TD20"),
        Some(
            "Autofattura per regolarizzazione e integrazione delle fatture \
             (ex art.6 c.8 e 9-bis d.lgs. 471/97 o art.46 c.5 D.L. 331/93)"
        )
    );
    assert_eq!(
        doc_type_label("TD24"),
        Some("Fattura differita di cui all'art. 21, comma 4, terzo periodo lett. a) DPR 633/72")
    );
    for n in (1..=9).chain(16..=28) {
        let code = format!("TD{n:02}");
        assert!(doc_type_label(&code).is_some(), "{code}");
    }
    assert_eq!(doc_type_label("TD10"), None);
    assert_eq!(doc_type_label("TD99"), None);
}
