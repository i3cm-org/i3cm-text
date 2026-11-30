//! The worker `templates-latex`: fills a LaTeX template with data and typesets it with
//! pdfLaTeX, which runs as the tool `pdflatex` in its own container (through a runner). Because
//! it uses a tool, it runs only in a drone, never as a preview.
//!
//! Task (JSON): `{ "engine": "latex", "output": "pdf", "data": { … }, "locale": "de-DE",
//! "today": "2026-11-29", "pdfStandard": "a-2b", "name": "letter-1" }`. Inputs: `template`
//! (the `.tex` file) and the assets by name (pictures for `image()`). Output: one blob
//! `<name>.pdf`.
//!
//! pdfLaTeX runs twice (page references and contents need a second pass), each time without
//! shell escape, with writing limited by kpathsea's paranoid mode (no absolute paths, no `..`,
//! no hidden files) and without the helper programs that would make missing fonts. pdfLaTeX
//! has no Lua, so a template cannot reach the operating system that way.
//!
//! Reading is not limited by TeX: `openin_any` has no effect in current TeX Live (it is still
//! set, for older versions). A template can read every file its process can read; the runner's
//! isolation of each task (own UID, own directory) keeps other tasks' files out of reach.

use i3cm_templates::{Assets, Error, Options};

/// What the worker needs from a tool host: run a command in a fresh working directory with
/// files placed in it and an environment, then fetch a file it produced.
pub trait ToolHost {
    fn run(
        &self,
        cmd: &str,
        args: &[String],
        env: &[(String, String)],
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
    pub stdout: String,
    pub files: Vec<String>,
}

/// The logical tool name the drone maps to its runners, and the command (found on the
/// container's `PATH`).
pub const TOOL: &str = "pdflatex";
pub const CMD: &str = "pdflatex";
/// Wall time for one pass.
pub const TIMEOUT_S: u32 = 60;
/// Placeholder the drone frame replaces with the absolute working directory of the tool run.
pub const CWD: &str = "{cwd}";
/// Picture types the worker hands to pdfLaTeX.
const PICTURES: [&str; 4] = ["png", "jpg", "jpeg", "pdf"];

pub struct Job {
    pub data: serde_json::Value,
    pub options: Options,
    pub name: String,
}

pub fn parse_task(task: &str) -> Result<Job, Error> {
    let t: serde_json::Value = serde_json::from_str(task)
        .map_err(|e| Error::new("worker.bad_task", format!("the task is not JSON: {e}")))?;
    let engine = t["engine"].as_str().unwrap_or("latex");
    let output = t["output"].as_str().unwrap_or("pdf");
    if engine != "latex" || output != "pdf" {
        return Err(Error::new(
            "worker.bad_task",
            format!("templates-latex writes PDF from LaTeX, not {engine} to {output}"),
        )
        .hint("Send engine latex and output pdf."));
    }
    if t.get("eInvoice").is_some_and(|v| !v.is_null()) {
        return Err(Error::new(
            "worker.bad_task",
            "e-invoices are embedded by the Typst engine only",
        ));
    }
    let mut options = Options {
        limits: i3cm_templates::Limits {
            max_template_bytes: 4 << 20,
            max_part_bytes: 16 << 20,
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
    if i3cm_templates::format::parse_date(&options.today).is_none() || options.today.len() != 10 {
        return Err(Error::new(
            "worker.bad_task",
            format!("today is not a date: {}", options.today),
        ));
    }
    options.pdf_standard = match t["pdfStandard"].as_str().map(str::trim) {
        None | Some("") => None,
        Some(s) if matches!(s.to_ascii_lowercase().as_str(), "a-2b" | "a-3b") => {
            Some(s.to_ascii_lowercase())
        }
        Some(s) => {
            return Err(Error::new(
                "worker.bad_task",
                format!("LaTeX writes PDF/A-2b or PDF/A-3b, not {s}"),
            ));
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
        data: t.get("data").cloned().unwrap_or(serde_json::json!({})),
        options,
        name: if trimmed.is_empty() {
            "document".into()
        } else {
            trimmed.into()
        },
    })
}

/// The arguments of one pass: no shell escape, stop at the first error, file names and line
/// numbers in messages, no format chosen by the first line, kpathsea paranoid for writing
/// (`openin_any` is set too but has no effect in current TeX Live).
pub fn pdflatex_args() -> Vec<String> {
    [
        "-no-shell-escape",
        "-interaction=nonstopmode",
        "-halt-on-error",
        "-file-line-error",
        "-no-parse-first-line",
        "-cnf-line=parse_first_line=f",
        "-cnf-line=shell_escape=f",
        "-cnf-line=openin_any=p",
        "-cnf-line=openout_any=p",
        "main.tex",
    ]
    .map(String::from)
    .to_vec()
}

/// The environment of one pass. The same limits as the arguments, also for kpathsea's own
/// lookups; no programs that would make missing fonts or formats; the run's own directory as
/// home and cache; the document date as the date TeX writes into the PDF.
pub fn pdflatex_env(today: &str) -> Vec<(String, String)> {
    let epoch = days_since_epoch(today).map(|d| d * 86_400).unwrap_or(0);
    let mut env: Vec<(String, String)> = [
        ("shell_escape", "f"),
        ("openin_any", "p"),
        ("openout_any", "p"),
        ("MKTEXPK", "0"),
        ("MKTEXTFM", "0"),
        ("MKTEXMF", "0"),
        ("MKTEXTEX", "0"),
        ("MKTEXFMT", "0"),
        ("FORCE_SOURCE_DATE", "1"),
    ]
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .to_vec();
    env.push(("HOME".into(), CWD.into()));
    env.push(("TEXMFVAR".into(), format!("{CWD}/texmf-var")));
    env.push(("SOURCE_DATE_EPOCH".into(), epoch.to_string()));
    env
}

/// Days from 1970-01-01 to a date `YYYY-MM-DD`.
fn days_since_epoch(date: &str) -> Option<i64> {
    let (y, m, d) = i3cm_templates::format::parse_date(date)?;
    let (y, m, d) = (y as i64, m as i64, d as i64);
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}

#[derive(Debug)]
pub struct Done {
    pub file_name: String,
    pub bytes: Vec<u8>,
}

/// The first error message TeX printed (`./main.tex:12: Undefined control sequence.`), without
/// the context lines after it: those show the text being typeset, which may come from the
/// data or from a file the template read.
fn tex_error(output: &str) -> String {
    let message = output
        .lines()
        .find_map(|l| {
            if let Some(m) = l.strip_prefix("! ") {
                return Some(m.to_string());
            }
            let (place, m) = l.split_once(".tex:")?;
            let (line, m) = m.split_once(": ")?;
            line.bytes()
                .all(|b| b.is_ascii_digit())
                .then(|| format!("{place}.tex:{line}: {m}"))
        })
        .unwrap_or_else(|| "no error message (see the exit code)".into());
    message.chars().take(200).collect()
}

/// Files of a pass the next pass needs: cross references, contents, lists, bookmarks.
const CARRIED: [&str; 5] = ["main.aux", "main.toc", "main.lof", "main.lot", "main.out"];
/// What the carried files may weigh together.
const MAX_CARRIED: usize = 16 << 20;

/// Whether a PDF carries the PDF/A identification `part` with conformance B.
fn marked_pdfa(pdf: &[u8], part: &str) -> bool {
    let text = String::from_utf8_lossy(pdf);
    text.contains(&format!("<pdfaid:part>{part}</pdfaid:part>"))
        && (text.contains("<pdfaid:conformance>B</pdfaid:conformance>")
            || text.contains("pdfaid:conformance=\"B\""))
        || text.contains(&format!("pdfaid:part=\"{part}\""))
            && text.contains("pdfaid:conformance=\"B\"")
}

pub fn run_job(
    job: &Job,
    template: &[u8],
    assets: &Assets,
    tools: &dyn ToolHost,
) -> Result<Done, Error> {
    let source = i3cm_templates::latex::fill(template, &job.data, assets, &job.options)?;
    let mut files = vec![("main.tex".to_string(), source.into_bytes())];
    for (name, bytes) in assets {
        let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
        if PICTURES.contains(&ext.as_str()) {
            i3cm_templates::check_asset_name(name)?;
            if name.starts_with("main.") || name.split('/').any(|s| s.starts_with('.')) {
                return Err(Error::new(
                    "latex.bad_asset",
                    format!(
                        "{name}: an asset may not be named like TeX's own files or start with a dot"
                    ),
                )
                .hint("Rename the asset."));
            }
            files.push((name.clone(), bytes.clone()));
        }
    }
    let env = pdflatex_env(&job.options.today);
    let mut carried: Vec<(String, Vec<u8>)> = vec![];
    for pass in 1..=2 {
        let mut f = files.clone();
        f.extend(carried.iter().cloned());
        let run = tools.run(CMD, &pdflatex_args(), &env, f, TIMEOUT_S)?;
        if run.timed_out {
            return Err(Error::new(
                "latex.timeout",
                format!("pdfLaTeX did not finish within {TIMEOUT_S} s (pass {pass})"),
            )
            .hint("Look for loops in the template that never end, or for very large data."));
        }
        if run.exit_code != Some(0) || !run.files.iter().any(|f| f == "main.pdf") {
            // the message comes from TeX's own output; the log is not fetched (it can be large)
            return Err(Error::new(
                "latex.compile_failed",
                format!("pdfLaTeX stopped (pass {pass}): {}", tex_error(&run.stdout)),
            )
            .hint("Fix the template at the named line; values from the data are escaped."));
        }
        if pass == 1 {
            let mut size = 0;
            for name in CARRIED.iter().filter(|n| run.files.iter().any(|f| f == *n)) {
                let bytes = tools.fetch(name)?;
                size += bytes.len();
                if size > MAX_CARRIED {
                    return Err(Error::new(
                        "latex.too_large",
                        "the files of the first pass exceed the size limit",
                    )
                    .hint("Look for loops that write to the contents or the cross references."));
                }
                carried.push((name.to_string(), bytes));
            }
            continue;
        }
        let bytes = tools.fetch("main.pdf")?;
        if !bytes.starts_with(b"%PDF-") {
            return Err(Error::new(
                "latex.compile_failed",
                "pdfLaTeX wrote something that is not a PDF",
            ));
        }
        if bytes.len() as u64 > job.options.limits.max_total_bytes {
            return Err(
                Error::new("latex.too_large", "the PDF exceeds the size limit")
                    .hint("Look for loops over large data."),
            );
        }
        // the PDF standard asked for must be the one written (a template could build its own
        // \DocumentMetadata at TeX time)
        if let Some(standard) = &job.options.pdf_standard {
            let part = &standard[2..3];
            if !marked_pdfa(&bytes, part) {
                return Err(Error::new(
                    "latex.pdf_standard",
                    format!("the PDF is not marked as PDF/A-{part}b"),
                )
                .hint("Do not set the PDF standard in the template; its settings set it."));
            }
        }
        return Ok(Done {
            file_name: format!("{}.pdf", job.name),
            bytes,
        });
    }
    unreachable!("two passes")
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
        let mut out = i3cm_templates::Error::new("latex.tool_error", e.description);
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
            env: &[(String, String)],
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
            let r = host::run_tool(super::TOOL, cmd, args, env, &files, timeout_s)
                .map_err(from_host)?;
            Ok(super::ToolRun {
                exit_code: r.exit_code,
                timed_out: r.timed_out,
                stderr: r.stderr,
                stdout: r.stdout,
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
                    concat!("templates-latex ", env!("CARGO_PKG_VERSION"), ", pdfLaTeX").into(),
                ),
            })
        }
    }

    export!(Worker);
}
