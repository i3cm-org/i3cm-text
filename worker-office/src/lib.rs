//! The worker `templates-office`: fills a DOCX or ODT template with data and converts the result to PDF
//! with LibreOffice, which runs as the tool `soffice` in its own container (through a runner).
//! Because it uses a tool, it runs only in a drone, never as a preview.
//!
//! Task (JSON): `{ "engine": "docx", "output": "pdf", "data": { … }, "locale": "de-DE",
//! "today": "2026-11-29", "pdfStandard": "a-2b", "name": "invoice-R-1" }`. Inputs: `template`
//! (the DOCX) and the assets by name. Output: one blob `<name>.pdf`.

use i3cm_templates::{Assets, Error, Options};

/// What the worker needs from a tool host: run a command in a fresh working directory with
/// files placed in it, then fetch a file it produced. The component implements it with
/// `run-tool` and `fetch-tool-file`; tests with a fake.
pub trait ToolHost {
    fn run(
        &self,
        cmd: &str,
        args: &[String],
        files: Vec<(String, Vec<u8>)>,
        timeout_s: u32,
    ) -> Result<ToolRun, Error>;
    fn fetch(&self, path: &str) -> Result<Vec<u8>, Error>;
}

/// The parts of a tool run the worker looks at.
pub struct ToolRun {
    pub exit_code: Option<i32>,
    pub timed_out: bool,
    pub stderr: String,
    pub files: Vec<String>,
}

/// The LibreOffice binary in the official `collabora/code` image (the `soffice` next to it is a
/// shell script, and the image has no shell).
pub const SOFFICE: &str = "/opt/collaboraoffice/program/soffice.bin";
/// The logical tool name the drone maps to its runners.
pub const TOOL: &str = "soffice";
/// Wall time for one conversion.
pub const TIMEOUT_S: u32 = 120;
/// Placeholder the drone frame replaces with the absolute working directory of the tool run.
pub const CWD: &str = "{cwd}";

pub struct Job {
    /// `docx` or `odt`
    pub engine: String,
    pub data: serde_json::Value,
    pub options: Options,
    pub name: String,
    /// LibreOffice's `SelectPdfVersion`: 0 plain PDF, 1 PDF/A-1b, 2 PDF/A-2b, 3 PDF/A-3b.
    pub pdf_version: u8,
}

