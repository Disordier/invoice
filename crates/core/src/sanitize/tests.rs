//! The attacks known against sanitizers. What is asked is that a browser, given
//! the cleaned page, builds nothing that is not allowed, not that the page is
//! written in one way.

use std::collections::HashSet;
use std::time::Duration;

use html5ever::parse_document;

use super::*;
use crate::render::{RenderError, View, render};

const LINK: &str = r#"<link rel="prerender" href="http://evil.test/x">"#;

fn later() -> Instant {
    Instant::now() + Duration::from_secs(60)
}

fn try_page(html: &str) -> Result<String, Unfit> {
    sanitize(html, later())
}

/// The page of a stylesheet with `body`, and with `top` before its template.
fn try_rendered(top: &str, body: &str) -> Result<String, RenderError> {
    let sheet = format!(
        r#"<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">{top}
        <xsl:template match="/">{body}</xsl:template></xsl:stylesheet>"#
    );
    let invoice = include_bytes!("../../tests/fixtures/ordinaria.xml");
    render(invoice, None, &View::Custom(sheet.into()))
}

fn rendered(body: &str) -> String {
    try_rendered("", body).unwrap_or_else(|error| panic!("{error}: {body}"))
}

/// A stylesheet body that puts `html` in the page as it is: a browser ends an
/// instruction at its first `>`.
fn verbatim(html: &str) -> String {
    let html = html.replace('&', "&amp;").replace('<', "&lt;");
    format!(
        r#"<xsl:processing-instruction name="x">><xsl:text>{}</xsl:text></xsl:processing-instruction>"#,
        html.replace("]]>", "]]&gt;")
    )
}

/// What a browser without scripts makes of a page.
struct Built {
    elements: Vec<(QualName, Vec<Attribute>)>,
    text: String,
}

fn build(page: &str) -> Built {
    let mut options = ParseOpts::default();
    options.tree_builder.scripting_enabled = false;
    let mut parser = parse_document(Tree::default(), options);
    parser.process(page.into());
    let elements = parser.tokenizer.sink.sink.seen.take();
    let text = visible_text(&parser.finish());
    Built { elements, text }
}

/// Without spaces: those between the tags may change place.
fn visible_text(nodes: &[Node]) -> String {
    fn collect(nodes: &[Node], at: usize, text: &mut String) {
        let name = &nodes[at].name;
        match &nodes[at].data {
            Data::Text(piece) => text.extend(piece.chars().filter(|c| !c.is_whitespace())),
            Data::Element(_)
                if name.ns != ns!(html)
                    || name.local == local_name!("style")
                    || REMOVED.contains(&&*name.local) => {}
            _ => {
                for &child in &nodes[at].children {
                    collect(nodes, child, text);
                }
            }
        }
    }
    let mut text = String::new();
    collect(nodes, DOCUMENT, &mut text);
    text
}

/// Fails if a browser would build anything that is not allowed.
fn assert_safe(page: &str) -> Built {
    assert!(page.starts_with(START), "{page}");
    let built = build(page);
    let name = |element: &(QualName, Vec<Attribute>)| element.0.local.to_string();
    let (start, rest) = built.elements.split_at(4);
    let start: Vec<_> = start.iter().map(name).collect();
    assert_eq!(start, ["html", "head", "meta", "meta"], "{page}");
    for (element, attributes) in rest {
        assert_eq!(element.ns, ns!(html), "{page}");
        let local = &*element.local;
        // The browser adds it by itself.
        let frame = local == "body";
        assert!(frame || ELEMENTS.contains(&local), "{local}: {page}");
        for attribute in attributes {
            let value = &*attribute.value;
            assert_eq!(attribute.name.ns, ns!(), "{page}");
            let allowed = match (local, &*attribute.name.local) {
                ("a", "href") => value.starts_with('#'),
                ("img", "src") => value.starts_with("data:image/") && !value.contains("svg"),
                ("details", "open") | ("li", "value") | ("ol", "start") => true,
                ("style", "media") => true,
                (_, other) => ATTRIBUTES.contains(&other),
            };
            assert!(allowed && !frame, "{local} {attribute:?}: {page}");
        }
    }
    built
}

