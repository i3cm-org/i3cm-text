//! Document templates for i3cm: fill a template with JSON data and produce a document.
//!
//! Two engines, one model:
//!
//! - [`typst`](crate::typst_engine): the template is a Typst source, data arrive as
//!   `/data.json`, the result is a PDF (optionally PDF/A). Everything runs in-process,
//!   without file system, network or packages.
//! - [`docx`]: the template is a Word document with Jinja-style tags in its text
//!   (`{{ … }}`, `{% … %}`, compatible with a subset of docxtpl), the result is a DOCX.
//!   With the feature `docx-pdf` the result can be turned into a PDF in pure Rust.
//!
//! Neither engine runs code from the template outside its sandbox: Typst only sees the
//! files handed to it, and the Jinja dialect has no file access, no imports and a fuel
//! limit. See `SECURITY.md`.

pub mod docx;
pub mod format;
pub mod minidocx;
pub mod typst_engine;

use std::collections::BTreeMap;

/// Files a template may use (images, fonts, includes), by name. Names are relative paths
/// such as `logo.png` or `fonts/Hausschrift.otf`.
pub type Assets = BTreeMap<String, Vec<u8>>;

/// Options shared by both engines.
#[derive(Debug, Clone)]
pub struct Options {
    /// Locale for number, money and date formatting (`de-DE`, `en-US`, …).
    pub locale: String,
    /// The date the document is made on (`YYYY-MM-DD`). Templates never read a clock, so
    /// the same input always yields the same document.
    pub today: String,
    /// PDF standard for Typst output: `None`, or `a-2b`, `a-3b`, `ua-1`, …
    pub pdf_standard: Option<String>,
    /// Limits against hostile templates and data.
    pub limits: Limits,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            locale: "de-DE".into(),
            today: "2026-01-01".into(),
            pdf_standard: None,
            limits: Limits::default(),
        }
    }
}

/// Limits. The host (a WebAssembly runtime with fuel or epochs and a memory cap) adds the
/// time limit; these keep a single document within bounds.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// Largest template, in bytes (for DOCX the archive).
    pub max_template_bytes: usize,
    /// Largest uncompressed part of a DOCX archive, and the sum of all parts.
    pub max_part_bytes: u64,
    pub max_total_bytes: u64,
    /// Most entries in a DOCX archive.
    pub max_entries: usize,
    /// Fuel for the Jinja engine (roughly: instructions).
    pub jinja_fuel: u64,
    /// Most pages of a Typst document.
    pub max_pages: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            max_template_bytes: 32 << 20,
            max_part_bytes: 64 << 20,
            max_total_bytes: 256 << 20,
            max_entries: 2000,
            jinja_fuel: 50_000_000,
            max_pages: 2000,
        }
    }
}

/// An error, shaped like the kernel's errors: a stable id, a description, a hint naming the
/// next step.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
#[error("{id}: {description}")]
pub struct Error {
    pub id: &'static str,
    pub description: String,
    pub hint: Option<String>,
}

impl Error {
    pub fn new(id: &'static str, description: impl Into<String>) -> Self {
        Error {
            id,
            description: description.into(),
            hint: None,
        }
    }
    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }
}

pub type Result<T> = std::result::Result<T, Error>;
