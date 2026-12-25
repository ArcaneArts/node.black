//! HTML as a tree, read the way browsers do. [`html5ever`] does the reading,
//! and this keeps the result in one list, so a file of a million elements
//! inside each other needs no recursion.

use html5ever::interface::{ElementFlags, NodeOrText, QuirksMode, TreeSink};
use html5ever::tendril::{StrTendril, TendrilSink};
use html5ever::tree_builder::TreeBuilderOpts;
use html5ever::{Attribute, ParseOpts, QualName, ns, parse_document};
use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// How much work the parser may do on one page. For each new element it looks
/// through the ones it is inside of, so a page of a hundred thousand elements
/// inside each other would keep it busy for minutes. A page of several
/// megabytes stays well below this.
const WORK: u64 = 30_000_000;
/// After how many bytes to look at that.
const PIECE: usize = 4096;
/// The parser compares each attribute with the ones before it in its tag. That
/// is quick, so this many count as one piece of work.
const QUICK: u64 = 20;

/// The top of every tree.
pub const TOP: usize = 0;

#[derive(Debug, Default)]
pub struct Tree {
    nodes: Vec<Node>,
}

#[derive(Debug, Default)]
struct Node {
    what: What,
    above: Option<usize>,
    before: Option<usize>,
    after: Option<usize>,
    first: Option<usize>,
    last: Option<usize>,
}

#[derive(Debug, Default)]
pub enum What {
    Element(Element),
    Text(String),
    /// Comments and everything else nobody sees.
    #[default]
    Other,
}

#[derive(Debug)]
pub struct Element {
    /// In small letters.
    pub name: String,
    /// Whether it is SVG or MathML and not HTML.
    pub foreign: bool,
    /// The words of its `class`.
    pub classes: Vec<String>,
    attributes: Vec<(String, String)>,
}

impl Element {
    fn sort_out_classes(&mut self) {
        let all = self.get("class").unwrap_or_default();
        let all = all.split_ascii_whitespace().take(100);
        self.classes = all.map(str::to_owned).collect();
    }
    pub fn get(&self, name: &str) -> Option<&str> {
        let found = self.attributes.iter().find(|(n, _)| n == name);
        found.map(|(_, value)| value.as_str())
    }
}

/// A step of a walk through a tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Enter(usize),
    Leave(usize),
}

impl Tree {
    /// Reads a page, or gives up if it was made to be endless work.
    pub fn read(html: &str) -> Option<Self> {
        let options = ParseOpts {
            tree_builder: TreeBuilderOpts {
                // Nothing we show may run scripts, so `noscript` is shown.
                scripting_enabled: false,
                // It is shown in a frame from `srcdoc`, and browsers read that
                // the modern way even if it does not ask for it.
                iframe_srcdoc: true,
                ..TreeBuilderOpts::default()
            },
            ..ParseOpts::default()
        };
        let building = Building::default();
        let work = building.work.clone();
        // The parser says nothing until a tag is over, so this comes first.
        work.set(attributes(html) / QUICK);
        if work.get() > WORK {
            return None;
        }
        let mut parser = parse_document(building, options);
        let mut rest = html;
        while !rest.is_empty() {
            let mut end = PIECE.min(rest.len());
            while !rest.is_char_boundary(end) {
                end += 1;
            }
            parser.process(rest[..end].into());
            rest = &rest[end..];
            if work.get() > WORK {
                return None;
            }
        }
        Some(parser.finish())
    }

    pub fn what(&self, at: usize) -> &What {
        &self.nodes[at].what
    }
    pub fn element(&self, at: usize) -> Option<&Element> {
        match &self.nodes[at].what {
            What::Element(element) => Some(element),
            _ => None,
        }
    }
    /// The element around this one.
    pub fn above(&self, at: usize) -> Option<usize> {
        self.nodes[at].above
    }
    /// The text directly inside an element, such as a style sheet.
    pub fn text(&self, at: usize) -> String {
        let mut out = String::new();
        let mut next = self.nodes[at].first;
        while let Some(at) = next {
            if let What::Text(text) = &self.nodes[at].what {
                out.push_str(text);
            }
            next = self.nodes[at].after;
        }
        out
    }

