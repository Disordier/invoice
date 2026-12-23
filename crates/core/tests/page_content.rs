//! The inner part of a page, taken to be put in another one.

use invoice_core::{View, page_content, render};

const INVOICE: &[u8] = include_bytes!("fixtures/ordinaria.xml");

/// The view of a style sheet of the user.
fn imported() -> View {
    View::Custom("".into())
}

fn same(css: &str) -> String {
    css.to_owned()
}

#[test]
fn only_what_is_inside_the_page_is_left() {
    let page = r#"<!DOCTYPE html><html lang="it"><head><meta charset="utf-8">
        <meta http-equiv="refresh" content="0;url=http://evil.test/"><title>Titolo</title></head>
        <body><p>Testo</p><script>no()</script><a href="http://evil.test/">x</a></body></html>"#;
    let content = page_content(page, &imported(), same).unwrap();
    assert!(content.contains("<p>Testo</p>"), "{content}");
    for absent in [
        "<!DOCTYPE",
        "<html",
        "<head",
        "<body",
        "<meta",
        "<title",
        "<script",
        "evil",
    ] {
        assert!(!content.contains(absent), "{absent}: {content}");
    }
}

/// A style sheet is read a few bytes at a time: the callback has it whole.
#[test]
fn each_style_sheet_is_given_whole() {
    let long = format!("p {{ color: red }}{} q {{ }}", " ".repeat(500));
    let page = format!("<style>{long}</style><p>x</p><style>b {{ }}</style>");
    let given = std::cell::RefCell::new(Vec::new());
    let content = page_content(&page, &imported(), |css| {
        given.borrow_mut().push(css.to_owned());
        "p { }".into()
    })
    .unwrap();
    assert_eq!(*given.borrow(), [long.as_str(), "b { }"]);
    assert_eq!(content, "<style>p { }</style><p>x</p><style>p { }</style>");
}

#[test]
fn the_declarations_of_an_element_are_given_too() {
    let page = r#"<p style="color: red" title="color: red">x</p>"#;
    let content = page_content(page, &imported(), |css| css.replace("red", "blue")).unwrap();
    assert_eq!(
        content,
        r#"<p style="color: blue" title="color: red">x</p>"#
    );
}

#[test]
fn an_own_view_keeps_its_text_and_its_style() {
    for view in [View::Semplificata, View::Completa] {
        let page = render(INVOICE, Some(0), &view).unwrap();
        let content = page_content(&page, &view, same).unwrap();
        assert!(content.contains("ALFA SRL"), "{content}");
        assert!(content.contains("N. <strong>42/A</strong>"), "{content}");
        assert!(content.contains("@media print"), "{content}");
    }
}

/// What the preview shows of an own view is printed, however large or deep.
#[test]
fn the_limits_of_an_imported_page_are_not_those_of_an_own_view() {
    let large = format!("<p>{}</p>", "x".repeat(17 << 20));
    let deep = format!("{}x", "<div>".repeat(600));
    for page in [large, deep] {
        assert!(page_content(&page, &imported(), same).is_err());
        for view in [View::Semplificata, View::Completa] {
            assert!(page_content(&page, &view, same).is_ok());
        }
    }
}
