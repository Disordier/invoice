//! The two stylesheets shipped with the program, checked through `render`.

use std::path::{Path, PathBuf};

use invoice_core::{
    View, doc_type_codes, doc_type_title, own_stylesheets, render, validate_stylesheet,
};
use roxmltree::{Document, Node};

const OWN_VIEWS: [View; 2] = [View::Semplificata, View::Completa];
const PAYLOAD: &str = r#""><img src=x onerror=alert(1)><script>alert(1)</script>"#;

fn path(relative: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(relative)
}

fn read(relative: &str) -> String {
    std::fs::read_to_string(path(relative)).unwrap()
}

fn fixture(name: &str) -> String {
    read(&format!("tests/fixtures/{name}"))
}

fn show(xml: &str, view: &View) -> String {
    render(xml.as_bytes(), None, view).unwrap()
}

fn r(name: &str, view: View) -> String {
    show(&fixture(name), &view)
}

fn escaped(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn replace_once(xml: &str, from: &str, to: &str) -> String {
    assert!(xml.contains(from), "{from}");
    xml.replacen(from, to, 1)
}

/// `xml` with the text of every element that has no children passed through
/// `change`, except the attached files.
fn with_leaves(xml: &str, change: impl Fn(&str) -> String) -> String {
    let doc = Document::parse(xml).unwrap();
    let mut result = String::new();
    let mut copied = 0;
    for leaf in leaves(&doc) {
        let text = leaf.first_child().unwrap();
        result.push_str(&xml[copied..text.range().start]);
        result.push_str(&escaped(&change(text.text().unwrap())));
        copied = text.range().end;
    }
    result + &xml[copied..]
}

fn leaves<'a>(doc: &'a Document) -> impl Iterator<Item = Node<'a, 'a>> {
    doc.root_element().descendants().filter(|n| {
        n.is_element()
            && !n.children().any(|c| c.is_element())
            && n.text().is_some()
            && n.tag_name().name() != "Attachment"
    })
}

/// How the views are expected to write a value of the invoice.
fn as_displayed(text: &str) -> String {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if text == "SI" {
        return "Sì".into();
    }
    if let [year, month, day] = text.split(['-', 'T']).take(3).collect::<Vec<_>>()[..]
        && digits(year)
        && digits(month)
        && digits(day)
    {
        let time = text.split_once('T').map(|(_, t)| format!(" {t}"));
        return format!("{day}/{month}/{year}{}", time.unwrap_or_default());
    }
    match text.split_once('.') {
        Some(("10000", "00")) => "10.000,00".into(),
        Some((whole, decimals)) if digits(whole.trim_start_matches('-')) && digits(decimals) => {
            format!("{whole},{decimals}")
        }
        _ => escaped(text),
    }
}

#[test]
fn semplificata_essenziale() {
    let h = r("completa_tutti_i_campi.xml", View::Semplificata);
    for s in [
        "ALFA SRL",
        "IT01234567890",
        "BETA SPA",
        "03333330334",
        "VIA ROMA 1/B",
        "00100 ROMA (RM)",
        "42/A",
        "15/03/2026",
        "TD01 – Fattura",
        "Fornitura di marzo",
        "Seconda causale",
        "Vite in acciaio",
        "PZ",
        "21,00",
        "10,50",
        "Sconto 10,00%",
        "N2.2 – Non soggette - altri casi",
        "22,38",
        "4,92",
        "41,79",
        "MP05 – Bonifico",
        "15/04/2026",
        "20,00",
        "IT60X0542811101000000123456",
        "ORD-DOC-1",
        "CUP-TEST-1",
        "DDT-901",
        "RT02 – Ritenuta persone giuridiche",
        "6,90",
        "TC04 – Cassa nazionale",
        "1,38",
        "2,00",
        "RF01 – Ordinario",
        "8001234567890",
        "ART-9",
        "Norma di prova",
        "ALFA FACTORING",
        "Banca di Prova",
        "PROVITRRXXX",
        "scheda-tecnica",
    ] {
        assert!(h.contains(s), "{s}");
    }
    // Only in the other view.
    for s in [
        "PROVA",
        "ProgressivoInvio",
        "INV77",
        "REA-654321",
        "CTR-DOC-1",
        "OMEGA TRASPORTI",
    ] {
        assert!(!h.contains(s), "{s}");
    }
}

