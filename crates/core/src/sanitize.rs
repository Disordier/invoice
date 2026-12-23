//! Cleans the page made with a stylesheet of the user.
//!
//! Neither a sandboxed frame nor a content security policy stops all that a page
//! can ask of the network: a browser follows `<link rel="prerender">` and its
//! like whatever they say, with the text of the invoice in the address. So only
//! the elements and the attributes known to be harmless are kept, as read by an
//! HTML parser: the engine sees text where a browser sees elements. The text of
//! the others stays: an invoice never shows less than what the stylesheet wrote.
//!
//! A sanitizer from outside is not used because the one there is, `ammonia`,
//! removes any element with a name that SVG or MathML have too (`text`, `line`,
//! `list`…) with its text, and cannot be interrupted.

use std::borrow::Cow;
use std::cell::{Cell, Ref, RefCell};
use std::time::Instant;

use html5ever::driver::Parser;
use html5ever::serialize::{HtmlSerializer, Serializer};
use html5ever::tendril::{StrTendril, TendrilSink};
use html5ever::tree_builder::{ElementFlags, NodeOrText, QuirksMode, TreeSink};
use html5ever::{Attribute, LocalName, ParseOpts, QualName, local_name, ns, parse_fragment};

// The largest page of a real invoice seen so far is under 200 kB, with less than
// 30 levels.

/// In bytes, both of what is read and of what is written.
const MAX_SIZE: usize = 16 << 20;
/// Elements one inside the other. Browsers too stop at about this number.
const MAX_DEPTH: usize = 512;
/// Elements and pieces of text. A few bytes can open again hundreds of elements.
const MAX_NODES: usize = 1 << 20;
/// Attributes of all the elements, and of one: the parser compares those of an
/// element with those of each one still open.
const MAX_ATTRIBUTES: usize = 1 << 20;
const MAX_ATTRIBUTES_OF_ONE: usize = 64;
/// How much is read, in bytes, between two checks of the limits. A tag of a few
/// bytes can copy as many attributes as [`MAX_DEPTH`] elements have.
const STEP: usize = 64;

#[rustfmt::skip]
const ELEMENTS: [&str; 77] = [
    "a", "abbr", "acronym", "address", "article", "aside", "b", "bdi", "bdo", "big",
    "blockquote", "br", "caption", "center", "cite", "code", "col", "colgroup", "dd", "del",
    "details", "dfn", "div", "dl", "dt", "em", "fieldset", "figcaption", "figure", "font",
    "footer", "h1", "h2", "h3", "h4", "h5", "h6", "header", "hr", "i", "img", "ins", "kbd",
    "label", "legend", "li", "main", "mark", "nav", "ol", "p", "pre", "q", "s", "samp",
    "section", "small", "span", "strike", "strong", "style", "sub", "summary", "sup", "table",
    "tbody", "td", "tfoot", "th", "thead", "time", "tr", "tt", "u", "ul", "var", "wbr",
];

/// Removed with what they hold, which is not text of the page; so are SVG and
/// MathML. Of any other element that is not kept, only the tag goes.
#[rustfmt::skip]
const REMOVED: [&str; 19] = [
    "applet", "audio", "canvas", "embed", "frame", "frameset", "iframe", "input", "noscript",
    "object", "option", "script", "select", "source", "template", "textarea", "title", "track",
    "video",
];

/// Not kept, but a `<div>` takes their place: without it their text would touch
/// that of what is near.
#[rustfmt::skip]
const BLOCKS: [&str; 11] = [
    "dialog", "dir", "form", "hgroup", "listing", "menu", "noembed", "noframes", "plaintext",
    "search", "xmp",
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

/// Why there is no page to show.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Unfit {
    NoText,
    /// Or it takes too long.
    TooLarge,
}

/// A page that can neither run nor ask anything.
pub(crate) fn sanitize(html: &str, deadline: Instant) -> Result<String, Unfit> {
    let deadline = Some(deadline);
    write(&read(html, deadline)?, START, None, deadline)
}

/// Says what a text of CSS becomes.
pub(crate) type Css<'a> = &'a dyn Fn(&str) -> String;

