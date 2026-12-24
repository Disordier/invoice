//! Turns an invoice into HTML with an XSLT 1.0 stylesheet.
//!
//! The engine choice is explained in `docs/decisions/xslt-engine.md`. Nothing
//! outside this file knows which engine is used.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use oxslt::catalog::ResourceLoader;
use oxslt::parse::{ParseOptions, parse};
use oxslt::serialize::serialize;
use oxslt::tree::{Document, NamePool};
use oxslt::xslt::compile::{StylesheetError, compile_with};
use oxslt::xslt::exec::{Limits, Transform};
use oxslt::xslt::ir::{Method, Stylesheet};

use crate::parse::{ParseError, extract_body, to_utf8, with_utf8_declaration};
use crate::renderer;
use crate::sanitize::{Unfit, content, sanitize};
use crate::text::{decode, lines_lost};

const XSLT_NS: &str = "http://www.w3.org/1999/XSL/Transform";
/// Would let the text of an invoice through as markup.
const UNESCAPED_OUTPUT: &str = "disable-output-escaping";

/// Recursive templates run on a thread of their own, so that their depth does
/// not depend on the caller's stack.
const STACK: usize = 256 << 20;
/// For a stylesheet of the user: it counts in the memory of a renderer.
pub(crate) const USER_STACK: usize = 64 << 20;
/// Far above any real invoice; stops a custom stylesheet that never ends. The
/// cleaning of its page has what is left of it.
pub(crate) const TIMEOUT: Duration = Duration::from_secs(20);

/// The engine accepts only self-contained stylesheets, so the part that the two
/// views share is joined to each of them here.
macro_rules! own_stylesheet {
    ($view:literal) => {
        concat!(
            include_str!($view),
            include_str!("../xsl/comune.xsl.inc"),
            "</xsl:stylesheet>\n"
        )
    };
}

const SEMPLIFICATA: &str = own_stylesheet!("../xsl/semplificata.xsl.inc");
const COMPLETA: &str = own_stylesheet!("../xsl/completa.xsl.inc");

/// The stylesheet to show an invoice with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum View {
    /// What is needed to read the invoice as a business document.
    Semplificata,
    /// Every field that has a value.
    Completa,
    /// A stylesheet supplied by the user: its text, not its path. The content
    /// of a file is turned into it by [`stylesheet_text`].
    Custom(Arc<str>),
}

