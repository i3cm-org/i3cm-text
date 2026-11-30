//! DOCX engine: fill a Word template that carries Jinja-style tags in its text.
//!
//! The tag language is a subset compatible with docxtpl:
//!
//! - `{{ customer.name }}`: a value; newlines become line breaks, tabs become tabs.
//! - `{% if … %}`, `{% for … %}`, `{% endif %}`, …: control flow inside a paragraph.
//! - `{%p … %}`: the tag replaces its whole paragraph (for a block of paragraphs).
//! - `{%tr … %}`: the tag replaces its whole table row (for a row per item).
//! - A paragraph or table row whose only text is one `{% … %}` tag is treated as if it
//!   had been written with `p` or `tr`, so `{% for p in items %}` alone in a row works.
//! - Filters `money`, `number`, `date`, and the function `image(name, width_mm=…,
//!   height_mm=…)` for an image from the assets.
//!
//! Word splits text into runs wherever formatting, spell checking or revision ids change,
//! so a tag can be spread over several `w:t` elements. Before rendering, the characters of
//! each tag are moved into the run where the tag starts; the rest of the formatting stays.
//!
//! What a template may do: no file access, no imports or includes (there is no loader), a
//! fuel limit on the engine, a recursion limit, limits on archive size and entries, no DTDs
//! (no entity expansion). Values are escaped for XML; only `image()` emits markup.

use std::collections::BTreeMap;
use std::io::{Cursor, Read, Write};
use std::sync::{Arc, Mutex};

use minijinja::value::{Kwargs, Value};
use minijinja::{Environment, UndefinedBehavior};
use quick_xml::Reader;
use quick_xml::events::Event;

use crate::format::{self, Locale};
use crate::{Assets, Error, Limits, Options, Result};

// ---------------------------------------------------------------------------------------
// A small XML tree that keeps everything it does not understand verbatim.

#[derive(Debug, Clone)]
pub(crate) enum Node {
    Elem(Elem),
    /// Character data, unescaped.
    Text(String),
    /// Markup from the source to emit as it is (declarations, comments, processing
    /// instructions); never evaluated as a tag.
    Raw(String),
    /// A block tag lifted out of a paragraph or row; evaluated by the engine.
    Tag(String),
}

/// Deepest element nesting accepted in a part.
const MAX_DEPTH: usize = 256;

/// What tells one office format from another for the template engine: which elements hold
/// document text, which are paragraphs, table rows and cells, and how a line break and a tab
/// are written. DOCX and ODT share everything else.
pub(crate) struct Dialect {
    pub(crate) odt: bool,
    /// Elements whose character data is document text.
    text_parents: &'static [&'static str],
    paragraphs: &'static [&'static str],
    row: &'static str,
    cell: &'static str,
    table: &'static str,
    /// The empty paragraph a cell gets when lifting took all of its paragraphs.
    empty_paragraph: &'static str,
    line_break: &'static str,
    tab: &'static str,
}

impl Dialect {
    fn is_text(&self, name: &str) -> bool {
        self.text_parents.contains(&name)
    }
    fn is_para(&self, name: &str) -> bool {
        self.paragraphs.contains(&name)
    }
}

pub(crate) const DOCX: Dialect = Dialect {
    odt: false,
    text_parents: &["w:t"],
    paragraphs: &["w:p"],
    row: "w:tr",
    cell: "w:tc",
    table: "w:tbl",
    empty_paragraph: "w:p",
    line_break: "</w:t><w:br/><w:t xml:space=\"preserve\">",
    tab: "</w:t><w:tab/><w:t xml:space=\"preserve\">",
};

pub(crate) const ODT: Dialect = Dialect {
    odt: true,
    text_parents: &["text:p", "text:h", "text:span", "text:a"],
    paragraphs: &["text:p", "text:h"],
    row: "table:table-row",
    cell: "table:table-cell",
    table: "table:table",
    empty_paragraph: "text:p",
    line_break: "<text:line-break/>",
    tab: "<text:tab/>",
};

#[derive(Debug, Clone)]
pub(crate) struct Elem {
    pub(crate) name: String,
    /// Attributes as written in the source, including the leading whitespace.
    pub(crate) attrs: String,
    pub(crate) children: Vec<Node>,
}

fn resolve_entity(name: &str) -> Option<String> {
    Some(match name {
        "amp" => "&".into(),
        "lt" => "<".into(),
        "gt" => ">".into(),
        "quot" => "\"".into(),
        "apos" => "'".into(),
        _ => {
            let num = name.strip_prefix('#')?;
            let (digits, radix) = match num.strip_prefix('x') {
                Some(hex) => (hex, 16),
                None => (num, 10),
            };
            if digits.is_empty() || !digits.chars().all(|c| c.is_digit(radix)) {
                return None;
            }
            let c = char::from_u32(u32::from_str_radix(digits, radix).ok()?)?;
            is_xml_char(c).then(|| c.to_string())?
        }
    })
}

/// The characters XML 1.0 allows in a document.
fn is_xml_char(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r') || (c >= ' ' && !matches!(c, '\u{fffe}' | '\u{ffff}'))
}

fn bad_xml(part: &str, detail: impl std::fmt::Display) -> Error {
    Error::new("docx.bad_xml", format!("{part}: {detail}"))
        .hint("Open and save the template in Word or LibreOffice, then try again.")
}

fn push_text(children: &mut Vec<Node>, text: &str) {
    if let Some(Node::Text(last)) = children.last_mut() {
        last.push_str(text);
    } else {
        children.push(Node::Text(text.to_owned()));
    }
}

pub(crate) fn parse_xml(part: &str, xml: &str) -> Result<Vec<Node>> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(false);
    let mut stack: Vec<Elem> = vec![Elem {
        name: String::new(),
        attrs: String::new(),
        children: vec![],
    }];
    loop {
        let event = reader.read_event().map_err(|e| bad_xml(part, e))?;
        let top = stack.last_mut().expect("root stays");
        match event {
            Event::Start(e) => {
                let name = e.name().as_ref().to_owned();
                let attrs = e.attributes_raw().to_owned();
                if stack.len() > MAX_DEPTH {
                    return Err(bad_xml(
                        part,
                        format!("elements nested deeper than {MAX_DEPTH}"),
                    ));
                }
                stack.push(Elem {
                    name,
                    attrs,
                    children: vec![],
                });
            }
            Event::Empty(e) => {
                let name = e.name().as_ref().to_owned();
                let attrs = e.attributes_raw().to_owned();
                top.children.push(Node::Elem(Elem {
                    name,
                    attrs,
                    children: vec![],
                }));
            }
            Event::End(e) => {
                if stack.len() < 2
                    || stack
                        .last()
                        .is_some_and(|t| t.name.as_bytes() != e.name().as_ref().as_bytes())
                {
                    return Err(bad_xml(part, "end tag does not match its start tag"));
                }
                let done = stack.pop().expect("checked above");
                let parent = stack.last_mut().expect("checked above");
                parent.children.push(Node::Elem(done));
            }
            Event::Text(t) => push_text(&mut top.children, &t.into_inner()),
            Event::GeneralRef(r) => {
                let name = r.into_inner();
                let text = resolve_entity(&name)
                    .ok_or_else(|| bad_xml(part, format!("unknown entity &{name};")))?;
                push_text(&mut top.children, &text);
            }
            Event::CData(c) => push_text(&mut top.children, &c.into_inner()),
            Event::DocType(_) => return Err(bad_xml(part, "DTDs are not allowed")),
            Event::Decl(_) => top.children.push(Node::Raw(
                "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>".into(),
            )),
            Event::PI(p) => top
                .children
                .push(Node::Raw(format!("<?{}?>", p.into_inner()))),
            Event::Comment(c) => top
                .children
                .push(Node::Raw(format!("<!--{}-->", c.into_inner()))),
            Event::Eof => break,
        }
    }
    if stack.len() != 1 {
        return Err(bad_xml(part, "unclosed element"));
    }
    Ok(stack.pop().expect("root").children)
}

/// Writes `s` so that the engine passes it through literally: every `{{`, `{%` and `{#`
/// becomes an expression that prints it.
fn write_literal(s: &str, out: &mut String) {
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '{'
            && let Some(&n @ ('{' | '%' | '#')) = chars.peek()
        {
            chars.next();
            out.push_str(&format!("{{{{ \"{{{n}\" }}}}"));
            continue;
        }
        out.push(c);
    }
}