    /// The step after this one. `skip` leaves out what is inside.
    pub fn next(&self, step: Step, skip: bool) -> Option<Step> {
        match step {
            Step::Enter(at) => Some(match self.nodes[at].first {
                Some(first) if !skip => Step::Enter(first),
                _ => Step::Leave(at),
            }),
            Step::Leave(TOP) => None,
            Step::Leave(at) => match self.nodes[at].after {
                Some(after) => Some(Step::Enter(after)),
                None => self.nodes[at].above.map(Step::Leave),
            },
        }
    }

    fn unlink(&mut self, at: usize) {
        let node = &mut self.nodes[at];
        let (above, before, after) = (node.above.take(), node.before.take(), node.after.take());
        match (before, above) {
            (Some(before), _) => self.nodes[before].after = after,
            (None, Some(above)) => self.nodes[above].first = after,
            (None, None) => {}
        }
        match (after, above) {
            (Some(after), _) => self.nodes[after].before = before,
            (None, Some(above)) => self.nodes[above].last = before,
            (None, None) => {}
        }
    }

    /// Puts a loose node at the end of another.
    fn put_last(&mut self, above: usize, at: usize) {
        self.unlink(at);
        let last = self.nodes[above].last.replace(at);
        self.nodes[at].above = Some(above);
        self.nodes[at].before = last;
        match last {
            Some(last) => self.nodes[last].after = Some(at),
            None => self.nodes[above].first = Some(at),
        }
    }

    fn put_before(&mut self, after: usize, at: usize) {
        self.unlink(at);
        let Some(above) = self.nodes[after].above else {
            return;
        };
        let before = self.nodes[after].before.replace(at);
        self.nodes[at].above = Some(above);
        self.nodes[at].before = before;
        self.nodes[at].after = Some(after);
        match before {
            Some(before) => self.nodes[before].after = Some(at),
            None => self.nodes[above].first = Some(at),
        }
    }

    fn make(&mut self, what: What) -> usize {
        self.nodes.push(Node {
            what,
            ..Node::default()
        });
        self.nodes.len() - 1
    }

    /// Adds to a text that is already there, if there is one.
    fn grow(&mut self, at: Option<usize>, more: &str) -> bool {
        match at.map(|at| &mut self.nodes[at].what) {
            Some(What::Text(text)) => {
                text.push_str(more);
                true
            }
            _ => false,
        }
    }
}

/// How many attributes will be compared with each other. This only looks for tags
/// and quotes. It takes some text in scripts for a tag, which does no harm.
fn attributes(html: &str) -> u64 {
    let (mut all, mut inside, mut quote, mut blank) = (0_u64, None::<u64>, None, false);
    let mut last = b' ';
    for b in html.bytes() {
        match (inside, quote) {
            (None, _) => {
                if last == b'<' && b.is_ascii_alphabetic() {
                    (inside, blank) = (Some(0), false);
                }
            }
            (Some(_), Some(q)) => {
                if b == q {
                    (quote, blank) = (None, true);
                }
            }
            (Some(many), None) => match b {
                b'>' => {
                    all = all.saturating_add(many.saturating_mul(many) / 2);
                    inside = None;
                }
                b'"' | b'\'' if last == b'=' || last.is_ascii_whitespace() => quote = Some(b),
                b if b.is_ascii_whitespace() || b == b'/' => blank = true,
                _ if blank => (inside, blank) = (Some(many + 1), false),
                _ => {}
            },
        }
        last = b;
    }
    let many = inside.unwrap_or_default();
    all.saturating_add(many.saturating_mul(many) / 2)
}

struct Building {
    tree: RefCell<Tree>,
    work: Rc<Cell<u64>>,
}

impl Default for Building {
    fn default() -> Self {
        let mut tree = Tree::default();
        tree.make(What::Other);
        Self {
            tree: RefCell::new(tree),
            work: Rc::default(),
        }
    }
}

#[derive(Clone)]
struct Handle {
    at: usize,
    name: Rc<QualName>,
}

impl Building {
    fn worked(&self, much: u64) {
        self.work.set(self.work.get() + much);
    }
    fn handle(&self, what: What) -> Handle {
        let name = QualName::new(None, ns!(), "".into());
        Handle {
            at: self.tree.borrow_mut().make(what),
            name: name.into(),
        }
    }
}

