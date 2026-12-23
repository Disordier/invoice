//! The document that is printed, and the job of printing it.
//!
//! Each invoice is in a shadow root of its own, made by the parser from a
//! `<template>`: no script is needed, and unlike a frame it is cut into pages.
//! The selectors of one invoice do not reach the others, nor the footer. What a
//! shadow root does not keep in is dealt with here:
//!
//! - what is drawn out of place, by the containment of the element around it;
//! - the rules of the whole document (`@page`, `@font-face`, `@import`…) and the
//!   names of page, by [`adapt_css`].
//!
//! The CSS of an imported stylesheet is not trusted: the engine has removed all
//! else that could run or ask for something.

use std::borrow::Cow;
use std::fmt::Write;

use invoice_core::{RenderError, is_control_or_bidi, page_content, render, unwrap_file};

use super::{AppError, Backend, InvoiceId, ViewRef, lock};

/// Most invoices printed at once.
pub const MAX_PRINTED: usize = 200;

/// The label of the window of printing, the only one that its page is given to.
pub const PRINT_WINDOW: &str = "print";

/// The longest file name in a footer, in characters.
const MAX_NAME: usize = 120;

macro_rules! csp {
    () => {
        "default-src 'none'; style-src 'unsafe-inline'; img-src data:"
    };
}

/// Nothing that the document holds can run or ask for anything.
pub const CSP: &str = csp!();

const START: &str = concat!(
    "<!DOCTYPE html><html lang=\"it\"><head><meta charset=\"utf-8\">",
    "<meta http-equiv=\"Content-Security-Policy\" content=\"",
    csp!(),
    "\"><title>Stampa</title>"
);

/// The paper, and the element around each invoice: it starts a page, and what
/// the invoice draws, positions or counts stays inside of it.
const STYLE: &str = "@page { size: A4; margin: 12mm 12mm 16mm }
html, body { margin: 0; padding: 0; background: #fff }
.fattura-stampata { display: block; break-before: page; contain: paint layout style }
.fattura-stampata:first-child { break-before: auto }
";

const FOOTER_FONT: &str = "font: 10px Arial, sans-serif; color: #5a6470";

/// What the elements that stand for `<html>` and `<body>` have without asking.
const INNER_STYLE: &str = "<style>x-html, x-body { display: block } x-body { margin: 8px }</style>";

/// An invoice to print: its page of the engine, and the name of its file.
pub struct PrintItem {
    pub file_name: String,
    pub html: String,
}

/// The name of a file and its XML.
type Content = (String, Vec<u8>);

/// A job that is ready: the window of printing asks for its page with `token`.
#[derive(Debug)]
pub struct PrintJob {
    pub token: String,
    /// How many of the invoices are not in the page.
    pub left_out: u32,
}

/// The job that is under way.
pub(super) struct Pending {
    token: String,
    /// Until the window takes it. It is only here: never on disk.
    page: Option<Vec<u8>>,
}

/// A file name as a CSS string: whatever the name, one string, which closes
/// neither the rule nor the `<style>` element that it is in.
pub fn css_string(text: &str) -> String {
    let cut = text.chars().count() > MAX_NAME;
    let shown = if cut { MAX_NAME - 1 } else { MAX_NAME };
    let mut string = String::from("\"");
    for c in text.chars().take(shown) {
        match c {
            '"' | '\\' | '<' | '>' | '{' | '}' => {
                // Writing to a string does not fail.
                let _ = write!(string, "\\{:x} ", u32::from(c));
            }
            c if is_control_or_bidi(c) => string.push('?'),
            c => string.push(c),
        }
    }
    if cut {
        string.push('…');
    }
    string.push('"');
    string
}

/// The CSS of a page as it is in the printed document.
///
/// What matters for isolation is done to the text as it is, without knowing
/// where in the CSS it is: no misreading can let something through, and a change
/// in a text or a comment does not matter.
///
/// - an `@` that could start a rule of the document is written as an escape,
///   which starts none and in a string is the same character. Only `@media` and
///   `@supports` are left;
/// - the properties `page` and `position`, however escaped, are renamed: with
///   the first an invoice could leave its footer or take that of another, with
///   the second paint a box on the pages of the invoices that follow;
/// - `<` before what could make it a tag is written as an escape.
///
/// The rest only serves the looks: in a shadow root there is no `<html>` nor
/// `<body>`, so their selectors are turned to the elements `x-html` and `x-body`.
pub fn adapt_css(css: &str) -> String {
    let mut adapted = String::with_capacity(css.len());
    let mut at = 0;
    // The last character before `at`, and how many backslashes end there.
    let mut before = None;
    let mut backslashes = 0;
    while let Some(c) = css[at..].chars().next() {
        let rest = &css[at..];
        let (replacement, length): (Cow<str>, usize) = match c {
            '@' if backslashes % 2 == 0 && !is_of_the_medium(&rest[1..]) => ("\\40 ".into(), 1),
            '<' if rest[1..].starts_with(|c: char| c.is_ascii_alphabetic() || "/!".contains(c)) => {
                ("\\3c ".into(), 1)
            }
            ':' if backslashes % 2 == 0 && is_root(&rest[1..]) => ("x-html".into(), 5),
            _ => match renamed(rest, before) {
                Some((name, length)) => (name.into(), length),
                None => (rest[..c.len_utf8()].into(), c.len_utf8()),
            },
        };
        adapted.push_str(&replacement);
        for c in css[at..at + length].chars() {
            backslashes = if c == '\\' { backslashes + 1 } else { 0 };
            before = Some(c);
        }
        at += length;
    }
    adapted
}

fn is_of_the_medium(rest: &str) -> bool {
    ["media", "supports"].iter().any(|name| {
        rest.get(..name.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(name))
            && rest[name.len()..].starts_with([' ', '\t', '\n', '\r', '\x0c', '('])
    })
}

fn is_root(rest: &str) -> bool {
    let (name, length) = ident(rest);
    name.eq_ignore_ascii_case("root") && length == 4 && is_selector(&rest[length..])
}

/// Whether what comes before `rest` is part of a selector.
fn is_selector(rest: &str) -> bool {
    rest.find(['{', ';', '}'])
        .is_some_and(|end| rest[end..].starts_with('{'))
}

fn is_name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '-' || c == '_' || !c.is_ascii()
}