/// Why an invoice could not be rendered.
#[derive(Debug, thiserror::Error)]
pub enum RenderError {
    #[error("foglio di stile {0}")]
    Stylesheet(String),
    #[error("trasformazione non riuscita: {0}")]
    Transform(String),
    /// Of a stylesheet of the user: the page, or the memory that it takes.
    #[error("Il foglio di stile produce un documento troppo grande.")]
    TooLarge,
    /// Of a stylesheet of the user.
    #[error("Il foglio di stile impiega troppo tempo.")]
    TooSlow,
    /// The program has not called
    /// [`start_renderer_if_asked`](crate::start_renderer_if_asked).
    #[error("Questo programma non può usare fogli di stile importati.")]
    Unavailable,
    /// See [`render_unless`].
    #[error("La pagina richiesta non serve più.")]
    Cancelled,
    #[error(transparent)]
    Parse(#[from] ParseError),
}

/// Renders the whole file or, with `body_index`, only that invoice of a batch.
///
/// The stylesheet cannot read or write files, nor use the network. It cannot
/// turn off escaping either, but it can still put invoice data where HTML does
/// not treat it as plain text (scripts, comments, links, copied elements). So
/// the page of a [`View::Custom`] is cleaned: only elements and attributes that
/// neither run nor load anything are left, under a policy that denies what its
/// style asks for. Show it all the same in a sandboxed frame with scripts
/// disabled. Details are in `docs/decisions/xslt-engine.md`.
///
/// Such a stylesheet is applied in a process of its own, with its memory capped:
/// the executable must have called
/// [`start_renderer_if_asked`](crate::start_renderer_if_asked).
pub fn render(xml: &[u8], body_index: Option<u32>, view: &View) -> Result<String, RenderError> {
    render_unless(xml, body_index, view, &|| false)
}

/// As [`render`], but gives up when `cancelled` says so, which with a
/// [`View::Custom`] is asked several times a second: while it waits because
/// others are at work, and while the stylesheet runs.
pub fn render_unless(
    xml: &[u8],
    body_index: Option<u32>,
    view: &View,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Result<String, RenderError> {
    let xml = match body_index {
        Some(index) => extract_body(xml, index)?,
        None => to_utf8(xml)?,
    };
    let own = |stylesheet: &str| {
        let deadline = Instant::now() + TIMEOUT;
        on_thread(STACK, || {
            transform(&xml, stylesheet.as_bytes(), deadline, STACK)
        })
    };
    match view {
        View::Semplificata => own(SEMPLIFICATA),
        View::Completa => own(COMPLETA),
        View::Custom(text) => {
            let (page, deadline) = renderer::apply(&xml, text.as_bytes(), cancelled)?;
            on_thread(STACK, || sanitize(&page, deadline).map_err(unfit))
        }
    }
}

/// What is inside a page of [`render`] made with `view`, to be put in another
/// one: cleaned as that of a [`View::Custom`], with each style sheet and each
/// `style` attribute as `css` says. The page of an own view is taken whole,
/// however large: the limits are for the style sheets of others.
pub fn page_content(
    page: &str,
    view: &View,
    css: impl Fn(&str) -> String,
) -> Result<String, RenderError> {
    let deadline = matches!(view, View::Custom(_)).then(|| Instant::now() + TIMEOUT);
    content(page, &css, deadline).map_err(unfit)
}

/// Why a page could not be cleaned.
fn unfit(unfit: Unfit) -> RenderError {
    let why = match unfit {
        Unfit::NoText => "il foglio di stile non produce nessun testo che si possa mostrare",
        Unfit::TooLarge => {
            "la pagina prodotta dal foglio di stile è troppo grande o troppo complessa"
        }
    };
    RenderError::Transform(why.into())
}

/// The stylesheets of `View::Semplificata` and `View::Completa`, for the tests.
#[doc(hidden)]
pub fn own_stylesheets() -> [&'static str; 2] {
    [SEMPLIFICATA, COMPLETA]
}

/// The text of the stylesheet file with content `xsl`, whatever its encoding,
/// for [`View::Custom`].
pub fn stylesheet_text(xsl: &[u8]) -> Result<String, RenderError> {
    let invalid = || {
        RenderError::Stylesheet("non valido: caratteri non validi o codifica non supportata".into())
    };
    let text = decode(xsl).map_err(|_| invalid())?;
    // The declaration may name the encoding that the text no longer has.
    let mut text = String::from_utf8(with_utf8_declaration(&text)).map_err(|_| invalid())?;
    // The line numbers of an error are to be those of the file.
    let declared = text.find("?>").map_or(0, |end| end + "?>".len());
    text.insert_str(declared, &"\n".repeat(lines_lost(xsl)));
    Ok(text)
}

/// Checks that a stylesheet can be used, without running it: in the same way,
/// and under the same limits, as [`render`] applies it.
pub fn validate_stylesheet(xsl: &[u8]) -> Result<(), RenderError> {
    renderer::validate(xsl)
}

/// The work of [`validate_stylesheet`].
pub(crate) fn check(xsl: &[u8]) -> Result<(), RenderError> {
    compile(xsl, &mut NamePool::new(), &ResourceLoader::none()).map(|_| ())
}

pub(crate) fn on_thread<T: Send>(
    stack: usize,
    work: impl FnOnce() -> Result<T, RenderError> + Send,
) -> Result<T, RenderError> {
    std::thread::scope(|scope| {
        std::thread::Builder::new()
            .name("xslt".into())
            .stack_size(stack)
            .spawn_scoped(scope, work)
            .map_err(|_| engine_error())?
            .join()
            .map_err(|_| engine_error())?
    })
}

/// The engine failed in a way that is not of the stylesheet, as far as known.
pub(crate) fn engine_error() -> RenderError {
    RenderError::Transform("errore interno del motore XSLT".into())
}

/// The page, made on a thread with `stack` bytes of stack.
pub(crate) fn transform(
    xml: &[u8],
    xsl: &[u8],
    deadline: Instant,
    stack: usize,
) -> Result<String, RenderError> {
    // The engine's own messages are in English and may quote the invoice.
    let failed =
        || RenderError::Transform("il foglio di stile non è applicabile a questa fattura".into());

    let names = &mut NamePool::new();
    let loader = ResourceLoader::none();
    let stylesheet = compile(xsl, names, &loader)?;
    let options = parse_options(xml);
    let source = parse(xml, names, &options).map_err(|_| failed())?;
    let limits = Limits {
        timeout: Some(deadline.saturating_duration_since(Instant::now())),
        // Past this the engine stops with an error instead of overflowing.
        stack: Some(stack / 8 * 7),
        ..Limits::default()
    };
    let result = Transform::run(
        &stylesheet,
        names,
        &loader,
        &options,
        source,
        Vec::new(),
        limits,
        &mut std::io::sink(),
    )
    .map_err(|_| failed())?;
    String::from_utf8(serialize(result, names, &stylesheet.output)).map_err(|_| failed())
}

fn compile(
    xsl: &[u8],
    names: &mut NamePool,
    loader: &ResourceLoader,
) -> Result<Stylesheet, RenderError> {
    let invalid = |why: String| RenderError::Stylesheet(format!("non valido: {why}"));

    let options = parse_options(xsl);
    let document = parse(xsl, names, &options)
        .map_err(|error| invalid(format!("XML non valido alla riga {}", error.line)))?;
    let mut stylesheet = compile_with(
        &document,
        Path::new(""),
        names,
        loader,
        &options,
        &mut Vec::new(),
    )
    .map_err(|error| match error {
        StylesheetError::Compile(errors) if !errors.is_empty() => {
            invalid(format!("errore XSLT alla riga {}", errors[0].location.line))
        }
        _ => invalid("errore XSLT".into()),
    })?;
    if let Some(line) = unescaped_output(&document, names) {
        return Err(invalid(format!(
            "usa {UNESCAPED_OUTPUT}, che non è ammesso (riga {line})"
        )));
    }
    match stylesheet.output.method {
        Method::Html => {}
        // Otherwise the engine would guess from the root element.
        Method::Unspecified => stylesheet.output.method = Method::Html,
        Method::Xml | Method::Text => {
            return Err(invalid("il metodo di output deve essere html".into()));
        }
    }
    // The result is a `String`, whatever encoding the stylesheet asks for.
    stylesheet.output.encoding = Some("UTF-8".into());
    Ok(stylesheet)
}

/// The line of the first XSLT instruction that turns off escaping, if any.
fn unescaped_output(document: &Document, names: &NamePool) -> Option<u32> {
    let xslt = names.get(XSLT_NS)?;
    let attribute = names.get(UNESCAPED_OUTPUT)?;
    let element = document.all_nodes().find(|&node| {
        document.name(node).is_some_and(|n| n.ns == Some(xslt))
            && document.attributes(node).any(|a| {
                document
                    .name(a)
                    .is_some_and(|n| n.ns.is_none() && n.local == attribute)
                    && document.value(a).is_none_or(|v| v.trim() != "no")
            })
    })?;
    Some(document.line(element))
}

fn parse_options(content: &[u8]) -> ParseOptions {
    let defaults = ParseOptions::default();
    ParseOptions {
        // Attachments can exceed the default. The content is already in memory.
        max_text: defaults.max_text.max(content.len()),
        load_dtd: false,
        dtd_attributes: false,
        ..defaults
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What there is to read in a page of the engine, a word at a time.
    fn words(page: &str) -> Vec<String> {
        let mut page = page.to_owned();
        for name in ["script", "title", "style"] {
            while let Some(start) = page.find(&format!("<{name}")) {
                let end = format!("</{name}>");
                let length = page[start..].find(&end).unwrap() + end.len();
                page.replace_range(start..start + length, "");
            }
        }
        let mut text = String::new();
        for part in page.split('<') {
            // The text is escaped: a `>` is only the end of a tag.
            text.push_str(part.split_once('>').map_or(part, |(_, after)| after));
        }
        text.split_whitespace().map(str::to_owned).collect()
    }

    #[test]
    fn cleaning_leaves_all_the_text() {
        let synthetic = include_str!("../tests/fixtures/foglio_sintetico.xsl");
        // The own ones too, as if they were of the user: they write much more.
        let [simple, complete] = own_stylesheets();
        let odd = synthetic.replace(
            "<table",
            "<title>no</title><script>no()</script><foo-bar><s>A</s><del>B</del></foo-bar>\
             <form><button>C</button></form><big>D</big><table",
        );
        assert_ne!(odd, synthetic);
        let invoices: [&[u8]; 5] = [
            include_bytes!("../tests/fixtures/ordinaria.xml"),
            include_bytes!("../tests/fixtures/completa_tutti_i_campi.xml"),
            include_bytes!("../tests/fixtures/semplificata.xml"),
            include_bytes!("../tests/fixtures/lotto.xml"),
            include_bytes!("../tests/fixtures/ostile.xml"),
        ];
        for invoice in invoices {
            for sheet in [synthetic, &odd, simple, complete] {
                let raw = transform(
                    &to_utf8(invoice).unwrap(),
                    sheet.as_bytes(),
                    Instant::now() + TIMEOUT,
                    STACK,
                )
                .unwrap();
                let clean = render(invoice, None, &View::Custom(sheet.into())).unwrap();
                assert_eq!(words(&clean), words(&raw));
            }
        }
    }
}
