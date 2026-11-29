//! The worker `templates`: fills a document template with data.
//!
//! Task (JSON):
//!
//! ```json
//! { "engine": "typst" | "docx", "output": "pdf" | "docx",
//!   "data": { … }, "locale": "de-DE", "today": "2026-11-29",
//!   "pdfStandard": "a-3b", "eInvoice": "factur-x-en16931", "name": "invoice-R-2026-0815" }
//! ```
//!
//! Inputs: `template` (the template's content) and any number of assets, each by the name
//! the template uses (`logo.png`, `fonts/Brand.otf`). Output: one blob, `<name>.pdf` or
//! `<name>.docx`, metrics `pages` (Typst), `bytes`, `ms` is left to the host.
//! No tools: the same component runs in a drone and in the kernel's preview.

use i3cm_templates::{Assets, Options};

/// What the worker does, without the component glue, so that it can be tested natively.
pub struct Job {
    pub engine: String,
    pub output: String,
    pub data: serde_json::Value,
    pub options: Options,
    pub name: String,
}

pub struct Done {
    pub file_name: String,
    pub media_type: &'static str,
    pub bytes: Vec<u8>,
    pub pages: Option<usize>,
    pub warnings: Vec<String>,
}

pub fn parse_task(task: &str) -> Result<Job, i3cm_templates::Error> {
    use i3cm_templates::Error;
    let t: serde_json::Value = serde_json::from_str(task).map_err(|e| {
        Error::new("worker.bad_task", format!("the task is not JSON: {e}"))
            .hint("Send {\"engine\": \"typst\", \"data\": {…}}.")
    })?;
    let engine = t["engine"].as_str().unwrap_or("typst").to_owned();
    let default_out = match engine.as_str() {
        "docx" => "docx",
        "odt" => "odt",
        _ => "pdf",
    };
    let output = t["output"].as_str().unwrap_or(default_out).to_owned();
    match (engine.as_str(), output.as_str()) {
        ("typst", "pdf") | ("docx", "docx") | ("odt", "odt") => {}
        #[cfg(feature = "docx-pdf")]
        ("docx", "pdf") => {}
        (e, o) => {
            return Err(
                Error::new("worker.bad_task", format!("engine {e} cannot write {o}"))
                    .hint("typst writes pdf, docx writes docx (pdf with the docx-pdf build)."),
            );
        }
    }
    // Inside the worker's memory (256 MiB in a preview) and the 16 MiB a module reads or hands
    // over: smaller archive limits than the library's defaults.
    let mut options = Options {
        limits: i3cm_templates::Limits {
            max_template_bytes: 16 << 20,
            max_part_bytes: 32 << 20,
            max_total_bytes: 64 << 20,
            ..i3cm_templates::Limits::default()
        },
        ..Options::default()
    };
    if let Some(l) = t["locale"].as_str() {
        options.locale = l.into();
    }
    // The date of the document comes from the caller; the worker has no clock to fall back on.
    options.today = t["today"].as_str().map(str::to_owned).ok_or_else(|| {
        Error::new("worker.bad_task", "the task has no `today`")
            .hint("Send the date of the document as \"today\": \"YYYY-MM-DD\".")
    })?;
    if i3cm_templates::format::parse_date(&options.today).is_none() {
        return Err(Error::new(
            "worker.bad_task",
            format!("today is not a date: {}", options.today),
        )
        .hint("Send the date as YYYY-MM-DD."));
    }
    options.pdf_standard = t["pdfStandard"].as_str().map(str::to_owned);
    options.e_invoice = match t.get("eInvoice") {
        None | Some(serde_json::Value::Null) => None,
        Some(serde_json::Value::String(s)) => Some(s.clone()),
        Some(_) => {
            return Err(Error::new("worker.bad_task", "eInvoice must be a text")
                .hint("Send \"eInvoice\": \"factur-x-en16931\" or \"factur-x-basic\"."));
        }
    };
    if options.e_invoice.is_some() && (engine != "typst" || output != "pdf") {
        return Err(Error::new(
            "worker.bad_task",
            "an e-invoice is embedded only by the Typst engine into PDF",
        )
        .hint("Send eInvoice only with engine typst and output pdf."));
    }
    if engine == "docx"
        && output == "pdf"
        && !matches!(options.pdf_standard.as_deref(), None | Some("a-2b"))
    {
        return Err(Error::new(
            "worker.bad_task",
            "PDF from DOCX supports only the standard a-2b",
        )
        .hint("Leave pdfStandard out or send \"a-2b\"."));
    }
    Ok(Job {
        engine,
        output,
        data: t.get("data").cloned().unwrap_or(serde_json::json!({})),
        options,
        name: t["name"].as_str().unwrap_or("document").to_owned(),
    })
}

