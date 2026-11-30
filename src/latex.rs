//! LaTeX templates: a `.tex` file with placeholders, filled with data into a LaTeX source that
//! a TeX engine (pdfLaTeX) turns into PDF.
//!
//! Placeholders use a syntax that does not clash with LaTeX: `\VAR{ customer.name }` for a
//! value, `\BLOCK{ for item in items }` … `\BLOCK{ endfor }` for loops and conditions,
//! `\#{ … }` for comments. Every value is escaped for LaTeX (`& % $ # _ { } ~ ^ \ < > | "`,
//! line feeds become `\newline{}`), so data never turn into commands. The filters `money`,
//! `number` and `date` are those of the other engines; `image("logo.png", width_mm=40)`
//! places an asset with `\includegraphics`.
//!
//! The PDF standard comes from the options: for PDF/A the engine puts
//! `\DocumentMetadata{pdfstandard=…}` before `\documentclass`; a template may not set its own.
//! Running TeX is not part of this module: the worker runs pdfLaTeX without shell escape and
//! with file access limited to its working directory.

use std::sync::Arc;

use minijinja::syntax::SyntaxConfig;
use minijinja::value::{Kwargs, Value};
use minijinja::{Environment, UndefinedBehavior};

use crate::docx::{CappedWriter, add_format_filters, context};
use crate::{Assets, Error, Options, Result};

/// Image files pdfLaTeX can include.
const IMAGE_TYPES: [&str; 4] = ["png", "jpg", "jpeg", "pdf"];

/// The PDF standards `\DocumentMetadata` is given.
fn pdf_standard(name: &str) -> Option<&'static str> {
    match name.to_ascii_lowercase().as_str() {
        "a-2b" => Some("a-2b"),
        "a-3b" => Some("a-3b"),
        _ => None,
    }
}

/// A value written into LaTeX: every character with a meaning of its own is replaced by a
/// command that prints it.
pub fn escape(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '\\' => o.push_str("\\textbackslash{}"),
            '{' => o.push_str("\\{"),
            '}' => o.push_str("\\}"),
            '#' => o.push_str("\\#"),
            '$' => o.push_str("\\$"),
            '%' => o.push_str("\\%"),
            '&' => o.push_str("\\&"),
            '_' => o.push_str("\\_"),
            '~' => o.push_str("\\textasciitilde{}"),
            '^' => o.push_str("\\textasciicircum{}"),
            '<' => o.push_str("\\textless{}"),
            '>' => o.push_str("\\textgreater{}"),
            '|' => o.push_str("\\textbar{}"),
            '"' => o.push_str("\\textquotedbl{}"),
            '\n' => o.push_str("\\newline{}"),
            // other control characters have no place in a document
            c if c.is_control() => {}
            c => o.push(c),
        }
    }
    o
}

/// LaTeX made by `image()`: the only output the formatter writes unescaped.
#[derive(Debug)]
struct Markup(String);

impl minijinja::value::Object for Markup {}

fn syntax() -> SyntaxConfig {
    SyntaxConfig::builder()
        .block_delimiters("\\BLOCK{", "}")
        .variable_delimiters("\\VAR{", "}")
        .comment_delimiters("\\#{", "}")
        .build()
        .expect("valid delimiters")
}

fn bad(what: impl Into<String>) -> Error {
    Error::new("latex.bad_template", what.into())
}

fn make_env(options: &Options, assets: Arc<Assets>) -> Environment<'static> {
    let mut env = Environment::new();
    env.set_syntax(syntax());
    env.set_undefined_behavior(UndefinedBehavior::SemiStrict);
    env.set_fuel(Some(options.limits.jinja_fuel));
    env.set_recursion_limit(64);
    for f in ["safe", "escape", "e"] {
        env.remove_filter(f);
    }
    env.set_formatter(|out, _state, value| {
        if let Some(m) = value.downcast_object_ref::<Markup>() {
            return out.write_str(&m.0).map_err(minijinja::Error::from);
        }
        if value.is_none() {
            return Ok(());
        }
        out.write_str(&escape(&value.to_string()))
            .map_err(minijinja::Error::from)
    });
    add_format_filters(&mut env, options);
    env.add_function(
        "image",
        move |name: String, kwargs: Kwargs| -> std::result::Result<Value, minijinja::Error> {
            let width_mm: Option<f64> = kwargs.get("width_mm")?;
            let height_mm: Option<f64> = kwargs.get("height_mm")?;
            kwargs.assert_all_used()?;
            let fail = |m: String| minijinja::Error::new(minijinja::ErrorKind::InvalidOperation, m);
            crate::check_asset_name(&name).map_err(|e| fail(e.description))?;
            // the name goes into \includegraphics as it is: plain characters only
            if !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-/".contains(&b))
            {
                return Err(fail(format!(
                    "image: {name}: use letters, digits, '.', '_', '-' and '/' only"
                )));
            }
            let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
            if !IMAGE_TYPES.contains(&ext.as_str()) {
                return Err(fail(format!("image: {name}: PNG, JPEG or PDF only")));
            }
            if !assets.contains_key(&name) {
                return Err(fail(format!("no asset named {name}")));
            }
            let mut opts = vec![];
            for (key, v) in [("width", width_mm), ("height", height_mm)] {
                if let Some(v) = v {
                    if !(v.is_finite() && v > 0.0 && v <= 2000.0) {
                        return Err(fail(format!(
                            "image: {key}_mm must be above 0 and at most 2000"
                        )));
                    }
                    opts.push(format!("{key}={v:.2}mm"));
                }
            }
            if opts.len() == 2 {
                opts.push("keepaspectratio=false".into());
            }
            Ok(Value::from_object(Markup(format!(
                "\\includegraphics[{}]{{{name}}}",
                opts.join(",")
            ))))
        },
    );
    env
}