fn escape_text(s: &str, out: &mut String) {
    let mut esc = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => esc.push_str("&amp;"),
            '<' => esc.push_str("&lt;"),
            '>' => esc.push_str("&gt;"),
            c if is_xml_char(c) => esc.push(c),
            _ => {}
        }
    }
    write_literal(&esc, out);
}

/// Serialises nodes as template source. Tags are evaluated only in the text of `w:t`
/// elements and where they were lifted; everything else (attributes, comments, other
/// text) is passed through literally. Text outside tags is escaped, the tags themselves are
/// emitted as they are, so that the engine reads `a < b` and not `a &lt; b`.
fn to_template(d: &Dialect, nodes: &[Node], out: &mut String, in_t: bool) {
    for node in nodes {
        match node {
            Node::Raw(r) => write_literal(r, out),
            Node::Tag(t) => out.push_str(t),
            Node::Text(t) if in_t => {
                for (is_tag, seg) in split_tags(t) {
                    if is_tag {
                        out.push_str(seg)
                    } else {
                        escape_text(seg, out)
                    }
                }
            }
            Node::Text(t) => escape_text(t, out),
            Node::Elem(e) => {
                out.push('<');
                out.push_str(&e.name);
                if !d.odt && e.name == "w:t" && !e.attrs.contains("xml:space") {
                    out.push_str(" xml:space=\"preserve\"");
                }
                write_literal(&e.attrs, out);
                if e.children.is_empty() {
                    out.push_str("/>");
                } else {
                    out.push('>');
                    to_template(d, &e.children, out, d.is_text(&e.name));
                    out.push_str(&format!("</{}>", e.name));
                }
            }
        }
    }
}

/// Serialises nodes as XML, without template processing.
fn to_xml(nodes: &[Node], out: &mut String) {
    for node in nodes {
        match node {
            Node::Raw(r) | Node::Tag(r) => out.push_str(r),
            Node::Text(t) => {
                for c in t.chars() {
                    match c {
                        '&' => out.push_str("&amp;"),
                        '<' => out.push_str("&lt;"),
                        '>' => out.push_str("&gt;"),
                        c => out.push(c),
                    }
                }
            }
            Node::Elem(e) if e.children.is_empty() => {
                out.push_str(&format!("<{}{}/>", e.name, e.attrs))
            }
            Node::Elem(e) => {
                out.push_str(&format!("<{}{}>", e.name, e.attrs));
                to_xml(&e.children, out);
                out.push_str(&format!("</{}>", e.name));
            }
        }
    }
}

// ---------------------------------------------------------------------------------------
// Tags in text.

/// Tags the engine evaluates. Jinja comments (`{# #}`) are not supported: `{#` is ordinary
/// text, as it may well be in a letter.
const OPENERS: [(&str, &str); 2] = [("{{", "}}"), ("{%", "%}")];

/// Finds tags in `s` as byte ranges. An opener without closer is an error.
fn find_tags(s: &str) -> std::result::Result<Vec<(usize, usize)>, usize> {
    let mut tags = vec![];
    let mut i = 0;
    while i + 1 < s.len() {
        let rest = &s[i..];
        if let Some((_, close)) = OPENERS.iter().find(|(open, _)| rest.starts_with(open)) {
            match rest[2..].find(close) {
                Some(end) => {
                    let stop = i + 2 + end + 2;
                    tags.push((i, stop));
                    i = stop;
                }
                None => return Err(i),
            }
        } else {
            i += rest.chars().next().map_or(1, char::len_utf8);
        }
    }
    Ok(tags)
}

/// Splits text into (is_tag, segment). Text with an unclosed tag counts as plain text here;
/// [`normalize_paragraph`] has already reported it.
fn split_tags(s: &str) -> Vec<(bool, &str)> {
    let Ok(tags) = find_tags(s) else {
        return vec![(false, s)];
    };
    let mut out = vec![];
    let mut at = 0;
    for (a, b) in tags {
        if a > at {
            out.push((false, &s[at..a]));
        }
        out.push((true, &s[a..b]));
        at = b;
    }
    if at < s.len() {
        out.push((false, &s[at..]));
    }
    out
}

/// What Word's autocorrect makes of quotes and spaces, turned back into what the engine reads.
fn clean_tag_char(c: char) -> char {
    match c {
        '\u{201c}' | '\u{201d}' | '\u{201e}' | '\u{00ab}' | '\u{00bb}' => '"',
        '\u{2018}' | '\u{2019}' | '\u{201a}' => '\'',
        '\u{00a0}' | '\u{2007}' | '\u{202f}' => ' ',
        c => c,
    }
}

fn texts_mut<'a>(d: &Dialect, e: &'a mut Elem, out: &mut Vec<&'a mut String>) {
    let text_here = d.is_text(&e.name);
    for child in e.children.iter_mut() {
        match child {
            Node::Text(s) if text_here => out.push(s),
            Node::Elem(c) => {
                if d.is_para(&c.name) {
                    continue; // nested paragraphs (text boxes, frames) are handled on their own
                }
                if !d.odt && c.name == "w:t" && c.children.is_empty() {
                    c.children.push(Node::Text(String::new()));
                }
                texts_mut(d, c, out);
            }
            _ => {}
        }
    }
}

/// Moves every tag of a paragraph into the text element where it starts.
fn normalize_paragraph(d: &Dialect, part: &str, p: &mut Elem) -> Result<()> {
    let mut texts = vec![];
    texts_mut(d, p, &mut texts);
    if texts.is_empty() {
        return Ok(());
    }
    let mut chars: Vec<(char, usize)> = vec![];
    for (owner, t) in texts.iter().enumerate() {
        chars.extend(t.chars().map(|c| (c, owner)));
    }
    let joined: String = chars.iter().map(|(c, _)| *c).collect();
    if !joined.contains('{') {
        return Ok(());
    }
    let tags = find_tags(&joined).map_err(|at| {
        let snippet: String = joined[at..].chars().take(40).collect();
        Error::new(
            "docx.unclosed_tag",
            format!("{part}: tag without end: {snippet}"),
        )
        .hint("Close the tag with }} or %} in the same paragraph.")
    })?;
    // byte offsets → char indices
    let byte_to_char: BTreeMap<usize, usize> = joined
        .char_indices()
        .enumerate()
        .map(|(ci, (bi, _))| (bi, ci))
        .collect();
    let n_chars = chars.len();
    let char_at = |b: usize| byte_to_char.get(&b).copied().unwrap_or(n_chars);
    for (a, b) in tags {
        let (ca, cb) = (char_at(a), char_at(b));
        let owner = chars[ca].1;
        for item in &mut chars[ca..cb] {
            item.0 = clean_tag_char(item.0);
            item.1 = owner;
        }
    }
    let mut rebuilt = vec![String::new(); texts.len()];
    for (c, owner) in chars {
        rebuilt[owner].push(c);
    }
    for (t, new) in texts.iter_mut().zip(rebuilt) {
        **t = new;
    }
    Ok(())
}

fn normalize(d: &Dialect, part: &str, nodes: &mut [Node]) -> Result<()> {
    for node in nodes.iter_mut() {
        if let Node::Elem(e) = node {
            normalize(d, part, &mut e.children)?;
            if d.is_para(&e.name) {
                normalize_paragraph(d, part, e)?;
            }
        }
    }
    Ok(())
}

/// The document text below `e`, not descending into nested tables (`skip_tables`, for a row)
/// or nested paragraphs (otherwise, for a paragraph: text boxes and frames).
fn all_text(d: &Dialect, e: &Elem, skip_tables: bool, out: &mut String) {
    let text_here = d.is_text(&e.name);
    for child in &e.children {
        match child {
            Node::Text(s) if text_here => out.push_str(s),
            Node::Elem(c) if skip_tables && c.name == d.table => {}
            Node::Elem(c) if !skip_tables && d.is_para(&c.name) => {}
            Node::Elem(c) => all_text(d, c, skip_tables, out),
            _ => {}
        }
    }
}