pub fn parse_task(task: &str) -> Result<Job, Error> {
    let t: serde_json::Value = serde_json::from_str(task)
        .map_err(|e| Error::new("worker.bad_task", format!("the task is not JSON: {e}")))?;
    let engine = t["engine"].as_str().unwrap_or("docx");
    let output = t["output"].as_str().unwrap_or("pdf");
    if !matches!(engine, "docx" | "odt") || output != "pdf" {
        return Err(Error::new(
            "worker.bad_task",
            format!("templates-office makes PDF from DOCX, not {output} from {engine}"),
        )
        .hint("Send engine docx and output pdf; other jobs belong to the worker templates."));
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
    options.today = t["today"].as_str().map(str::to_owned).ok_or_else(|| {
        Error::new("worker.bad_task", "the task has no `today`")
            .hint("Send the date of the document as \"today\": \"YYYY-MM-DD\".")
    })?;
    if i3cm_templates::format::parse_date(&options.today).is_none() {
        return Err(Error::new(
            "worker.bad_task",
            format!("today is not a date: {}", options.today),
        ));
    }
    let pdf_version = match t["pdfStandard"].as_str() {
        None => 0,
        Some("a-1b") => 1,
        Some("a-2b") => 2,
        Some("a-3b") => 3,
        Some(other) => {
            return Err(Error::new(
                "worker.bad_task",
                format!("LibreOffice writes PDF/A-1b, -2b or -3b, not {other}"),
            )
            .hint("Send pdfStandard a-1b, a-2b or a-3b, or leave it out."));
        }
    };
    let cleaned: String = t["name"]
        .as_str()
        .unwrap_or("document")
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
    Ok(Job {
        engine: engine.to_string(),
        data: t.get("data").cloned().unwrap_or(serde_json::json!({})),
        options,
        name: if trimmed.is_empty() {
            "document".into()
        } else {
            trimmed.into()
        },
        pdf_version,
    })
}

/// The arguments for LibreOffice: its own profile inside the run's working directory, no
/// window, no recovery, conversion to PDF (PDF/A when asked) into `out/`.
pub fn soffice_args(input: &str, pdf_version: u8) -> Vec<String> {
    let filter = if pdf_version == 0 {
        "pdf:writer_pdf_Export".to_string()
    } else {
        format!(
            "pdf:writer_pdf_Export:{{\"SelectPdfVersion\":{{\"type\":\"long\",\"value\":\"{pdf_version}\"}}}}"
        )
    };
    vec![
        format!("-env:UserInstallation=file://{CWD}/profile"),
        "--headless".into(),
        "--norestore".into(),
        "--convert-to".into(),
        filter,
        "--outdir".into(),
        "out".into(),
        input.into(),
    ]
}

#[derive(Debug)]
pub struct Done {
    pub file_name: String,
    pub bytes: Vec<u8>,
}

pub fn run_job(
    job: &Job,
    template: &[u8],
    assets: &Assets,
    tools: &dyn ToolHost,
) -> Result<Done, Error> {
    let (filled, input) = if job.engine == "odt" {
        (
            i3cm_templates::odt::fill(template, &job.data, assets, &job.options)?,
            "document.odt",
        )
    } else {
        (
            i3cm_templates::docx::fill(template, &job.data, assets, &job.options)?,
            "document.docx",
        )
    };
    // Fonts among the assets go into the profile, where LibreOffice looks for user fonts.
    let mut files = vec![(input.to_string(), filled)];
    for (name, bytes) in assets {
        if i3cm_templates::is_font_name(name) {
            // the whole asset path in one file name, so that fonts of the same name do not clash
            let file = name.replace('/', "_");
            files.push((format!("profile/user/fonts/{file}"), bytes.clone()));
        }
    }
    let run = tools.run(
        SOFFICE,
        &soffice_args(input, job.pdf_version),
        files,
        TIMEOUT_S,
    )?;
    let out = "out/document.pdf";
    if run.timed_out {
        return Err(Error::new(
            "office.timeout",
            format!("LibreOffice did not finish within {TIMEOUT_S} s"),
        )
        .hint("Simplify the document, or try again when the office container is less busy."));
    }
    if run.exit_code != Some(0)
        || !run
            .files
            .iter()
            .any(|f| f == out || f.ends_with("/out/document.pdf"))
    {
        let tail: String = run
            .stderr
            .lines()
            .rev()
            .take(5)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect::<Vec<_>>()
            .join("\n");
        return Err(Error::new(
            "office.convert_failed",
            format!(
                "LibreOffice did not write the PDF (exit {:?}): {tail}",
                run.exit_code
            ),
        )
        .hint("Open the filled DOCX in an office program; it may be damaged."));
    }
    let bytes = tools.fetch(out)?;
    if !bytes.starts_with(b"%PDF-") {
        return Err(Error::new(
            "office.convert_failed",
            "LibreOffice wrote something that is not a PDF",
        ));
    }
    Ok(Done {
        file_name: format!("{}.pdf", job.name),
        bytes,
    })
}

#[cfg(target_arch = "wasm32")]
mod component {
    wit_bindgen::generate!({ path: "wit", world: "worker" });

    use i3cm::worker::host;
    use i3cm::worker::types::{ToolFile, Verdict};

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

    struct Tools;

    fn from_host(e: Error) -> i3cm_templates::Error {
        let mut out = i3cm_templates::Error::new("office.tool_error", e.description);
        out.hint = e.hint;
        if e.error_id == "worker.needs_tools" {
            out.id = "worker.needs_tools";
        }
        out
    }

    impl super::ToolHost for Tools {
        fn run(
            &self,
            cmd: &str,
            args: &[String],
            files: Vec<(String, Vec<u8>)>,
            timeout_s: u32,
        ) -> Result<super::ToolRun, i3cm_templates::Error> {
            let files: Vec<ToolFile> = files
                .into_iter()
                .map(|(path, bytes)| ToolFile {
                    path,
                    input: None,
                    bytes: Some(bytes),
                })
                .collect();
            let r = host::run_tool(super::TOOL, cmd, args, &[], &files, timeout_s)
                .map_err(from_host)?;
            Ok(super::ToolRun {
                exit_code: r.exit_code,
                timed_out: r.timed_out,
                stderr: r.stderr,
                files: r.files,
            })
        }
        fn fetch(&self, path: &str) -> Result<Vec<u8>, i3cm_templates::Error> {
            host::fetch_tool_file(super::TOOL, path).map_err(from_host)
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
            let done = super::run_job(&job, &template, &assets, &Tools).map_err(err)?;
            host::write_output(&done.file_name, "application/pdf", &done.bytes)?;
            Ok(Output {
                verdict: Verdict::Ok,
                texts: vec![],
                blobs: vec![done.file_name],
                metrics: vec![("bytes".to_string(), done.bytes.len() as u64)],
                note: None,
                tool_version: Some(
                    concat!(
                        "templates-office ",
                        env!("CARGO_PKG_VERSION"),
                        ", LibreOffice"
                    )
                    .into(),
                ),
            })
        }
    }

    export!(Worker);
}