/// Fills a LaTeX template with data. The result is the LaTeX source of the document, with
/// `\DocumentMetadata` for the PDF standard of the options.
pub fn fill(
    template: &[u8],
    data: &serde_json::Value,
    assets: &Assets,
    options: &Options,
) -> Result<String> {
    if template.len() > options.limits.max_template_bytes {
        return Err(Error::new(
            "latex.too_large",
            "template exceeds the size limit",
        ));
    }
    let src = std::str::from_utf8(template)
        .map_err(|_| bad("the template is not UTF-8").hint("Save the .tex file as UTF-8."))?;
    if !src.contains("\\documentclass") {
        return Err(bad("the template has no \\documentclass").hint(
            "A LaTeX template is a whole document, from \\documentclass to \\end{document}.",
        ));
    }
    if src.contains("DocumentMetadata") {
        return Err(bad("the template sets \\DocumentMetadata itself").hint(
            "Remove it; the PDF standard comes from the template's settings (pdfStandard).",
        ));
    }
    let metadata = match options.pdf_standard.as_deref() {
        None => None,
        Some(s) => Some(pdf_standard(s).ok_or_else(|| {
            Error::new(
                "template.bad_option",
                format!("LaTeX writes PDF/A-2b or PDF/A-3b, not {s}"),
            )
            .hint("Use a-2b or a-3b, or no standard.")
        })?),
    };
    if options.e_invoice.is_some() {
        return Err(Error::new(
            "template.bad_option",
            "e-invoices are embedded by the Typst engine only",
        ));
    }
    let env = make_env(options, Arc::new(assets.clone()));
    let tmpl = env
        .template_from_str(src)
        .map_err(|e| render_error(src, &e))?;
    let ctx = Value::from(minijinja::value::Serde(context(data, options)));
    let mut capped = CappedWriter {
        buf: Vec::new(),
        cap: options.limits.max_part_bytes as usize,
    };
    tmpl.render_captured_to(&ctx, &mut capped)
        .map(drop)
        .map_err(|e| {
            if capped.buf.len() > capped.cap {
                Error::new(
                    "latex.too_large",
                    "the filled document exceeds the size limit",
                )
                .hint("Look for loops over large data.")
            } else {
                render_error(src, &e)
            }
        })?;
    let filled = String::from_utf8(capped.buf).map_err(|_| bad("output is not UTF-8"))?;
    Ok(match metadata {
        Some(standard) => {
            let lang = options.locale.split(['-', '_']).next().unwrap_or("de");
            let lang = if lang.bytes().all(|b| b.is_ascii_alphabetic()) && !lang.is_empty() {
                lang
            } else {
                "de"
            };
            format!("\\DocumentMetadata{{pdfstandard={standard}, lang={lang}}}\n{filled}")
        }
        None => filled,
    })
}

fn render_error(src: &str, err: &minijinja::Error) -> Error {
    let mut description = format!("{}", err.kind());
    if let Some(detail) = err.detail() {
        description.push_str(&format!(": {detail}"));
    }
    if let Some(line) = err.line() {
        description = format!("line {line}: {description}");
        if let Some(text) = src.lines().nth(line.saturating_sub(1)) {
            description.push_str(&format!(
                " in {}",
                text.trim().chars().take(120).collect::<String>()
            ));
        }
    }
    let hint = match err.kind() {
        minijinja::ErrorKind::UndefinedError => {
            "A field the template uses is missing in the data; test with `is defined` or `default`."
        }
        _ => "Check the \\VAR{…} and \\BLOCK{…} tags at the named line.",
    };
    Error::new("latex.render_failed", description).hint(hint)
}
