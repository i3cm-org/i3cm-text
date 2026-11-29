//! Typst engine: compile a template with data into a PDF, without file system, network,
//! clock or packages.
//!
//! The template sees a virtual project:
//!
//! | path          | content                                   |
//! |---------------|-------------------------------------------|
//! | `/main.typ`   | the template                              |
//! | `/data.json`  | the data                                  |
//! | `/i3cm.typ`   | helpers: `data`, `money`, `number`, `date` |
//! | `/<asset>`    | every asset by its name (images, `.typ` includes, fonts) |
//!
//! Fonts are Typst's bundled fonts plus every asset ending in `.otf`, `.ttf`, `.ttc` or
//! `.otc`. Packages (`@preview/…`) and plugins (`.wasm`) are refused.

use std::collections::HashMap;

use serde_json::Value;
use typst::diag::{FileError, FileResult, PackageError, Severity, SourceDiagnostic};
use typst::foundations::{Binding, Bytes, Datetime, Dict, IntoValue, Value as TypstValue};
use typst::syntax::{FileId, RootedPath, Source, VirtualPath, VirtualRoot};
use typst::text::{Font, FontBook};
use typst::utils::LazyHash;
use typst::{Library, LibraryExt, World, WorldExt};
use typst_layout::PagedDocument;
use typst_pdf::{PdfOptions, PdfStandard, PdfStandards, Timestamp};

use crate::{Assets, Error, Options, Result};

const HELPERS: &str = include_str!("i3cm.typ");

/// The result of a Typst render.
#[derive(Debug, Clone)]
pub struct Rendered {
    pub pdf: Vec<u8>,
    pub pages: usize,
    /// Warnings of the compiler, one line each (`file:line:column: message`).
    pub warnings: Vec<String>,
}

/// Fonts are parsed once per process; they are the same for every document.
fn bundled_fonts() -> &'static [Font] {
    static FONTS: std::sync::OnceLock<Vec<Font>> = std::sync::OnceLock::new();
    FONTS.get_or_init(|| {
        #[cfg(feature = "bundled-fonts")]
        return typst_assets::fonts()
            .flat_map(|data| Font::iter(Bytes::new(data)))
            .collect();
        #[cfg(not(feature = "bundled-fonts"))]
        Vec::new()
    })
}

struct SandboxWorld {
    library: LazyHash<Library>,
    book: LazyHash<FontBook>,
    fonts: Vec<Font>,
    main: FileId,
    sources: HashMap<FileId, Source>,
    files: HashMap<FileId, Bytes>,
    today: Datetime,
}

fn project_id(path: &str) -> Option<FileId> {
    let vpath = VirtualPath::new(path).ok()?;
    Some(RootedPath::new(VirtualRoot::Project, vpath).intern())
}

