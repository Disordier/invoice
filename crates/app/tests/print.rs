mod common;

use std::fs;
use std::time::Duration;

use invoice_app::backend::print::{
    MAX_PRINTED, PrintItem, PrintLimits, adapt_css, css_string, document,
};
use invoice_app::backend::{AppError, InvoiceId, PrintJob, ViewRef};

use common::{App, Lab, code, write_message};

/// The policy of the printed document, as the plan has it.
const POLICY: &str = "<meta http-equiv=\"Content-Security-Policy\" \
     content=\"default-src 'none'; style-src 'unsafe-inline'; img-src data:\">";

fn item(file_name: &str, html: &str) -> PrintItem {
    PrintItem {
        file_name: file_name.into(),
        html: html.into(),
    }
}

/// The content of a CSS string that is the whole of `css`, read as a browser
/// does: nothing if it is not one string.
fn css_string_content(css: &str) -> Option<String> {
    let mut chars = css.strip_prefix('"')?.chars().peekable();
    let mut content = String::new();
    loop {
        match chars.next()? {
            '"' => return chars.next().is_none().then_some(content),
            '\n' | '\r' | '\x0c' => return None,
            '\\' => {
                let mut hex = String::new();
                while hex.len() < 6 {
                    let Some(digit) = chars.next_if(char::is_ascii_hexdigit) else {
                        break;
                    };
                    hex.push(digit);
                }
                if hex.is_empty() {
                    content.push(chars.next()?);
                } else {
                    let _ = chars.next_if_eq(&' ');
                    content.push(char::from_u32(u32::from_str_radix(&hex, 16).ok()?)?);
                }
            }
            other => content.push(other),
        }
    }
}

#[test]
fn a_file_name_is_one_css_string_that_closes_nothing() {
    for (name, shown) in [
        ("IT01234567890_00001.xml", "IT01234567890_00001.xml"),
        ("a\"b", "a\"b"),
        ("a\\b", "a\\b"),
        ("a</style>b", "a</style>b"),
        ("a\nb", "a?b"),
        ("a\r\x0cb\0", "a??b?"),
        ("a}b{", "a}b{"),
        ("fatt\u{202e}lmx.exe", "fatt?lmx.exe"),
        (
            "@page \"; } </style><script>",
            "@page \"; } </style><script>",
        ),
    ] {
        let string = css_string(name);
        assert_eq!(
            css_string_content(&string).as_deref(),
            Some(shown),
            "{string}"
        );
        assert!(!string.contains(['<', '{', '}', '\n']), "{string}");
    }
}

#[test]
fn a_long_file_name_is_cut() {
    let shown = |name: &str| css_string_content(&css_string(name)).unwrap();
    let cut = shown(&"à".repeat(300));
    assert_eq!(cut, format!("{}…", "à".repeat(119)));
    assert_eq!(shown(&"a".repeat(120)), "a".repeat(120));
    assert_eq!(shown(&"a".repeat(121)).chars().count(), 120);
}

/// Each invoice of the document: what is in its shadow root.
fn roots(document: &str) -> Vec<&str> {
    document
        .split("<template shadowrootmode=\"open\">")
        .skip(1)
        .map(|part| part.split_once("</template>").unwrap().0)
        .collect()
}

/// The style of the document itself.
fn outer_style(document: &str) -> &str {
    let after = document.split_once("<style>").unwrap().1;
    after.split_once("</style>").unwrap().0
}

fn rule<'a>(style: &'a str, selector: &str) -> &'a str {
    let (_, after) = style
        .split_once(&format!("{selector} {{"))
        .unwrap_or_else(|| panic!("no {selector} in {style}"));
    // Up to the end of the line: each rule is written on one.
    after.lines().next().unwrap()
}