/// The new name of what `rest` starts with, and the length of the old one.
fn renamed(rest: &str, before: Option<char>) -> Option<(&'static str, usize)> {
    // Inside of a longer name, or the name of a class or of an id.
    if before.is_some_and(|c| is_name_char(c) || c == '.' || c == '#') {
        return None;
    }
    let (name, length) = ident(rest);
    let after = &rest[length..];
    // Two properties are taken away. `page` would give pages the footer of
    // another invoice; a box out of its place, by `position`, is painted on the
    // pages of the invoices that follow, whatever contains it.
    let property = [("page", "x-page"), ("position", "x-position")]
        .into_iter()
        .find(|(old, _)| name.eq_ignore_ascii_case(old));
    if let Some((_, new)) = property {
        return skip_space(after).starts_with(':').then_some((new, length));
    }
    let element = [("html", "x-html"), ("body", "x-body")]
        .into_iter()
        .find(|(old, _)| name.eq_ignore_ascii_case(old))?;
    (!after.starts_with('(') && is_selector(after)).then_some((element.1, length))
}

/// The identifier that `css` starts with, its escapes read, and its length in
/// bytes: that of nothing if there is none.
fn ident(css: &str) -> (String, usize) {
    let mut name = String::new();
    let mut chars = css.char_indices().peekable();
    let mut length = 0;
    // None of the names that are looked for is longer.
    while let Some(&(at, c)) = chars.peek() {
        if c == '\\' {
            chars.next();
            let mut code = 0;
            let mut digits = 0;
            while digits < 6 {
                let Some((_, digit)) = chars.next_if(|(_, c)| c.is_ascii_hexdigit()) else {
                    break;
                };
                code = code * 16 + digit.to_digit(16).unwrap_or_default();
                digits += 1;
            }
            if digits > 0 {
                chars.next_if(|(_, c)| c.is_ascii_whitespace());
                name.push(char::from_u32(code).unwrap_or('\u{fffd}'));
            } else {
                match chars.next() {
                    Some((_, c)) if !"\n\r\x0c".contains(c) => name.push(c),
                    _ => break,
                }
            }
        } else if is_name_char(c) {
            chars.next();
            name.push(c);
        } else {
            return (name, at);
        }
        length = chars.peek().map_or(css.len(), |&(at, _)| at);
    }
    (name, length)
}

/// `css` without the spaces and the comments that it starts with.
fn skip_space(mut css: &str) -> &str {
    loop {
        css = css.trim_start_matches(|c: char| c.is_ascii_whitespace());
        let Some(comment) = css.strip_prefix("/*") else {
            return css;
        };
        css = comment.split_once("*/").map_or("", |(_, after)| after);
    }
}