/// If the element carries a block tag for `kind` (`tr` or `p`), returns the tag to put in
/// its place: `{%tr x %}` anywhere in it, or a single `{% x %}` as its only text.
fn block_tag(d: &Dialect, e: &Elem, kind: &str) -> Option<String> {
    let mut text = String::new();
    all_text(d, e, kind == "tr", &mut text);
    for (prefix, dash) in [(format!("{{%{kind} "), ""), (format!("{{%-{kind} "), "-")] {
        if let Some(start) = text.find(&prefix) {
            let end = start + text[start..].find("%}")? + 2;
            // keep the space after the kind: "{%tr for x %}" → "{% for x %}"
            let inner = &text[start + prefix.len() - 1..end - 2];
            return Some(format!("{{%{dash}{inner}%}}"));
        }
    }
    let t = text.trim();
    if t.starts_with("{%")
        && t.ends_with("%}")
        && t.matches("{%").count() == 1
        && !t.starts_with("{%-")
    {
        return Some(t.to_owned());
    }
    None
}

fn lift(d: &Dialect, nodes: &mut [Node], in_cell: bool) {
    // A table cell must keep at least one paragraph: its only paragraph is never lifted.
    let paragraphs = nodes
        .iter()
        .filter(|n| matches!(n, Node::Elem(e) if d.is_para(&e.name)))
        .count();
    for node in nodes.iter_mut() {
        let replace = match node {
            Node::Elem(e) if e.name == d.row => block_tag(d, e, "tr"),
            Node::Elem(e) if d.is_para(&e.name) && !(in_cell && paragraphs == 1) => {
                block_tag(d, e, "p")
            }
            _ => None,
        };
        if let Some(tag) = replace {
            *node = Node::Tag(tag);
        } else if let Node::Elem(e) = node {
            let cell = e.name == d.cell;
            lift(d, &mut e.children, cell);
            // Lifting may take every paragraph out of a cell; the office programs need one.
            if cell
                && !e
                    .children
                    .iter()
                    .any(|c| matches!(c, Node::Elem(p) if d.is_para(&p.name)))
            {
                e.children.push(Node::Elem(Elem {
                    name: d.empty_paragraph.into(),
                    attrs: String::new(),
                    children: vec![],
                }));
            }
        }
    }
}

/// Whether the nodes carry a tag the engine evaluates.
fn has_tags(d: &Dialect, nodes: &[Node], in_t: bool) -> bool {
    nodes.iter().any(|n| match n {
        Node::Tag(_) => true,
        Node::Text(t) if in_t => find_tags(t).is_ok_and(|tags| !tags.is_empty()),
        Node::Elem(e) => has_tags(d, &e.children, d.is_text(&e.name)),
        _ => false,
    })
}

// ---------------------------------------------------------------------------------------
// Rendering.

/// Largest side of an image placed with `image()`, in millimetres.
const MAX_IMAGE_MM: f64 = 2000.0;

fn write_value(d: &Dialect, out: &mut String, s: &str) {
    let chars: Vec<char> = s.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        // ODF collapses runs of spaces and drops them at the edges of a paragraph: every space
        // at the start or the end of a value, or after another space, is written as `text:s`.
        if d.odt && c == ' ' {
            let edge =
                i == 0 || i + 1 == chars.len() || chars[i - 1] == ' ' || chars[i - 1] == '\n';
            out.push_str(if edge { "<text:s/>" } else { " " });
            continue;
        }
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '\n' => out.push_str(d.line_break),
            '\r' => {}
            '\t' => out.push_str(d.tab),
            c if !is_xml_char(c) => {}
            c => out.push(c),
        }
    }
}

/// One relationship from a part to an image.
#[derive(Debug, Clone)]
struct ImageUse {
    rel_id: String,
    media_path: String,
}

/// One image file written into the archive.
#[derive(Debug, Clone)]
struct Media {
    path: String,
    bytes: Vec<u8>,
    ext: &'static str,
}

/// Most `image()` calls in one document.
const MAX_IMAGES: usize = 500;

/// A piece of DrawingML made by `image()`: the only markup the formatter writes unescaped.
#[derive(Debug)]
struct ImageMarkup(String);

impl minijinja::value::Object for ImageMarkup {}

#[derive(Default)]
struct ImageState {
    /// Relationships per part, one per asset, in the order they were first placed.
    by_part: BTreeMap<String, Vec<(String, ImageUse)>>,
    /// Image files by asset name: each asset is stored once, whatever uses it.
    media: BTreeMap<String, Media>,
    /// Names already in the archive, so that media files never collide with them.
    taken: std::collections::BTreeSet<String>,
    counter: usize,
    calls: usize,
    current_part: String,
}

fn as_number(v: &Value) -> std::result::Result<f64, minijinja::Error> {
    if let Some(s) = v.as_str() {
        return s.trim().parse::<f64>().map_err(|_| {
            minijinja::Error::new(
                minijinja::ErrorKind::InvalidOperation,
                format!("not a number: {s}"),
            )
        });
    }
    f64::try_from(v.clone()).map_err(|_| {
        minijinja::Error::new(
            minijinja::ErrorKind::InvalidOperation,
            format!("not a number: {v}"),
        )
    })
}

fn image_markup(n: usize, rel_id: &str, name: &str, cx: u64, cy: u64) -> String {
    let id = 10_000 + n;
    let name = name.replace(['"', '<', '>', '&'], "_");
    format!(
        "</w:t></w:r><w:r><w:drawing>\
<wp:inline xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\" distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\">\
<wp:extent cx=\"{cx}\" cy=\"{cy}\"/><wp:docPr id=\"{id}\" name=\"Picture {id}\"/>\
<a:graphic xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\">\
<a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/picture\">\
<pic:pic xmlns:pic=\"http://schemas.openxmlformats.org/drawingml/2006/picture\">\
<pic:nvPicPr><pic:cNvPr id=\"{id}\" name=\"{name}\"/><pic:cNvPicPr/></pic:nvPicPr>\
<pic:blipFill><a:blip xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" r:embed=\"{rel_id}\"/>\
<a:stretch><a:fillRect/></a:stretch></pic:blipFill>\
<pic:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm>\
<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic>\
</wp:inline></w:drawing></w:r><w:r><w:t xml:space=\"preserve\">"
    )
}

/// An image in ODF: a frame anchored as a character, its file in the package's `Pictures/`.
fn odt_image_markup(n: usize, path: &str, cx: u64, cy: u64) -> String {
    let (w, h) = (cx as f64 / 36000.0, cy as f64 / 36000.0);
    format!(
        "<draw:frame xmlns:draw=\"urn:oasis:names:tc:opendocument:xmlns:drawing:1.0\" \
xmlns:svg=\"urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0\" \
xmlns:text=\"urn:oasis:names:tc:opendocument:xmlns:text:1.0\" \
draw:name=\"i3cm-image-{n}\" text:anchor-type=\"as-char\" svg:width=\"{w:.2}mm\" svg:height=\"{h:.2}mm\">\
<draw:image xmlns:xlink=\"http://www.w3.org/1999/xlink\" xlink:href=\"{path}\" xlink:type=\"simple\" \
xlink:show=\"embed\" xlink:actuate=\"onLoad\"/></draw:frame>"
    )
}

/// The formatting filters every text engine shares: `money`, `number` and `date`, with the
/// rules of [`crate::format`] and the locale of the options.
pub(crate) fn add_format_filters(env: &mut Environment<'static>, options: &Options) {
    let loc = Locale::parse(&options.locale);
    env.add_filter(
        "money",
        move |v: Value,
              currency: Option<String>|
              -> std::result::Result<String, minijinja::Error> {
            Ok(format::money(
                as_number(&v)?,
                currency.as_deref().unwrap_or("EUR"),
                &loc,
            ))
        },
    );
    env.add_filter(
        "number",
        move |v: Value, decimals: Option<u32>| -> std::result::Result<String, minijinja::Error> {
            let decimals = decimals.unwrap_or(2);
            if decimals > format::MAX_DECIMALS {
                return Err(minijinja::Error::new(
                    minijinja::ErrorKind::InvalidOperation,
                    format!("number: at most {} decimals", format::MAX_DECIMALS),
                ));
            }
            Ok(format::number(as_number(&v)?, decimals, &loc))
        },
    );
    env.add_filter(
        "date",
        move |v: String, style: Option<String>| -> std::result::Result<String, minijinja::Error> {
            format::date(&v, style.as_deref().unwrap_or("short"), &loc).ok_or_else(|| {
                minijinja::Error::new(
                    minijinja::ErrorKind::InvalidOperation,
                    format!("not a date (YYYY-MM-DD): {v}"),
                )
            })
        },
    );
}