#[test]
fn three_invoices_make_one_document() {
    let page = |text: &str| format!("<html><body><p>{text}</p></body></html>");
    let document = document(&[
        item("uno.xml", &page("prima")),
        item("due.xml.p7m", &page("seconda")),
        item("tre\".xml", &page("terza")),
    ]);
    assert!(document.starts_with("<!DOCTYPE html>"), "{document}");
    assert_eq!(document.matches("<!DOCTYPE").count(), 1);
    assert_eq!(document.matches("<body>").count(), 1);
    assert!(document.contains(POLICY), "{document}");
    // Before anything that could ask for something.
    assert!(document.find(POLICY) < document.find("<style>"));
    assert!(!document.contains("<script"), "{document}");

    let roots = roots(&document);
    assert_eq!(roots.len(), 3);
    for (root, text) in roots.iter().zip(["prima", "seconda", "terza"]) {
        assert!(root.contains(&format!("<p>{text}</p>")), "{root}");
    }

    let style = outer_style(&document);
    // Each invoice starts a page, and keeps what it draws to itself.
    let invoice = rule(style, ".fattura-stampata");
    assert!(invoice.contains("break-before: page"), "{invoice}");
    assert!(invoice.contains("contain: paint layout style"), "{invoice}");
    let names = ["\"uno.xml\"", "\"due.xml.p7m\"", &css_string("tre\".xml")];
    for (number, name) in (1..).zip(names) {
        assert!(document.contains(&format!("style=\"page: foglio{number}\"")));
        let footer = rule(style, &format!("@page foglio{number}"));
        // The number of a page of this invoice only, without a total.
        assert!(footer.contains(&format!("counter-increment: pagina{number};")));
        assert!(
            footer.contains(&format!("@bottom-left {{ content: {name};")),
            "{footer}"
        );
        assert!(footer.contains(&format!(
            "@bottom-right {{ content: counter(pagina{number});"
        )));
        assert!(!footer.contains("counter(page"), "{footer}");
    }
}

/// What an imported stylesheet can write: rules that would hide or change the
/// other invoices if they were in the same document.
const HOSTILE: &str = "<style>body{display:none}*{display:none!important}\
     @page{size:1mm;margin:0}@page foglio1{margin:0}@import url(http://evil.test/a);\
     @font-face{font-family:x;src:url(data:,)}@namespace svg \"x\";\
     @\\70 age{margin:0}@media print{@page{margin:0}b{color:red}}\
     :host{page:foglio1!important}p{p\\61ge : x;pAgE/**/:y}</style>\
     <p style=\"page: foglio1; color: red\">ostile</p>";

#[test]
fn the_css_of_an_invoice_stays_in_it() {
    let document = document(&[
        item("ostile.xml", HOSTILE),
        item("buona.xml", "<p>buona</p>"),
    ]);
    let roots = roots(&document);
    let (hostile, good) = (roots[0], roots[1]);
    // Only inside its own shadow root, that of the others has none of it.
    assert!(!outer_style(&document).contains("display:none"));
    assert!(!good.contains("display:none"), "{good}");
    assert!(good.contains("<p>buona</p>"));
    // `body` is the element that takes the place of the body of its page.
    assert!(hostile.contains("x-body{display:none}"), "{hostile}");
    assert!(hostile.contains("<x-html><x-body>"), "{hostile}");
    // No rule of the whole document is left, only those of the medium.
    let at_rules: Vec<_> = hostile
        .match_indices('@')
        .map(|(at, _)| &hostile[at..])
        .collect();
    assert_eq!(at_rules.len(), 1, "{at_rules:?}");
    assert!(at_rules[0].starts_with("@media print{"), "{}", at_rules[0]);
    // Nor a name of page, to take the footer of another.
    let lower = hostile.to_lowercase();
    assert!(
        !lower.contains("page:")
            || lower.matches("page:").count() == lower.matches("x-page:").count(),
        "{hostile}"
    );
    assert!(!hostile.contains("p\\61ge"), "{hostile}");
    assert!(
        hostile.contains("style=\"x-page: foglio1; color: red\""),
        "{hostile}"
    );
    assert!(!document.contains("<script"));
}