pub fn run_job(job: &Job, template: &[u8], assets: &Assets) -> Result<Done, i3cm_templates::Error> {
    use i3cm_templates::{Error, docx, typst_engine};
    // A plain file name: letters, digits, "-", "_", "."; no leading dot; at most 100 characters.
    let cleaned: String = job
        .name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || "-_.".contains(c) {
                c
            } else {
                '_'
            }
        })
        .take(100)
        .collect();
    let trimmed = cleaned.trim_start_matches('.');
    let safe_name = if trimmed.is_empty() {
        "document"
    } else {
        trimmed
    };
    match job.engine.as_str() {
        "typst" => {
            let src = std::str::from_utf8(template)
                .map_err(|_| Error::new("worker.bad_input", "the Typst template is not UTF-8"))?;
            let r = typst_engine::render(src, &job.data, assets, &job.options)?;
            Ok(Done {
                file_name: format!("{safe_name}.pdf"),
                media_type: "application/pdf",
                bytes: r.pdf,
                pages: Some(r.pages),
                warnings: r.warnings,
            })
        }
        "odt" => Ok(Done {
            file_name: format!("{safe_name}.odt"),
            media_type: "application/vnd.oasis.opendocument.text",
            bytes: i3cm_templates::odt::fill(template, &job.data, assets, &job.options)?,
            pages: None,
            warnings: vec![],
        }),
        _ => {
            let filled = docx::fill(template, &job.data, assets, &job.options)?;
            if job.output == "pdf" {
                #[cfg(feature = "docx-pdf")]
                {
                    let fonts: Vec<Vec<u8>> = assets
                        .iter()
                        .filter(|(n, _)| i3cm_templates::is_font_name(n))
                        .map(|(_, b)| b.clone())
                        .collect();
                    let pdf = docx::to_pdf(&filled, &fonts, job.options.pdf_standard.is_some())?;
                    return Ok(Done {
                        file_name: format!("{safe_name}.pdf"),
                        media_type: "application/pdf",
                        bytes: pdf,
                        pages: None,
                        warnings: vec![],
                    });
                }
            }
            Ok(Done {
                file_name: format!("{safe_name}.docx"),
                media_type: "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
                bytes: filled,
                pages: None,
                warnings: vec![],
            })
        }
    }
}

#[cfg(target_arch = "wasm32")]
mod component {
    wit_bindgen::generate!({ path: "wit", world: "worker" });

    use i3cm::worker::host;
    use i3cm::worker::types::Verdict;

    struct Worker;

    fn err(e: i3cm_templates::Error) -> Error {
        Error {
            error_id: e.id.into(),
            description: e.description,
            hint: e.hint,
        }
    }

    fn read_all(name: &str) -> Result<Vec<u8>, Error> {
        let mut out = vec![];
        loop {
            let b = host::read_input(name, out.len() as u64, 4 << 20)?;
            if b.is_empty() {
                return Ok(out);
            }
            out.extend_from_slice(&b);
        }
    }

    impl Guest for Worker {
        fn run(task: String, inputs: Vec<InputRef>) -> Result<Output, Error> {
            let job = super::parse_task(&task).map_err(err)?;
            if !inputs.iter().any(|i| i.name == "template") {
                return Err(Error {
                    error_id: "worker.bad_input".into(),
                    description: "the input `template` is missing".into(),
                    hint: Some("Name the template's content `template`.".into()),
                });
            }
            let template = read_all("template")?;
            let mut assets = i3cm_templates::Assets::new();
            for i in inputs.iter().filter(|i| i.name != "template") {
                assets.insert(i.name.clone(), read_all(&i.name)?);
            }
            let done = super::run_job(&job, &template, &assets).map_err(err)?;
            for w in &done.warnings {
                host::log(w);
            }
            host::write_output(&done.file_name, done.media_type, &done.bytes)?;
            let mut metrics = vec![("bytes".to_string(), done.bytes.len() as u64)];
            if let Some(p) = done.pages {
                metrics.push(("pages".into(), p as u64));
            }
            Ok(Output {
                verdict: Verdict::Ok,
                texts: vec![],
                blobs: vec![done.file_name],
                metrics,
                note: None,
                tool_version: Some(
                    concat!("templates ", env!("CARGO_PKG_VERSION"), ", typst 0.15.1").into(),
                ),
            })
        }
    }

    export!(Worker);
}
