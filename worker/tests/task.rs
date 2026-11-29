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