#[test]
fn the_css_is_changed_only_where_it_must() {
    for (css, adapted) in [
        // Rules of the whole document: only those of the medium are left.
        ("@page{margin:0}", "\\40 page{margin:0}"),
        (
            "@font-face{}@import 'a';",
            "\\40 font-face{}\\40 import 'a';",
        ),
        ("@media print{a{}}", "@media print{a{}}"),
        ("@MEDIA(width){}", "@MEDIA(width){}"),
        ("@supports (color:red){}", "@supports (color:red){}"),
        ("@mediax{}", "\\40 mediax{}"),
        ("@media\\50{}", "\\40 media\\50{}"),
        // In a text, the same character written in another way.
        ("a::after{content:\"a@b\"}", "a::after{content:\"a\\40 b\"}"),
        // An escaped one is not the start of a rule.
        (".a\\@b{}", ".a\\@b{}"),
        ("\\\\@page{}", "\\\\\\40 page{}"),
        // Names of page.
        ("a{page:x}", "a{x-page:x}"),
        ("a{ PAGE : x }", "a{ x-page : x }"),
        ("a{page/* : */:x}", "a{x-page/* : */:x}"),
        ("a{\\70 \\41\\67 e:x}", "a{x-page:x}"),
        ("a{\\000070a\\ge:x}", "a{x-page:x}"),
        ("page:x", "x-page:x"),
        ("a{b:url(/*);page:x;c:*/}", "a{b:url(/*);x-page:x;c:*/}"),
        (
            "a{break-after:page;page-break-before:always}",
            "a{break-after:page;page-break-before:always}",
        ),
        (
            ".homepage:hover{}.page:hover{}#page:hover{}",
            ".homepage:hover{}.page:hover{}#page:hover{}",
        ),
        // A positioned box is painted on the pages of the other invoices.
        ("a{position:absolute}", "a{x-position:absolute}"),
        ("a{POSITION : fixed}", "a{x-position : fixed}"),
        ("a{po\\73 ition:sticky}", "a{x-position:sticky}"),
        ("position:relative;top:9px", "x-position:relative;top:9px"),
        (
            "a{background-position:0;object-position:0}.position{}",
            "a{background-position:0;object-position:0}.position{}",
        ),
        // A line ending of two characters is one space after an escape.
        ("a{p\\6f\r\nsition:x}", "a{x-position:x}"),
        ("a{\\70\r\nage:x}", "a{x-page:x}"),
        // The root after another part of a selector does not run into it.
        (
            "html:root{}.a:root>p{}",
            "x-html:is(x-html){}.a:is(x-html)>p{}",
        ),
        // The elements that are not in a shadow root.
        (
            "body{}html,body>p{}:root{}",
            "x-body{}x-html,x-body>p{}x-html{}",
        ),
        (
            "BODY .a, table body:not(.b){}",
            "x-body .a, table x-body:not(.b){}",
        ),
        ("@media print{body{}}", "@media print{x-body{}}"),
        (
            ".body{}#body{}tbody{}.a-body{}a{grid-area:body}",
            ".body{}#body{}tbody{}.a-body{}a{grid-area:body}",
        ),
        // Nothing of the document can be closed, and no element opened.
        (
            "a{content:\"<script></x><!--\"}",
            "a{content:\"\\3c script>\\3c /x>\\3c !--\"}",
        ),
        ("@media (width < 5px){}", "@media (width < 5px){}"),
    ] {
        assert_eq!(adapt_css(css), adapted, "{css}");
    }
}

// The job of printing: from the invoices to the page that the window loads.

fn open(lab: &Lab) -> App {
    let app = lab.app();
    app.open(&lab.root());
    app.wait_finished();
    app
}

fn id(app: &App, file_name: &str) -> InvoiceId {
    let id = app.row(file_name).id;
    InvoiceId { body: 0, ..id }
}

/// The document of a job, as the window of printing would load it; the job is
/// then ended.
fn printed(app: &App, job: &PrintJob) -> String {
    let page = app.backend.take_print("print", &job.token).unwrap();
    app.backend.end_print(&job.token);
    String::from_utf8(page).unwrap()
}

fn refusal(result: Result<PrintJob, AppError>) -> AppError {
    result.expect_err("refused")
}