/// The same without what comes before the content of a page, and with each style
/// sheet and each `style` attribute as `css` says. Without a `deadline` there
/// are no limits, of time or of size: for a page of our own style sheets.
pub(crate) fn content(html: &str, css: Css, deadline: Option<Instant>) -> Result<String, Unfit> {
    write(&read(html, deadline)?, "", Some(css), deadline)
}

/// Parses the page a step at a time, because the parser cannot be stopped.
fn read(html: &str, deadline: Option<Instant>) -> Result<Vec<Node>, Unfit> {
    let mut parser = parser();
    if feed(&mut parser, html, deadline) {
        Ok(parser.finish())
    } else {
        Err(Unfit::TooLarge)
    }
}

fn parser() -> Parser<Tree> {
    let context = QualName::new(None, ns!(html), local_name!("div"));
    let mut options = ParseOpts::default();
    // It would do it at each step.
    options.tokenizer.discard_bom = false;
    parse_fragment(Tree::default(), options, context, Vec::new(), false)
}

/// Whether the page is within the limits, if there are any.
fn feed(parser: &mut Parser<Tree>, html: &str, deadline: Option<Instant>) -> bool {
    if deadline.is_some() && html.len() > MAX_SIZE {
        return false;
    }
    // The mark of the order of the bytes.
    let mut rest = html.strip_prefix('\u{feff}').unwrap_or(html);
    while !rest.is_empty() {
        let (step, after) = rest.split_at(rest.floor_char_boundary(STEP));
        parser.process(step.into());
        rest = after;
        let tree = &parser.tokenizer.sink.sink;
        if deadline.is_some_and(|end| tree.too_large.get() || Instant::now() > end) {
            return false;
        }
    }
    true
}

enum Visit {
    Node(usize),
    End(QualName),
}

/// Writes what is allowed of a tree. Not recursive: the depth of the tree is up
/// to the page.
fn write(
    nodes: &[Node],
    start: &str,
    css: Option<Css>,
    deadline: Option<Instant>,
) -> Result<String, Unfit> {
    let mut page = HtmlSerializer::new(start.as_bytes().to_vec(), Default::default());
    let mut has_text = false;
    let mut to_visit = vec![Visit::Node(DOCUMENT)];
    while let Some(visit) = to_visit.pop() {
        if deadline.is_some_and(|end| page.writer.len() > MAX_SIZE || Instant::now() > end) {
            return Err(Unfit::TooLarge);
        }
        let node = match visit {
            Visit::Node(at) => &nodes[at],
            Visit::End(name) => {
                page.end_elem(name).map_err(|_| Unfit::TooLarge)?;
                continue;
            }
        };
        let written = match &node.data {
            Data::Document => None,
            Data::Ignored => continue,
            Data::Text(text) => {
                let parent = node.parent.map(|at| &nodes[at].name.local);
                has_text |= parent != Some(&local_name!("style")) && !text.trim().is_empty();
                page.write_text(text).map_err(|_| Unfit::TooLarge)?;
                continue;
            }
            Data::Element(attributes) => match fate(&node.name) {
                Fate::Removed => continue,
                Fate::Unwrapped => None,
                Fate::Block => Some((html_name("div"), &[][..])),
                Fate::Kept => Some((node.name.clone(), &attributes[..])),
            },
        };
        if let Some((name, attributes)) = written {
            let values: Vec<Cow<str>> = attributes
                .iter()
                .map(|attribute| match css {
                    Some(css) if &*attribute.name.local == "style" => css(&attribute.value).into(),
                    _ => Cow::Borrowed(&*attribute.value),
                })
                .collect();
            let attributes = attributes.iter().map(|a| &a.name);
            page.start_elem(name.clone(), attributes.zip(values.iter().map(|v| &**v)))
                .map_err(|_| Unfit::TooLarge)?;
            let style_sheet = name.local == local_name!("style");
            to_visit.push(Visit::End(name));
            // Its text is in as many pieces as the parser was given: the whole of
            // it is wanted.
            if let Some(css) = css.filter(|_| style_sheet) {
                let mut sheet = String::new();
                for &child in &node.children {
                    if let Data::Text(text) = &nodes[child].data {
                        sheet.push_str(text);
                    }
                }
                page.write_text(&css(&sheet)).map_err(|_| Unfit::TooLarge)?;
                continue;
            }
        }
        to_visit.extend(node.children.iter().rev().map(|&child| Visit::Node(child)));
    }
    if !has_text {
        return Err(Unfit::NoText);
    }
    String::from_utf8(page.writer).map_err(|_| Unfit::TooLarge)
}