impl SandboxWorld {
    fn new(
        template: &str,
        data: &Value,
        assets: &Assets,
        options: &Options,
        invoice_xml: Option<&str>,
    ) -> Result<Self> {
        if template.len() > options.limits.max_template_bytes {
            return Err(Error::new(
                "template.too_large",
                "template exceeds the size limit",
            ));
        }
        let (y, m, d) = crate::format::parse_date(&options.today).ok_or_else(|| {
            Error::new(
                "template.bad_option",
                format!("today is not a date: {}", options.today),
            )
            .hint("Pass the date as YYYY-MM-DD.")
        })?;
        let today = Datetime::from_ymd(y, m, d).ok_or_else(|| {
            Error::new(
                "template.bad_option",
                format!("today is not a date: {}", options.today),
            )
        })?;

        let mut inputs = Dict::new();
        inputs.insert("locale".into(), options.locale.as_str().into_value());
        inputs.insert("today".into(), options.today.as_str().into_value());
        let mut library = Library::builder().with_inputs(inputs).build();
        // `plugin()` runs WebAssembly given as a file or as bytes the template builds itself;
        // a tenant template must not run code. Replace it, also behind `std.plugin`.
        library
            .global
            .scope_mut()
            .bind("plugin".into(), Binding::detached(TypstValue::None));
        library.std = Binding::detached(library.global.clone());

        let mut fonts: Vec<Font> = bundled_fonts().to_vec();
        let mut sources = HashMap::new();
        let mut files = HashMap::new();
        let id = |p: &str| {
            project_id(p).ok_or_else(|| {
                Error::new("template.bad_asset", format!("not a valid asset name: {p}"))
                    .hint("Use a relative path such as logo.png or fonts/Brand.otf.")
            })
        };

        let main = id("/main.typ")?;
        let mut text = template.to_owned();
        if let Some(xml) = invoice_xml {
            // The e-invoice is attached by the engine, after the template's own content; the
            // template can read the file but not replace it (reserved name), and no other
            // attachment passes the check after layout.
            files.insert(
                id(&format!("/{}", crate::einvoice::FILE_NAME))?,
                Bytes::new(xml.as_bytes().to_vec()),
            );
            text.push_str(&format!(
                "\n#std.pdf.attach(\"/{}\", relationship: \"alternative\", mime-type: \"text/xml\", description: \"Factur-X invoice\")\n",
                crate::einvoice::FILE_NAME
            ));
        }
        sources.insert(main, Source::new(main, text));
        let helpers = id("/i3cm.typ")?;
        sources.insert(helpers, Source::new(helpers, HELPERS.to_owned()));
        let data_bytes = serde_json::to_vec(data).expect("JSON value serialises");
        files.insert(id("/data.json")?, Bytes::new(data_bytes));

        for (name, bytes) in assets {
            crate::check_asset_name(name)?;
            let path = format!("/{name}");
            if matches!(path.as_str(), "/main.typ" | "/data.json" | "/i3cm.typ")
                || path.eq_ignore_ascii_case(&format!("/{}", crate::einvoice::FILE_NAME))
            {
                return Err(Error::new(
                    "template.bad_asset",
                    format!("reserved name: {name}"),
                ));
            }
            if crate::is_font_name(name) {
                let before = fonts.len();
                fonts.extend(Font::iter(Bytes::new(bytes.clone())));
                if fonts.len() == before {
                    return Err(Error::new(
                        "template.bad_font",
                        format!("not a font: {name}"),
                    ));
                }
                continue;
            }
            // Plugins would run foreign code in the host. `plugin()` does not look at the file
            // name, so WebAssembly is refused by its content, whatever the asset is called.
            if bytes.starts_with(b"\0asm") {
                return Err(Error::new(
                    "template.bad_asset",
                    format!("{name}: WebAssembly is not allowed"),
                )
                .hint("Templates cannot use plugins."));
            }
            let fid = id(&path)?;
            if path.ends_with(".typ") {
                let text = String::from_utf8(bytes.clone()).map_err(|_| {
                    Error::new("template.bad_asset", format!("{name} is not UTF-8"))
                })?;
                sources.insert(fid, Source::new(fid, text));
            } else {
                files.insert(fid, Bytes::new(bytes.clone()));
            }
        }

        let book = FontBook::from_fonts(&fonts);
        Ok(SandboxWorld {
            library: LazyHash::new(library),
            book: LazyHash::new(book),
            fonts,
            main,
            sources,
            files,
            today,
        })
    }

    fn check_access(&self, id: FileId) -> FileResult<()> {
        if let VirtualRoot::Package(spec) = id.root() {
            return Err(FileError::Package(PackageError::NotFound(spec.clone())));
        }
        if id
            .vpath()
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("wasm"))
        {
            // Plugins would run foreign code; not for tenant templates.
            return Err(FileError::AccessDenied);
        }
        Ok(())
    }
}

impl World for SandboxWorld {
    fn library(&self) -> &LazyHash<Library> {
        &self.library
    }
    fn book(&self) -> &LazyHash<FontBook> {
        &self.book
    }
    fn main(&self) -> FileId {
        self.main
    }
    fn source(&self, id: FileId) -> FileResult<Source> {
        self.check_access(id)?;
        self.sources
            .get(&id)
            .cloned()
            .ok_or_else(|| FileError::NotFound(id.vpath().get_without_slash().into()))
    }
    fn file(&self, id: FileId) -> FileResult<Bytes> {
        self.check_access(id)?;
        if let Some(s) = self.sources.get(&id) {
            return Ok(Bytes::from_string(s.clone()));
        }
        self.files
            .get(&id)
            .cloned()
            .ok_or_else(|| FileError::NotFound(id.vpath().get_without_slash().into()))
    }
    fn font(&self, index: usize) -> Option<Font> {
        self.fonts.get(index).cloned()
    }
    fn today(&self, _offset: Option<typst::foundations::Duration>) -> Option<Datetime> {
        Some(self.today)
    }
}