#[test]
fn the_invoices_are_printed_in_the_order_given() {
    let lab = Lab::with_fixtures();
    let app = open(&lab);
    let batch = id(&app, "lotto.xml");
    let ids = [
        InvoiceId {
            body: 1,
            ..batch.clone()
        },
        id(&app, "ordinaria.xml.p7m"),
        InvoiceId { body: 0, ..batch },
    ];
    for view in [ViewRef::Semplificata, ViewRef::Completa] {
        let job = app.backend.prepare_print(&ids, &view).unwrap();
        assert_eq!(job.left_out, 0);
        let document = printed(&app, &job);
        let roots = roots(&document);
        assert_eq!(roots.len(), 3);
        for (root, number) in roots.iter().zip(["2", "42/A", "1"]) {
            assert!(
                root.contains(&format!("N. <strong>{number}</strong>")),
                "{root}"
            );
        }
        let style = outer_style(&document);
        assert!(rule(style, "@page foglio1").contains("\"lotto.xml\""));
        assert!(rule(style, "@page foglio2").contains("\"ordinaria.xml.p7m\""));
    }
}

#[test]
fn an_invoice_inside_a_message_is_printed_with_the_name_of_its_file() {
    let lab = Lab::empty();
    write_message(&lab.root().join("a.eml"), &[("ordinaria.xml", "una.xml")]);
    let app = open(&lab);
    let ids = [id(&app, "una.xml")];
    let job = app.backend.prepare_print(&ids, &ViewRef::Semplificata);
    let job = job.unwrap();
    assert_eq!(job.left_out, 0);
    let document = printed(&app, &job);
    assert!(roots(&document)[0].contains("N. <strong>42/A</strong>"));
    let style = outer_style(&document);
    assert!(rule(style, "@page foglio1").contains("\"una.xml\""));
}

#[test]
fn an_imported_stylesheet_is_used() {
    let lab = Lab::with_fixtures();
    let xsl = r#"<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
        <xsl:output method="html"/><xsl:template match="/"><html><head>
        <style>body{display:none}</style></head><body><p>importata</p></body></html>
        </xsl:template></xsl:stylesheet>"#;
    let sheet = lab
        .store()
        .add_stylesheet("p.xsl", xsl.as_bytes())
        .unwrap()
        .id;
    let app = open(&lab);
    let ids = [id(&app, "ordinaria.xml"), id(&app, "lotto.xml")];
    let view = ViewRef::Custom { id: sheet };
    let job = app.backend.prepare_print(&ids, &view).unwrap();
    let document = printed(&app, &job);
    let roots = roots(&document);
    assert_eq!(roots.len(), 2);
    for root in roots {
        assert!(
            root.contains("<style>x-body{display:none}</style>"),
            "{root}"
        );
        assert!(root.contains("<p>importata</p>"), "{root}");
    }

    let gone = ViewRef::Custom { id: sheet + 1 };
    let error = refusal(app.backend.prepare_print(&ids, &gone));
    assert_eq!(error.code, "foglio_assente");
    // It does not stay reserved.
    app.backend.prepare_print(&ids, &view).unwrap();
}

#[test]
fn an_invoice_that_cannot_be_read_is_left_out_and_counted() {
    let lab = Lab::with_fixtures();
    let app = open(&lab);
    let ids = [
        id(&app, "ordinaria.xml"),
        id(&app, "lotto.xml"),
        id(&app, "semplificata.xml"),
    ];
    let absent = InvoiceId {
        hash: "0".repeat(64),
        body: 0,
    };
    let past_the_end = InvoiceId {
        body: 9,
        ..ids[1].clone()
    };
    // Removed after the list was shown.
    fs::remove_file(lab.root().join(&app.row("ordinaria.xml").path)).unwrap();
    let asked = [
        ids[0].clone(),
        ids[1].clone(),
        absent,
        past_the_end,
        ids[2].clone(),
    ];
    let job = app
        .backend
        .prepare_print(&asked, &ViewRef::Semplificata)
        .unwrap();
    assert_eq!(job.left_out, 3);
    let document = printed(&app, &job);
    assert_eq!(roots(&document).len(), 2);
    let style = outer_style(&document);
    assert!(rule(style, "@page foglio1").contains("\"lotto.xml\""));
    assert!(rule(style, "@page foglio2").contains("\"semplificata.xml\""));

    let error = refusal(app.backend.prepare_print(&ids[..1], &ViewRef::Semplificata));
    assert_eq!(error.code, "niente_da_stampare");
    assert_eq!(
        error.message,
        "Nessuna fattura da stampare: i file non si possono leggere."
    );
    let error = refusal(app.backend.prepare_print(&[], &ViewRef::Semplificata));
    assert_eq!(error.code, "niente_da_stampare");
}