fn plain(attributes: Vec<Attribute>) -> Vec<(String, String)> {
    let all = attributes.into_iter();
    all.map(|a| (a.name.local.to_string(), a.value.to_string()))
        .collect()
}

impl TreeSink for Building {
    type Handle = Handle;
    type Output = Tree;
    type ElemName<'a> = &'a QualName;

    fn finish(self) -> Tree {
        self.tree.into_inner()
    }
    fn parse_error(&self, _: Cow<'static, str>) {}
    fn get_document(&self) -> Handle {
        Handle {
            at: TOP,
            name: QualName::new(None, ns!(), "".into()).into(),
        }
    }
    fn elem_name<'a>(&'a self, target: &'a Handle) -> &'a QualName {
        self.worked(1);
        &target.name
    }
    fn create_element(
        &self,
        name: QualName,
        attributes: Vec<Attribute>,
        _: ElementFlags,
    ) -> Handle {
        self.worked(20);
        let mut element = Element {
            name: name.local.to_ascii_lowercase().to_string(),
            foreign: name.ns != ns!(html),
            classes: Vec::new(),
            attributes: plain(attributes),
        };
        element.sort_out_classes();
        Handle {
            at: self.tree.borrow_mut().make(What::Element(element)),
            name: name.into(),
        }
    }
    fn create_comment(&self, _: StrTendril) -> Handle {
        self.handle(What::Other)
    }
    fn create_pi(&self, _: StrTendril, _: StrTendril) -> Handle {
        self.handle(What::Other)
    }
    fn append(&self, parent: &Handle, child: NodeOrText<Handle>) {
        let mut tree = self.tree.borrow_mut();
        match child {
            NodeOrText::AppendNode(node) => tree.put_last(parent.at, node.at),
            NodeOrText::AppendText(text) => {
                let last = tree.nodes[parent.at].last;
                if !tree.grow(last, &text) {
                    let at = tree.make(What::Text(text.to_string()));
                    tree.put_last(parent.at, at);
                }
            }
        }
    }
    fn append_before_sibling(&self, sibling: &Handle, child: NodeOrText<Handle>) {
        let mut tree = self.tree.borrow_mut();
        match child {
            NodeOrText::AppendNode(node) => tree.put_before(sibling.at, node.at),
            NodeOrText::AppendText(text) => {
                let before = tree.nodes[sibling.at].before;
                if !tree.grow(before, &text) {
                    let at = tree.make(What::Text(text.to_string()));
                    tree.put_before(sibling.at, at);
                }
            }
        }
    }
    fn append_based_on_parent_node(
        &self,
        element: &Handle,
        before: &Handle,
        child: NodeOrText<Handle>,
    ) {
        let inside = self.tree.borrow().nodes[element.at].above.is_some();
        match inside {
            true => self.append_before_sibling(element, child),
            false => self.append(before, child),
        }
    }
    fn append_doctype_to_document(&self, _: StrTendril, _: StrTendril, _: StrTendril) {}
    /// Not part of the tree, so it is never shown.
    fn get_template_contents(&self, _: &Handle) -> Handle {
        self.handle(What::Other)
    }
    fn same_node(&self, x: &Handle, y: &Handle) -> bool {
        self.worked(1);
        x.at == y.at
    }
    fn set_quirks_mode(&self, _: QuirksMode) {}
    fn add_attrs_if_missing(&self, target: &Handle, more: Vec<Attribute>) {
        if let What::Element(element) = &mut self.tree.borrow_mut().nodes[target.at].what {
            self.worked((element.attributes.len() * more.len()) as u64);
            for (name, value) in plain(more) {
                if element.get(&name).is_none() {
                    element.attributes.push((name, value));
                }
            }
            element.sort_out_classes();
        }
    }
    fn remove_from_parent(&self, target: &Handle) {
        self.tree.borrow_mut().unlink(target.at);
    }
    fn reparent_children(&self, node: &Handle, new_parent: &Handle) {
        let mut tree = self.tree.borrow_mut();
        while let Some(first) = tree.nodes[node.at].first {
            tree.put_last(new_parent.at, first);
        }
    }
}