/// The one document with all the invoices, each from a new page, with its pages
/// numbered from 1 and the name of its file at the bottom of each. The total of
/// its pages cannot be known by CSS, which only has that of the whole document.
pub fn document(items: &[PrintItem]) -> String {
    let mut style = STYLE.to_owned();
    let mut body = String::new();
    for (number, item) in (1..).zip(items) {
        let name = css_string(&item.file_name);
        // A counter that only the pages of this name increment.
        let _ = writeln!(
            style,
            "@page foglio{number} {{ counter-increment: pagina{number}; \
             @bottom-left {{ content: {name}; {FOOTER_FONT} }} \
             @bottom-right {{ content: counter(pagina{number}); {FOOTER_FONT} }} }}"
        );
        // It fails only past limits that the page of a real invoice is far from.
        let content = page_content(&item.html, adapt_css)
            .unwrap_or_else(|_| "<p>Questa fattura non si può stampare.</p>".into());
        let _ = writeln!(
            body,
            "<div class=\"fattura-stampata\" style=\"page: foglio{number}\">\
             <div><template shadowrootmode=\"open\">{INNER_STYLE}\
             <x-html><x-body>{content}</x-body></x-html></template></div></div>"
        );
    }
    format!("{START}<style>{style}</style></head><body>\n{body}</body></html>")
}

impl Backend {
    /// Makes the page of these invoices, which stays here until the window of
    /// printing takes it. One job at a time: it is over with [`Self::end_print`].
    /// An invoice that cannot be shown is left out and counted. No lock is held
    /// while the pages are made, which can take long.
    pub fn prepare_print(&self, ids: &[InvoiceId], view: &ViewRef) -> Result<PrintJob, AppError> {
        if ids.len() > MAX_PRINTED {
            let message =
                format!("Si possono stampare al massimo {MAX_PRINTED} fatture per volta.");
            return Err(AppError::new("troppe", message));
        }
        let token = token()?;
        {
            let mut printing = lock(&self.printing);
            if printing.is_some() {
                return Err(AppError::new(
                    "stampa_in_corso",
                    "C'è già una stampa aperta: chiudi la finestra «Stampa» prima di avviarne \
                     un'altra.",
                ));
            }
            *printing = Some(Pending {
                token: token.clone(),
                page: None,
            });
        }
        match self.print_page(ids, view) {
            Ok((page, left_out)) => {
                if let Some(pending) = lock(&self.printing).as_mut() {
                    pending.page = Some(page.into_bytes());
                }
                Ok(PrintJob { token, left_out })
            }
            Err(error) => {
                self.end_print(&token);
                Err(error)
            }
        }
    }

    fn print_page(&self, ids: &[InvoiceId], view: &ViewRef) -> Result<(String, u32), AppError> {
        let view = self.view(view)?;
        let session = self.session()?;
        let mut items = Vec::new();
        let mut left_out = 0;
        let mut problem = None;
        // Invoices of the same file are usually one after the other.
        let mut last: Option<(&str, Option<Content>)> = None;
        for id in ids {
            if last.as_ref().is_none_or(|(hash, _)| *hash != id.hash) {
                let file = session.source(&id.hash).ok().and_then(|source| {
                    let file = unwrap_file(&source.file_name, &source.bytes).ok()?;
                    Some((source.file_name, file.xml))
                });
                last = Some((&id.hash, file));
            }
            let Some((_, Some((file_name, xml)))) = &last else {
                left_out += 1;
                continue;
            };
            match render(xml, Some(id.body), &view) {
                Ok(html) => items.push(PrintItem {
                    file_name: file_name.clone(),
                    html,
                }),
                // It would fail with all of them.
                Err(error @ RenderError::Stylesheet(_)) => return Err(error.into()),
                Err(error) => {
                    left_out += 1;
                    problem = Some(error);
                }
            }
        }
        if items.is_empty() {
            return Err(match problem {
                Some(error) => error.into(),
                None if ids.is_empty() => {
                    AppError::new("niente_da_stampare", "Nessuna fattura da stampare.")
                }
                None => AppError::new(
                    "niente_da_stampare",
                    "Nessuna fattura da stampare: i file non si possono leggere.",
                ),
            });
        }
        Ok((document(&items), left_out))
    }

    /// The page of the job with this token, once, and only for the window of
    /// printing.
    pub fn take_print(&self, window: &str, token: &str) -> Option<Vec<u8>> {
        if window != PRINT_WINDOW {
            return None;
        }
        let mut printing = lock(&self.printing);
        let pending = printing.as_mut().filter(|pending| pending.token == token)?;
        pending.page.take()
    }

    /// The window of the job with this token is closed, or could not be opened.
    pub fn end_print(&self, token: &str) {
        let mut printing = lock(&self.printing);
        if printing
            .as_ref()
            .is_some_and(|pending| pending.token == token)
        {
            *printing = None;
        }
    }
}

/// A token that cannot be guessed.
fn token() -> Result<String, AppError> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes)
        .map_err(|_| AppError::new("interno", "Errore interno imprevisto."))?;
    Ok(format!("{:032x}", u128::from_le_bytes(bytes)))
}