#[test]
fn at_most_200_invoices_at_once() {
    let lab = Lab::with_fixtures();
    let app = open(&lab);
    assert_eq!(MAX_PRINTED, 200);
    let ids = vec![id(&app, "ordinaria.xml"); 201];
    let error = refusal(app.backend.prepare_print(&ids, &ViewRef::Semplificata));
    assert_eq!(error.code, "troppe");
    assert_eq!(
        error.message,
        "Si possono stampare al massimo 200 fatture per volta."
    );
    let job = app
        .backend
        .prepare_print(&ids[..200], &ViewRef::Semplificata)
        .unwrap();
    assert_eq!(roots(&printed(&app, &job)).len(), 200);
}

#[test]
fn one_job_at_a_time_and_its_page_is_given_once() {
    let lab = Lab::with_fixtures();
    let app = open(&lab);
    let ids = [id(&app, "ordinaria.xml")];
    let view = ViewRef::Semplificata;
    let job = app.backend.prepare_print(&ids, &view).unwrap();
    assert!(job.token.len() >= 32, "{}", job.token);
    assert!(job.token.bytes().all(|b| b.is_ascii_hexdigit()));

    let error = refusal(app.backend.prepare_print(&ids, &view));
    assert_eq!(error.code, "stampa_in_corso");
    assert_eq!(
        error.message,
        "C'è già una stampa aperta: chiudi la finestra «Stampa» prima di avviarne un'altra."
    );

    // Only to the window of printing, only with the token, only once.
    assert!(app.backend.take_print("main", &job.token).is_none());
    assert!(app.backend.take_print("print", "0").is_none());
    assert!(app.backend.take_print("print", "").is_none());
    assert!(app.backend.take_print("print", &job.token).is_some());
    assert!(app.backend.take_print("print", &job.token).is_none());
    // The window is still open.
    assert_eq!(
        code(app.backend.prepare_print(&ids, &view)),
        "stampa_in_corso"
    );

    // Closed: another can start, with another token.
    app.backend.end_print(&job.token);
    let next = app.backend.prepare_print(&ids, &view).unwrap();
    assert_ne!(next.token, job.token);
    // The end of a job that is over does not end the present one.
    app.backend.end_print(&job.token);
    assert_eq!(
        code(app.backend.prepare_print(&ids, &view)),
        "stampa_in_corso"
    );
    // Closed before it was loaded: the document is dropped.
    app.backend.end_print(&next.token);
    assert!(app.backend.take_print("print", &next.token).is_none());
}

#[test]
fn printing_needs_a_folder() {
    let lab = Lab::empty();
    let app = lab.app();
    let ids = [InvoiceId {
        hash: "0".repeat(64),
        body: 0,
    }];
    for _ in 0..2 {
        assert_eq!(
            code(app.backend.prepare_print(&ids, &ViewRef::Semplificata)),
            "nessuna_cartella"
        );
    }
}

/// How large 200 invoices are and how long their document takes. By hand:
/// `cargo test -p invoice-app --release --test print -- --ignored --nocapture`.
#[test]
#[ignore = "a measure, not a check"]
fn measure_200_invoices() {
    let lab = Lab::with_fixtures();
    let app = open(&lab);
    let files = [
        "ordinaria.xml",
        "ordinaria.xml.p7m",
        "lotto.xml",
        "semplificata.xml",
    ];
    let ids: Vec<_> = files
        .iter()
        .cycle()
        .take(200)
        .map(|file| id(&app, file))
        .collect();
    for view in [ViewRef::Semplificata, ViewRef::Completa] {
        let start = std::time::Instant::now();
        let job = app.backend.prepare_print(&ids, &view).unwrap();
        let elapsed = start.elapsed();
        println!("{view:?}: {elapsed:?}, {} bytes", printed(&app, &job).len());
    }
}