/// The article codes replace the line number; the VAT nature stays in the summary.
#[test]
fn semplificata_righe() {
    let h = r("completa_tutti_i_campi.xml", View::Semplificata);
    let lines = h.split_once(r#"class="righe""#).unwrap().1;
    let lines = lines.split_once("</section>").unwrap().0;
    assert!(!lines.contains("<th>N.</th>"));
    assert!(lines.contains("<th>Codice articolo</th><th>Descrizione</th>"));
    assert!(lines.contains(r#"<span class="etichetta">EAN</span> <span>8001234567890</span>"#));
    assert!(lines.contains("ART-9"));
    // Without VAT the cell holds the code of the reason, not its description.
    assert!(lines.contains(r#"<td class="num">N2.2</td>"#));
    assert!(lines.contains(r#"<td class="num">22,00%</td>"#));
    assert!(!lines.contains("Non soggette"));
    assert!(h.contains("N2.2 – Non soggette - altri casi"));

    // Two discounts on a line: each on a line of its own.
    assert!(lines.contains(r#"<td class="sconti"><div>"#));
    assert!(h.contains(".sconti div { white-space: nowrap }"));

    // A single code needs no type to be told apart; the Completa keeps it.
    let one = fixture("completa_tutti_i_campi.xml");
    let (before, rest) = one.split_once("<CodiceArticolo>").unwrap();
    let (_, after) = rest.split_once("</CodiceArticolo>").unwrap();
    let one = format!("{before}{after}");
    let h = show(&one, &View::Semplificata);
    assert!(!h.contains(r#"<span class="etichetta">EAN</span>"#));
    assert!(h.contains(r#"<td class="codici"><div><span>"#));
    assert!(show(&one, &View::Completa).contains("Codice articolo ("));

    // No line has a code: no column.
    let h = r("ordinaria.xml", View::Semplificata);
    assert!(!h.contains("Codice articolo"));
    assert!(h.contains("<tr><th>Descrizione</th>"));
    assert!(r("ordinaria.xml", View::Completa).contains("<th>N.</th>"));
}

/// The sums of the VAT summary: never rounded, and absent when they are not numbers.
#[test]
fn totali_del_riepilogo() {
    for view in OWN_VIEWS {
        let h = show(&fixture("completa_tutti_i_campi.xml"), &view);
        let totals = h.split_once(r#"class="totali""#).unwrap().1;
        assert!(
            totals.contains("<dt>Totale imponibile:</dt> <dd>35,88</dd>"),
            "{totals}"
        );
        assert!(totals.contains("<dt>Totale imposta:</dt> <dd>4,92</dd>"));
        assert!(totals.contains("<dt>Sconto sul totale:</dt> <dd>1,00</dd>"));

        let xml = fixture("ordinaria.xml");
        let odd = xml.replace("<Imposta>33.00</Imposta>", "<Imposta>33.005</Imposta>");
        assert_ne!(odd, xml);
        assert!(show(&odd, &view).contains("<dt>Totale imposta:</dt> <dd>33,005</dd>"));
        let text = xml.replace("<Imposta>33.00</Imposta>", "<Imposta>abc</Imposta>");
        assert!(!show(&text, &view).contains("Totale imposta"));
        assert!(!r("semplificata.xml", view.clone()).contains("Totale imponibile"));
    }
}

/// One row for each charge, and no reference to line numbers that are not shown.
#[test]
fn semplificata_oneri_e_riferimenti() {
    let h = r("completa_tutti_i_campi.xml", View::Semplificata);
    let charges = h.split_once(r#"class="oneri""#).unwrap().1;
    let charges = charges.split_once("</section>").unwrap().0;
    assert_eq!(charges.matches("<tr>").count(), 4);
    assert!(charges.contains(
        r#"<td>Ritenuta</td><td class="descrizione">RT02 – Ritenuta persone giuridiche"#
    ));
    assert!(charges.contains(r#"<td class="num">20,00%</td><td class="num">6,90</td>"#));
    assert!(charges.contains("<td>Bollo virtuale</td>"));
    assert!(!h.contains("Righe della fattura"));
    assert!(r("completa_tutti_i_campi.xml", View::Completa).contains("Righe della fattura"));
}

#[test]
fn completa_ha_tutto() {
    let xml = fixture("completa_tutti_i_campi.xml");
    let html = show(&xml, &View::Completa);
    let doc = Document::parse(&xml).unwrap();
    for leaf in leaves(&doc) {
        let name = leaf.tag_name().name();
        let shown = match name {
            // Written as words.
            "Tipo" => "Sconto".into(),
            _ => as_displayed(leaf.text().unwrap()),
        };
        assert!(html.contains(&shown), "{name}: {shown}");
    }
    // Every field has an Italian label: none falls back to the element name.
    for leaf in leaves(&doc) {
        let name = leaf.tag_name().name();
        // One word, as in "Telefono" or "ABI", is a label already.
        let compound = name.contains(char::is_lowercase)
            && name.chars().filter(|c| c.is_uppercase()).count() > 1;
        if compound {
            assert!(!html.contains(&format!("{name}:")), "{name}");
        }
    }
    // Attached files are listed, not copied into the page.
    assert!(!html.contains("Y2lhbw=="));

    for (class, text) in [
        ("altri-dati", "PROVA"),
        ("trasmissione", "INV77"),
        ("allegati", "scheda-tecnica"),
        ("trasporto", "OMEGA TRASPORTI"),
        ("veicoli", "Data di prima immatricolazione"),
    ] {
        let block = html
            .split_once(&format!(r#"class="{class}""#))
            .unwrap_or_else(|| panic!("{class}"))
            .1;
        assert!(block.contains(text), "{class}: {text}");
    }
}

#[test]
fn completa_contiene_la_semplificata() {
    for name in [
        "completa_tutti_i_campi.xml",
        "ordinaria.xml",
        "semplificata.xml",
    ] {
        let essential = r(name, View::Semplificata);
        let full = r(name, View::Completa);
        let (_, essential) = essential.split_once("<body>").unwrap();
        for piece in essential.split(['<', '>']).step_by(2) {
            assert!(full.contains(piece), "{name}: {piece}");
        }
    }
}

/// A field the layout does not have (or no longer has) is still readable.
#[test]
fn completa_mostra_campi_sconosciuti() {
    let mut xml = fixture("completa_tutti_i_campi.xml");
    for (i, parent) in [
        "DatiTrasmissione",
        "CedentePrestatore",
        "CessionarioCommittente",
        "DatiGenerali",
        "DatiGeneraliDocumento",
        "DatiOrdineAcquisto",
        "DettaglioLinee",
        "AltriDatiGestionali",
        "DatiRiepilogo",
        "DettaglioPagamento",
        "DatiTrasporto",
        "DatiVeicoli",
        "Allegati",
    ]
    .iter()
    .enumerate()
    {
        let field = format!("<CampoNuovo>valore-{i}-nuovo</CampoNuovo></{parent}>");
        xml = replace_once(&xml, &format!("</{parent}>"), &field);
    }
    let html = show(&xml, &View::Completa);
    for i in 0..13 {
        assert!(html.contains(&format!("valore-{i}-nuovo")), "{i}");
    }
    assert!(html.contains("CampoNuovo:"));
}

#[test]
fn fattura_semplificata_formato() {
    for view in OWN_VIEWS {
        let h = r("semplificata.xml", view);
        for s in [
            "TD07 – Fattura semplificata",
            ">7<",
            "01/04/2026",
            "ALFA SRL",
            "IT01234567890",
            "VIA ROMA 1",
            "MARIO ROSSI",
            "RSSMRA80A01H501U",
            "VIA MILANO 2",
            "Vendita al banco",
            "22,00%",
            "12,20",
        ] {
            assert!(h.contains(s), "{s}");
        }
        assert!(!h.contains(r#"class="riepilogo-iva""#));
    }
    assert!(r("semplificata.xml", View::Completa).contains("RF01 – Ordinario"));
}

/// Every field of the simplified layout, the optional ones included.
#[test]
fn fattura_semplificata_completa() {
    let mut xml = fixture("semplificata.xml");
    for (from, to) in [
        (
            "<RegimeFiscale>",
            "<StabileOrganizzazione><Indirizzo>VIA NAPOLI 3</Indirizzo><CAP>80100</CAP><Comune>NAPOLI</Comune><Nazione>IT</Nazione></StabileOrganizzazione><RappresentanteFiscale><IdFiscaleIVA><IdPaese>IT</IdPaese><IdCodice>02222220222</IdCodice></IdFiscaleIVA><Denominazione>DELTA SNC</Denominazione></RappresentanteFiscale><IscrizioneREA><Ufficio>VT</Ufficio><NumeroREA>REA-1</NumeroREA><StatoLiquidazione>LS</StatoLiquidazione></IscrizioneREA><RegimeFiscale>",
        ),
        ("</Numero>", "</Numero><BolloVirtuale>SI</BolloVirtuale>"),
        (
            "</DatiGenerali>",
            "<DatiFatturaRettificata><NumeroFR>RETT-5</NumeroFR><DataFR>2026-02-28</DataFR><ElementiRettificati>Importo errato</ElementiRettificati></DatiFatturaRettificata></DatiGenerali>",
        ),
        (
            "<Aliquota>22.00</Aliquota>",
            "<Imposta>2.20</Imposta><Aliquota>22.00</Aliquota>",
        ),
        (
            "</DatiIVA>",
            "</DatiIVA><Natura>N4</Natura><RiferimentoNormativo>Norma di prova</RiferimentoNormativo>",
        ),
    ] {
        xml = replace_once(&xml, from, to);
    }
    let html = show(&xml, &View::Completa);
    let doc = Document::parse(&xml).unwrap();
    for leaf in leaves(&doc) {
        let shown = as_displayed(leaf.text().unwrap());
        assert!(html.contains(&shown), "{}: {shown}", leaf.tag_name().name());
    }
    // The representative's name is not taken for the supplier's.
    let short = show(&xml, &View::Semplificata);
    assert!(short.contains("ALFA SRL") && !short.contains("DELTA SNC"));
    assert!(short.contains("<td>Bollo virtuale</td>"));
}

#[test]
fn prefissi_e_namespace() {
    let expected = OWN_VIEWS.map(|view| r("ordinaria.xml", view));
    // The last one also puts every element in the namespace.
    let unprefixed = fixture("ordinaria.xml")
        .replace("p:FatturaElettronica", "FatturaElettronica")
        .replace("xmlns:p=", "xmlns=");
    for xml in [fixture("prefisso_ns2.xml"), unprefixed] {
        assert_eq!(OWN_VIEWS.map(|view| show(&xml, &view)), expected);
    }
}

#[test]
fn blocchi_assenti() {
    for view in OWN_VIEWS {
        let h = r("ordinaria.xml", view);
        for class in ["cedente", "cessionario", "righe", "riepilogo-iva"] {
            assert!(h.contains(&format!(r#"class="{class}""#)), "{class}");
        }
        for class in [
            "pagamento",
            "altri-dati",
            "riferimenti",
            "oneri",
            "trasporto",
            "veicoli",
        ] {
            assert!(!h.contains(&format!(r#"class="{class}""#)), "{class}");
        }
        for heading in ["Sconti", "U.M.", "Pagamento"] {
            assert!(!h.contains(heading), "{heading}");
        }
    }
}

/// Elements that are there but empty count as absent.
#[test]
fn blocchi_vuoti() {
    let blank = with_leaves(&fixture("completa_tutti_i_campi.xml"), |_| " ".into());
    for view in OWN_VIEWS {
        let html = show(&blank, &view);
        let (_, body) = html.split_once("<body>").unwrap();
        let text: Vec<&str> = body
            .split(['<', '>'])
            .step_by(2)
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .collect();
        // Only the title of the document and the names of the two parties.
        assert_eq!(
            text,
            [
                "Fattura",
                "Cedente / prestatore",
                "Cessionario / committente"
            ]
        );
    }
}

#[test]
fn escape() {
    for view in OWN_VIEWS {
        let h = r("ostile.xml", view);
        assert!(!h.contains("<script>alert(1)</script>"));
        assert!(h.contains("&lt;script&gt;"));
        assert!(h.contains("A &amp; B &lt;b&gt;"));
        assert!(!h.contains("<b>"));
    }
}

#[test]
fn nessun_contesto_eseguibile() {
    let shown = escaped(PAYLOAD);
    let check = |html: &str, at_least: usize| {
        assert!(!html.contains("<script") && !html.contains("<img"));
        assert!(!html.replace(&shown, "").contains("onerror="));
        let found = html.matches(&shown).count();
        assert!(found >= at_least, "{found} < {at_least}");

        // No tag carries anything but fixed, harmless attributes.
        for tag in html.split('<').skip(1).filter_map(|t| t.split_once('>')) {
            assert!(!tag.0.contains("alert"), "{}", tag.0);
        }
    };

    let hostile = fixture("ostile.xml");
    let count = hostile.matches(&shown).count();
    assert!(count > 90, "{count}");
    check(&show(&hostile, &View::Completa), count);
    check(&show(&hostile, &View::Semplificata), 30);

    // The same in every field, also where a number, a date or a code belongs.
    for name in ["completa_tutti_i_campi.xml", "semplificata.xml"] {
        let everywhere = with_leaves(&fixture(name), |_| PAYLOAD.into());
        let count = everywhere.matches(&shown).count();
        check(&show(&everywhere, &View::Completa), count);
        check(&show(&everywhere, &View::Semplificata), 10);
    }
}

/// What the escaping of the engine does not cover is never used at all.
#[test]
fn fogli_senza_costrutti_pericolosi() {
    const XSLT: &str = "http://www.w3.org/1999/XSL/Transform";
    for sheet in own_stylesheets() {
        let doc = Document::parse(sheet).unwrap();
        for node in doc.descendants().filter(Node::is_element) {
            let name = node.tag_name().name();
            if node.tag_name().namespace() == Some(XSLT) {
                let allowed = [
                    "stylesheet",
                    "output",
                    "decimal-format",
                    "template",
                    "param",
                    "with-param",
                    "variable",
                    "call-template",
                    "apply-templates",
                    "for-each",
                    "if",
                    "choose",
                    "when",
                    "otherwise",
                    "value-of",
                    "text",
                ];
                assert!(allowed.contains(&name), "xsl:{name}");
                assert!(!node.has_attribute("disable-output-escaping"));
            } else {
                assert!(!["script", "img", "a", "link", "iframe"].contains(&name));
                for attribute in node.attributes() {
                    let allowed = ["class", "lang", "colspan"];
                    assert!(allowed.contains(&attribute.name()), "{attribute:?}");
                    // Fixed text, not a value of the invoice.
                    assert!(!attribute.value().contains('{'), "{attribute:?}");
                }
                if name == "style" {
                    assert!(node.children().all(|c| c.is_text()));
                }
            }
        }
    }
}

#[test]
fn niente_risorse_esterne() {
    for view in OWN_VIEWS {
        for name in ["completa_tutti_i_campi.xml", "semplificata.xml"] {
            let h = r(name, view.clone());
            for s in [
                "http://", "https://", "src=", "href=", "url(", "@import", "<script",
            ] {
                assert!(!h.contains(s), "{s}");
            }
        }
    }
}

#[test]
fn stampa_a4() {
    for view in OWN_VIEWS {
        let h = r("ordinaria.xml", view);
        assert!(h.contains("@page { size: A4; margin: 12mm 12mm 16mm;"));
        assert!(h.contains(r#"@bottom-right { content: counter(page) " / " counter(pages);"#));
        assert!(h.contains("thead { display: table-header-group }"));
    }
}

/// The engine accepts one document per stylesheet: the fragments in `xsl/` are
/// put together when the program is compiled.
#[test]
fn fogli_assemblati() {
    let sheets = own_stylesheets();
    assert_ne!(sheets[0], sheets[1]);
    for sheet in sheets {
        validate_stylesheet(sheet.as_bytes()).unwrap();

        let doc = Document::parse(sheet).unwrap();
        assert_eq!(doc.root_element().tag_name().name(), "stylesheet");
        assert_eq!(sheet.matches("<?xml ").count(), 1);
        assert_eq!(sheet.matches("<xsl:stylesheet").count(), 1);
        assert!(!sheet.contains("xsl:import") && !sheet.contains("xsl:include"));

        // The engine only notices these when they are reached.
        let named = |tag: &str| -> Vec<&str> {
            let nodes = doc.descendants().filter(|n| n.tag_name().name() == tag);
            nodes.filter_map(|n| n.attribute("name")).collect()
        };
        let templates = named("template");
        for (i, name) in templates.iter().enumerate() {
            assert!(!templates[..i].contains(name), "{name} defined twice");
        }
        for name in named("call-template") {
            assert!(templates.contains(&name), "{name} is missing");
        }
    }
}

/// A minimal invoice with `code` in the only place where `field` is allowed.
fn invoice_with_code(field: &str, code: &str) -> String {
    let element = format!("<{field}>{code}</{field}>");
    let of = |name: &str, default: &str| {
        if name == field {
            element.clone()
        } else {
            default.to_owned()
        }
    };
    format!(
        "<FatturaElettronica><FatturaElettronicaHeader><CedentePrestatore><DatiAnagrafici>{regime}</DatiAnagrafici></CedentePrestatore></FatturaElettronicaHeader>\
         <FatturaElettronicaBody><DatiGenerali><DatiGeneraliDocumento>{doc_type}<Numero>1</Numero>\
         <DatiRitenuta>{withholding}</DatiRitenuta><DatiCassaPrevidenziale>{fund}</DatiCassaPrevidenziale></DatiGeneraliDocumento></DatiGenerali>\
         <DatiBeniServizi><DatiRiepilogo><AliquotaIVA>0.00</AliquotaIVA>{nature}</DatiRiepilogo></DatiBeniServizi>\
         <DatiPagamento>{terms}<DettaglioPagamento>{method}</DettaglioPagamento></DatiPagamento></FatturaElettronicaBody></FatturaElettronica>",
        regime = of("RegimeFiscale", ""),
        doc_type = of("TipoDocumento", ""),
        withholding = of("TipoRitenuta", ""),
        fund = of("TipoCassa", ""),
        nature = of("Natura", ""),
        terms = of("CondizioniPagamento", ""),
        method = of("ModalitaPagamento", ""),
    )
}

#[test]
fn ogni_tipo_documento_ha_la_sua_descrizione() {
    for code in doc_type_codes() {
        let label = doc_type_title(code).unwrap();
        for view in OWN_VIEWS {
            let html = show(&invoice_with_code("TipoDocumento", code), &view);
            assert!(html.contains(&format!(">{code} – {label}<")), "{code}");
        }
    }
}

#[test]
fn ogni_codice_ha_la_descrizione_ufficiale() {
    let tables = read("../../docs/decisions/tabelle-codici.md");
    let mut checked = 0;
    for section in tables.split("\n## ").skip(1) {
        let (field, rows) = section.split_once('\n').unwrap();
        let field = field.trim();
        for row in rows.lines().filter(|_| !field.contains(' ')) {
            let cells: Vec<&str> = row.split('|').map(str::trim).collect();
            let ["", code, label, ""] = cells[..] else {
                continue;
            };
            if code == "Codice" || code.starts_with('-') {
                continue;
            }
            let xml = invoice_with_code(field, code);
            let expected = format!(">{code} – {label}<");
            assert!(
                show(&xml, &View::Completa).contains(&expected),
                "{field} {code}"
            );
            assert!(
                show(&xml, &View::Semplificata).contains(&expected),
                "{field} {code}"
            );
            checked += 1;
        }
    }
    // 20 regimes, 3 terms, 23 methods, 24 natures, 22 funds, 6 withholdings.
    assert_eq!(checked, 98);
}

#[test]
fn codice_sconosciuto() {
    for field in [
        "TipoDocumento",
        "RegimeFiscale",
        "Natura",
        "CondizioniPagamento",
        "ModalitaPagamento",
        "TipoCassa",
        "TipoRitenuta",
    ] {
        // TD01 is a code, but only of another table.
        let unknown = if field == "TipoDocumento" {
            "MP05"
        } else {
            "TD01"
        };
        for code in ["XX99", unknown] {
            let xml = invoice_with_code(field, code);
            assert!(
                show(&xml, &View::Completa).contains(&format!(">{code}<")),
                "{field} {code}"
            );
            if field != "RegimeFiscale" {
                assert!(show(&xml, &View::Semplificata).contains(&format!(">{code}<")));
            }
        }
    }
}

#[test]
fn numeri() {
    let line = |quantity: &str, price: &str, total: &str| {
        let xml = fixture("completa_tutti_i_campi.xml");
        let xml = replace_once(&xml, "<Quantita>2.00<", &format!("<Quantita>{quantity}<"));
        let xml = replace_once(
            &xml,
            "<PrezzoUnitario>10.50<",
            &format!("<PrezzoUnitario>{price}<"),
        );
        replace_once(
            &xml,
            "<PrezzoTotale>21.00<",
            &format!("<PrezzoTotale>{total}<"),
        )
    };
    for (quantity, price, total, shown) in [
        (
            "1.50000000",
            "0.12345678",
            "0.19",
            ["1,50", "0,12345678", "0,19"],
        ),
        (
            "1000.5",
            "1234567.891",
            "1235185788.95",
            ["1.000,50", "1.234.567,891", "1.235.185.788,95"],
        ),
        ("-1.250", "-0.5", "-1234.5", ["-1,25", "-0,50", "-1.234,50"]),
        (
            "999999999999.12345678",
            "+3",
            "7",
            ["999.999.999.999,12345678", "+3,00", "7,00"],
        ),
        (
            "3",
            "0.33333333",
            "0.99999999",
            ["3,00", "0,33333333", "0,99999999"],
        ),
        // Not numbers: shown as they are.
        ("1,5", "1.2.3", "n/d", ["1,5", "1.2.3", "n/d"]),
        ("1E3", ".", "-", ["1E3", ".", "-"]),
    ] {
        let xml = line(quantity, price, total);
        for view in OWN_VIEWS {
            let html = show(&xml, &view);
            for value in shown {
                assert!(html.contains(&format!(">{value}<")), "{value}");
            }
            assert!(!html.contains("NaN"));
        }
    }
}

/// `xml` with another value in the first `field`.
fn with_field(xml: &str, field: &str, value: &str) -> String {
    let (before, rest) = xml.split_once(&format!("<{field}>")).unwrap();
    let (_, after) = rest.split_once('<').unwrap();
    format!("{before}<{field}>{value}<{after}")
}

/// A viewer shows the amounts of the invoice, it does not round them.
#[test]
fn importi_mai_arrotondati() {
    let xml = fixture("completa_tutti_i_campi.xml");
    let in_both = [
        "PrezzoTotale",
        "ImponibileImporto",
        "Imposta",
        "ImportoTotaleDocumento",
        "ImportoPagamento",
        "Quantita",
        "PrezzoUnitario",
        "ImportoRitenuta",
        "ImportoBollo",
        "ImportoContributoCassa",
        "ImponibileCassa",
        "Arrotondamento",
    ];
    let only_full = [
        "CapitaleSociale",
        "SpeseAccessorie",
        "ScontoPagamentoAnticipato",
        "PenalitaPagamentiRitardati",
        "RiferimentoNumero",
        "PesoLordo",
        "PesoNetto",
    ];
    for (value, shown) in [
        ("1.005", "1,005"),
        ("0.145", "0,145"),
        ("1.23500000", "1,235"),
        ("0.125", "0,125"),
        ("-0.004", "-0,004"),
        ("-0.00", "0,00"),
        ("1234567.5", "1.234.567,50"),
        ("abc", "abc"),
        // Every length of the first group, and zeros in the middle.
        ("7", "7,00"),
        ("100", "100,00"),
        ("1000", "1.000,00"),
        ("10020.0300400", "10.020,03004"),
        ("100000", "100.000,00"),
        // Beyond the precision of floating point numbers.
        (
            "-12345678901234567890.12345678",
            "-12.345.678.901.234.567.890,12345678",
        ),
        ("0007.10", "7,10"),
        (".5", "0,50"),
        ("-0", "0,00"),
        ("--1", "--1"),
        ("1 000.00", "1 000.00"),
    ] {
        for (view, fields) in [
            (View::Semplificata, in_both.to_vec()),
            (View::Completa, [&in_both[..], &only_full[..]].concat()),
        ] {
            // Each field must add one: the text may be in the page already.
            let count = |value: &str| {
                let set = |xml: String, field: &&str| with_field(&xml, field, value);
                let html = show(&fields.iter().fold(xml.clone(), set), &view);
                // The sums of the summary are worked out, not copied.
                let copied: String = html
                    .split(r#"<div class="somma">"#)
                    .enumerate()
                    .map(|(i, part)| match part.split_once("</div>") {
                        Some((_, rest)) if i > 0 => rest,
                        _ => part,
                    })
                    .collect();
                copied.matches(&format!(">{shown}<")).count()
            };
            assert_eq!(count(value), count("") + fields.len(), "{value}");
        }
    }
    for (field, value, shown) in [
        ("Importo", "1.005", "<dd>1,005<"),
        ("Percentuale", "12.345", "Sconto 12,345%<"),
        ("AliquotaRitenuta", "11.505", ">11,505%<"),
    ] {
        for view in OWN_VIEWS {
            let html = show(&with_field(&xml, field, value), &view);
            assert!(html.contains(shown), "{field}");
        }
    }
}

/// Not a real value, but it must not stop the page.
#[test]
fn numeri_lunghissimi() {
    let xml = fixture("completa_tutti_i_campi.xml");
    for (value, shown) in [
        (
            "1".repeat(100_000),
            format!("1{},00", ".111".repeat(33_333)),
        ),
        (format!("1.5{}", "0".repeat(100_000)), "1,50".into()),
    ] {
        for view in OWN_VIEWS {
            let html = show(&with_field(&xml, "PrezzoTotale", &value), &view);
            assert!(html.contains(&format!(">{shown}<")), "{value:.9}");
        }
    }
}

/// For a credit note the original invoice is what the reader needs.
#[test]
fn fatture_collegate() {
    let linked = r("completa_tutti_i_campi.xml", View::Semplificata);
    let (_, block) = linked.split_once(r#"class="riferimenti""#).unwrap();
    let (block, _) = block.split_once("</section>").unwrap();
    for s in ["Fattura collegata", ">FTC-DOC-1<", ">05/02/2026<"] {
        assert!(block.contains(s), "{s}");
    }
}

#[test]
fn fattura_rettificata() {
    let xml = replace_once(
        &fixture("semplificata.xml"),
        "</DatiGenerali>",
        "<DatiFatturaRettificata><NumeroFR>RETT-5</NumeroFR><DataFR>2026-02-28</DataFR><ElementiRettificati>Importo errato</ElementiRettificati></DatiFatturaRettificata></DatiGenerali>",
    );
    for view in OWN_VIEWS {
        let html = show(&xml, &view);
        let (_, block) = html.split_once(r#"class="riferimenti""#).unwrap();
        let (block, _) = block.split_once("</section>").unwrap();
        for s in [
            "Fattura rettificata",
            ">RETT-5<",
            ">28/02/2026<",
            ">Importo errato<",
        ] {
            assert!(block.contains(s), "{s}");
        }
    }
}

#[test]
fn date() {
    let xml = fixture("completa_tutti_i_campi.xml");
    for (value, shown) in [
        ("2026-03-15", "15/03/2026"),
        ("2026-03-15+01:00", "15/03/2026"),
        ("2026-03-15Z", "15/03/2026"),
        ("15 marzo 2026", "15 marzo 2026"),
        ("abcd-ef-gh", "abcd-ef-gh"),
    ] {
        let xml = replace_once(&xml, "<Data>2026-03-15<", &format!("<Data>{value}<"));
        for view in OWN_VIEWS {
            assert!(show(&xml, &view).contains(&format!(">{shown}<")), "{value}");
        }
    }
    assert!(show(&xml, &View::Completa).contains("03/03/2026 08:30:00"));
}

/// The total is optional: without it the page says that it was worked out.
#[test]
fn totale_non_indicato() {
    let xml = fixture("ordinaria.xml");
    let total = "<ImportoTotaleDocumento>183.00</ImportoTotaleDocumento>";
    let without = replace_once(&xml, total, "");
    for view in OWN_VIEWS {
        let html = show(&xml, &view);
        assert!(html.contains("Totale documento") && !html.contains("calcolat"));

        let html = show(&without, &view);
        assert!(!html.contains("Totale documento"));
        assert!(html.contains("calcolato") && html.contains("183,00"));

        // Nothing to add up.
        let broken = replace_once(&without, "<Imposta>33.00<", "<Imposta>x<");
        assert!(!show(&broken, &view).contains("calcolato"));
    }
}

#[test]
fn scadenza_in_giorni() {
    let xml = replace_once(
        &fixture("completa_tutti_i_campi.xml"),
        "<DataScadenzaPagamento>2026-04-15</DataScadenzaPagamento>",
        "",
    );
    for view in OWN_VIEWS {
        let html = show(&xml, &view);
        assert!(html.contains(">30 giorni dal 16/03/2026<"));
        assert!(html.contains(">60 giorni<"));
    }
}

#[test]
fn lotto() {
    for view in OWN_VIEWS {
        let whole = r("lotto.xml", view.clone());
        assert_eq!(whole.matches("<article").count(), 3);
        for i in 1..=3 {
            assert!(whole.contains(&format!("Servizio {i}")));
        }
        let one = render(fixture("lotto.xml").as_bytes(), Some(1), &view).unwrap();
        assert_eq!(one.matches("<article").count(), 1);
        assert!(one.contains("Servizio 2") && !one.contains("Servizio 1"));
    }
}

/// `UPDATE_GOLDEN=1 cargo test -p invoice-core --test views` writes them anew.
#[test]
fn golden() {
    let update = std::env::var_os("UPDATE_GOLDEN").is_some();
    for name in [
        "completa_tutti_i_campi",
        "ordinaria",
        "semplificata",
        "lotto",
        "ostile",
    ] {
        for (view, view_name) in OWN_VIEWS.into_iter().zip(["semplificata", "completa"]) {
            let html = r(&format!("{name}.xml"), view);
            let golden = path(&format!("tests/golden/{name}.{view_name}.html"));
            if update {
                std::fs::write(&golden, &html).unwrap();
            }
            let expected = std::fs::read_to_string(&golden).unwrap();
            assert!(
                html == expected.replace("\r\n", "\n"),
                "{} differs: check the page, then run with UPDATE_GOLDEN=1",
                golden.display()
            );
        }
    }
}

/// The layout for a narrow window is not for paper: some engines measure a
/// printed page as narrow.
#[test]
fn the_rules_for_a_narrow_window_are_only_for_the_screen() {
    for stylesheet in invoice_core::own_stylesheets() {
        let narrow: Vec<&str> = stylesheet
            .lines()
            .filter(|line| line.contains("@media") && line.contains("max-width"))
            .collect();
        assert!(!narrow.is_empty());
        for rule in narrow {
            assert!(rule.contains("@media screen and ("), "{rule}");
        }
    }
}