fn make_env(
    d: &'static Dialect,
    options: &Options,
    assets: Arc<Assets>,
    images: Arc<Mutex<ImageState>>,
) -> Environment<'static> {
    let mut env = Environment::new();
    env.set_undefined_behavior(UndefinedBehavior::SemiStrict);
    env.set_fuel(Some(options.limits.jinja_fuel));
    env.set_recursion_limit(64);
    // Values are always escaped for XML; these filters would only escape twice or promise
    // raw output that never comes.
    for f in ["safe", "escape", "e"] {
        env.remove_filter(f);
    }
    env.set_formatter(move |out, _state, value| {
        // Only image() markup passes unescaped; strings marked safe by `|safe` or other
        // builtins are escaped like any value.
        if let Some(m) = value.downcast_object_ref::<ImageMarkup>() {
            return out.write_str(&m.0).map_err(minijinja::Error::from);
        }
        if value.is_none() {
            return Ok(());
        }
        let mut s = String::new();
        write_value(d, &mut s, &value.to_string());
        out.write_str(&s).map_err(minijinja::Error::from)
    });

    add_format_filters(&mut env, options);
    env.add_function(
        "image",
        move |name: String, kwargs: Kwargs| -> std::result::Result<Value, minijinja::Error> {
            let width_mm: Option<f64> = kwargs.get("width_mm")?;
            let height_mm: Option<f64> = kwargs.get("height_mm")?;
            kwargs.assert_all_used()?;
            let fail = |m: String| minijinja::Error::new(minijinja::ErrorKind::InvalidOperation, m);
            for (what, v) in [("width_mm", width_mm), ("height_mm", height_mm)] {
                if let Some(v) = v
                    && !(v.is_finite() && v > 0.0 && v <= MAX_IMAGE_MM)
                {
                    return Err(fail(format!(
                        "image: {what} must be above 0 and at most {MAX_IMAGE_MM}"
                    )));
                }
            }
            crate::check_asset_name(&name).map_err(|e| fail(e.description))?;
            let bytes = assets
                .get(&name)
                .ok_or_else(|| fail(format!("no asset named {name}")))?;
            let ext = match imagesize::image_type(bytes)
                .map_err(|_| fail(format!("{name} is not an image")))?
            {
                imagesize::ImageType::Png => "png",
                imagesize::ImageType::Jpeg => "jpeg",
                imagesize::ImageType::Gif => "gif",
                _ => {
                    return Err(fail(format!(
                        "{name}: only PNG, JPEG and GIF are supported"
                    )));
                }
            };
            let size =
                imagesize::blob_size(bytes).map_err(|_| fail(format!("{name}: size unknown")))?;
            // 96 dpi when no size is given; one millimetre is 36000 EMU, one pixel 9525 EMU.
            let (w_px, h_px) = (size.width.max(1) as f64, size.height.max(1) as f64);
            let (cx, cy) = match (width_mm, height_mm) {
                // Without a size the image keeps its pixels at 96 dpi, capped like a given size.
                (Some(w), Some(h)) => (w * 36000.0, h * 36000.0),
                (Some(w), None) => (w * 36000.0, w * 36000.0 * h_px / w_px),
                (None, Some(h)) => (h * 36000.0 * w_px / h_px, h * 36000.0),
                (None, None) => (w_px * 9525.0, h_px * 9525.0),
            };
            let max = MAX_IMAGE_MM * 36000.0;
            let scale = (max / cx).min(max / cy).min(1.0);
            let (cx, cy) = ((cx * scale).max(1.0), (cy * scale).max(1.0));
            let mut st = images.lock().expect("not poisoned");
            st.calls += 1;
            if st.calls > MAX_IMAGES {
                return Err(fail(format!(
                    "image: at most {MAX_IMAGES} images per document"
                )));
            }
            if !st.media.contains_key(&name) {
                let path = loop {
                    st.counter += 1;
                    let (p, full) = if d.odt {
                        let p = format!("Pictures/i3cm-image-{}.{ext}", st.counter);
                        (p.clone(), p)
                    } else {
                        let p = format!("media/i3cm-image-{}.{ext}", st.counter);
                        (p.clone(), format!("word/{p}"))
                    };
                    if !st.taken.contains(&full) {
                        break p;
                    }
                };
                st.media.insert(
                    name.clone(),
                    Media {
                        path,
                        bytes: bytes.clone(),
                        ext,
                    },
                );
            }
            let media_path = st.media[&name].path.clone();
            let part = st.current_part.clone();
            let n = st.calls;
            if d.odt {
                // ODF names the file directly; the manifest lists it.
                return Ok(Value::from_object(ImageMarkup(odt_image_markup(
                    n,
                    &media_path,
                    cx as u64,
                    cy as u64,
                ))));
            }
            let uses = st.by_part.entry(part).or_default();
            let rel_id = match uses.iter().find(|(a, _)| *a == name) {
                Some((_, u)) => u.rel_id.clone(),
                None => {
                    let rel_id = format!("rIdI3cm{}", uses.len() + 1);
                    uses.push((
                        name.clone(),
                        ImageUse {
                            rel_id: rel_id.clone(),
                            media_path,
                        },
                    ));
                    rel_id
                }
            };
            let markup = image_markup(n, &rel_id, &name, cx as u64, cy as u64);
            Ok(Value::from_object(ImageMarkup(markup)))
        },
    );
    env
}

fn render_error(part: &str, source: &str, err: &minijinja::Error) -> Error {
    let mut description = format!("{part}: {}", err.kind());
    if let Some(detail) = err.detail() {
        description.push_str(&format!(": {detail}"));
    }
    if let Some(range) = err.range() {
        // Name the tag the error is in, which is what the author wrote.
        let before = &source[..range.start];
        let start = before
            .rfind("{{")
            .max(before.rfind("{%"))
            .unwrap_or(range.start);
        let after = &source[range.end..];
        let close = [after.find("}}"), after.find("%}")]
            .into_iter()
            .flatten()
            .min();
        let end = close
            .map_or(range.end, |e| range.end + e + 2)
            .min(source.len());
        if let Some(snippet) = source.get(start..end) {
            description.push_str(&format!(" in {snippet}"));
        }
    }
    let hint = match err.kind() {
        minijinja::ErrorKind::UndefinedError => {
            "Check the name against the data, or guard it with {% if … %}."
        }
        minijinja::ErrorKind::SyntaxError => {
            "Check that every {% for %} and {% if %} has its {% endfor %} or {% endif %}."
        }
        minijinja::ErrorKind::OutOfFuel => {
            "The template does too much work; look for loops over large data."
        }
        _ => "Check the tag against the data.",
    };
    Error::new("docx.render_failed", description).hint(hint)
}

fn is_template_part(d: &Dialect, name: &str) -> bool {
    if d.odt {
        return name == "content.xml" || name == "styles.xml";
    }
    let Some(file) = name.strip_prefix("word/") else {
        return false;
    };
    if file.contains('/') || !file.ends_with(".xml") {
        return false;
    }
    let stem = &file[..file.len() - 4];
    stem == "document"
        || stem == "footnotes"
        || stem == "endnotes"
        || ["header", "footer"].iter().any(|p| {
            stem.strip_prefix(p)
                .is_some_and(|n| n.chars().all(|c| c.is_ascii_digit()))
        })
}