enum Fate {
    Kept,
    /// Only a `<div>` is left of the tag.
    Block,
    /// Nothing is left of the tag.
    Unwrapped,
    /// With what it holds.
    Removed,
}

fn fate(name: &QualName) -> Fate {
    let local = &&*name.local;
    // The parser puts here only what is really inside of an `<svg>` or a `<math>`.
    if name.ns != ns!(html) || REMOVED.contains(local) {
        Fate::Removed
    } else if ELEMENTS.contains(local) {
        Fate::Kept
    } else if BLOCKS.contains(local) {
        Fate::Block
    } else {
        Fate::Unwrapped
    }
}

fn is_allowed(element: &QualName, attribute: &Attribute) -> bool {
    let name = &*attribute.name.local;
    let value = &*attribute.value;
    attribute.name.ns == ns!()
        && match (&*element.local, name) {
            ("a", "href") => value.starts_with('#'),
            ("img", "src") => is_image(value),
            ("details", "open") | ("li", "value") | ("ol", "start") | ("style", "media") => true,
            _ => ATTRIBUTES.contains(&name),
        }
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

fn html_name(local: &str) -> QualName {
    QualName::new(None, ns!(html), LocalName::from(local))
}

struct Node {
    /// Empty if it is not an element.
    name: QualName,
    data: Data,
    parent: Option<usize>,
    children: Vec<usize>,
    /// Not exact after the parser has moved an element that holds others.
    depth: usize,
    integration_point: bool,
}

enum Data {
    Document,
    /// With the allowed attributes only.
    Element(Vec<Attribute>),
    Text(StrTendril),
    /// A comment or an instruction.
    Ignored,
}

/// The first of the nodes.
const DOCUMENT: usize = 0;

/// What the parser builds: the nodes are known by their position.
struct Tree {
    nodes: RefCell<Vec<Node>>,
    /// How many attributes the parser has given, with their size in bytes. The
    /// refused ones too: the parser copies them all for each element it opens
    /// again.
    attributes: Cell<usize>,
    attribute_bytes: Cell<usize>,
    too_large: Cell<bool>,
    /// The elements as they come from the parser.
    #[cfg(test)]
    seen: RefCell<Vec<(QualName, Vec<Attribute>)>>,
}

impl Default for Tree {
    fn default() -> Tree {
        let tree = Tree {
            nodes: RefCell::default(),
            attributes: Cell::new(0),
            attribute_bytes: Cell::new(0),
            #[cfg(test)]
            seen: RefCell::default(),
            too_large: Cell::new(false),
        };
        tree.add(no_name(), Data::Document);
        tree
    }
}

fn no_name() -> QualName {
    QualName::new(None, ns!(), local_name!(""))
}

impl Tree {
    fn add(&self, name: QualName, data: Data) -> usize {
        let mut nodes = self.nodes.borrow_mut();
        nodes.push(Node {
            name,
            data,
            parent: None,
            children: Vec::new(),
            depth: 0,
            integration_point: false,
        });
        if nodes.len() > MAX_NODES {
            self.too_large.set(true);
        }
        nodes.len() - 1
    }

    fn count(&self, attributes: &[Attribute]) {
        let size = |a: &Attribute| a.name.local.len() + a.value.len();
        let count = self.attributes.get() + attributes.len();
        let bytes = self.attribute_bytes.get() + attributes.iter().map(size).sum::<usize>();
        self.attributes.set(count);
        self.attribute_bytes.set(bytes);
        if attributes.len() > MAX_ATTRIBUTES_OF_ONE || count > MAX_ATTRIBUTES || bytes > MAX_SIZE {
            self.too_large.set(true);
        }
    }

    /// Puts `child` in `parent`, at the end or before one of its children.
    fn insert(&self, parent: usize, before: Option<usize>, child: NodeOrText<usize>) {
        let child = match child {
            NodeOrText::AppendNode(node) => {
                self.remove_from_parent(&node);
                node
            }
            NodeOrText::AppendText(text) => self.add(no_name(), Data::Text(text)),
        };
        let nodes = &mut *self.nodes.borrow_mut();
        let depth = nodes[parent].depth + 1;
        if depth > MAX_DEPTH {
            self.too_large.set(true);
        }
        nodes[child].parent = Some(parent);
        nodes[child].depth = depth;
        let siblings = &mut nodes[parent].children;
        // From the end, where the parser works.
        let at = before.and_then(|before| siblings.iter().rposition(|&node| node == before));
        siblings.insert(at.unwrap_or(siblings.len()), child);
    }

    fn parent(&self, node: usize) -> Option<usize> {
        self.nodes.borrow()[node].parent
    }
}

impl TreeSink for Tree {
    type Handle = usize;
    type Output = Vec<Node>;
    type ElemName<'a> = Ref<'a, QualName>;

    fn finish(self) -> Vec<Node> {
        self.nodes.into_inner()
    }

    fn get_document(&self) -> usize {
        DOCUMENT
    }

    fn elem_name<'a>(&'a self, target: &'a usize) -> Ref<'a, QualName> {
        Ref::map(self.nodes.borrow(), |nodes| &nodes[*target].name)
    }

    fn same_node(&self, x: &usize, y: &usize) -> bool {
        x == y
    }

    fn create_element(
        &self,
        name: QualName,
        mut attributes: Vec<Attribute>,
        flags: ElementFlags,
    ) -> usize {
        #[cfg(test)]
        self.seen
            .borrow_mut()
            .push((name.clone(), attributes.clone()));
        self.count(&attributes);
        // Now, so that they do not take up memory.
        attributes.retain(|attribute| is_allowed(&name, attribute));
        attributes.shrink_to_fit();
        let element = self.add(name, Data::Element(attributes));
        self.nodes.borrow_mut()[element].integration_point =
            flags.mathml_annotation_xml_integration_point;
        element
    }

    fn is_mathml_annotation_xml_integration_point(&self, target: &usize) -> bool {
        self.nodes.borrow()[*target].integration_point
    }

    fn create_comment(&self, _: StrTendril) -> usize {
        self.add(no_name(), Data::Ignored)
    }

    fn create_pi(&self, _: StrTendril, _: StrTendril) -> usize {
        self.add(no_name(), Data::Ignored)
    }

    /// The element itself: it is removed with what it holds.
    fn get_template_contents(&self, target: &usize) -> usize {
        *target
    }

    fn append(&self, parent: &usize, child: NodeOrText<usize>) {
        self.insert(*parent, None, child);
    }

    fn append_before_sibling(&self, sibling: &usize, child: NodeOrText<usize>) {
        // The parser says that there is one.
        let parent = self.parent(*sibling).unwrap_or(DOCUMENT);
        self.insert(parent, Some(*sibling), child);
    }

    fn append_based_on_parent_node(
        &self,
        element: &usize,
        previous: &usize,
        child: NodeOrText<usize>,
    ) {
        if self.parent(*element).is_some() {
            self.append_before_sibling(element, child);
        } else {
            self.append(previous, child);
        }
    }

    fn remove_from_parent(&self, target: &usize) {
        let nodes = &mut *self.nodes.borrow_mut();
        let Some(parent) = nodes[*target].parent.take() else {
            return;
        };
        let siblings = &mut nodes[parent].children;
        if let Some(at) = siblings.iter().rposition(|node| node == target) {
            siblings.remove(at);
        }
    }

    fn reparent_children(&self, node: &usize, new_parent: &usize) {
        let nodes = &mut *self.nodes.borrow_mut();
        let children = std::mem::take(&mut nodes[*node].children);
        for &child in &children {
            nodes[child].parent = Some(*new_parent);
        }
        nodes[*new_parent].children.extend(children);
    }

    fn parse_error(&self, _: Cow<'static, str>) {}
    fn append_doctype_to_document(&self, _: StrTendril, _: StrTendril, _: StrTendril) {}
    fn set_quirks_mode(&self, _: QuirksMode) {}
    /// Of a second `<html>` or `<body>`: a browser gives them to the first,
    /// here they are dropped.
    fn add_attrs_if_missing(&self, _element: &usize, _attributes: Vec<Attribute>) {
        #[cfg(test)]
        if !_attributes.is_empty() {
            let name = self.nodes.borrow()[*_element].name.clone();
            self.seen.borrow_mut().push((name, _attributes));
        }
    }
}

#[cfg(test)]
mod tests;
