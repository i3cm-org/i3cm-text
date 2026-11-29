use std::cell::RefCell;

use i3cm_templates::{Assets, Error};
use i3cm_worker_templates_office::{SOFFICE, ToolHost, ToolRun, parse_task, run_job, soffice_args};

/// One recorded call: command, arguments, placed file names.
type Call = (String, Vec<String>, Vec<String>);

/// A tool host that records the call and answers with a prepared run.
struct Fake {
    calls: RefCell<Vec<Call>>,
    exit: Option<i32>,
    timed_out: bool,
    pdf: Vec<u8>,
    write_file: bool,
}

impl Fake {
    fn ok() -> Self {
        Fake {
            calls: RefCell::new(vec![]),
            exit: Some(0),
            timed_out: false,
            pdf: b"%PDF-1.7 test".to_vec(),
            write_file: true,
        }
    }
}

impl ToolHost for Fake {
    fn run(
        &self,
        cmd: &str,
        args: &[String],
        files: Vec<(String, Vec<u8>)>,
        _t: u32,
    ) -> Result<ToolRun, Error> {
        self.calls.borrow_mut().push((
            cmd.into(),
            args.to_vec(),
            files.iter().map(|f| f.0.clone()).collect(),
        ));
        let mut out = vec!["document.docx".to_string()];
        if self.write_file {
            out.push("out/document.pdf".into());
        }
        Ok(ToolRun {
            exit_code: self.exit,
            timed_out: self.timed_out,
            stderr: "Error: source file could not be loaded".into(),
            files: out,
        })
    }
    fn fetch(&self, path: &str) -> Result<Vec<u8>, Error> {
        assert_eq!(path, "out/document.pdf");
        Ok(self.pdf.clone())
    }
}

fn docx() -> Vec<u8> {
    std::fs::read("../examples/docx/letter.docx").unwrap()
}

fn data() -> serde_json::Value {
    serde_json::from_slice(&std::fs::read("../examples/data/letter.json").unwrap()).unwrap()
}

fn assets() -> Assets {
    let mut a = Assets::new();
    a.insert(
        "logo.png".into(),
        std::fs::read("../examples/assets/logo.png").unwrap(),
    );
    a.insert("fonts/Brand.OTF".into(), b"font".to_vec());
    a
}

fn task(extra: &str) -> String {
    format!(
        r#"{{"engine": "docx", "output": "pdf", "today": "2026-11-29", "name": "Brief an X/Y", "data": {}{extra}}}"#,
        data()
    )
}

#[test]
fn fills_then_converts_with_libreoffice() {
    let job = parse_task(&task(r#", "pdfStandard": "a-2b""#)).unwrap();
    let tools = Fake::ok();
    let done = run_job(&job, &docx(), &assets(), &tools).unwrap();
    assert_eq!(done.file_name, "Brief_an_X_Y.pdf");
    assert!(done.bytes.starts_with(b"%PDF-"));
    let calls = tools.calls.borrow();
    let (cmd, args, files) = &calls[0];
    assert_eq!(cmd, SOFFICE);
    assert_eq!(args[0], "-env:UserInstallation=file://{cwd}/profile");
    assert!(args.windows(2).any(|w| w[0] == "--convert-to"
        && w[1].contains("\"SelectPdfVersion\":{\"type\":\"long\",\"value\":\"2\"}")));
    assert_eq!(args.last().unwrap(), "document.docx");
    // the filled document and the font, placed in the profile
    assert_eq!(
        files,
        &vec![
            "document.docx".to_string(),
            "profile/user/fonts/fonts_Brand.OTF".to_string()
        ]
    );
}

#[test]
fn plain_pdf_without_standard() {
    let a = soffice_args("x.docx", 0);
    assert!(a.contains(&"pdf:writer_pdf_Export".to_string()));
}

#[test]
fn failures_are_reported() {
    let job = parse_task(&task("")).unwrap();
    let mut t = Fake::ok();
    t.exit = Some(1);
    t.write_file = false;
    let e = run_job(&job, &docx(), &assets(), &t).unwrap_err();
    assert_eq!(e.id, "office.convert_failed");
    assert!(
        e.description.contains("could not be loaded"),
        "{}",
        e.description
    );
    let mut t = Fake::ok();
    t.timed_out = true;
    assert_eq!(
        run_job(&job, &docx(), &assets(), &t).unwrap_err().id,
        "office.timeout"
    );
    let mut t = Fake::ok();
    t.pdf = b"<html>".to_vec();
    assert_eq!(
        run_job(&job, &docx(), &assets(), &t).unwrap_err().id,
        "office.convert_failed"
    );
    // a template error comes before LibreOffice is called
    let t = Fake::ok();
    let e = run_job(&job, b"not a docx", &assets(), &t).unwrap_err();
    assert_eq!(e.id, "docx.bad_archive");
    assert!(t.calls.borrow().is_empty());
}

#[test]
fn tasks_are_checked() {
    for bad in [
        r#"{"engine": "typst", "today": "2026-11-29"}"#,
        r#"{"engine": "docx", "output": "docx", "today": "2026-11-29"}"#,
        r#"{"engine": "docx", "output": "pdf"}"#,
        r#"{"engine": "docx", "output": "pdf", "today": "2026-11-29", "pdfStandard": "ua-1"}"#,
    ] {
        assert_eq!(
            parse_task(bad).err().unwrap().id,
            "worker.bad_task",
            "{bad}"
        );
    }
    let j = parse_task(r#"{"engine": "docx", "output": "pdf", "today": "2026-11-29", "name": "..", "pdfStandard": "a-3b"}"#).unwrap();
    assert_eq!((j.name.as_str(), j.pdf_version), ("document", 3));
}

#[test]
fn odt_goes_to_libreoffice_as_odt() {
    let job =
        parse_task(r#"{"engine": "odt", "output": "pdf", "today": "2026-11-29", "data": {}}"#)
            .unwrap();
    let tools = Fake::ok();
    let odt = {
        use std::io::Write;
        let mut buf = std::io::Cursor::new(Vec::new());
        let mut z = zip::ZipWriter::new(&mut buf);
        let o = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        z.start_file("mimetype", o).unwrap();
        z.write_all(b"application/vnd.oasis.opendocument.text")
            .unwrap();
        z.start_file("content.xml", o).unwrap();
        z.write_all(b"<office:document-content xmlns:office=\"o\" xmlns:text=\"t\"><office:body><office:text><text:p>x</text:p></office:text></office:body></office:document-content>").unwrap();
        z.finish().unwrap();
        buf.into_inner()
    };
    run_job(&job, &odt, &Assets::new(), &tools).unwrap();
    let calls = tools.calls.borrow();
    assert_eq!(calls[0].1.last().unwrap(), "document.odt");
    assert_eq!(calls[0].2[0], "document.odt");
}