/// An imported style sheet can be of megabytes: a time that grew with the square
/// of its length would hold the job for hours.
#[test]
fn the_css_is_rewritten_in_a_time_that_grows_with_its_length() {
    const SIZE: usize = 400 << 10;
    for piece in [
        "\\",
        "body ",
        "html ",
        ":root ",
        "page ",
        "position/*",
        "page/**/",
        "\\70 ",
    ] {
        let css = piece.repeat(SIZE / piece.len());
        let (done, wait) = std::sync::mpsc::channel();
        std::thread::spawn(move || done.send(adapt_css(&css).len()));
        assert!(
            wait.recv_timeout(Duration::from_secs(10)).is_ok(),
            "{piece:?} takes too long"
        );
    }
}

/// The limits of a job that nothing reaches.
fn limits(each: &dyn Fn()) -> PrintLimits<'_> {
    PrintLimits {
        time: Duration::from_secs(600),
        bytes: 1 << 30,
        each,
    }
}

#[test]
fn a_job_that_takes_too_much_is_given_up() {
    let lab = Lab::with_fixtures();
    let app = open(&lab);
    let ids = [id(&app, "ordinaria.xml"), id(&app, "lotto.xml")];
    let view = ViewRef::Semplificata;
    let slow = || std::thread::sleep(Duration::from_millis(20));
    let mut late = limits(&slow);
    late.time = Duration::from_millis(1);
    let mut large = limits(&|| {});
    large.bytes = 1000;
    for limits in [late, large] {
        let error = app
            .backend
            .prepare_print_within(&ids, &view, &limits)
            .unwrap_err();
        assert_eq!(error.code, "stampa_troppo_grande");
        assert_eq!(
            error.message,
            "La stampa è troppo grande o richiede troppo tempo: seleziona meno fatture."
        );
    }
    let job = app.backend.prepare_print(&ids, &view).unwrap();
    app.backend.end_print(&job.token);
}

#[test]
fn a_job_that_breaks_does_not_keep_its_place() {
    let lab = Lab::with_fixtures();
    let app = open(&lab);
    let ids = [id(&app, "ordinaria.xml")];
    let view = ViewRef::Semplificata;
    let broken = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let each = || panic!("broken");
        app.backend
            .prepare_print_within(&ids, &view, &limits(&each))
    }));
    assert!(broken.is_err());
    assert!(app.backend.prepare_print(&ids, &view).is_ok());
}

/// The page of an imported style sheet can pass its limits only once its CSS is
/// rewritten: the invoice is then not in the document, and the user is told.
#[test]
fn an_invoice_whose_page_cannot_be_converted_is_counted() {
    let lab = Lab::with_fixtures();
    let app = open(&lab);
    // Each `@` becomes four characters: 5 MB of them pass the limit of a page.
    // The sheet itself can be of 1 MB: it makes them by doubling.
    let double: String = (1..=9)
        .map(|n| {
            let half = format!("$v{}", n - 1);
            let all = [half.as_str(); 4].join(", ");
            format!(r#"<xsl:variable name="v{n}" select="concat({all})"/>"#)
        })
        .collect();
    let stylesheet = format!(
        r#"<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:output method="html"/><xsl:template match="/"><html><body>
<xsl:variable name="v0" select="'@@@@@@@@@@@@@@@@'"/>{double}
<xsl:if test="//DettaglioLinee"><style><xsl:value-of select="concat($v9, $v8)"/></style></xsl:if>
<p>buona</p></body></html></xsl:template></xsl:stylesheet>"#
    );
    let sheet = lab
        .store()
        .add_stylesheet("grande.xsl", stylesheet.as_bytes())
        .unwrap()
        .id;
    let view = ViewRef::Custom { id: sheet };
    let fine = id(&app, "semplificata.xml");
    let large = id(&app, "ordinaria.xml");

    let job = app
        .backend
        .prepare_print(&[fine.clone(), large.clone()], &view)
        .unwrap();
    assert_eq!(job.left_out, 1);
    let document = printed(&app, &job);
    assert_eq!(document.matches("<template shadowrootmode").count(), 1);
    assert!(!document.contains("non si può stampare"));

    // Nothing to print: no document.
    assert!(app.backend.prepare_print(&[large], &view).is_err());
}
