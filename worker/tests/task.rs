use i3cm_templates::Assets;
use i3cm_worker_templates::{parse_task, run_job};

#[test]
fn task_needs_today() {
    assert_eq!(
        parse_task(r#"{"engine": "typst"}"#).err().unwrap().id,
        "worker.bad_task"
    );
    assert_eq!(parse_task("not json").err().unwrap().id, "worker.bad_task");
    assert!(parse_task(r#"{"engine": "typst", "today": "2026-11-29"}"#).is_ok());
}

#[test]
fn engine_and_output_must_fit() {
    let e = parse_task(r#"{"engine": "typst", "output": "docx", "today": "2026-11-29"}"#)
        .err()
        .unwrap();
    assert_eq!(e.id, "worker.bad_task");
}

#[test]
fn output_names_are_plain() {
    for (name, want) in [
        ("..", "document.pdf"),
        ("../../etc/x", "_.._etc_x.pdf"),
        ("", "document.pdf"),
        ("Rechnung R-1", "Rechnung_R-1.pdf"),
    ] {
        let task =
            serde_json::json!({"engine": "typst", "today": "2026-11-29", "name": name}).to_string();
        let job = parse_task(&task).unwrap();
        let done = run_job(&job, b"x", &Assets::new()).unwrap();
        assert_eq!(done.file_name, want, "{name:?}");
        assert!(!done.file_name.contains('/'));
    }
}

#[test]
fn typst_and_docx_jobs_run() {
    let job = parse_task(r#"{"engine": "typst", "today": "2026-11-29", "data": {"x": "Hallo"}}"#)
        .unwrap();
    let done = run_job(
        &job,
        b"#import \"/i3cm.typ\": data\n#data.x",
        &Assets::new(),
    )
    .unwrap();
    assert!(done.bytes.starts_with(b"%PDF-") && done.pages == Some(1));
    let docx = std::fs::read("../examples/docx/letter.docx").unwrap();
    let data = std::fs::read_to_string("../examples/data/letter.json").unwrap();
    let mut assets = Assets::new();
    assets.insert(
        "logo.png".into(),
        std::fs::read("../examples/assets/logo.png").unwrap(),
    );
    let task = format!(r#"{{"engine": "docx", "today": "2026-11-29", "data": {data}}}"#);
    let done = run_job(&parse_task(&task).unwrap(), &docx, &assets).unwrap();
    assert!(done.file_name.ends_with(".docx") && done.bytes.starts_with(b"PK"));
}

#[test]
fn today_must_be_a_date() {
    for d in ["2026-02-31", "2026-13-01", "morgen"] {
        let task = serde_json::json!({"engine": "docx", "today": d}).to_string();
        assert_eq!(
            parse_task(&task).err().unwrap().id,
            "worker.bad_task",
            "{d}"
        );
    }
}

#[test]
fn odt_jobs_run() {
    let task = r#"{"engine": "odt", "today": "2026-11-29", "data": {"name": "X & Y"}}"#;
    let job = parse_task(task).unwrap();
    assert_eq!(job.output, "odt");
    // a minimal ODT built in place
    use std::io::Write;
    let mut buf = std::io::Cursor::new(Vec::new());
    {
        let mut z = zip::ZipWriter::new(&mut buf);
        let o = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        z.start_file("mimetype", o).unwrap();
        z.write_all(b"application/vnd.oasis.opendocument.text")
            .unwrap();
        z.start_file("content.xml", o).unwrap();
        z.write_all(b"<office:document-content xmlns:office=\"o\" xmlns:text=\"t\"><office:body><office:text><text:p>{{ name }}</text:p></office:text></office:body></office:document-content>").unwrap();
        z.start_file("META-INF/manifest.xml", o).unwrap();
        z.write_all(b"<manifest:manifest xmlns:manifest=\"m\"/>")
            .unwrap();
        z.finish().unwrap();
    }
    let done = run_job(&job, &buf.into_inner(), &Assets::new()).unwrap();
    assert!(done.file_name.ends_with(".odt"));
    assert_eq!(done.media_type, "application/vnd.oasis.opendocument.text");
    assert!(
        i3cm_templates::odt::body_text(&done.bytes)
            .unwrap()
            .contains("X & Y")
    );
}

#[test]
fn e_invoice_jobs_run() {
    let data = std::fs::read_to_string("../examples/data/einvoice.json").unwrap();
    let template = std::fs::read("../examples/typst/einvoice.typ").unwrap();
    let mut assets = Assets::new();
    assets.insert(
        "logo.png".into(),
        std::fs::read("../examples/assets/logo.png").unwrap(),
    );
    let task = format!(
        r#"{{"engine": "typst", "today": "2026-11-29", "eInvoice": "factur-x-en16931", "data": {data}}}"#
    );
    let done = run_job(&parse_task(&task).unwrap(), &template, &assets).unwrap();
    i3cm_templates::einvoice::check_pdf(&done.bytes, i3cm_templates::einvoice::Profile::En16931)
        .unwrap();
    let bad = format!(
        r#"{{"engine": "docx", "today": "2026-11-29", "eInvoice": "factur-x-en16931", "data": {data}}}"#
    );
    assert_eq!(
        parse_task(&bad).err().map(|e| e.id),
        Some("worker.bad_task")
    );
    let odd =
        format!(r#"{{"engine": "typst", "today": "2026-11-29", "eInvoice": 5, "data": {data}}}"#);
    assert_eq!(
        parse_task(&odd).err().map(|e| e.id),
        Some("worker.bad_task")
    );
}
