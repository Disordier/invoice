//! Cleans the page made with a stylesheet of the user.
//!
//! Neither a sandboxed frame nor a content security policy stops all that a page
//! can ask of the network: a browser follows `<link rel="prerender">` and its
//! like whatever they say, with the text of the invoice in the address. So what
//! is known to be harmless is kept and the rest is not, as read by an HTML
//! parser: the engine sees text where a browser sees elements.

use std::borrow::Cow;
use std::cell::{Cell, Ref, RefCell};
use std::collections::HashSet;

use ammonia::Builder;
use html5ever::tendril::{StrTendril, TendrilSink};
use html5ever::tree_builder::{ElementFlags, NodeOrText, QuirksMode, TreeSink};
use html5ever::{Attribute, LocalName, QualName, local_name, ns, parse_fragment};

/// `time` too, for its text: stylesheets write the dates in it.
#[rustfmt::skip]
const ELEMENTS: [&str; 54] = [
    "a", "article", "aside", "b", "blockquote", "br", "caption", "center", "code", "col",
    "colgroup", "dd", "div", "dl", "dt", "em", "fieldset", "font", "footer", "h1", "h2", "h3",
    "h4", "h5", "h6", "header", "hr", "i", "img", "label", "legend", "li", "main", "nav", "ol",
    "p", "pre", "section", "small", "span", "strong", "style", "sub", "sup", "table", "tbody",
    "td", "tfoot", "th", "thead", "time", "tr", "u", "ul",
];

/// On any element.
#[rustfmt::skip]
const ATTRIBUTES: [&str; 23] = [
    "align", "alt", "bgcolor", "border", "cellpadding", "cellspacing", "class", "color",
    "colspan", "dir", "face", "headers", "height", "id", "lang", "name", "rowspan", "scope",
    "size", "style", "title", "valign", "width",
];

/// The style is kept as it is: the policy denies the addresses in it, also where
/// the page is opened on its own.
const START: &str = "<!DOCTYPE html><meta charset=\"utf-8\">\
    <meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; \
    style-src 'unsafe-inline'; img-src data:; base-uri 'none'; form-action 'none'\">";

/// A page that can neither run nor ask anything; `None` if no text is left.
pub(crate) fn sanitize(html: &str) -> Option<String> {
    let found = inspect(html);
    // The sanitizer would keep what is inside of the elements it does not know.
    let removed = found
        .elements
        .iter()
        .map(|name| &*name.local)
        .filter(|name| !ELEMENTS.contains(name))
        .collect();
    let clean = Builder::empty()
        .tags(ELEMENTS.into())
        .clean_content_tags(removed)
        .generic_attributes(ATTRIBUTES.into())
        .add_tag_attributes("a", ["href"])
        .add_tag_attributes("img", ["src"])
        .url_schemes(["data"].into())
        .link_rel(None)
        .attribute_filter(|element, attribute, value| {
            let allowed = match (element, attribute) {
                ("a", "href") => value.starts_with('#'),
                ("img", "src") => is_image(value),
                _ => true,
            };
            allowed.then_some(Cow::Borrowed(value))
        })
        .clean(html)
        .to_string();
    inspect(&clean).text.then(|| format!("{START}{clean}"))
}

/// SVG is not among them: it is a document.
fn is_image(address: &str) -> bool {
    ["png", "jpeg", "gif", "bmp"].iter().any(|kind| {
        address
            .strip_prefix("data:image/")
            .and_then(|rest| rest.strip_prefix(kind))
            .is_some_and(|rest| rest.starts_with([';', ',']))
    })
}

/// What a browser would find in a page.
struct Contents {
    elements: HashSet<QualName>,
    /// Whether there is something to read.
    text: bool,
}

/// Parses as the sanitizer does.
fn inspect(html: &str) -> Contents {
    let context = QualName::new(None, ns!(html), local_name!("div"));
    let options = Default::default();
    parse_fragment(Inspector::default(), options, context, Vec::new(), false).one(html)
}

/// Follows the parser without building a tree: a node is only a number, the
/// position of its name.
struct Inspector {
    names: RefCell<Vec<QualName>>,
    text: Cell<bool>,
}

impl Default for Inspector {
    fn default() -> Inspector {
        Inspector {
            // The first is the document, which has no name.
            names: RefCell::new(vec![unnamed()]),
            text: Cell::new(false),
        }
    }
}

fn unnamed() -> QualName {
    QualName::new(None, ns!(), LocalName::from(""))
}

impl Inspector {
    fn add(&self, name: QualName) -> usize {
        let mut names = self.names.borrow_mut();
        names.push(name);
        names.len() - 1
    }

    fn read(&self, parent: Option<&usize>, child: &NodeOrText<usize>) {
        let NodeOrText::AppendText(text) = child else {
            return;
        };
        let style = parent.is_some_and(|&at| self.names.borrow()[at].local == local_name!("style"));
        if !style && text.chars().any(|c| !c.is_whitespace()) {
            self.text.set(true);
        }
    }
}

impl TreeSink for Inspector {
    type Handle = usize;
    type Output = Contents;
    type ElemName<'a> = Ref<'a, QualName>;

    fn finish(self) -> Contents {
        let names = self.names.into_inner().into_iter();
        Contents {
            elements: names.filter(|name| !name.local.is_empty()).collect(),
            text: self.text.get(),
        }
    }

    fn get_document(&self) -> usize {
        0
    }

    fn elem_name<'a>(&'a self, target: &'a usize) -> Ref<'a, QualName> {
        Ref::map(self.names.borrow(), |names| &names[*target])
    }

    fn same_node(&self, x: &usize, y: &usize) -> bool {
        x == y
    }

    fn create_element(&self, name: QualName, _: Vec<Attribute>, _: ElementFlags) -> usize {
        self.add(name)
    }

    fn create_comment(&self, _: StrTendril) -> usize {
        self.add(unnamed())
    }

    fn create_pi(&self, _: StrTendril, _: StrTendril) -> usize {
        self.add(unnamed())
    }

    fn get_template_contents(&self, _: &usize) -> usize {
        self.add(unnamed())
    }

    fn append(&self, parent: &usize, child: NodeOrText<usize>) {
        self.read(Some(parent), &child);
    }

    fn append_before_sibling(&self, _: &usize, child: NodeOrText<usize>) {
        self.read(None, &child);
    }

    fn append_based_on_parent_node(&self, _: &usize, _: &usize, child: NodeOrText<usize>) {
        self.read(None, &child);
    }

    fn parse_error(&self, _: Cow<'static, str>) {}
    fn append_doctype_to_document(&self, _: StrTendril, _: StrTendril, _: StrTendril) {}
    fn set_quirks_mode(&self, _: QuirksMode) {}
    fn add_attrs_if_missing(&self, _: &usize, _: Vec<Attribute>) {}
    fn remove_from_parent(&self, _: &usize) {}
    fn reparent_children(&self, _: &usize, _: &usize) {}
}