fn assert_cleaned(html: &str) -> Built {
    let built = assert_safe(&rendered(&format!("<p>prima</p>{}", verbatim(html))));
    assert!(built.text.contains("prima"), "{html}");
    built
}

#[test]
fn markup_that_changes_when_read_again() {
    let tricks = [
        // The classics: an element of one language that comes out in another.
        format!(
            r#"<math><mtext><table><mglyph><style><!--</style><img title="--&gt;{}">"#,
            LINK.replace('"', "&quot;")
        ),
        format!(r#"<form><math><mtext></form><form><mglyph><style></math>{LINK}"#),
        format!(
            r#"<math><annotation-xml encoding="text/html"><style></math>{LINK}</style></annotation-xml></math>"#
        ),
        r#"<noscript><p title="</noscript><link rel=prerender href=//evil.test>">"#.into(),
        format!(
            "<svg></p><style><a title=\"</style>{}\">",
            LINK.replace('"', "'")
        ),
        format!(
            "<svg><p><style><a title=\"</style>{}\">",
            LINK.replace('"', "'")
        ),
        format!("<svg><desc><style></svg>{LINK}</style></desc></svg>"),
        // Styles that do not end, or end sooner than it seems.
        format!("<style>p {{ }} </style {LINK}"),
        format!("<style>p {{ }} </styl{LINK}"),
        format!("<style></style>{LINK}</style>"),
        format!("<style></STYLE\n>{LINK}</style>"),
        format!("<style><!-- </style>{LINK} --></style>"),
        format!("<style>/*]]>*/</style>{LINK}"),
        format!("<svg><style><![CDATA[</style>{LINK}]]></style></svg>"),
        // Comments and sections.
        format!("<!-->{LINK}-->"),
        format!("<!--->{LINK}-->"),
        format!("<!--x--!>{LINK}-->"),
        format!("<![CDATA[x>{LINK}]]>"),
        format!("]]>{LINK}<!--"),
        format!("<textarea></textarea>{LINK}</textarea>"),
        format!("<title><a title=\"</title>{}\">", LINK.replace('"', "'")),
        format!("<xmp><p title=\"</xmp>{}\">", LINK.replace('"', "'")),
        format!("<template><style></template>{LINK}</style></template>"),
        format!("<plaintext>{LINK}"),
    ];
    for trick in tricks {
        assert_cleaned(&trick);
    }
}

#[test]
fn nothing_comes_before_the_policy() {
    for top in [
        r#"<xsl:output method="html" doctype-public="-//W3C//DTD HTML 3.2//EN"/>"#,
        r#"<xsl:output method="html" doctype-system="about:legacy-compat"/>"#,
        r#"<xsl:output method="html" doctype-public='x"&gt;&lt;link rel="preconnect" href="//evil.test"&gt;' doctype-system="y"/>"#,
        r#"<xsl:output method="html" doctype-system='x"&gt;&lt;link rel="preconnect" href="//evil.test"&gt;'/>"#,
    ] {
        let page = try_rendered(top, "<html><body><p>x</p></body></html>").unwrap();
        assert_safe(&page);
    }
    for body in [
        "&#xFEFF;<html><body><p>x</p></body></html>",
        r#"<html><head><meta http-equiv="Content-Security-Policy" content="default-src *"/><base href="http://evil.test/"/></head><body><p>x</p></body></html>"#,
        r#"<base href="http://evil.test/"/><meta charset="utf-7"/><p>x</p>"#,
        r#"<meta http-equiv="refresh" content="0;url=//evil.test"/><p>x</p>"#,
    ] {
        let built = assert_safe(&rendered(body));
        assert_eq!(built.text.trim_start_matches('\u{feff}'), "x", "{body}");
    }
    assert_cleaned("<!DOCTYPE x SYSTEM \"><meta charset=utf-7>");
}

#[test]
fn values_stay_in_their_attribute() {
    for value in [
        r#"&quot;><link rel=preconnect href=//evil.test>"#,
        r#"&quot; onclick=&quot;x()"#,
        r#"'><script>x()</script>"#,
        "a&#10;b&#13;c&#9;d",
        "</p></style><!--",
        "&amp;quot; onclick=&amp;quot;x()",
        "`>&#xA0;<",
    ] {
        let value = value.replace('<', "&lt;");
        let page = rendered(&format!(
            r#"<p title="{value}" class="{value}" style="{value}">x</p>"#
        ));
        let built = assert_safe(&page);
        assert_eq!(built.text, "x", "{value}");
        // Still there, and all of one element.
        let (_, attributes) = built.elements.last().unwrap();
        assert_eq!(attributes.len(), 3, "{page}");
        assert_eq!(attributes[0].value, attributes[1].value);
    }
    // XML has no NUL, so not through an invoice or a stylesheet.
    for html in [
        "<p title=\"a\0b\"o\0nclick=x()>x</p>",
        "<p\0 onclick=x()>x</p>",
        "<sty\0le>x</style><a href=\"\0#x\">x</a>",
        "<a href=\"\0http://evil.test/\">x</a>",
        "x<li\0nk rel=preconnect href=//evil.test>",
    ] {
        assert_safe(&try_page(html).unwrap());
    }
}

#[test]
fn addresses_that_only_look_harmless() {
    for address in [
        " #x",
        "&#9;#x",
        "&#10;#x",
        "&#xA0;#x",
        "&#0;#x",
        "//evil.test#x",
        "\\\\evil.test",
        "/\\evil.test",
        "http:#x",
        "?#x",
        "JaVaScRiPt:x()",
        "java&#9;script:x()",
        "&#1;javascript:x()",
        "data:text/html,#x",
    ] {
        let built = assert_cleaned(&format!(r#"<a href="{address}">vai</a>"#));
        assert!(built.text.contains("vai"), "{address}");
        let has_address = |(_, attributes): &(_, Vec<Attribute>)| !attributes.is_empty();
        assert!(!built.elements[4..].iter().any(has_address), "{address}");
    }
    // The character is the same as if it were written: a point of the page.
    let page = rendered(&verbatim(r#"<a href="&#35;x">vai</a>"#));
    assert_safe(&page);
    assert!(page.contains(r##"<a href="#x">vai</a>"##));

    for source in [
        " data:image/png,x",
        "&#10;data:image/png,x",
        "DATA:image/png,x",
        "data:IMAGE/png,x",
        "data:image/svg+xml,x",
        "data:image/&#10;png,x",
        "data:image/png&#10;,x",
        "data:image/png+svg,x",
        "data:&#9;image/svg+xml,x",
        "//evil.test/data:image/png,x",
    ] {
        let page = rendered(&format!(
            "<p>x</p>{}",
            verbatim(&format!(r#"<img src="{source}">"#))
        ));
        assert_safe(&page);
        assert!(page.contains("<img>"), "{source}: {page}");
    }
    assert_cleaned(r#"<img src="data:image/png,x&quot; onerror=&quot;x()">"#);
}

#[test]
fn names_with_a_prefix_or_a_namespace() {
    const SVG: &str = "http://www.w3.org/2000/svg";
    const XHTML: &str = "http://www.w3.org/1999/xhtml";
    for (body, text) in [
        (
            format!(r#"<s:svg xmlns:s="{SVG}"><s:a xlink:href="http://evil.test/" xmlns:xlink="http://www.w3.org/1999/xlink">x</s:a></s:svg>"#),
            Some("x"),
        ),
        (
            format!(r#"<xsl:element name="svg" namespace="{SVG}"><xsl:element name="style" namespace="{SVG}">&lt;/style>&lt;link rel="preconnect" href="//evil.test"></xsl:element></xsl:element>"#),
            None,
        ),
        (
            format!(r#"<xsl:element name="link" namespace="{XHTML}"><xsl:attribute name="rel">preconnect</xsl:attribute><xsl:attribute name="href">//evil.test</xsl:attribute></xsl:element>"#),
            Some(""),
        ),
        (
            format!(r#"<h:p xmlns:h="{XHTML}" onclick="x()">x</h:p>"#),
            Some("x"),
        ),
        (
            format!(r#"<h:script xmlns:h="{XHTML}">x</h:script>"#),
            None,
        ),
        (
            r#"<xsl:element name="{concat('scr', 'ipt')}">x()</xsl:element>"#.into(),
            Some(""),
        ),
        (
            r#"<p xml:base="http://evil.test/" xml:lang="it">x</p>"#.into(),
            Some("x"),
        ),
        (
            r#"<a xlink:href="http://evil.test/" xmlns:xlink="http://www.w3.org/1999/xlink">x</a>"#.into(),
            Some("x"),
        ),
        (
            r#"<a><xsl:attribute name="href" namespace="http://www.w3.org/1999/xlink">http://evil.test/</xsl:attribute>x</a>"#.into(),
            Some("x"),
        ),
    ] {
        let built = assert_safe(&rendered(&format!("<p>prima</p>{body}")));
        if let Some(text) = text {
            assert_eq!(built.text, format!("prima{text}"), "{body}");
        }
    }
    assert_cleaned(r#"<svg><a xlink:href="http://evil.test/" xml:base="http://evil.test/">x"#);
}

#[test]
fn text_out_of_place_stays() {
    for html in [
        "<table><tr>10,00<td>20,00</td></tr></table>",
        "<table><tr><td>10,00</td></tr>20,00</table>",
        "<table>10,00<caption>20,00</caption></table>",
        "<table><colgroup>10,00<col>20,00</colgroup></table>",
        "<table><tr><td>10,00<table>20,00</td></tr></table>",
        "<tr>10,00</tr><td>20,00</td>",
        "<p>10,00<table><tr><b>20,00</table>",
        "<a>10,00<table><a>20,00</a></table></a>",
        "10,00</body></html>20,00",
        "<select><table><tr><td>no</table></select>10,00 20,00",
    ] {
        let text = assert_cleaned(html).text;
        assert!(
            text.contains("10,00") && text.contains("20,00"),
            "{html}: {text}"
        );
    }
}

/// A small generator, always with the same numbers (xorshift).
struct Random(u64);

impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % limit
    }

    fn pick<'a>(&mut self, from: &[&'a str]) -> &'a str {
        from[self.below(from.len())]
    }

    /// Markup without any order.
    fn soup(&mut self) -> String {
        const OTHERS: &[&str] = &[
            "link",
            "meta",
            "base",
            "svg",
            "math",
            "mtext",
            "mi",
            "mglyph",
            "malignmark",
            "annotation-xml",
            "foreignObject",
            "desc",
            "text",
            "g",
            "foo-bar",
            "button",
            "nobr",
            "marquee",
            "body",
            "html",
            "head",
            "image",
            "ruby",
            "rt",
            "optgroup",
            "param",
        ];
        const VALUES: &[&str] = &[
            "x",
            "#x",
            "http://evil.test/",
            "javascript:x()",
            "data:image/png,x",
            "data:image/svg+xml,x",
            "text/html",
            "</style>",
            "--&gt;",
            "&quot;",
            "'><b>",
            "&lt;",
        ];
        const NAMES: &[&str] = &[
            "href",
            "src",
            "onclick",
            "style",
            "class",
            "title",
            "rel",
            "xlink:href",
            "encoding",
            "srcdoc",
            "value",
            "media",
            "action",
            "a\"b",
            "=",
            "open",
        ];
        const PIECES: &[&str] = &[
            "<!--",
            "-->",
            "--!>",
            "]]>",
            "<![CDATA[",
            "<",
            ">",
            "\"",
            "'",
            "&",
            "&lt;",
            "&#60;",
            "</",
            "/>",
            "<?x ",
            "<!x ",
            "\0",
            "\n",
            "\u{a0}",
            "<!DOCTYPE x>",
            "\u{feff}",
        ];
        let mut html = String::new();
        for word in 0..5 + self.below(40) {
            let list = [&ELEMENTS[..], &REMOVED, &BLOCKS, OTHERS][self.below(4)];
            let name = self.pick(list);
            match self.below(10) {
                0..=2 => {
                    html.push_str(&format!("<{name}"));
                    for _ in 0..self.below(3) {
                        let (key, value) = (self.pick(NAMES), self.pick(VALUES));
                        let quote = self.pick(&["\"", "\"", "\"", "'", ""]);
                        html.push_str(&format!(" {key}={quote}{value}{quote}"));
                    }
                    html.push('>');
                }
                3 | 4 => html.push_str(&format!("</{name}>")),
                5 => html.push_str(self.pick(PIECES)),
                // Kept or not according to their value: often.
                6 => html.push_str(&format!("<a href=\"{}\">", self.pick(VALUES))),
                7 => html.push_str(&format!("<img src=\"{}\">", self.pick(VALUES))),
                _ => html.push_str(&format!("t{word} ")),
            }
        }
        html
    }
}

fn names(built: &Built) -> HashSet<QualName> {
    built
        .elements
        .iter()
        .map(|(name, _)| name.clone())
        .collect()
}

/// For any page: only what is allowed is left, no text is lost, and cleaning
/// again changes neither.
fn assert_properties(html: &str) -> bool {
    let expected = visible_text(&read(html, Some(later())).unwrap());
    let page = match try_page(html) {
        Ok(page) => page,
        Err(unfit) => {
            assert_eq!((unfit, &*expected), (Unfit::NoText, ""), "{html:?}");
            return false;
        }
    };
    let built = assert_safe(&page);
    assert_eq!(built.text, expected, "{html:?}\n{page}");
    let again = assert_safe(&try_page(&page).unwrap());
    assert_eq!(again.text, expected, "{html:?}\n{page}");
    assert!(names(&again).is_subset(&names(&built)), "{html:?}\n{page}");
    true
}

/// The generator often makes the two attributes that are kept or not according
/// to their value.
#[test]
fn the_generator_makes_links_and_images() {
    let mut random = Random(0x5EED_CAFE_F00D);
    let pages: Vec<_> = (0..500).map(|_| random.soup()).collect();
    for start in ["<a href=", "<img src="] {
        let with = pages.iter().filter(|page| page.contains(start)).count();
        assert!(with > 350, "{start}: {with}");
    }
}

/// A second `<html>` or `<body>` makes no element, but a browser gives its
/// attributes to the first: the checks must see them.
#[test]
#[should_panic(expected = "onclick")]
fn an_attribute_merged_onto_the_body_is_seen() {
    assert_safe(&format!("{START}<p>x</p><body onclick=x()>"));
}

#[test]
#[should_panic(expected = "onclick")]
fn an_attribute_merged_onto_the_root_is_seen() {
    assert_safe(&format!("{START}<p>x</p><html onclick=x()>"));
}

#[test]
fn any_page_becomes_safe_and_keeps_its_text() {
    let mut random = Random(0x5EED_CAFE_F00D);
    let with_text = (0..500).filter(|_| assert_properties(&random.soup()));
    assert!(with_text.count() > 250);
}

/// The parser takes a mark at the start of each step for the one of the page.
#[test]
fn a_page_read_in_steps_loses_no_character() {
    let marks = "\u{feff}".repeat(1000);
    let page = try_page(&format!("<p>x{marks}</p>")).unwrap();
    assert_eq!(page.matches('\u{feff}').count(), 1000);
    // The one of the page is not text.
    assert_eq!(try_page("\u{feff}<p>x</p>"), try_page("<p>x</p>"));
    assert_eq!(try_page("\u{feff}"), Err(Unfit::NoText));
}

#[test]
fn a_page_already_clean_does_not_change() {
    let page = rendered(
        r##"<html><head><style media="print">p > b { }</style></head><body><h1 class="t">A &amp; B</h1>
        <table border="1"><tr><td title="&quot;">1 &lt; 2</td></tr></table><a href="#x">x</a><form>y</form></body></html>"##,
    );
    assert_eq!(try_page(&page).unwrap(), page);
}

#[test]
fn a_page_has_limits() {
    assert!(try_page(&"a ".repeat(1 << 20)).is_ok());
    // Too much to read.
    assert_eq!(try_page(&"a".repeat(MAX_SIZE + 1)), Err(Unfit::TooLarge));
    // Too much to write.
    let escaped = "&".repeat(MAX_SIZE / 4);
    assert_eq!(try_page(&escaped), Err(Unfit::TooLarge));
    // The parser opens again the elements left open, in each paragraph.
    let open: String = (0..400).map(|i| format!("<b id={i}>")).collect();
    let page = format!("<p>{open}{}", "<p>x".repeat(10_000));
    assert_eq!(try_page(&page), Err(Unfit::TooLarge));
}

/// `count` elements left open, each with the `attributes`, that the parser opens
/// again with a copy of all of them in each of the `paragraphs`.
fn reopened(count: usize, attributes: &str, paragraphs: usize) -> String {
    let open: String = (0..count)
        .map(|i| format!("<b id={i}{attributes}>"))
        .collect();
    format!("<p>{open}{}", "<p>x".repeat(paragraphs))
}

#[test]
fn attributes_have_a_limit() {
    let refused = |count| (0..count).map(|i| format!(" a{i}")).collect::<String>();
    let allowed: String = ATTRIBUTES
        .iter()
        .filter(|&&name| name != "id")
        .map(|name| format!(" {name}=x"))
        .collect();
    let long = format!(" title={}", "x".repeat(10_000));
    for (what, page) in [
        ("allowed", reopened(500, &allowed, 2080)),
        ("many", reopened(400, &refused(3000), 20)),
        (
            "just under the limit of one",
            reopened(200, &refused(60), 400),
        ),
        ("long", reopened(100, &long, 200)),
    ] {
        let mut parser = parser();
        let start = Instant::now();
        assert!(!feed(&mut parser, &page, Some(later())), "{what}");
        let time = start.elapsed();
        let tree = &parser.tokenizer.sink.sink;
        // What a step adds past the limit is little.
        let count = tree.attributes.get();
        assert!(count < 3 * MAX_ATTRIBUTES, "{what}: {count}");
        let bytes = tree.attribute_bytes.get();
        assert!(bytes < 2 * MAX_SIZE, "{what}: {bytes}");
        // The budgets above are the proof. The time is bounded only for the
        // pages made to be costly, and widely: a debug build on a shared
        // machine is slow, and in production the deadline bounds it anyway.
        if what != "allowed" {
            assert!(time < Duration::from_secs(30), "{what}: {time:?}");
        }
    }
    // Through the engine too, with its message.
    let error = try_rendered("", &verbatim(&reopened(500, &allowed, 2080))).unwrap_err();
    assert_eq!(
        error.to_string(),
        "trasformazione non riuscita: \
         la pagina prodotta dal foglio di stile è troppo grande o troppo complessa"
    );
    // Many, but of many elements.
    assert!(try_page(&format!("<p{allowed}>x</p>").repeat(20_000)).is_ok());
}

#[test]
fn a_page_has_the_time_that_is_left() {
    assert_eq!(sanitize("<p>x</p>", Instant::now()), Err(Unfit::TooLarge));
}