/// Reads all entries of the archive within the limits, in their order.
pub(crate) fn read_archive(
    d: &Dialect,
    bytes: &[u8],
    limits: &Limits,
) -> Result<Vec<(String, Vec<u8>)>> {
    if bytes.len() > limits.max_template_bytes {
        return Err(Error::new(
            "docx.too_large",
            "template exceeds the size limit",
        ));
    }
    let bad = |e: zip::result::ZipError| {
        Error::new(
            "docx.bad_archive",
            format!("not an office document archive: {e}"),
        )
        .hint("Save the template as Word document (.docx) or OpenDocument text (.odt).")
    };
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).map_err(bad)?;
    if archive.len() > limits.max_entries {
        return Err(Error::new(
            "docx.too_large",
            format!("{} entries, at most {}", archive.len(), limits.max_entries),
        ));
    }
    let mut total = 0u64;
    let mut entries = vec![];
    for i in 0..archive.len() {
        let mut file = archive.by_index(i).map_err(bad)?;
        if file.is_dir() {
            continue;
        }
        let name = file.name().map_err(bad)?.into_owned();
        let mut buf = vec![];
        // Read at most one byte more than allowed: the declared size may lie.
        (&mut file)
            .take(limits.max_part_bytes + 1)
            .read_to_end(&mut buf)
            .map_err(|e| Error::new("docx.bad_archive", format!("{name}: {e}")))?;
        total += buf.len() as u64;
        if buf.len() as u64 > limits.max_part_bytes || total > limits.max_total_bytes {
            return Err(Error::new(
                "docx.too_large",
                format!("{name}: archive unpacks beyond the limit"),
            ));
        }
        entries.push((name, buf));
    }
    let names: std::collections::BTreeSet<String> =
        entries.iter().map(|(n, _)| n.clone()).collect();
    if names.len() != entries.len() {
        return Err(
            Error::new("docx.bad_archive", "the archive holds an entry twice")
                .hint("Save the template again in Word or LibreOffice."),
        );
    }
    if d.odt {
        let mime = entries
            .iter()
            .find(|(n, _)| n == "mimetype")
            .map(|(_, b)| b.as_slice());
        if mime != Some(b"application/vnd.oasis.opendocument.text".as_slice()) {
            return Err(
                Error::new("docx.bad_archive", "not an OpenDocument text (mimetype)")
                    .hint("Save the template as OpenDocument text (.odt)."),
            );
        }
    }
    for (name, bytes) in &entries {
        // Names are plain relative paths: no `..`, no absolute paths, no backslashes.
        if crate::check_asset_name(name).is_err() {
            return Err(Error::new(
                "docx.bad_archive",
                format!("entry with an unsafe name: {name:?}"),
            )
            .hint("Save the template again in Word or LibreOffice."));
        }
        if !allowed_entry(d, name) {
            return Err(Error::new("docx.bad_archive", format!("{name}: not a part a template may hold"))
                .hint("Templates may contain text, pictures (PNG, JPEG, GIF, BMP, TIFF, EMF, WMF) and fonts; remove embedded objects, SVG pictures and macros."));
        }
        // A link to anything outside the package would make the office program that converts the
        // document fetch or read it; only hyperlinks may point outside.
        if d.odt
            && (name.ends_with(".xml") || name.ends_with(".rdf"))
            && odt_external_link(
                bytes,
                &names,
                name == "meta.xml" || name.ends_with("/meta.xml"),
            )
        {
            return Err(Error::new(
                "docx.external_link",
                format!("{name}: the template refers to an outside file"),
            )
            .hint("Embed linked images and objects in the document instead of linking them."));
        }
    }
    if !d.odt
        && let Some(part) = docx_outside(d, &entries)
    {
        return Err(Error::new(
            "docx.external_link",
            format!("{part}: the template refers to an outside file"),
        )
        .hint("Embed linked pictures instead of linking them; remove fields that include files (INCLUDETEXT, INCLUDEPICTURE, LINK), an attached document template and mail merge settings."));
    }
    let (main, kind) = if d.odt {
        ("content.xml", "OpenDocument text (.odt)")
    } else {
        ("word/document.xml", "Word document (.docx)")
    };
    if !entries.iter().any(|(n, _)| n == main) {
        return Err(Error::new("docx.bad_archive", format!("{main} is missing"))
            .hint(format!("Save the template as {kind}.")));
    }
    Ok(entries)
}

/// Most parts with tags (document, headers, footers, notes) in one template; each gets its
/// own fuel.
const MAX_TEMPLATE_PARTS: usize = 64;

fn check_part_count(d: &Dialect, entries: &[(String, Vec<u8>)]) -> Result<()> {
    let n = entries
        .iter()
        .filter(|(n, _)| is_template_part(d, n))
        .count();
    if n > MAX_TEMPLATE_PARTS {
        return Err(Error::new(
            "docx.too_large",
            format!("{n} document parts, at most {MAX_TEMPLATE_PARTS}"),
        ));
    }
    Ok(())
}

/// Collects the engine's output and stops it at `cap` bytes.
pub(crate) struct CappedWriter {
    pub(crate) buf: Vec<u8>,
    pub(crate) cap: usize,
}

