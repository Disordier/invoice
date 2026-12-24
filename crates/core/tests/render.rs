use std::path::Path;

use invoice_core::{ParseError, RenderError, View, render, stylesheet_text, validate_stylesheet};
use tempfile::TempDir;

/// Written for this test, with the constructs stylesheets in circulation
/// rely on: version 1.1, BOM, `position( )`, `current()`, attribute value
/// templates, named templates with parameters, tables.
const SYNTHETIC: &str = include_str!("fixtures/foglio_sintetico.xsl");

fn fx(name: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name);
    std::fs::read(path).unwrap()
}

fn custom_view(text: &str) -> View {
    View::Custom(text.into())
}

/// A stylesheet whose root template holds `body`.
fn sheet(body: &str) -> String {
    format!(
        r#"<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"><xsl:template match="/">{body}</xsl:template></xsl:stylesheet>"#
    )
}

fn render_custom(xml: &[u8], stylesheet: &str) -> Result<String, RenderError> {
    render(xml, None, &custom_view(stylesheet))
}

#[test]
fn foglio_dal_contenuto() {
    let view = custom_view(&format!("\u{feff}{SYNTHETIC}"));
    let html = render(&fx("ordinaria.xml"), None, &view).unwrap();
    assert!(html.contains(r#"<h1 class="n1">42/A</h1>"#), "{html}");
    assert!(html.contains("<time>15/03/2026</time>"));
    assert!(html.contains("Consulenza: 1.000,00"));
    assert!(html.contains(" ok"));
    assert!(!html.contains(" ko"));
    assert_eq!(html.matches("<hr>").count(), 1);
    // HTML syntax, not XML: raw style text and no self-closed div.
    assert!(html.contains("div > p"));
    assert!(html.contains("<div></div>"));
    assert!(
        html.contains("<table border=\"1\"><tbody><tr><th>IVA</th></tr>"),
        "{html}"
    );
    assert!(html.contains("<td align=\"right\">22.00</td>"), "{html}");
}

#[test]
fn un_solo_body_del_lotto() {
    let view = custom_view(SYNTHETIC);
    let html = render(&fx("lotto.xml"), Some(2), &view).unwrap();
    assert!(html.contains(r#"<h1 class="n1">3</h1>"#));
    assert!(html.contains("Servizio 3"));
    assert!(!html.contains("Servizio 1"));

    let whole = render(&fx("lotto.xml"), None, &view).unwrap();
    assert!(whole.contains("Servizio 1") && whole.contains("Servizio 3"));

    assert!(matches!(
        render(&fx("lotto.xml"), Some(3), &view),
        Err(RenderError::Parse(ParseError::Malformed(_)))
    ));
}

#[test]
fn testo_di_un_foglio_in_altre_codifiche() {
    let stylesheet = format!(
        r#"<?xml version="1.0" encoding="ISO-8859-1"?>{}"#,
        sheet("<p>città</p>")
    );
    // Every character of this one has the same code in Latin-1.
    let latin1: Vec<u8> = stylesheet.chars().map(|c| c as u8).collect();
    let utf16: Vec<u8> = "\u{feff}"
        .encode_utf16()
        .chain(sheet("<p>città</p>").encode_utf16())
        .flat_map(u16::to_le_bytes)
        .collect();

    for bytes in [latin1, utf16] {
        let text = stylesheet_text(&bytes).unwrap();
        let html = render_custom(&fx("ordinaria.xml"), &text).unwrap();
        assert!(html.contains("<p>città</p>"), "{html}");
    }
}

#[test]
fn testo_di_un_foglio_con_byte_non_validi() {
    let error = stylesheet_text(b"<a>\xff</a>").unwrap_err();
    assert!(matches!(error, RenderError::Stylesheet(_)));
    assert_eq!(
        error.to_string(),
        "foglio di stile non valido: caratteri non validi o codifica non supportata"
    );
}

#[test]
fn custom() {
    let html = render_custom(
        &fx("ordinaria.xml"),
        &sheet(r#"<p id="n"><xsl:value-of select="//Numero"/></p>"#),
    )
    .unwrap();
    assert!(html.contains(r#"<p id="n">42/A</p>"#));
}

#[test]
fn testo_della_fattura_con_escape() {
    let xml = String::from_utf8(fx("ordinaria.xml"))
        .unwrap()
        .replace("ALFA SRL", "A &amp; B &lt;b&gt;");
    let html = render_custom(
        xml.as_bytes(),
        &sheet(r#"<p><xsl:value-of select="//Denominazione"/></p>"#),
    )
    .unwrap();
    assert!(html.contains("A &amp; B &lt;b&gt;"));
    assert!(!html.contains("<b>"));
}

#[test]
fn attributi_con_escape() {
    let xml = String::from_utf8(fx("ordinaria.xml"))
        .unwrap()
        .replace("ALFA SRL", "&quot;&apos;&gt;&lt;script&gt;");
    let html = render_custom(
        xml.as_bytes(),
        &sheet(r#"<html><body><p title="{//Denominazione}">x</p></body></html>"#),
    )
    .unwrap();
    assert!(
        html.contains(r#"<p title="&quot;'&gt;&lt;script&gt;">x</p>"#),
        "{html}"
    );
}

#[test]
fn sempre_utf8() {
    // Both the invoice and the stylesheet's output ask for a legacy encoding.
    let stylesheet = sheet(r#"<html><head/><body><xsl:value-of select="//CedentePrestatore//Denominazione"/> €</body></html>"#)
        .replace(
            "<xsl:template",
            r#"<xsl:output method="html" encoding="ISO-8859-1"/><xsl:template"#,
        );
    let html = render_custom(&fx("win1252.xml"), &stylesheet).unwrap();
    let name = invoice_core::parse_summaries(&fx("win1252.xml")).unwrap()[0]
        .supplier
        .name
        .clone();
    assert!(!name.is_ascii());
    assert!(html.contains(&format!("{name} €")), "{html}");
    assert!(html.contains("<meta charset=\"utf-8\">"));
}

#[test]
fn foglio_invalido() {
    assert!(validate_stylesheet(b"<not-xsl/>").is_err());
    assert!(validate_stylesheet(b"<<<").is_err());
    assert!(validate_stylesheet(b"").is_err());
    assert!(validate_stylesheet(sheet(r#"<xsl:value-of select="1 +"/>"#).as_bytes()).is_err());
    validate_stylesheet(sheet("<p/>").as_bytes()).unwrap();
    validate_stylesheet(SYNTHETIC.as_bytes()).unwrap();
}

#[test]
fn template_mancante() {
    // As in libxslt, only noticed when the call is reached.
    let result = render_custom(
        &fx("ordinaria.xml"),
        &sheet(r#"<xsl:call-template name="x"/>"#),
    );
    assert!(matches!(result, Err(RenderError::Transform(_))));
}

#[test]
fn errori_in_italiano_senza_testo_della_libreria() {
    let error = validate_stylesheet(b"<a>\n<<</a>").unwrap_err();
    assert_eq!(
        error.to_string(),
        "foglio di stile non valido: XML non valido alla riga 2"
    );
    let error = validate_stylesheet(sheet(r#"<xsl:value-of select="1 +"/>"#).as_bytes());
    assert_eq!(
        error.unwrap_err().to_string(),
        "foglio di stile non valido: errore XSLT alla riga 1"
    );
}

/// `sheet` with top-level declarations before the template.
fn sheet_with(declarations: &str, body: &str) -> String {
    sheet(body).replace("<xsl:template", &format!("{declarations}<xsl:template"))
}

/// Both entry points must refuse the stylesheet.
fn assert_refused(stylesheet: &str, message: &str) {
    let error = validate_stylesheet(stylesheet.as_bytes()).unwrap_err();
    assert_eq!(error.to_string(), message, "{stylesheet}");

    let error = render_custom(&fx("ordinaria.xml"), stylesheet).unwrap_err();
    assert!(matches!(error, RenderError::Stylesheet(_)));
    assert_eq!(error.to_string(), message, "{stylesheet}");
}

#[test]
fn escape_non_disattivabile() {
    let message = "foglio di stile non valido: \
        usa disable-output-escaping, che non è ammesso (riga 1)";
    for body in [
        r#"<p><xsl:value-of select="//Denominazione" disable-output-escaping="yes"/></p>"#,
        r#"<p><xsl:text disable-output-escaping="yes">&lt;b></xsl:text></p>"#,
        // The engine ignores the spaces.
        r#"<p><xsl:value-of select="//Denominazione" disable-output-escaping=" yes "/></p>"#,
    ] {
        assert_refused(&sheet(body), message);
    }

    // Also in a template that is never called, and in one without xsl:stylesheet.
    let unused = r#"<xsl:template name="unused"><xsl:value-of select="." disable-output-escaping="yes"/></xsl:template>"#;
    assert_refused(&sheet_with(unused, "<p/>"), message);
    assert_refused(
        r#"<p xsl:version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"><xsl:value-of select="//Denominazione" disable-output-escaping="yes"/></p>"#,
        message,
    );

    // "no" is the default, and only the attribute counts.
    let harmless = sheet(
        r#"<p title="disable-output-escaping"><xsl:value-of select="//Numero" disable-output-escaping="no"/></p>"#,
    );
    let html = render_custom(&fx("ordinaria.xml"), &harmless).unwrap();
    assert!(html.contains(">42/A</p>"));
}

#[test]
fn solo_output_html() {
    for method in ["text", "xml", "x:other"] {
        let output = format!(r#"<xsl:output method="{method}" xmlns:x="urn:x"/>"#);
        assert_refused(
            &sheet_with(&output, "<p/>"),
            "foglio di stile non valido: il metodo di output deve essere html",
        );
    }
}

#[test]
fn senza_xsl_output_produce_html() {
    let xml = String::from_utf8(fx("ordinaria.xml"))
        .unwrap()
        .replace("ALFA SRL", "&lt;script>alert(1)&lt;/script>");
    // A root element other than <html> would otherwise select XML.
    let body = r#"<div><p><xsl:value-of select="//Denominazione"/></p><br/><i></i></div>"#;
    for stylesheet in [
        sheet(body),
        sheet_with(r#"<xsl:output indent="no"/>"#, body),
    ] {
        let html = render_custom(xml.as_bytes(), &stylesheet).unwrap();
        // HTML output is indented unless told otherwise.
        assert_eq!(
            html.replace('\n', "")
                .split_once("form-action 'none'\">")
                .unwrap()
                .1,
            "<div><p>&lt;script&gt;alert(1)&lt;/script&gt;</p><br><i></i></div>"
        );
    }
}

#[test]
fn foglio_non_legge_file() {
    let dir = TempDir::new().unwrap();
    let secret = dir.path().join("secret.xml");
    std::fs::write(&secret, "<s>root:</s>").unwrap();
    let path = secret.to_str().unwrap().replace('\\', "/");

    // Absolute path, file URL and path relative to the stylesheet.
    for target in [
        "/etc/passwd",
        &path,
        &format!("file://{path}"),
        "secret.xml",
    ] {
        let stylesheet = sheet(&format!(
            r#"<p>[<xsl:value-of select="document('{target}')"/>]</p>"#
        ));
        if let Ok(html) = render_custom(&fx("ordinaria.xml"), &stylesheet) {
            assert!(!html.contains("root:"), "{target}: {html}");
        }
    }

    let included =
        "<xsl:stylesheet version='1.0' xmlns:xsl='http://www.w3.org/1999/XSL/Transform'/>";
    std::fs::write(dir.path().join("other.xsl"), included).unwrap();
    let including = sheet("<p/>").replace(
        "<xsl:template",
        "<xsl:include href='other.xsl'/><xsl:template",
    );
    assert!(matches!(
        render_custom(&fx("ordinaria.xml"), &including),
        Err(RenderError::Stylesheet(_))
    ));
}

#[test]
fn foglio_non_scrive_file() {
    let dir = TempDir::new().unwrap();
    let target = dir.path().join("written.html");
    let stylesheet = sheet(&format!(
        r#"<exsl:document href="{}" xmlns:exsl="http://exslt.org/common" xsl:extension-element-prefixes="exsl"><p/></exsl:document>"#,
        target.to_str().unwrap().replace('\\', "/")
    ));
    let _ = render_custom(&fx("ordinaria.xml"), &stylesheet);
    assert!(!target.exists());
}

#[test]
fn ricorsione_infinita() {
    let stylesheet = sheet(r#"<xsl:call-template name="loop"/>"#).replace(
        "</xsl:stylesheet>",
        r#"<xsl:template name="loop"><p><xsl:call-template name="loop"/></p></xsl:template></xsl:stylesheet>"#,
    );
    assert!(matches!(
        render_custom(&fx("ordinaria.xml"), &stylesheet),
        Err(RenderError::Transform(_))
    ));
}

/// The limit on memory needs a `main`: it is tested in `renderer.rs`.
#[test]
fn risultato_troppo_grande() {
    let xml = String::from_utf8(fx("ordinaria.xml"))
        .unwrap()
        .replace("Y2lhbw==", &"A".repeat(7_000_000));
    let copy = r#"<xsl:value-of select="//Attachment"/>"#;
    let error = render_custom(
        xml.as_bytes(),
        &sheet(&format!("<p>{}</p>", copy.repeat(10))),
    );
    assert!(matches!(error, Err(RenderError::TooLarge)));
    assert_eq!(
        error.unwrap_err().to_string(),
        "Il foglio di stile produce un documento troppo grande."
    );
}

#[test]
fn allegato_grande() {
    // Larger than the engine's default limit for one text node.
    let xml = String::from_utf8(fx("ordinaria.xml"))
        .unwrap()
        .replace("Y2lhbw==", &"A".repeat(11_000_000));
    let html = render_custom(
        xml.as_bytes(),
        &sheet(r#"<p><xsl:value-of select="string-length(//Attachment)"/></p>"#),
    )
    .unwrap();
    assert!(html.contains("<p>11000000</p>"));
}

#[test]
fn xml_non_fattura() {
    let view = custom_view(SYNTHETIC);
    assert!(matches!(
        render(&fx("metadati_MT.xml"), None, &view),
        Err(RenderError::Parse(ParseError::NotAnInvoice))
    ));
    assert!(matches!(
        render(&fx("xxe.xml"), None, &view),
        Err(RenderError::Parse(ParseError::Forbidden(_)))
    ));
    assert!(matches!(
        render(&fx("rotto.xml"), Some(0), &view),
        Err(RenderError::Parse(ParseError::Malformed(_)))
    ));
}

/// What is rewritten at the start of a file does not move the lines below.
#[test]
fn le_righe_di_un_errore_sono_quelle_del_file() {
    let body = r#"<xsl:stylesheet version="1.0"
 xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/">
<xsl:value-of select="(("/>
</xsl:template></xsl:stylesheet>"#;
    // The wrong expression is on the fourth line of `body`.
    for (before, line) in [
        ("", 4),
        ("<?xml version=\"1.0\"?>\n", 5),
        ("<?xml version=\"1.0\"\n encoding=\"UTF-8\"\n?>\n", 7),
        ("\n\r\n<?xml version=\"1.0\"?>\n", 7),
        ("\n\n", 6),
    ] {
        let file = format!("{before}{body}");
        let utf16: Vec<u8> = "\u{feff}"
            .encode_utf16()
            .chain(file.encode_utf16())
            .flat_map(u16::to_le_bytes)
            .collect();
        for bytes in [file.as_bytes(), &utf16] {
            let text = stylesheet_text(bytes).unwrap();
            let error = validate_stylesheet(text.as_bytes()).unwrap_err();
            assert!(
                error.to_string().ends_with(&format!("alla riga {line}")),
                "{before:?}: {error}"
            );
        }
    }
}

/// Some programs name the encoding this way.
#[test]
fn iso_latin_1_con_i_trattini() {
    let stylesheet = format!(
        r#"<?xml version="1.0" encoding="ISO-LATIN-1"?>{}"#,
        sheet("<p>città</p>")
    );
    let latin1: Vec<u8> = stylesheet.chars().map(|c| c as u8).collect();
    let text = stylesheet_text(&latin1).unwrap();
    let html = render_custom(&fx("ordinaria.xml"), &text).unwrap();
    assert!(html.contains("<p>città</p>"), "{html}");
}
