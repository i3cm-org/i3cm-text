//! ODT engine: fill an OpenDocument text template with the same tag language as DOCX
//! (`{{ … }}`, `{% … %}`, `{%p … %}`, `{%tr … %}`, the filters and `image()`), see
//! [`crate::docx`].
//!
//! What differs from DOCX is handled inside the shared engine: text lies directly in
//! `text:p`, `text:h`, `text:span` and `text:a`; tags split over spans are merged like Word's
//! runs; a line break becomes `text:line-break`, a tab `text:tab`, and runs of spaces are kept
//! with `text:s`; an image becomes an inline `draw:frame` with its file under `Pictures/`,
//! listed in `META-INF/manifest.xml`. Tags are evaluated in `content.xml` and `styles.xml`
//! (headers and footers live there). The `mimetype` entry stays first and uncompressed.
//! Links to files outside the package (linked images, objects, sections) are refused;
//! hyperlinks are allowed. Errors share the ids of the DOCX engine (`docx.*`).

use crate::docx::{self, Node, ODT};
use crate::{Assets, Limits, Options, Result};

/// Fills an ODT template with data and returns the new ODT.
pub fn fill(
    template: &[u8],
    data: &serde_json::Value,
    assets: &Assets,
    options: &Options,
) -> Result<Vec<u8>> {
    docx::fill_with(&ODT, template, data, assets, options)
}

/// Checks a template without data; returns the parts that carry tags.
pub fn check(template: &[u8], options: &Options) -> Result<Vec<String>> {
    docx::check_with(&ODT, template, options)
}

/// The text of `content.xml`, paragraphs separated by newlines. For tests and checks.
pub fn body_text(odt: &[u8]) -> Result<String> {
    let entries = docx::read_archive(&ODT, odt, &Limits::default())?;
    let (_, content) = entries
        .iter()
        .find(|(n, _)| n == "content.xml")
        .expect("checked");
    let nodes = docx::parse_xml("content.xml", &String::from_utf8_lossy(content))?;
    fn walk(nodes: &[Node], text_here: bool, out: &mut String) {
        for n in nodes {
            match n {
                Node::Text(t) if text_here => out.push_str(t),
                Node::Elem(e) => match e.name.as_str() {
                    "text:line-break" => out.push('\n'),
                    "text:tab" => out.push('\t'),
                    "text:s" => {
                        let count = e
                            .attrs
                            .split("text:c=\"")
                            .nth(1)
                            .and_then(|r| r.split('"').next())
                            .and_then(|c| c.parse::<usize>().ok())
                            .unwrap_or(1);
                        out.push_str(&" ".repeat(count));
                    }
                    name => {
                        let text = matches!(name, "text:p" | "text:h" | "text:span" | "text:a");
                        walk(&e.children, text, out);
                        if name == "text:p" || name == "text:h" {
                            out.push('\n');
                        }
                    }
                },
                _ => {}
            }
        }
    }
    let mut out = String::new();
    walk(&nodes, false, &mut out);
    Ok(out)
}