fn describe(world: &SandboxWorld, diag: &SourceDiagnostic) -> String {
    let mut place = String::new();
    if let Some(id) = diag.span.id()
        && let (Ok(source), Some(range)) = (world.source(id), world.range(diag.span))
        && let Some((line, col)) = source.lines().byte_to_line_column(range.start)
    {
        let file = id.vpath().get_without_slash();
        place = format!("{file}:{}:{}: ", line + 1, col + 1);
    }
    let mut line = format!("{place}{}", diag.message);
    for hint in &diag.hints {
        line.push_str(&format!(" (hint: {})", hint.v));
    }
    line
}

fn describe_all(
    world: &SandboxWorld,
    diags: &[SourceDiagnostic],
    severity: Severity,
) -> Vec<String> {
    diags
        .iter()
        .filter(|d| d.severity == severity)
        .map(|d| describe(world, d))
        .collect()
}

fn pdf_standards(name: Option<&str>) -> Result<PdfStandards> {
    let Some(name) = name else {
        return Ok(PdfStandards::default());
    };
    let standard = match name.to_ascii_lowercase().as_str() {
        "a-1b" => PdfStandard::A_1b,
        "a-2b" => PdfStandard::A_2b,
        "a-2u" => PdfStandard::A_2u,
        "a-2a" => PdfStandard::A_2a,
        "a-3b" => PdfStandard::A_3b,
        "a-3u" => PdfStandard::A_3u,
        "a-3a" => PdfStandard::A_3a,
        "a-4" => PdfStandard::A_4,
        "ua-1" => PdfStandard::Ua_1,
        other => {
            return Err(Error::new(
                "template.bad_option",
                format!("unknown PDF standard: {other}"),
            )
            .hint("Use one of a-1b, a-2b, a-2u, a-2a, a-3b, a-3u, a-3a, a-4, ua-1."));
        }
    };
    PdfStandards::new(&[standard])
        .map_err(|e| Error::new("template.bad_option", e.message().to_string()))
}

/// Compiles the template to pages, without writing a PDF.
fn compile(world: &SandboxWorld, limits: &crate::Limits) -> Result<(PagedDocument, Vec<String>)> {
    let warned = typst::compile::<PagedDocument>(world);
    let warnings = describe_all(world, &warned.warnings, Severity::Warning);
    let doc = warned.output.map_err(|errors| {
        let lines = describe_all(world, &errors, Severity::Error);
        Error::new("template.compile_failed", lines.join("\n"))
            .hint("Fix the template at the named line; data are in /data.json.")
    })?;
    if doc.pages().len() > limits.max_pages {
        return Err(Error::new(
            "template.too_many_pages",
            format!("{} pages, at most {}", doc.pages().len(), limits.max_pages),
        ));
    }
    Ok((doc, warnings))
}

/// Templates may not attach files: an attached file would travel with the document unseen, and
/// a second or forged `factur-x.xml` could pass for the e-invoice. With an e-invoice, the only
/// attachment is the one the engine adds, with exactly its content.
fn check_attachments(doc: &PagedDocument, xml: Option<&str>) -> Result<()> {
    use typst::foundations::NativeElement;
    use typst::introspection::Introspector;
    use typst::pdf::AttachElem;
    let found = doc.introspector().query(&AttachElem::ELEM.select());
    let ours = |c: &typst::foundations::Content| {
        c.to_packed::<AttachElem>().is_some_and(|a| {
            xml.is_some_and(|x| a.data.as_slice() == x.as_bytes())
                && a.path.derived.trim_start_matches('/') == crate::einvoice::FILE_NAME
        })
    };
    let expected = usize::from(xml.is_some());
    if found.len() != expected || (expected == 1 && !ours(&found[0])) {
        return Err(Error::new(
            "template.attachment",
            "the template attaches files",
        )
        .hint("Remove pdf.attach from the template; an e-invoice is attached by the template's settings."));
    }
    Ok(())
}