impl Write for CappedWriter {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        if self.buf.len() + data.len() > self.cap {
            self.buf.resize(self.cap + 1, 0);
            return Err(std::io::Error::other("output too large"));
        }
        self.buf.extend_from_slice(data);
        Ok(data.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// The attributes of an element as written in the source, with entities decoded; `None` when
/// they do not parse.
fn attributes(raw: &str) -> Option<Vec<(String, String)>> {
    let xml = format!("<x {raw}/>");
    let mut reader = Reader::from_str(&xml);
    let Ok(Event::Empty(e)) = reader.read_event() else {
        return None;
    };
    e.attributes()
        .map(|a| {
            let a = a.ok()?;
            let key = String::from_utf8_lossy(a.key.as_ref().as_bytes()).into_owned();
            Some((
                key,
                a.normalized_value(quick_xml::XmlVersion::Implicit1_0)
                    .ok()?
                    .into_owned(),
            ))
        })
        .collect()
}

/// The local part of a qualified name (`w:instrText` → `instrText`).
fn local(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

/// Field types that make an office program read or fetch another file.
const FETCHING_FIELDS: [&str; 7] = [
    "INCLUDEPICTURE",
    "INCLUDETEXT",
    "INCLUDE",
    "LINK",
    "DDE",
    "DDEAUTO",
    "IMPORT",
];

/// Elements of WordprocessingML that pull in other files or data sources.
const FETCHING_ELEMENTS: [&str; 4] = ["altChunk", "attachedTemplate", "subDoc", "mailMerge"];

/// Elements that may use an outside hyperlink relationship or address.
const HYPERLINK_USERS: [&str; 3] = ["hyperlink", "hlinkClick", "hlinkHover"];

/// Attributes (by local name) that may carry an address on other elements (VML and the like).
const URL_ATTRS: [&str; 4] = ["src", "href", "url", "link"];

/// File types a template package may hold besides XML: images and fonts. Anything else
/// (scripts, embedded documents, OLE objects, SVG) is refused: an office program might open it.
const MEDIA: [&str; 12] = [
    "png", "jpg", "jpeg", "gif", "bmp", "tif", "tiff", "emf", "wmf", "odttf", "ttf", "otf",
];

/// Whether an archive entry is of a kind a template may contain.
fn allowed_entry(d: &Dialect, name: &str) -> bool {
    let file = name.rsplit('/').next().unwrap_or(name);
    let ext = file
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    // parts that are parsed and checked must carry their extension in lower case, as office
    // programs write it; otherwise a part could escape the checks by its spelling
    if matches!(ext.as_str(), "xml" | "rels" | "rdf") {
        return file.ends_with(&format!(".{ext}"));
    }
    if MEDIA.contains(&ext.as_str()) {
        return true;
    }
    // ODF: the type of the package, LibreOffice's layout cache, and the metafile pictures that
    // stand in for embedded objects
    d.odt
        && (name == "mimetype" || name == "layout-cache" || name.starts_with("ObjectReplacements/"))
}

/// The first word of a field instruction, upper case: the field's type.
fn field_type(instruction: &str) -> String {
    instruction
        .split(|c: char| c.is_whitespace() || c == '"' || c == '\\')
        .find(|w| !w.is_empty())
        .unwrap_or("")
        .to_ascii_uppercase()
}

/// Resolves a relationship target against the folder of its part. `None` when it leaves the
/// package or is not a plain package path.
fn resolve_target(base: &str, target: &str) -> Option<String> {
    let t = target.trim();
    if t.is_empty() || t.contains(':') || t.contains('\\') || t.contains('%') {
        return None;
    }
    let mut parts: Vec<&str> = if let Some(abs) = t.strip_prefix('/') {
        abs.split('/').collect()
    } else {
        base.split('/')
            .filter(|p| !p.is_empty())
            .chain(t.split('/'))
            .collect()
    };
    let mut out: Vec<&str> = vec![];
    for p in parts.drain(..) {
        match p {
            "" | "." => {}
            ".." => {
                out.pop()?;
            }
            p => out.push(p),
        }
    }
    Some(out.join("/"))
}

/// The first DOCX part that would make an office program fetch or read something outside the
/// package, if any. Checked across the whole archive:
///
/// * every relationship that is not an outside hyperlink must point inside the package once
///   resolved against its part's folder (no scheme, no backslash, not above the root); the
///   main document must be `word/document.xml`;
/// * an outside relationship is allowed only with the hyperlink type, and only if the part it
///   belongs to uses its id on hyperlink elements and nowhere else (an image could otherwise
///   point at it with `r:link`);
/// * no part may carry `w:altChunk`, `w:attachedTemplate`, `w:subDoc` or `w:mailMerge`, nor an
///   address in `src`, `href`, `url` or `link` outside hyperlinks;
/// * no field may be of a fetching type (`INCLUDEPICTURE`, `INCLUDETEXT`, `INCLUDE`, `LINK`,
///   `DDE`, `DDEAUTO`, `IMPORT`): the instruction of each field is gathered from all text
///   between its `begin` and `separate`, however it is split, and its first word is its type.
fn docx_outside(d: &Dialect, entries: &[(String, Vec<u8>)]) -> Option<String> {
    const HYPERLINK: [&str; 2] = [
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink",
        "http://purl.oclc.org/ooxml/officeDocument/relationships/hyperlink",
    ];
    // outside hyperlink ids by the part they belong to
    let mut hyperlinks: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (name, bytes) in entries.iter().filter(|(n, _)| n.ends_with(".rels")) {
        let Some(nodes) = std::str::from_utf8(bytes)
            .ok()
            .and_then(|t| parse_xml(name, t).ok())
        else {
            return Some(name.clone());
        };
        let (dir, file) = name.rsplit_once('/').unwrap_or(("", name));
        let folder = dir.strip_suffix("_rels").unwrap_or(dir).to_string();
        let source = format!("{folder}{}", file.strip_suffix(".rels").unwrap_or(file));
        for n in &nodes {
            let Node::Elem(root) = n else { continue };
            for c in &root.children {
                let Node::Elem(rel) = c else { continue };
                let Some(attrs) = attributes(&rel.attrs) else {
                    return Some(name.clone());
                };
                let get = |k: &str| {
                    attrs
                        .iter()
                        .find(|(n, _)| n == k)
                        .map(|(_, v)| v.trim().to_string())
                };
                let target = get("Target").unwrap_or_default();
                if get("TargetMode").is_some_and(|m| m.eq_ignore_ascii_case("external")) {
                    if !get("Type").is_some_and(|t| HYPERLINK.contains(&t.as_str())) {
                        return Some(name.clone());
                    }
                    hyperlinks
                        .entry(source.clone())
                        .or_default()
                        .push(get("Id").unwrap_or_default());
                    continue;
                }
                let Some(resolved) = resolve_target(&folder, &target) else {
                    return Some(name.clone());
                };
                if name == "_rels/.rels"
                    && get("Type").is_some_and(|t| t.ends_with("/officeDocument"))
                    && resolved != "word/document.xml"
                {
                    return Some(name.clone());
                }
            }
        }
    }
    for (name, bytes) in entries
        .iter()
        .filter(|(n, _)| !n.ends_with(".rels") && (n.ends_with(".xml") || n.ends_with(".rdf")))
    {
        let Some(nodes) = std::str::from_utf8(bytes)
            .ok()
            .and_then(|t| parse_xml(name, t).ok())
        else {
            // a template part that does not parse is reported as docx.bad_xml by the check
            if is_template_part(d, name) {
                continue;
            }
            return Some(name.clone());
        };
        let ids = hyperlinks.get(name).cloned().unwrap_or_default();
        let mut fields: Vec<(String, bool)> = vec![];
        if walk_docx(&nodes, &ids, &mut fields) {
            return Some(name.clone());
        }
        // a field left open at the end of the part
        if fields
            .iter()
            .any(|(text, active)| *active && FETCHING_FIELDS.contains(&field_type(text).as_str()))
        {
            return Some(name.clone());
        }
    }
    None
}

/// Walks a DOCX part: true when it holds a fetching element, an address outside hyperlinks, an
/// outside hyperlink id used elsewhere than on a hyperlink, or a field of a fetching type.
/// `fields` is the stack of open fields: their instruction so far, and whether it is still
/// being read (between `begin` and `separate`).
fn walk_docx(nodes: &[Node], hyperlink_ids: &[String], fields: &mut Vec<(String, bool)>) -> bool {
    let fetching = |text: &str| FETCHING_FIELDS.contains(&field_type(text).as_str());
    for n in nodes {
        match n {
            Node::Text(t) => {
                if let Some((text, true)) = fields.last_mut() {
                    text.push_str(t);
                }
            }
            Node::Elem(e) => {
                let name = local(&e.name);
                if FETCHING_ELEMENTS.contains(&name) {
                    return true;
                }
                let Some(attrs) = attributes(&e.attrs) else {
                    return true;
                };
                if !HYPERLINK_USERS.contains(&name) {
                    for (k, v) in &attrs {
                        let v = v.trim();
                        if hyperlink_ids.iter().any(|id| id == v) {
                            return true;
                        }
                        if URL_ATTRS.contains(&local(k))
                            && (v.contains(':') || v.contains("//") || v.contains('\\'))
                        {
                            return true;
                        }
                    }
                }
                if name == "fldSimple"
                    && attrs
                        .iter()
                        .any(|(k, v)| local(k) == "instr" && fetching(v))
                {
                    return true;
                }
                // an instruction outside any field is read as a field of its own
                if fields.is_empty() && name.to_ascii_lowercase().contains("instr") {
                    let text: String = e
                        .children
                        .iter()
                        .filter_map(|c| match c {
                            Node::Text(t) => Some(t.as_str()),
                            _ => None,
                        })
                        .collect();
                    if fetching(&text) {
                        return true;
                    }
                }
                if name == "fldChar" {
                    let kind = attrs
                        .iter()
                        .find(|(k, _)| local(k) == "fldCharType")
                        .map(|(_, v)| v.trim().to_string());
                    match kind.as_deref() {
                        Some("begin") => fields.push((String::new(), true)),
                        Some("separate") => {
                            if let Some(f) = fields.last_mut() {
                                if f.1 && fetching(&f.0) {
                                    return true;
                                }
                                f.1 = false;
                            }
                        }
                        Some("end") => {
                            if let Some((text, active)) = fields.pop()
                                && active
                                && fetching(&text)
                            {
                                return true;
                            }
                        }
                        _ => {}
                    }
                }
                if walk_docx(&e.children, hyperlink_ids, fields) {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

const ODF_TEXT: &str = "urn:oasis:names:tc:opendocument:xmlns:text:1.0";
const ODF_DRAW: &str = "urn:oasis:names:tc:opendocument:xmlns:drawing:1.0";
const ODF_META: &str = "urn:oasis:names:tc:opendocument:xmlns:meta:1.0";

/// Attributes (by local name) that ODF uses for URLs of files or data sources.
const ODF_LINK_ATTRS: [&str; 8] = [
    "href",
    "image-data",
    "target-location",
    "datasource",
    "data-source",
    "src",
    "url",
    "database-name",
];

/// ODF elements of dynamic data exchange with other programs.
const ODF_DDE: [&str; 4] = [
    "dde-source",
    "dde-link",
    "dde-connection-decl",
    "dde-connection",
];

fn is_xmlns(attr: &str) -> bool {
    attr == "xmlns" || attr.starts_with("xmlns:")
}

/// The namespace scope of an element: the one around it with its own declarations added.
fn scope_of(
    outer: &BTreeMap<String, String>,
    attrs: &[(String, String)],
) -> BTreeMap<String, String> {
    let mut scope = outer.clone();
    for (k, v) in attrs {
        if let Some(prefix) = k.strip_prefix("xmlns:") {
            scope.insert(prefix.to_string(), v.clone());
        }
    }
    scope
}

/// The namespace and local name of an element in a scope.
fn expanded<'a>(scope: &'a BTreeMap<String, String>, name: &'a str) -> (&'a str, &'a str) {
    let (prefix, local) = name.split_once(':').unwrap_or(("", name));
    (scope.get(prefix).map(String::as_str).unwrap_or(""), local)
}

/// Whether an ODF part refers to anything outside the package. Every link attribute
/// (`ODF_LINK_ATTRS`, any prefix, entities decoded) must name an entry of the package under
/// `Pictures/`, `ObjectReplacements/` or an embedded object `Object N` (with an optional `./`),
/// without `%`, `?`, `#`, `:` or `&`; elements of dynamic data exchange are refused. Hyperlinks
/// (`text:a`, `draw:a`) are exempt, and in a `meta.xml` the note of the template a document
/// was made from (`meta:template`, removed when filling); both told by namespace, not prefix.
fn odt_external_link(
    bytes: &[u8],
    names: &std::collections::BTreeSet<String>,
    is_meta: bool,
) -> bool {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return true;
    };
    let Ok(nodes) = parse_xml("odt", text) else {
        return true;
    };
    let inside = |href: &str| {
        let inner = href
            .trim()
            .strip_prefix("./")
            .unwrap_or(href.trim())
            .trim_end_matches('/');
        let allowed_place = inner.starts_with("Pictures/")
            || inner.starts_with("ObjectReplacements/")
            || inner.starts_with("Object ");
        allowed_place
            && !inner.contains(['%', '?', '#', ':', '&', '\\'])
            && crate::check_asset_name(inner).is_ok()
            && (names.contains(inner) || names.iter().any(|n| n.starts_with(&format!("{inner}/"))))
    };
    fn walk(
        nodes: &[Node],
        scope: &BTreeMap<String, String>,
        is_meta: bool,
        inside: &dyn Fn(&str) -> bool,
    ) -> bool {
        nodes.iter().any(|n| {
            let Node::Elem(e) = n else { return false };
            let Some(attrs) = attributes(&e.attrs) else {
                return true;
            };
            let scope = scope_of(scope, &attrs);
            let (uri, name) = expanded(&scope, &e.name);
            if ODF_DDE.contains(&name) {
                return true;
            }
            if !is_meta && name == "template" && uri == ODF_META {
                return true;
            }
            let exempt = (name == "a" && (uri == ODF_TEXT || uri == ODF_DRAW))
                || (is_meta && name == "template" && uri == ODF_META);
            let outside = !exempt
                && attrs
                    .iter()
                    .any(|(k, v)| !is_xmlns(k) && ODF_LINK_ATTRS.contains(&local(k)) && !inside(v));
            outside || walk(&e.children, &scope, is_meta, inside)
        })
    }
    walk(&nodes, &BTreeMap::new(), is_meta, &inside)
}

/// A `meta.xml` without `meta:template` (told by namespace): the note of the template a
/// document was made from points into someone's file system and has no place in a generated
/// document.
fn strip_meta_template(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut nodes = parse_xml("meta.xml", std::str::from_utf8(bytes).ok()?).ok()?;
    fn strip(nodes: &mut Vec<Node>, scope: &BTreeMap<String, String>) {
        nodes.retain(|n| match n {
            Node::Elem(e) => {
                let attrs = attributes(&e.attrs).unwrap_or_default();
                let inner = scope_of(scope, &attrs);
                expanded(&inner, &e.name) != (ODF_META, "template")
            }
            _ => true,
        });
        for n in nodes.iter_mut() {
            if let Node::Elem(e) = n {
                let attrs = attributes(&e.attrs).unwrap_or_default();
                let inner = scope_of(scope, &attrs);
                strip(&mut e.children, &inner);
            }
        }
    }
    strip(&mut nodes, &BTreeMap::new());
    let mut out = String::new();
    to_xml(&nodes, &mut out);
    Some(out.into_bytes())
}

/// Adds the image files to the ODF manifest.
fn add_manifest(manifest: &[u8], media: &[(&str, &str)]) -> Result<Vec<u8>> {
    let part = "META-INF/manifest.xml";
    let text = std::str::from_utf8(manifest).map_err(|_| bad_xml(part, "not UTF-8"))?;
    let mut nodes = parse_xml(part, text)?;
    let root = nodes
        .iter_mut()
        .find_map(|n| match n {
            Node::Elem(e) if e.name == "manifest:manifest" => Some(e),
            _ => None,
        })
        .ok_or_else(|| bad_xml(part, "no manifest element"))?;
    for (path, ext) in media {
        root.children.push(Node::Raw(format!(
            "<manifest:file-entry manifest:full-path=\"{path}\" manifest:media-type=\"image/{ext}\"/>"
        )));
    }
    let mut out = String::new();
    to_xml(&nodes, &mut out);
    Ok(out.into_bytes())
}

fn rels_path(part: &str) -> String {
    let (dir, file) = part.rsplit_once('/').unwrap_or(("", part));
    format!("{dir}/_rels/{file}.rels")
}

fn add_relationships(part: &str, existing: Option<&[u8]>, images: &[ImageUse]) -> Result<Vec<u8>> {
    let rp = rels_path(part);
    let mut nodes = match existing {
        Some(b) => parse_xml(
            &rp,
            std::str::from_utf8(b).map_err(|_| bad_xml(&rp, "not UTF-8"))?,
        )?,
        None => parse_xml(
            &rp,
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"></Relationships>",
        )?,
    };
    let root = nodes
        .iter_mut()
        .find_map(|n| match n {
            Node::Elem(e) if e.name == "Relationships" => Some(e),
            _ => None,
        })
        .ok_or_else(|| bad_xml(&rp, "no Relationships element"))?;
    for img in images {
        let taken = root.children.iter().any(
            |c| matches!(c, Node::Elem(e) if e.attrs.contains(&format!("Id=\"{}\"", img.rel_id))),
        );
        if taken {
            return Err(bad_xml(
                &rp,
                format!("relationship id {} is already used", img.rel_id),
            ));
        }
        root.children.push(Node::Raw(format!(
            "<Relationship Id=\"{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/image\" Target=\"{}\"/>",
            img.rel_id, img.media_path
        )));
    }
    let mut out = String::new();
    to_xml(&nodes, &mut out);
    Ok(out.into_bytes())
}

fn add_content_types(types: &[u8], exts: &[&str]) -> Result<Vec<u8>> {
    let part = "[Content_Types].xml";
    let text = std::str::from_utf8(types).map_err(|_| bad_xml(part, "not UTF-8"))?;
    let mut nodes = parse_xml(part, text)?;
    let root = nodes
        .iter_mut()
        .find_map(|n| match n {
            Node::Elem(e) if e.name == "Types" => Some(e),
            _ => None,
        })
        .ok_or_else(|| bad_xml(part, "no Types element"))?;
    for ext in exts {
        let known = root.children.iter().any(|c| match c {
            Node::Elem(e) if e.name == "Default" => {
                let a = e.attrs.to_ascii_lowercase();
                a.contains(&format!("extension=\"{ext}\""))
                    || a.contains(&format!("extension='{ext}'"))
            }
            _ => false,
        });
        if !known {
            root.children.push(Node::Raw(format!(
                "<Default Extension=\"{ext}\" ContentType=\"image/{ext}\"/>"
            )));
        }
    }
    let mut out = String::new();
    to_xml(&nodes, &mut out);
    Ok(out.into_bytes())
}

/// The context the template sees: the keys of the data object at the top level, plus
/// `data` (the whole data), `today` and `locale` from the options. These three names win
/// over keys of the same name in the data; such keys stay readable as `data.today` and so on.
pub(crate) fn context(data: &serde_json::Value, options: &Options) -> serde_json::Value {
    let mut map = match data {
        serde_json::Value::Object(m) => m.clone(),
        _ => serde_json::Map::new(),
    };
    map.insert("data".into(), data.clone());
    map.insert("today".into(), options.today.clone().into());
    map.insert("locale".into(), options.locale.clone().into());
    serde_json::Value::Object(map)
}

/// Turns one XML part into template source.
/// Turns one XML part into template source; also says whether it carries tags.
fn prepare_part(d: &Dialect, part: &str, xml: &str) -> Result<(String, bool)> {
    let mut nodes = parse_xml(part, xml)?;
    normalize(d, part, &mut nodes)?;
    lift(d, &mut nodes, false);
    let mut src = String::with_capacity(xml.len());
    to_template(d, &nodes, &mut src, false);
    Ok((src, has_tags(d, &nodes, false)))
}

/// Checks a template without data: tags closed, syntax right. Returns the names of the
/// parts that carry tags.
pub fn check(template: &[u8], options: &Options) -> Result<Vec<String>> {
    check_with(&DOCX, template, options)
}

pub(crate) fn check_with(
    d: &'static Dialect,
    template: &[u8],
    options: &Options,
) -> Result<Vec<String>> {
    let entries = read_archive(d, template, &options.limits)?;
    check_part_count(d, &entries)?;
    let env = make_env(d, options, Arc::new(Assets::new()), Arc::default());
    let mut with_tags = vec![];
    for (name, bytes) in &entries {
        if !is_template_part(d, name) {
            continue;
        }
        let xml = std::str::from_utf8(bytes).map_err(|_| bad_xml(name, "not UTF-8"))?;
        let (src, tags) = prepare_part(d, name, xml)?;
        if tags {
            with_tags.push(name.clone());
        }
        env.template_from_str(&src)
            .map_err(|e| render_error(name, &src, &e))?;
    }
    Ok(with_tags)
}

/// Fills a DOCX template with data and returns the new DOCX.
pub fn fill(
    template: &[u8],
    data: &serde_json::Value,
    assets: &Assets,
    options: &Options,
) -> Result<Vec<u8>> {
    fill_with(&DOCX, template, data, assets, options)
}

pub(crate) fn fill_with(
    d: &'static Dialect,
    template: &[u8],
    data: &serde_json::Value,
    assets: &Assets,
    options: &Options,
) -> Result<Vec<u8>> {
    let entries = read_archive(d, template, &options.limits)?;
    check_part_count(d, &entries)?;
    let images = Arc::new(Mutex::new(ImageState {
        taken: entries.iter().map(|(n, _)| n.clone()).collect(),
        ..ImageState::default()
    }));
    let env = make_env(d, options, Arc::new(assets.clone()), images.clone());
    let ctx = Value::from(minijinja::value::Serde(context(data, options)));

    let mut out_entries: Vec<(String, Vec<u8>)> = vec![];
    let mut total_out = 0u64;
    for (name, bytes) in &entries {
        if !is_template_part(d, name) {
            let bytes = if d.odt && (name == "meta.xml" || name.ends_with("/meta.xml")) {
                strip_meta_template(bytes).ok_or_else(|| bad_xml(name, "does not parse"))?
            } else {
                bytes.clone()
            };
            out_entries.push((name.clone(), bytes));
            continue;
        }
        let xml = std::str::from_utf8(bytes).map_err(|_| bad_xml(name, "not UTF-8"))?;
        let (src, _) = prepare_part(d, name, xml)?;
        images.lock().expect("not poisoned").current_part = name.clone();
        let tmpl = env
            .template_from_str(&src)
            .map_err(|e| render_error(name, &src, &e))?;
        let mut capped = CappedWriter {
            buf: Vec::new(),
            cap: options.limits.max_part_bytes as usize,
        };
        tmpl.render_captured_to(&ctx, &mut capped)
            .map(drop)
            .map_err(|e| {
                if capped.buf.len() > capped.cap {
                    Error::new(
                        "docx.too_large",
                        format!("{name}: the filled part exceeds the size limit"),
                    )
                    .hint("Look for loops over large data.")
                } else {
                    render_error(name, &src, &e)
                }
            })?;
        total_out += capped.buf.len() as u64;
        if total_out > options.limits.max_total_bytes {
            return Err(Error::new(
                "docx.too_large",
                "the filled document exceeds the size limit",
            )
            .hint("Look for loops over large data."));
        }
        let rendered =
            String::from_utf8(capped.buf).map_err(|_| bad_xml(name, "output is not UTF-8"))?;
        // A loop that opens in one element and closes in another breaks the XML; say so
        // here rather than handing Word a broken file.
        parse_xml(name, &rendered).map_err(|e| {
            Error::new("docx.broken_structure", format!("{name}: the filled part is not well-formed ({})", e.description))
                .hint("A {% for %} or {% if %} must start and end in the same paragraph, or use {%p %} / {%tr %} for whole paragraphs and rows.")
        })?;
        out_entries.push((name.clone(), rendered.into_bytes()));
    }

    let st = images.lock().expect("not poisoned");
    if d.odt {
        // Images: files under Pictures/, listed in the manifest.
        let media: Vec<(&str, &str)> = st
            .media
            .values()
            .map(|m| (m.path.as_str(), m.ext))
            .collect();
        if !media.is_empty() {
            let e = out_entries
                .iter_mut()
                .find(|(n, _)| n == "META-INF/manifest.xml")
                .ok_or_else(|| bad_xml("META-INF/manifest.xml", "missing"))?;
            e.1 = add_manifest(&e.1, &media)?;
        }
        for m in st.media.values() {
            out_entries.push((m.path.clone(), m.bytes.clone()));
        }
    }
    // DOCX images: relationships per part, media files, content types (none for ODF, whose
    // image() records no relationships).
    let mut exts: Vec<&str> = vec![];
    for (part, uses) in &st.by_part {
        let rp = rels_path(part);
        let pos = out_entries.iter().position(|(n, _)| *n == rp);
        let uses: Vec<ImageUse> = uses.iter().map(|(_, u)| u.clone()).collect();
        let new = add_relationships(part, pos.map(|i| out_entries[i].1.as_slice()), &uses)?;
        match pos {
            Some(i) => out_entries[i].1 = new,
            None => out_entries.push((rp, new)),
        }
    }
    for m in st.media.values().filter(|_| !d.odt) {
        out_entries.push((format!("word/{}", m.path), m.bytes.clone()));
        if !exts.contains(&m.ext) {
            exts.push(m.ext);
        }
    }
    if !exts.is_empty() {
        let e = out_entries
            .iter_mut()
            .find(|(n, _)| n == "[Content_Types].xml")
            .ok_or_else(|| bad_xml("[Content_Types].xml", "missing"))?;
        e.1 = add_content_types(&e.1, &exts)?;
    }
    drop(st);

    let mut buf = Cursor::new(Vec::new());
    {
        let mut zw = zip::ZipWriter::new(&mut buf);
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .last_modified_time(zip::DateTime::default());
        // [Content_Types].xml first, as Word writes it; ODF needs `mimetype` first and stored.
        let first = if d.odt {
            "mimetype"
        } else {
            "[Content_Types].xml"
        };
        out_entries.sort_by_key(|(n, _)| n != first);
        for (name, bytes) in &out_entries {
            let opts = if name == "mimetype" {
                opts.compression_method(zip::CompressionMethod::Stored)
            } else {
                opts
            };
            zw.start_file(name.as_str(), opts)
                .map_err(|e| Error::new("docx.write_failed", e.to_string()))?;
            zw.write_all(bytes)
                .map_err(|e| Error::new("docx.write_failed", e.to_string()))?;
        }
        zw.finish()
            .map_err(|e| Error::new("docx.write_failed", e.to_string()))?;
    }
    Ok(buf.into_inner())
}

/// The text of the document body, paragraphs separated by newlines. For tests and checks.
pub fn body_text(docx: &[u8]) -> Result<String> {
    let entries = read_archive(&DOCX, docx, &Limits::default())?;
    let (_, doc) = entries
        .iter()
        .find(|(n, _)| n == "word/document.xml")
        .expect("checked");
    let nodes = parse_xml("word/document.xml", &String::from_utf8_lossy(doc))?;
    fn walk(nodes: &[Node], out: &mut String) {
        for n in nodes {
            if let Node::Elem(e) = n {
                match e.name.as_str() {
                    "w:t" => {
                        for c in &e.children {
                            if let Node::Text(t) = c {
                                out.push_str(t);
                            }
                        }
                    }
                    "w:br" => out.push('\n'),
                    "w:tab" => out.push('\t'),
                    "w:pPr" | "w:rPr" => {}
                    _ => {
                        walk(&e.children, out);
                        if e.name == "w:p" {
                            out.push('\n');
                        }
                    }
                }
            }
        }
    }
    let mut out = String::new();
    walk(&nodes, &mut out);
    Ok(out)
}

/// Converts a DOCX into a PDF in pure Rust (layout by Typst through `office2pdf`). The
/// layout follows Word closely for letters and invoices, not exactly; fonts the document
/// names must be among `fonts` or Typst's bundled fonts.
#[cfg(feature = "docx-pdf")]
pub fn to_pdf(docx: &[u8], fonts: &[Vec<u8>], pdf_a: bool) -> Result<Vec<u8>> {
    let opts = office2pdf::config::ConvertOptions {
        font_bytes: fonts.to_vec(),
        pdf_standard: pdf_a.then_some(office2pdf::config::PdfStandard::PdfA2b),
        ..Default::default()
    };
    let result = office2pdf::convert_bytes(docx, office2pdf::config::Format::Docx, &opts)
        .map_err(|e| Error::new("docx.pdf_failed", e.to_string()))?;
    Ok(result.pdf)
}
