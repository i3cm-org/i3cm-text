use i3cm_templates::{Assets, Error};
use i3cm_worker_templates_latex::*;
use std::cell::RefCell;

/// One tool call: command, arguments, environment, file names.
type Call = (String, Vec<String>, Vec<(String, String)>, Vec<String>);

struct Fake {
    calls: RefCell<Vec<Call>>,
    pdf: Vec<u8>,
    exit: Option<i32>,
    timed_out: bool,
    log: &'static str,
}

impl Fake {
    fn ok() -> Fake {
        Fake {
            calls: RefCell::new(vec![]),
            pdf: b"%PDF-1.7 <pdfaid:part>2</pdfaid:part><pdfaid:conformance>B</pdfaid:conformance>"
                .to_vec(),
            exit: Some(0),
            timed_out: false,
            log: "",
        }
    }
}

impl ToolHost for Fake {
    fn run(
        &self,
        cmd: &str,
        args: &[String],
        env: &[(String, String)],
        files: Vec<(String, Vec<u8>)>,
        _t: u32,
    ) -> Result<ToolRun, Error> {
        self.calls.borrow_mut().push((
            cmd.into(),
            args.to_vec(),
            env.to_vec(),
            files.iter().map(|(p, _)| p.clone()).collect(),
        ));
        let mut out = vec!["main.log".to_string()];
        if self.exit == Some(0) {
            out.extend(["main.pdf".into(), "main.aux".into()]);
        }
        Ok(ToolRun {
            exit_code: self.exit,
            timed_out: self.timed_out,
            stderr: String::new(),
            stdout: self.log.to_string(),
            files: out,
        })
    }
    fn fetch(&self, path: &str) -> Result<Vec<u8>, Error> {
        Ok(match path {
            "main.pdf" => self.pdf.clone(),
            "main.aux" => b"\\relax".to_vec(),
            _ => self.log.as_bytes().to_vec(),
        })
    }
}

fn job(extra: &str) -> Job {
    parse_task(&format!(r#"{{"engine": "latex", "today": "2026-11-29", "data": {{"x": "a&b"}}, "name": "Brief 1"{extra}}}"#)).unwrap()
}

const T: &[u8] = b"\\documentclass{article}\\begin{document}\\VAR{x}\\end{document}";

#[test]
fn two_passes_in_the_sandbox() {
    let f = Fake::ok();
    let mut a = Assets::new();
    a.insert("logo.png".into(), vec![1]);
    a.insert("notes.txt".into(), vec![2]);
    let done = run_job(&job(r#", "pdfStandard": "a-2b""#), T, &a, &f).unwrap();
    assert_eq!(done.file_name, "Brief_1.pdf");
    let calls = f.calls.borrow();
    assert_eq!(calls.len(), 2);
    let (cmd, args, env, files) = &calls[0];
    assert_eq!(cmd, "pdflatex");
    for a in [
        "-no-shell-escape",
        "-halt-on-error",
        "-cnf-line=openin_any=p",
        "-cnf-line=openout_any=p",
        "-cnf-line=shell_escape=f",
    ] {
        assert!(args.contains(&a.to_string()), "{a}");
    }
    for (k, v) in [
        ("openin_any", "p"),
        ("openout_any", "p"),
        ("shell_escape", "f"),
        ("MKTEXPK", "0"),
        ("MKTEXFMT", "0"),
        ("SOURCE_DATE_EPOCH", "1795910400"),
        ("HOME", "{cwd}"),
    ] {
        assert!(env.contains(&(k.to_string(), v.to_string())), "{k}");
    }
    // only pictures go along, and the second pass gets the aux file of the first
    assert_eq!(files, &vec!["main.tex".to_string(), "logo.png".to_string()]);
    assert!(calls[1].3.contains(&"main.aux".to_string()));
}

#[test]
fn errors() {
    let f = Fake {
        exit: Some(1),
        log: "This is pdfTeX\n./main.tex:3: Undefined control sequence.\nl.3 \\foo\n",
        ..Fake::ok()
    };
    let e = run_job(&job(""), T, &Assets::new(), &f).unwrap_err();
    assert_eq!(e.id, "latex.compile_failed");
    assert!(
        e.description
            .contains("main.tex:3: Undefined control sequence"),
        "{}",
        e.description
    );
    let f = Fake {
        timed_out: true,
        exit: None,
        ..Fake::ok()
    };
    assert_eq!(
        run_job(&job(""), T, &Assets::new(), &f).unwrap_err().id,
        "latex.timeout"
    );
    let f = Fake {
        pdf: b"<html>".to_vec(),
        ..Fake::ok()
    };
    assert_eq!(
        run_job(&job(""), T, &Assets::new(), &f).unwrap_err().id,
        "latex.compile_failed"
    );
    let f = Fake {
        pdf: [b"%PDF-".to_vec(), vec![0; 65 << 20]].concat(),
        ..Fake::ok()
    };
    assert_eq!(
        run_job(&job(""), T, &Assets::new(), &f).unwrap_err().id,
        "latex.too_large"
    );
}

#[test]
fn tasks() {
    for bad in [
        r#"{"engine": "typst", "today": "2026-11-29"}"#,
        r#"{"engine": "latex", "output": "docx", "today": "2026-11-29"}"#,
        r#"{"engine": "latex"}"#,
        r#"{"engine": "latex", "today": "2026-11-29", "pdfStandard": "ua-1"}"#,
        r#"{"engine": "latex", "today": "2026-11-29", "eInvoice": "factur-x-en16931"}"#,
    ] {
        assert_eq!(
            parse_task(bad).err().map(|e| e.id),
            Some("worker.bad_task"),
            "{bad}"
        );
    }
    assert_eq!(
        job(r#", "pdfStandard": "A-3B""#)
            .options
            .pdf_standard
            .as_deref(),
        Some("a-3b")
    );
}

#[test]
fn error_text_pdf_mark_asset_names_and_first_line() {
    // the error names the message, not the text around it
    let f = Fake {
        exit: Some(1),
        log: "./main.tex:1: Undefined control sequence.\nl.1 root:x:0:0:root:/root:/bin/bash \\foo\n",
        ..Fake::ok()
    };
    let e = run_job(&job(""), T, &Assets::new(), &f).unwrap_err();
    assert!(
        e.description
            .contains("main.tex:1: Undefined control sequence.")
            && !e.description.contains("root:x"),
        "{}",
        e.description
    );
    // the standard asked for must be in the PDF
    let f = Fake {
        pdf: b"%PDF-1.7 plain".to_vec(),
        ..Fake::ok()
    };
    assert_eq!(
        run_job(&job(r#", "pdfStandard": "a-2b""#), T, &Assets::new(), &f)
            .unwrap_err()
            .id,
        "latex.pdf_standard"
    );
    assert_eq!(
        run_job(
            &job(r#", "pdfStandard": "a-3b""#),
            T,
            &Assets::new(),
            &Fake::ok()
        )
        .unwrap_err()
        .id,
        "latex.pdf_standard"
    );
    assert!(
        run_job(
            &job(""),
            T,
            &Assets::new(),
            &Fake {
                pdf: b"%PDF-1.7 plain".to_vec(),
                ..Fake::ok()
            }
        )
        .is_ok()
    );
    // assets named like TeX's files or hidden
    for name in ["main.pdf", ".x.png", "a/.b.png"] {
        let mut a = Assets::new();
        a.insert(name.into(), vec![1]);
        assert!(run_job(&job(""), T, &a, &Fake::ok()).is_err(), "{name}");
    }
    // the first line cannot choose another format
    assert!(pdflatex_args().contains(&"-no-parse-first-line".to_string()));
}