/// Renders a Typst template with data into a PDF.
pub fn render(
    template: &str,
    data: &Value,
    assets: &Assets,
    options: &Options,
) -> Result<Rendered> {
    let profile = options
        .e_invoice
        .as_deref()
        .map(crate::einvoice::Profile::parse)
        .transpose()?;
    let (data, xml) = match profile {
        Some(p) => {
            if !options
                .pdf_standard
                .as_deref()
                .is_none_or(|s| s.eq_ignore_ascii_case("a-3b"))
            {
                return Err(Error::new(
                    "template.bad_option",
                    "an e-invoice is embedded only in PDF/A-3b",
                )
                .hint("Leave pdfStandard out or set it to a-3b."));
            }
            let (d, x) = crate::einvoice::prepare(data, p)?;
            (d, Some(x))
        }
        None => (data.clone(), None),
    };
    let world = SandboxWorld::new(template, &data, assets, options, xml.as_deref())?;
    let (doc, warnings) = compile(&world, &options.limits)?;
    check_attachments(&doc, xml.as_deref())?;
    let standard = if profile.is_some() {
        Some("a-3b")
    } else {
        options.pdf_standard.as_deref()
    };
    let standards = pdf_standards(standard)?;
    let pdf_options = PdfOptions {
        ident: typst::foundations::Smart::Custom("i3cm-template".into()),
        creator: typst::foundations::Smart::Custom(Some("i3cm".into())),
        timestamp: Some(Timestamp::new_utc(world.today)),
        standards,
        ..PdfOptions::default()
    };
    let pdf = typst_pdf::pdf(&doc, &pdf_options).map_err(|errors| {
        Error::new(
            "template.pdf_failed",
            describe_all(&world, &errors, Severity::Error).join("\n"),
        )
    })?;
    let pdf = match profile {
        Some(p) => {
            let pdf = crate::einvoice::add_xmp(&pdf, p)?;
            crate::einvoice::check_pdf(&pdf, p)?;
            pdf
        }
        None => pdf,
    };
    Ok(Rendered {
        pdf,
        pages: doc.pages().len(),
        warnings,
    })
}

/// Renders the template and returns the text of each page, in reading order of the layout.
/// For tests and for a quick check of a template without looking at the PDF.
pub fn render_text(
    template: &str,
    data: &Value,
    assets: &Assets,
    options: &Options,
) -> Result<Vec<String>> {
    let world = SandboxWorld::new(template, data, assets, options, None)?;
    let (doc, _) = compile(&world, &options.limits)?;
    check_attachments(&doc, None)?;
    Ok(doc.pages().iter().map(|p| frame_text(&p.frame)).collect())
}

/// Counts the images placed in the document.
pub fn count_images(
    template: &str,
    data: &Value,
    assets: &Assets,
    options: &Options,
) -> Result<usize> {
    let world = SandboxWorld::new(template, data, assets, options, None)?;
    let (doc, _) = compile(&world, &options.limits)?;
    check_attachments(&doc, None)?;
    fn count(frame: &typst::layout::Frame) -> usize {
        frame
            .items()
            .map(|(_, item)| match item {
                typst::layout::FrameItem::Image(..) => 1,
                typst::layout::FrameItem::Group(g) => count(&g.frame),
                _ => 0,
            })
            .sum()
    }
    Ok(doc.pages().iter().map(|p| count(&p.frame)).sum())
}

fn frame_text(frame: &typst::layout::Frame) -> String {
    let mut out = String::new();
    for (_, item) in frame.items() {
        match item {
            typst::layout::FrameItem::Text(t) => {
                out.push_str(&t.text);
                out.push(' ');
            }
            typst::layout::FrameItem::Group(g) => out.push_str(&frame_text(&g.frame)),
            _ => {}
        }
    }
    out
}
