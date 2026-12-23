use std::path::{Path, PathBuf};

use invoice_core::{ParseError, RenderError, View, render, validate_stylesheet};
use tempfile::TempDir;

/// Where the ministerial stylesheet was saved: see docs/decisions/xslt-engine.md.
const MINISTERIAL_XSL: &str = "INVOICE_MINISTERIAL_XSL";

/// Written for this test, with the constructs the ministerial stylesheet
/// relies on: version 1.1, BOM, `position( )`, `current()`, attribute value
/// templates, named templates with parameters.
const SYNTHETIC: &str = r##"<?xml version="1.0"?>
<xsl:stylesheet version="1.1" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:f="http://ivaservizi.agenziaentrate.gov.it/docs/xsd/fatture/v1.2">
<xsl:output method="html" indent="no"/>
<xsl:decimal-format name="it" decimal-separator="," grouping-separator="."/>
<xsl:template name="date">
  <xsl:param name="iso"/>
  <xsl:param name="year" select="substring($iso, 1, 4)"/>
  <xsl:value-of select="concat(substring($iso, 9, 2), '/', substring($iso, 6, 2), '/', $year)"/>
</xsl:template>
<xsl:template match="/">
<html><head><style>div > p { margin: 0 }</style></head><body>
<xsl:for-each select="f:FatturaElettronica/FatturaElettronicaBody">
  <h1 class="n{position()}"><xsl:value-of select="DatiGenerali/DatiGeneraliDocumento/Numero"/></h1>
  <time><xsl:call-template name="date">
    <xsl:with-param name="iso" select="DatiGenerali/DatiGeneraliDocumento/Data"/>
  </xsl:call-template></time>
  <xsl:for-each select="DatiBeniServizi/DettaglioLinee">
    <xsl:if test="(position( )) > 1"><hr/></xsl:if>
    <p><xsl:value-of select="Descrizione"/>: <xsl:value-of select="format-number(PrezzoTotale * 10, '#.##0,00', 'it')"/>
    <xsl:choose>
      <xsl:when test="AliquotaIVA = current()/../DatiRiepilogo/AliquotaIVA"> ok</xsl:when>
      <xsl:otherwise> ko</xsl:otherwise>
    </xsl:choose></p>
  </xsl:for-each>
</xsl:for-each>
<div></div></body></html>
</xsl:template>
</xsl:stylesheet>"##;

fn fx(name: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name);
    std::fs::read(path).unwrap()
}

fn save(dir: &TempDir, text: &str) -> PathBuf {
    let path = dir.path().join("sheet.xsl");
    std::fs::write(&path, text).unwrap();
    path
}

/// A stylesheet whose root template holds `body`.
fn sheet(body: &str) -> String {
    format!(
        r#"<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"><xsl:template match="/">{body}</xsl:template></xsl:stylesheet>"#
    )
}

fn render_custom(xml: &[u8], stylesheet: &str) -> Result<String, RenderError> {
    let dir = TempDir::new().unwrap();
    render(xml, None, &View::Custom(save(&dir, stylesheet)))
}

fn ministerial() -> View {
    let path = std::env::var_os(MINISTERIAL_XSL)
        .unwrap_or_else(|| panic!("set {MINISTERIAL_XSL} to the official stylesheet"));
    View::Ministeriale(path.into())
}

#[test]
#[ignore = "needs the official stylesheet, which may not be redistributed"]
fn ministeriale_ordinaria() {
    let html = render(&fx("ordinaria.xml"), None, &ministerial()).unwrap();
    assert!(html.contains("ALFA SRL"));
    assert!(html.contains("42/A"));
    assert!(html.to_lowercase().contains("<html"));
    assert!(html.contains("Consulenza"));
    assert!(html.contains("(15 "));
}

#[test]
#[ignore = "needs the official stylesheet, which may not be redistributed"]
fn ministeriale_lotto_un_body() {
    let html = render(&fx("lotto.xml"), Some(2), &ministerial()).unwrap();
    assert!(html.contains("<span>3</span>"));
    assert!(html.contains("Servizio 3"));
    assert!(!html.contains("Servizio 1"));
    assert!(!html.contains("2026-05-01"));
}

#[test]
fn ministeriale_da_percorso() {
    let dir = TempDir::new().unwrap();
    let view = View::Ministeriale(save(&dir, &format!("\u{feff}{SYNTHETIC}")));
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
}

#[test]
fn un_solo_body_del_lotto() {
    let dir = TempDir::new().unwrap();
    let view = View::Ministeriale(save(&dir, SYNTHETIC));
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
fn foglio_ministeriale_assente() {
    let missing = View::Ministeriale(PathBuf::from("/non/esiste/ministeriale.xsl"));
    let error = render(&fx("ordinaria.xml"), None, &missing).unwrap_err();
    assert!(matches!(error, RenderError::Stylesheet(_)));
    assert!(error.to_string().contains("non leggibile"), "{error}");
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
    assert!(html.contains("charset=UTF-8"));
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

/// Both entry points must refuse the stylesheet, whichever view it is for.
fn assert_refused(stylesheet: &str, message: &str) {
    let error = validate_stylesheet(stylesheet.as_bytes()).unwrap_err();
    assert_eq!(error.to_string(), message, "{stylesheet}");

    let dir = TempDir::new().unwrap();
    let path = save(&dir, stylesheet);
    for view in [View::Custom(path.clone()), View::Ministeriale(path)] {
        let error = render(&fx("ordinaria.xml"), None, &view).unwrap_err();
        assert!(matches!(error, RenderError::Stylesheet(_)));
        assert_eq!(error.to_string(), message, "{stylesheet}");
    }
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
            html.replace('\n', ""),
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
        let stylesheet = save(
            &dir,
            &sheet(&format!(
                r#"<p>[<xsl:value-of select="document('{target}')"/>]</p>"#
            )),
        );
        if let Ok(html) = render(&fx("ordinaria.xml"), None, &View::Custom(stylesheet)) {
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
    let view = View::Custom(save(&dir, &including));
    assert!(matches!(
        render(&fx("ordinaria.xml"), None, &view),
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
    let dir = TempDir::new().unwrap();
    let view = View::Ministeriale(save(&dir, SYNTHETIC));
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

#[test]
fn viste_non_ancora_disponibili() {
    for view in [View::Semplificata, View::Completa] {
        let error = render(&fx("ordinaria.xml"), None, &view).unwrap_err();
        assert!(matches!(error, RenderError::Stylesheet(m) if m == "non disponibile"));
    }
}
