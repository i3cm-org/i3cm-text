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
enum Node {
    Elem(Elem),
    /// Character data, unescaped.
    Text(String),
    /// Markup to emit as it is (declarations, comments, processing instructions, lifted tags).
    Raw(String),
}

#[derive(Debug, Clone)]
struct Elem {
    name: String,
    /// Attributes as written in the source, including the leading whitespace.
    attrs: String,
    children: Vec<Node>,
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
            let code = match num.strip_prefix('x') {
                Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                None => num.parse().ok()?,
            };
            char::from_u32(code)?.to_string()
        }
    })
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

fn parse_xml(part: &str, xml: &str) -> Result<Vec<Node>> {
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
            Event::End(_) => {
                let done = stack.pop().expect("balanced");
                let parent = stack
                    .last_mut()
                    .ok_or_else(|| bad_xml(part, "unbalanced end tag"))?;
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

fn escape_text(s: &str, out: &mut String) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            c => out.push(c),
        }
    }
}

/// Serialises nodes as template source: text outside tags is escaped, the tags themselves
/// are emitted as they are, so that the engine reads `a < b` and not `a &lt; b`.
fn to_template(nodes: &[Node], out: &mut String) {
    for node in nodes {
        match node {
            Node::Raw(r) => out.push_str(r),
            Node::Text(t) => {
                for (is_tag, seg) in split_tags(t) {
                    if is_tag {
                        out.push_str(seg)
                    } else {
                        escape_text(seg, out)
                    }
                }
            }
            Node::Elem(e) => {
                let attrs = if e.name == "w:t" && !e.attrs.contains("xml:space") {
                    format!(" xml:space=\"preserve\"{}", e.attrs)
                } else {
                    e.attrs.clone()
                };
                if e.children.is_empty() {
                    out.push_str(&format!("<{}{}/>", e.name, attrs));
                } else {
                    out.push_str(&format!("<{}{}>", e.name, attrs));
                    to_template(&e.children, out);
                    out.push_str(&format!("</{}>", e.name));
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------------------
// Tags in text.

const OPENERS: [(&str, &str); 3] = [("{{", "}}"), ("{%", "%}"), ("{#", "#}")];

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

fn texts_mut<'a>(e: &'a mut Elem, out: &mut Vec<&'a mut String>) {
    for child in e.children.iter_mut() {
        if let Node::Elem(c) = child {
            if c.name == "w:p" {
                continue; // nested paragraphs (text boxes) are handled on their own
            }
            if c.name == "w:t" {
                if c.children.is_empty() {
                    c.children.push(Node::Text(String::new()));
                }
                for t in c.children.iter_mut() {
                    if let Node::Text(s) = t {
                        out.push(s);
                    }
                }
            } else {
                texts_mut(c, out);
            }
        }
    }
}

/// Moves every tag of a paragraph into the text element where it starts.
fn normalize_paragraph(part: &str, p: &mut Elem) -> Result<()> {
    let mut texts = vec![];
    texts_mut(p, &mut texts);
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
        .hint("Close the tag with }}, %} or #} in the same paragraph.")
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
    for (i, t) in texts.iter_mut().enumerate() {
        **t = chars
            .iter()
            .filter(|(_, o)| *o == i)
            .map(|(c, _)| *c)
            .collect();
    }
    Ok(())
}

fn normalize(part: &str, nodes: &mut [Node]) -> Result<()> {
    for node in nodes.iter_mut() {
        if let Node::Elem(e) = node {
            normalize(part, &mut e.children)?;
            if e.name == "w:p" {
                normalize_paragraph(part, e)?;
            }
        }
    }
    Ok(())
}

fn all_text(e: &Elem, out: &mut String) {
    for child in &e.children {
        match child {
            Node::Elem(c) if c.name == "w:t" => {
                for t in &c.children {
                    if let Node::Text(s) = t {
                        out.push_str(s);
                    }
                }
            }
            Node::Elem(c) => all_text(c, out),
            _ => {}
        }
    }
}

/// If the element carries a block tag for `kind` (`tr` or `p`), returns the tag to put in
/// its place: `{%tr x %}` anywhere in it, or a single `{% x %}` as its only text.
fn block_tag(e: &Elem, kind: &str) -> Option<String> {
    let mut text = String::new();
    all_text(e, &mut text);
    let explicit = format!("{{%{kind} ");
    let explicit_trim = format!("{{%-{kind} ");
    if let Some(start) = text.find(&explicit).or_else(|| text.find(&explicit_trim)) {
        let end = start + text[start..].find("%}")? + 2;
        let inner = &text[start + 2 + kind.len()..end - 2];
        return Some(format!("{{%{inner}%}}"));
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

fn lift(nodes: &mut [Node]) {
    for node in nodes.iter_mut() {
        let replace = match node {
            Node::Elem(e) if e.name == "w:tr" => block_tag(e, "tr"),
            Node::Elem(e) if e.name == "w:p" => block_tag(e, "p"),
            _ => None,
        };
        if let Some(tag) = replace {
            *node = Node::Raw(tag);
        } else if let Node::Elem(e) = node {
            lift(&mut e.children);
        }
    }
}

// ---------------------------------------------------------------------------------------
// Rendering.

const BREAK: &str = "</w:t><w:br/><w:t xml:space=\"preserve\">";
const TAB: &str = "</w:t><w:tab/><w:t xml:space=\"preserve\">";

fn write_value(out: &mut String, s: &str) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\n' => out.push_str(BREAK),
            '\r' => {}
            '\t' => out.push_str(TAB),
            c if (c as u32) < 0x20 => {} // not allowed in XML 1.0
            c => out.push(c),
        }
    }
}

#[derive(Debug, Clone)]
struct ImageUse {
    rel_id: String,
    media_path: String,
    bytes: Vec<u8>,
    ext: String,
}

#[derive(Default)]
struct ImageState {
    /// Images per part, in the order they were placed.
    by_part: BTreeMap<String, Vec<ImageUse>>,
    counter: usize,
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

fn make_env(
    options: &Options,
    assets: Arc<Assets>,
    images: Arc<Mutex<ImageState>>,
) -> Environment<'static> {
    let mut env = Environment::new();
    env.set_undefined_behavior(UndefinedBehavior::SemiStrict);
    env.set_fuel(Some(options.limits.jinja_fuel));
    env.set_recursion_limit(64);
    env.set_formatter(|out, _state, value| {
        if value.is_safe() {
            return out
                .write_str(value.as_str().unwrap_or_default())
                .map_err(minijinja::Error::from);
        }
        if value.is_none() {
            return Ok(());
        }
        let mut s = String::new();
        write_value(&mut s, &value.to_string());
        out.write_str(&s).map_err(minijinja::Error::from)
    });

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
            Ok(format::number(as_number(&v)?, decimals.unwrap_or(2), &loc))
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
    env.add_function(
        "image",
        move |name: String, kwargs: Kwargs| -> std::result::Result<Value, minijinja::Error> {
            let width_mm: Option<f64> = kwargs.get("width_mm")?;
            let height_mm: Option<f64> = kwargs.get("height_mm")?;
            kwargs.assert_all_used()?;
            let fail = |m: String| minijinja::Error::new(minijinja::ErrorKind::InvalidOperation, m);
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
                (Some(w), Some(h)) => (w * 36000.0, h * 36000.0),
                (Some(w), None) => (w * 36000.0, w * 36000.0 * h_px / w_px),
                (None, Some(h)) => (h * 36000.0 * w_px / h_px, h * 36000.0),
                (None, None) => (w_px * 9525.0, h_px * 9525.0),
            };
            let mut st = images.lock().expect("not poisoned");
            st.counter += 1;
            let n = st.counter;
            let use_ = ImageUse {
                rel_id: format!("rIdI3cm{n}"),
                media_path: format!("media/i3cm-image-{n}.{ext}"),
                bytes: bytes.clone(),
                ext: ext.to_owned(),
            };
            let markup = image_markup(n, &use_.rel_id, &name, cx as u64, cy as u64);
            let part = st.current_part.clone();
            st.by_part.entry(part).or_default().push(use_);
            Ok(Value::from_safe_string(markup))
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

fn is_template_part(name: &str) -> bool {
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
fn read_archive(bytes: &[u8], limits: &Limits) -> Result<Vec<(String, Vec<u8>)>> {
    if bytes.len() > limits.max_template_bytes {
        return Err(Error::new(
            "docx.too_large",
            "template exceeds the size limit",
        ));
    }
    let bad = |e: zip::result::ZipError| {
        Error::new("docx.bad_archive", format!("not a DOCX archive: {e}"))
            .hint("Save the template as Word document (.docx).")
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
    if !entries.iter().any(|(n, _)| n == "word/document.xml") {
        return Err(
            Error::new("docx.bad_archive", "word/document.xml is missing")
                .hint("Save the template as Word document (.docx)."),
        );
    }
    Ok(entries)
}

fn rels_path(part: &str) -> String {
    let (dir, file) = part.rsplit_once('/').unwrap_or(("", part));
    format!("{dir}/_rels/{file}.rels")
}

fn add_relationships(existing: Option<&[u8]>, images: &[ImageUse]) -> Vec<u8> {
    let mut rels: String = existing
        .map(|b| String::from_utf8_lossy(b).into_owned())
        .unwrap_or_else(|| {
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"></Relationships>".into()
        });
    let mut add = String::new();
    for img in images {
        add.push_str(&format!(
            "<Relationship Id=\"{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/image\" Target=\"{}\"/>",
            img.rel_id, img.media_path
        ));
    }
    if let Some(at) = rels.rfind("</Relationships>") {
        rels.insert_str(at, &add);
    }
    rels.into_bytes()
}

fn add_content_types(types: &[u8], exts: &[&str]) -> Vec<u8> {
    let mut s = String::from_utf8_lossy(types).into_owned();
    for ext in exts {
        let needle = format!("Extension=\"{ext}\"");
        if !s.to_ascii_lowercase().contains(&needle) {
            let entry = format!("<Default Extension=\"{ext}\" ContentType=\"image/{ext}\"/>");
            if let Some(at) = s.rfind("</Types>") {
                s.insert_str(at, &entry);
            }
        }
    }
    s.into_bytes()
}

/// The context the template sees: the keys of the data object at the top level, plus
/// `data` (the whole), `today` and `locale`.
fn context(data: &serde_json::Value, options: &Options) -> serde_json::Value {
    let mut map = match data {
        serde_json::Value::Object(m) => m.clone(),
        _ => serde_json::Map::new(),
    };
    map.insert("data".into(), data.clone());
    map.entry("today")
        .or_insert_with(|| options.today.clone().into());
    map.entry("locale")
        .or_insert_with(|| options.locale.clone().into());
    serde_json::Value::Object(map)
}

/// Turns one XML part into template source.
fn prepare_part(part: &str, xml: &str) -> Result<String> {
    let mut nodes = parse_xml(part, xml)?;
    normalize(part, &mut nodes)?;
    lift(&mut nodes);
    let mut src = String::with_capacity(xml.len());
    to_template(&nodes, &mut src);
    Ok(src)
}

/// Checks a template without data: tags closed, syntax right. Returns the names of the
/// parts that carry tags.
pub fn check(template: &[u8], options: &Options) -> Result<Vec<String>> {
    let entries = read_archive(template, &options.limits)?;
    let env = make_env(options, Arc::new(Assets::new()), Arc::default());
    let mut with_tags = vec![];
    for (name, bytes) in &entries {
        if !is_template_part(name) {
            continue;
        }
        let xml = std::str::from_utf8(bytes).map_err(|_| bad_xml(name, "not UTF-8"))?;
        let src = prepare_part(name, xml)?;
        if src.contains("{{") || src.contains("{%") {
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
    let entries = read_archive(template, &options.limits)?;
    let images = Arc::new(Mutex::new(ImageState::default()));
    let env = make_env(options, Arc::new(assets.clone()), images.clone());
    let ctx = Value::from(minijinja::value::Serde(context(data, options)));

    let mut out_entries: Vec<(String, Vec<u8>)> = vec![];
    for (name, bytes) in &entries {
        if !is_template_part(name) {
            out_entries.push((name.clone(), bytes.clone()));
            continue;
        }
        let xml = std::str::from_utf8(bytes).map_err(|_| bad_xml(name, "not UTF-8"))?;
        let src = prepare_part(name, xml)?;
        images.lock().expect("not poisoned").current_part = name.clone();
        let tmpl = env
            .template_from_str(&src)
            .map_err(|e| render_error(name, &src, &e))?;
        let rendered = tmpl
            .render(&ctx)
            .map_err(|e| render_error(name, &src, &e))?;
        // A loop that opens in one element and closes in another breaks the XML; say so
        // here rather than handing Word a broken file.
        parse_xml(name, &rendered).map_err(|e| {
            Error::new("docx.broken_structure", format!("{name}: the filled part is not well-formed ({})", e.description))
                .hint("A {% for %} or {% if %} must start and end in the same paragraph, or use {%p %} / {%tr %} for whole paragraphs and rows.")
        })?;
        out_entries.push((name.clone(), rendered.into_bytes()));
    }

    // Images: relationships per part, media files, content types.
    let st = images.lock().expect("not poisoned");
    let mut exts: Vec<&str> = vec![];
    for (part, uses) in &st.by_part {
        let rp = rels_path(part);
        let pos = out_entries.iter().position(|(n, _)| *n == rp);
        let new = add_relationships(pos.map(|i| out_entries[i].1.as_slice()), uses);
        match pos {
            Some(i) => out_entries[i].1 = new,
            None => out_entries.push((rp, new)),
        }
        for u in uses {
            out_entries.push((format!("word/{}", u.media_path), u.bytes.clone()));
            if !exts.contains(&u.ext.as_str()) {
                exts.push(&u.ext);
            }
        }
    }
    if !exts.is_empty()
        && let Some(e) = out_entries
            .iter_mut()
            .find(|(n, _)| n == "[Content_Types].xml")
    {
        e.1 = add_content_types(&e.1, &exts);
    }
    drop(st);

    let mut buf = Cursor::new(Vec::new());
    {
        let mut zw = zip::ZipWriter::new(&mut buf);
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .last_modified_time(zip::DateTime::default());
        // [Content_Types].xml first, as Word writes it.
        out_entries.sort_by_key(|(n, _)| n != "[Content_Types].xml");
        for (name, bytes) in &out_entries {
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
    let entries = read_archive(docx, &Limits::default())?;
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
