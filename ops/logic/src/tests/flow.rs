use serde_json::{Value, json};

use super::fake::{Fake, invoice, job, template, with_hash};
use crate::data::{Rule, parse_rule, template_hash, title};
use crate::{fail, job_input, request, start_run, store};

const NOW: &str = "2026-11-29T10:00:00Z";

fn err_id(e: &str) -> String {
    serde_json::from_str::<Value>(e).unwrap()["error_id"]
        .as_str()
        .unwrap()
        .to_string()
}

fn caller() -> Fake {
    Fake::default()
        .with("A1", json!({ "id": "A1", "parts": [{ "type": "tpl:Asset", "attributes": { "name": "logo.png" } }] }))
        .with("A2", json!({ "id": "A2", "parts": [{ "type": "tpl:Asset", "attributes": { "name": "fonts/Brand.otf" } }] }))
        .me("U")
        .with("T", template("active", Some(r#"{"follow": {"customer": "customer", "items": "items[]"}}"#)))
        .with("I", invoice())
        .with("C", json!({ "id": "C", "parts": [{ "type": "base:Company", "attributes": { "name": "Beispiel AG" } }] }))
        .with("L1", json!({ "id": "L1", "parts": [{ "type": "sales:Line", "attributes": { "text": "A" } }] }))
        .with("L2", json!({ "id": "L2", "parts": [{ "type": "sales:Line", "attributes": { "text": "B" } }] }))
        // L3 is not readable by the caller
        .may("R_SALES", "create@dms:Document")
        // the caller holds its assignment at its request room already
        .may("R_REQ", "read")
        .rooms3()
}

fn system() -> Fake {
    let mut s = Fake::default()
        .me("SYS")
        .creating(json!({ "job": "J", "doc": "D", "run": "RUN", "job0": "J0", "job1": "J1" }));
    s = s
        .rooms3()
        .with(
            "R_REQ",
            json!({ "id": "R_REQ", "room": "R_REQS", "rooms": ["R_REQS"] }),
        )
        .with("I", invoice());
    s.query_items = vec![json!({ "id": "SET" })];
    s.views.insert("SET".into(), json!({ "id": "SET", "parts": [{ "type": "tpl:Settings", "attributes": { "dataOperations": ["sales:invoiceData"] } }] }));
    s
}

#[test]
fn request_reads_data_with_the_callers_rights() {
    let (c, s) = (caller(), system());
    let r = request(&c, &s, &json!({ "template": "T", "object": "I" }), NOW).unwrap();
    assert_eq!(r["job"], "J");
    assert_eq!(r["title"], "Rechnung R-1");
    let ops = s.ops();
    let create = &ops[0];
    assert_eq!(create["op"], "create");
    assert_eq!(create["room"], "R_REQ");
    let values = &create["types"]["tpl:Job"];
    assert_eq!(values["state"], "open");
    assert_eq!(values["documentDate"], "2026-11-29");
    assert!(
        values["templateHash"]
            .as_str()
            .unwrap()
            .starts_with("sha256:")
    );
    assert_eq!(values["targetRoom"], "R_SALES");
    assert!(values["dataHash"].as_str().unwrap().starts_with("sha256:"));
    let text = ops.iter().find(|o| o["op"] == "text").unwrap();
    let data: Value = serde_json::from_str(text["content"].as_str().unwrap()).unwrap();
    assert_eq!(data["number"], "R-1", "first part wins");
    assert_eq!(data["note"], "x");
    assert_eq!(data["customer"]["name"], "Beispiel AG");
    // L3 is left out: the caller cannot read it
    assert_eq!(data["items"].as_array().unwrap().len(), 2);
    let links: Vec<&Value> = ops.iter().filter(|o| o["op"] == "link").collect();
    assert!(
        links
            .iter()
            .any(|l| l["reference"] == "tpl:Job.requestedBy" && l["to"] == "U")
    );
    assert!(
        links
            .iter()
            .any(|l| l["reference"] == "tpl:Job.subjects" && l["to"] == "I")
    );
}

#[test]
fn same_data_same_hash() {
    let (c, s1, s2) = (caller(), system(), system());
    let a = request(&c, &s1, &json!({ "template": "T", "object": "I" }), NOW).unwrap();
    let b = request(
        &c,
        &s2,
        &json!({ "template": "T", "object": "I" }),
        "2026-12-01T00:00:00Z",
    )
    .unwrap();
    assert_eq!(a["dataHash"], b["dataHash"]);
}

#[test]
fn request_checks_template_objects_and_target() {
    let s = system();
    // inactive template, caller may not write it
    let c = caller().with("T", template("draft", None));
    assert_eq!(
        err_id(&request(&c, &s, &json!({ "template": "T", "object": "I" }), NOW).unwrap_err()),
        "tpl.template_inactive"
    );
    // an author may use the draft
    let c = caller()
        .with("T", template("draft", None))
        .may("T", "write");
    assert!(request(&c, &s, &json!({ "template": "T", "object": "I" }), NOW).is_ok());
    // unknown template, unreadable object
    let c = caller();
    assert_eq!(
        err_id(&request(&c, &s, &json!({ "template": "X" }), NOW).unwrap_err()),
        "tpl.not_found"
    );
    assert_eq!(
        err_id(&request(&c, &s, &json!({ "template": "T", "object": "L3" }), NOW).unwrap_err()),
        "tpl.not_found"
    );
    // no right to file a document where it would go
    let mut c = caller();
    c.may.clear();
    assert_eq!(
        err_id(&request(&c, &s, &json!({ "template": "T", "object": "I" }), NOW).unwrap_err()),
        "tpl.no_target_rights"
    );
    // too many objects
    let many: Vec<String> = (0..60).map(|i| format!("o{i}")).collect();
    assert_eq!(
        err_id(
            &request(
                &caller(),
                &s,
                &json!({ "template": "T", "objects": many }),
                NOW
            )
            .unwrap_err()
        ),
        "tpl.too_many_objects"
    );
}

#[test]
fn data_rule_with_operation() {
    let mut c = caller().with(
        "T",
        template(
            "active",
            Some(r#"{"op": "sales:invoiceData", "params": {"invoice": "$id", "all": "$ids"}}"#),
        ),
    );
    c.call_result = json!({ "number": "R-9", "gross": 10 });
    let s = system();
    let r = request(&c, &s, &json!({ "template": "T", "object": "I" }), NOW).unwrap();
    assert_eq!(r["title"], "Rechnung R-9");
    let calls = c.calls.borrow();
    assert_eq!(calls[0].0, "sales:invoiceData");
    assert_eq!(calls[0].1, json!({ "invoice": "I", "all": ["I"] }));
}

#[test]
fn data_rules_are_checked() {
    assert_eq!(parse_rule(None).unwrap(), Rule::Object { follow: vec![] });
    for bad in [
        "[]",
        "{\"op\": \"x\"}",
        "{\"follow\": {\"a\": 1}}",
        "{\"what\": 1}",
        "nope",
    ] {
        assert_eq!(
            err_id(&parse_rule(Some(bad)).unwrap_err()),
            "tpl.bad_data_rule",
            "{bad}"
        );
    }
    let mut c = caller().with("T", template("active", Some(r#"{"op": "x:y"}"#)));
    c.call_result = json!([1, 2]);
    assert_eq!(
        err_id(
            &request(
                &c,
                &system(),
                &json!({ "template": "T", "object": "I" }),
                NOW
            )
            .unwrap_err()
        ),
        "tpl.bad_data_rule"
    );
}

#[test]
fn titles() {
    let d = json!({ "number": "R-1", "n": 3, "o": {} });
    assert_eq!(title("Rechnung {number}", &d), "Rechnung R-1");
    assert_eq!(title("{n}. Mahnung {missing} {o}", &d), "3. Mahnung");
    assert_eq!(title("offen {", &d), "offen {");
    let inv = json!({ "invoice": { "number": "R-7" }, "a": { "b": { "c": { "d": 1 } } } });
    assert_eq!(title("Rechnung {invoice.number}", &inv), "Rechnung R-7");
    assert_eq!(title("{a.b.c.d}|{invoice}|{x.y}", &inv), "||");
}

fn drone() -> Fake {
    with_hash(Fake::default()
        .me("DRONE")
        .with("J", job("open", 0, None))
        .with("T", template("active", None))
        .with("A1", json!({ "id": "A1", "parts": [{ "type": "tpl:Asset", "attributes": { "name": "logo.png" } }] }))
        .with("A2", json!({ "id": "A2", "parts": [{ "type": "tpl:Asset", "attributes": { "name": "fonts/Brand.otf" } }] }))
        .text("J", "tpl:data", r#"{"number":"R-1"}"#)
        .may("J", "create@tpl:Attempt"))
}

#[test]
fn job_input_is_stable_and_complete() {
    let d = drone();
    let a = job_input(&d, &json!({ "id": "J" })).unwrap();
    assert_eq!(a, job_input(&d, &json!({ "id": "J" })).unwrap());
    assert_eq!(a["worker"], "templates");
    assert_eq!(
        a["task"],
        json!({ "engine": "typst", "output": "pdf", "data": { "number": "R-1" }, "locale": "de-DE",
        "today": "2026-11-29", "name": "Rechnung R-1", "pdfStandard": "a-3b" })
    );
    assert_eq!(
        a["inputs"],
        json!([{ "name": "template", "object": "T", "sha256": null }, { "name": "fonts/Brand.otf", "object": "A2", "sha256": null }, { "name": "logo.png", "object": "A1", "sha256": null }])
    );
    let d = drone().with("J", job("done", 0, None));
    assert_eq!(
        err_id(&job_input(&d, &json!({ "id": "J" })).unwrap_err()),
        "tpl.job_closed"
    );
}

fn sys_with_job(state: &str, run: Option<&str>) -> Fake {
    let mut s = with_hash(
        system()
            .with("J", job(state, 0, run))
            .with("T", template("active", None))
            .with("A1", json!({ "id": "A1", "parts": [{ "type": "tpl:Asset", "attributes": { "name": "logo.png" } }] }))
            .with("A2", json!({ "id": "A2", "parts": [{ "type": "tpl:Asset", "attributes": { "name": "fonts/Brand.otf" } }] })),
    );
    if state == "done" {
        s.views.get_mut("J").unwrap()["references"]["result"] = json!(["D0"]);
    }
    s
}

#[test]
fn store_files_the_document_and_is_idempotent() {
    let mut d = drone();
    d.uploads.insert("upl_d".into(), b"%PDF-1.7".to_vec());
    let s = sys_with_job("open", None);
    let r = store(
        &d,
        &s,
        &json!({ "id": "J", "status": "done", "upload": "upl_d", "mediaType": "application/pdf",
        "toolVersion": "templates@0.1.0", "metrics": { "pages": 1 } }),
    )
    .unwrap();
    assert_eq!(
        r,
        json!({ "job": "J", "document": "D", "metrics": { "pages": 1 } })
    );
    assert_eq!(s.put.borrow()[0], b"%PDF-1.7");
    let ops = s.ops();
    assert_eq!(ops[0]["room"], "R_SALES");
    assert_eq!(
        ops[0]["types"]["dms:Document"],
        json!({ "title": "Rechnung R-1", "documentDate": "2026-11-29" })
    );
    assert_eq!(
        ops[1],
        json!({ "op": "content", "id": "doc", "mediaType": "application/pdf", "filename": "Rechnung R-1.pdf", "ticket": "upl_sys_1" })
    );
    assert_eq!(
        ops[2]["values"],
        json!({ "templateHash": s.views["J"]["parts"][0]["attributes"]["templateHash"], "dataHash": "sha256:ab", "engine": "typst (templates@0.1.0)" })
    );
    assert_eq!(s.orders.borrow()[0]["expectVersions"], json!({ "J": 12 }));
    assert!(
        ops.iter()
            .any(|o| o["reference"] == "dms:Document.concerns" && o["to"] == "I")
    );
    assert!(
        ops.iter()
            .any(|o| o["op"] == "update" && o["types"]["tpl:Job"]["state"] == "done")
    );

    // a second call for the done job answers the same document and writes nothing
    let s = sys_with_job("done", None);
    let r = store(
        &d,
        &s,
        &json!({ "id": "J", "status": "done", "upload": "upl_d", "mediaType": "application/pdf" }),
    )
    .unwrap();
    assert_eq!(r, json!({ "job": "J", "document": "D0" }));
    assert!(s.ops().is_empty());
    // failed job, wrong status
    let s = sys_with_job("failed", None);
    assert_eq!(
        err_id(
            &store(
                &d,
                &s,
                &json!({ "id": "J", "status": "done", "upload": "upl_d", "mediaType": "application/pdf" })
            )
            .unwrap_err()
        ),
        "tpl.job_closed"
    );
    assert_eq!(
        err_id(&store(&d, &s, &json!({ "id": "J", "status": "failed" })).unwrap_err()),
        "tpl.bad_params"
    );
}

#[test]
fn fail_retries_until_the_third_attempt() {
    let d = drone();
    let s = sys_with_job("open", None);
    let r = fail(&d, &s, &json!({ "id": "J", "status": "retry", "errorId": "worker.budget", "description": "too slow" })).unwrap();
    assert_eq!(r, json!({ "job": "J", "state": "open", "attempts": 1 }));
    let mut s = sys_with_job("open", None);
    s.views.get_mut("J").unwrap()["parts"][0]["attributes"]["attempts"] = json!(2);
    let r = fail(&d, &s, &json!({ "id": "J", "status": "retry", "errorId": "worker.budget", "description": "too slow" })).unwrap();
    assert_eq!(r["state"], "failed");
    let s = sys_with_job("open", None);
    let r = fail(&d, &s, &json!({ "id": "J", "status": "failed", "errorId": "template.compile_failed", "description": "main.typ:3:1: unknown variable", "hint": "fix line 3" })).unwrap();
    assert_eq!(r["state"], "failed");
    let text = s.ops().into_iter().find(|o| o["op"] == "text").unwrap();
    assert_eq!(
        text["content"],
        "template.compile_failed: main.typ:3:1: unknown variable\nfix line 3"
    );
    let s = sys_with_job("done", None);
    assert_eq!(
        err_id(
            &fail(
                &d,
                &s,
                &json!({ "id": "J", "status": "failed", "errorId": "x", "description": "y" })
            )
            .unwrap_err()
        ),
        "tpl.job_closed"
    );
    assert_eq!(
        err_id(
            &fail(
                &d,
                &s,
                &json!({ "id": "J", "status": "done", "errorId": "x", "description": "y" })
            )
            .unwrap_err()
        ),
        "tpl.bad_params"
    );
}

#[test]
fn reports_are_guarded_by_the_job_version() {
    let d = drone();
    let s = sys_with_job("open", Some("RUN"));
    fail(
        &d,
        &s,
        &json!({ "id": "J", "status": "failed", "errorId": "x", "description": "y" }),
    )
    .unwrap();
    let order = &s.orders.borrow()[0];
    assert_eq!(order["expectVersions"], json!({ "J": 12 }));
    // the run keeps no counters: nothing is written to it
    assert!(!s.ops().iter().any(|o| o["id"] == "RUN"));
}

#[test]
fn runs_are_continued_only_by_their_requester_with_the_same_template_and_filter() {
    let run = |by: &str, filter: &str| {
        json!({ "id": "RUN", "parts": [{ "type": "tpl:Run", "attributes": { "filter": filter, "total": 3 } }],
        "references": { "requestedBy": [by], "template": ["T"] } })
    };
    let mut c = caller().with("RUN", run("U", "@sales:overdue"));
    c.query_items = vec![json!({ "id": "I" })];
    let s = system();
    let params = json!({ "template": "T", "type": "sales:Invoice", "filter": "sales:overdue", "run": "RUN" });
    let r = start_run(&c, &s, &params, NOW).unwrap();
    assert_eq!(r["run"], "RUN");
    assert_eq!(s.ops().last().unwrap()["types"]["tpl:Run"]["total"], 4);
    assert!(s.orders.borrow()[0]["expectVersions"].get("RUN").is_some());
    for other in [run("OTHER", "@sales:overdue"), run("U", "@sales:all")] {
        let c = caller().with("RUN", other);
        assert_eq!(
            err_id(&start_run(&c, &system(), &params, NOW).unwrap_err()),
            "tpl.not_found"
        );
    }
}

#[test]
fn start_run_opens_one_job_per_readable_object() {
    let mut c = caller().with("I2", json!({ "id": "I2", "room": "R_OTHER", "parts": [{ "type": "sales:Invoice", "attributes": { "number": "R-2" } }] }));
    c.query_items = vec![json!({ "id": "I" }), json!({ "id": "I2" })];
    // no right to file documents in I2's room: skipped
    let s = system().with(
        "I2",
        json!({ "id": "I2", "room": "R_OTHER", "rooms": ["R_OTHER"] }),
    );
    let r = start_run(
        &c,
        &s,
        &json!({ "template": "T", "type": "sales:Invoice", "filter": "sales:overdue" }),
        NOW,
    )
    .unwrap();
    assert_eq!(r["run"], "RUN");
    assert_eq!(r["jobs"], json!(["J0"]));
    assert_eq!(
        r["skipped"],
        json!([{ "object": "I2", "errorId": "tpl.no_target_rights" }])
    );
    let ops = s.ops();
    assert_eq!(ops[0]["types"]["tpl:Run"]["filter"], "@sales:overdue");
    assert!(
        ops.iter()
            .any(|o| o["reference"] == "tpl:Job.run" && o["from"] == "job0" && o["to"] == "run")
    );
    assert_eq!(ops.last().unwrap()["types"]["tpl:Run"]["total"], 1);
    assert_eq!(
        err_id(
            &start_run(
                &c,
                &s,
                &json!({ "template": "T", "type": "sales:Invoice" }),
                NOW
            )
            .unwrap_err()
        ),
        "tpl.bad_params"
    );
}

#[test]
fn only_the_drone_may_report() {
    // the requester can read the job, but holds no right on tpl:Attempt
    let mut requester = Fake::default().me("U").with("J", job("open", 0, None));
    requester.uploads.insert("u".into(), b"forged".to_vec());
    let s = sys_with_job("open", None);
    let e = store(
        &requester,
        &s,
        &json!({ "id": "J", "status": "done", "upload": "u", "mediaType": "application/pdf" }),
    )
    .unwrap_err();
    assert_eq!(err_id(&e), "tpl.not_a_renderer");
    let e = fail(
        &requester,
        &s,
        &json!({ "id": "J", "status": "failed", "errorId": "x", "description": "y" }),
    )
    .unwrap_err();
    assert_eq!(err_id(&e), "tpl.not_a_renderer");
    assert!(s.ops().is_empty());
}

#[test]
fn file_names_are_plain() {
    use crate::drone::clean_filename;
    assert_eq!(clean_filename("Rechnung R-1", "pdf"), "Rechnung R-1.pdf");
    assert_eq!(
        clean_filename("../../etc/passwd", "pdf"),
        "_.._etc_passwd.pdf"
    );
    assert_eq!(clean_filename("..", "pdf"), "document.pdf");
    assert_eq!(clean_filename("a\nb", "docx"), "a_b.docx");
    assert_eq!(clean_filename("brief.PDF", "pdf"), "brief.PDF");
}

#[test]
fn templates_for_a_type_refuse_other_objects() {
    let mut t = template("active", None);
    t["parts"][0]["attributes"]["forType"] = json!("sales:Order");
    let c = caller().with("T", t);
    let e = request(
        &c,
        &system(),
        &json!({ "template": "T", "object": "I" }),
        NOW,
    )
    .unwrap_err();
    assert_eq!(err_id(&e), "tpl.wrong_type");
    let mut t = template("active", None);
    t["parts"][0]["attributes"]["forType"] = json!("sales:Invoice");
    assert!(
        request(
            &caller().with("T", t),
            &system(),
            &json!({ "template": "T", "object": "I" }),
            NOW
        )
        .is_ok()
    );
}

#[test]
fn asset_names_are_checked_at_request() {
    for (a1, a2) in [("logo.png", "logo.png"), ("template", "x"), ("", "x")] {
        let c = caller()
            .with("A1", json!({ "id": "A1", "parts": [{ "type": "tpl:Asset", "attributes": { "name": a1 } }] }))
            .with("A2", json!({ "id": "A2", "parts": [{ "type": "tpl:Asset", "attributes": { "name": a2 } }] }));
        let e = request(
            &c,
            &system(),
            &json!({ "template": "T", "object": "I" }),
            NOW,
        )
        .unwrap_err();
        assert_eq!(err_id(&e), "tpl.bad_asset", "{a1} {a2}");
    }
}

#[test]
fn data_operations_follow_the_naming_rule() {
    assert!(parse_rule(Some(r#"{"op": "sales:invoiceData"}"#)).is_ok());
    for bad in [
        r#"{"op": "base:deleteAll"}"#,
        r#"{"op": "tpl:fakeData"}"#,
        r#"{"op": "x:Data"}"#,
    ] {
        assert_eq!(
            err_id(&parse_rule(Some(bad)).unwrap_err()),
            "tpl.bad_data_rule",
            "{bad}"
        );
    }
}

#[test]
fn object_list_limit_counts_the_single_object_too() {
    let many: Vec<String> = (0..50).map(|i| format!("o{i}")).collect();
    let e = request(
        &caller(),
        &system(),
        &json!({ "template": "T", "objects": many, "object": "I" }),
        NOW,
    )
    .unwrap_err();
    assert_eq!(err_id(&e), "tpl.too_many_objects");
}

#[test]
fn a_template_changed_since_the_request_is_refused() {
    let d = drone().with("T", {
        let mut t = template("active", None);
        t["parts"][0]["attributes"]["pdfStandard"] = json!("a-2b");
        t
    });
    assert_eq!(
        err_id(&job_input(&d, &json!({ "id": "J" })).unwrap_err()),
        "tpl.template_changed"
    );
    let mut d = drone();
    d.uploads.insert("u".into(), b"x".to_vec());
    let s = sys_with_job("open", None).with("T", {
        let mut t = template("active", None);
        t["parts"][0]["attributes"]["pdfStandard"] = json!("a-2b");
        t
    });
    let e = store(
        &d,
        &s,
        &json!({ "id": "J", "status": "done", "upload": "u", "mediaType": "application/pdf" }),
    )
    .unwrap_err();
    assert_eq!(err_id(&e), "tpl.template_changed");
    assert!(s.ops().is_empty());
}

#[test]
fn file_names_avoid_reserved_characters() {
    use crate::drone::clean_filename;
    assert_eq!(
        clean_filename("a:b*c?d\"e<f>g|h. ", "pdf"),
        "a_b_c_d_e_f_g_h.pdf"
    );
}

#[test]
fn empty_for_type_means_any() {
    let mut t = template("active", None);
    t["parts"][0]["attributes"]["forType"] = json!("  ");
    assert!(
        request(
            &caller().with("T", t),
            &system(),
            &json!({ "template": "T", "object": "I" }),
            NOW
        )
        .is_ok()
    );
}

#[test]
fn linking_jobs_to_a_template_does_not_count_as_a_change() {
    // the kernel moves the template's version when a job is linked to it
    let mut d = drone();
    d.views.get_mut("T").unwrap()["_version"] = json!(99);
    assert!(job_input(&d, &json!({ "id": "J" })).is_ok());
    // a new file of an asset does count
    let mut d = drone();
    d.views.get_mut("A1").unwrap()["content"] = json!({ "sha256": "other" });
    assert_eq!(
        err_id(&job_input(&d, &json!({ "id": "J" })).unwrap_err()),
        "tpl.template_changed"
    );
}

#[test]
fn review_round_three() {
    // too many assets are refused at request
    let mut t = template("active", None);
    t["referencesTruncated"] = json!(["assets"]);
    assert_eq!(
        err_id(
            &request(
                &caller().with("T", t),
                &system(),
                &json!({ "template": "T", "object": "I" }),
                NOW
            )
            .unwrap_err()
        ),
        "tpl.too_many_assets"
    );
    // op with other keys
    assert_eq!(
        err_id(&parse_rule(Some(r#"{"op": "sales:invoiceData", "follow": {}}"#)).unwrap_err()),
        "tpl.bad_data_rule"
    );
    // continuing a run with an empty page writes nothing
    let run = json!({ "id": "RUN", "parts": [{ "type": "tpl:Run", "attributes": { "filter": "@sales:overdue", "total": 3 } }],
        "references": { "requestedBy": ["U"], "template": ["T"] } });
    let c = caller().with("RUN", run);
    let s = system();
    let r = start_run(&c, &s, &json!({ "template": "T", "type": "sales:Invoice", "filter": "sales:overdue", "run": "RUN" }), NOW).unwrap();
    assert_eq!(r["run"], "RUN");
    // no job, only the cursor moves on
    let ops = s.ops();
    assert_eq!(ops.len(), 1);
    assert_eq!(ops[0]["id"], "RUN");
}

#[test]
fn the_worker_is_chosen_at_request() {
    let worker_of = |attrs: Value| {
        let mut t = template("active", None);
        for (k, v) in attrs.as_object().unwrap() {
            t["parts"][0]["attributes"][k] = v.clone();
        }
        let s = system();
        request(
            &caller().with("T", t),
            &s,
            &json!({ "template": "T", "object": "I" }),
            NOW,
        )
        .unwrap();
        s.ops()[0]["types"]["tpl:Job"]["worker"].clone()
    };
    assert_eq!(worker_of(json!({})), "templates");
    assert_eq!(worker_of(json!({ "engine": "latex" })), "templates-latex");
    assert_eq!(
        worker_of(json!({ "engine": "docx", "output": "docx" })),
        "templates"
    );
    assert_eq!(
        worker_of(json!({ "engine": "docx", "output": "pdf" })),
        "templates-office"
    );
    assert_eq!(
        worker_of(
            json!({ "engine": "docx", "output": "pdf", "pdfRoute": "worker", "pdfStandard": "a-2b" })
        ),
        "templates"
    );
    // jobInput names the job's worker
    let mut d = drone();
    d.views.get_mut("J").unwrap()["parts"][0]["attributes"]["worker"] = json!("templates-office");
    assert_eq!(
        job_input(&d, &json!({ "id": "J" })).unwrap()["worker"],
        "templates-office"
    );
}

#[test]
fn data_operations_must_be_allowed_by_the_tenant() {
    let c = caller().with(
        "T",
        template("active", Some(r#"{"op": "crm:contactData"}"#)),
    );
    let e = request(
        &c,
        &system(),
        &json!({ "template": "T", "object": "I" }),
        NOW,
    )
    .unwrap_err();
    assert_eq!(err_id(&e), "tpl.operation_not_allowed");
    let mut s = system();
    s.query_items.clear();
    let c = caller().with(
        "T",
        template("active", Some(r#"{"op": "sales:invoiceData"}"#)),
    );
    assert_eq!(
        err_id(&request(&c, &s, &json!({ "template": "T", "object": "I" }), NOW).unwrap_err()),
        "tpl.operation_not_allowed"
    );
}

#[test]
fn a_failing_data_operation_fails_the_whole_run_page() {
    let mut c = caller().with(
        "T",
        template("active", Some(r#"{"op": "sales:invoiceData"}"#)),
    );
    c.query_items = vec![json!({ "id": "I" })];
    c.call_error = Some(r#"{"error_id": "sales.broken", "description": "x"}"#.into());
    let s = system();
    let e = start_run(
        &c,
        &s,
        &json!({ "template": "T", "type": "sales:Invoice", "filter": "sales:overdue" }),
        NOW,
    )
    .unwrap_err();
    assert_eq!(err_id(&e), "sales.broken");
    assert!(s.ops().is_empty());
}

#[test]
fn run_pages_are_taken_once() {
    let run = |cursor: Value| {
        json!({ "id": "RUN", "parts": [{ "type": "tpl:Run", "attributes": { "filter": "@sales:overdue", "total": 3, "cursor": cursor } }],
        "references": { "requestedBy": ["U"], "template": ["T"] } })
    };
    let params = |after: Option<&str>| {
        let mut p = json!({ "template": "T", "type": "sales:Invoice", "filter": "sales:overdue", "run": "RUN" });
        if let Some(a) = after {
            p["after"] = json!(a);
        }
        p
    };
    let mut c = caller().with("RUN", run(json!("I0")));
    c.query_items = vec![json!({ "id": "I" })];
    // the right page
    let s = system();
    start_run(&c, &s, &params(Some("I0")), NOW).unwrap();
    assert!(
        s.ops().last().unwrap()["types"]["tpl:Run"]
            .get("cursor")
            .is_some()
    );
    // the same page again, or no after
    assert_eq!(
        err_id(&start_run(&c, &system(), &params(Some("X")), NOW).unwrap_err()),
        "tpl.run_cursor"
    );
    assert_eq!(
        err_id(&start_run(&c, &system(), &params(None), NOW).unwrap_err()),
        "tpl.run_cursor"
    );
}

#[test]
fn document_date_can_be_given() {
    let s = system();
    request(
        &caller(),
        &s,
        &json!({ "template": "T", "object": "I", "documentDate": "2026-12-01" }),
        NOW,
    )
    .unwrap();
    assert_eq!(s.ops()[0]["types"]["tpl:Job"]["documentDate"], "2026-12-01");
    let e = request(
        &caller(),
        &system(),
        &json!({ "template": "T", "object": "I", "documentDate": "2026-02-30" }),
        NOW,
    )
    .unwrap_err();
    assert_eq!(err_id(&e), "tpl.bad_params");
}

#[test]
fn templates_must_have_a_possible_engine_and_output() {
    let mut t = template("active", None);
    t["parts"][0]["attributes"]["output"] = json!("docx");
    assert_eq!(
        err_id(
            &request(
                &caller().with("T", t),
                &system(),
                &json!({ "template": "T", "object": "I" }),
                NOW
            )
            .unwrap_err()
        ),
        "tpl.bad_template"
    );
}

#[test]
fn store_checks_the_media_type_and_clears_the_data() {
    let mut d = drone();
    d.uploads.insert("u".into(), b"x".to_vec());
    let s = sys_with_job("open", None);
    let e = store(
        &d,
        &s,
        &json!({ "id": "J", "status": "done", "upload": "u", "mediaType": "text/html" }),
    )
    .unwrap_err();
    assert_eq!(err_id(&e), "tpl.bad_params");
    store(
        &d,
        &s,
        &json!({ "id": "J", "status": "done", "upload": "u", "mediaType": "application/pdf" }),
    )
    .unwrap();
    assert!(
        s.ops()
            .iter()
            .any(|o| o["op"] == "text" && o["textType"] == "tpl:data" && o["content"].is_null())
    );
    // a final failure clears them too, a retry keeps them
    let s = sys_with_job("open", None);
    fail(
        &d,
        &s,
        &json!({ "id": "J", "status": "retry", "errorId": "x", "description": "y" }),
    )
    .unwrap();
    assert!(!s.ops().iter().any(|o| o["textType"] == "tpl:data"));
    let s = sys_with_job("open", None);
    fail(
        &d,
        &s,
        &json!({ "id": "J", "status": "failed", "errorId": "x", "description": "y" }),
    )
    .unwrap();
    assert!(
        s.ops()
            .iter()
            .any(|o| o["textType"] == "tpl:data" && o["content"].is_null())
    );
}

#[test]
fn job_input_names_the_sha256_of_each_input() {
    let mut d = drone();
    d.views.get_mut("T").unwrap()["content"]["sha256"] = json!("aa");
    d.views.get_mut("A1").unwrap()["content"] = json!({ "sha256": "bb" });
    let d = with_hash(d);
    let a = job_input(&d, &json!({ "id": "J" })).unwrap();
    assert_eq!(a["inputs"][0]["sha256"], "aa");
    assert!(
        a["inputs"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["name"] == "logo.png" && i["sha256"] == "bb")
    );
}

#[test]
fn renaming_or_retiring_a_template_does_not_change_its_state() {
    let mut d = drone();
    d.views.get_mut("T").unwrap()["parts"][0]["attributes"]["name"] = json!("Neu");
    d.views.get_mut("T").unwrap()["parts"][0]["attributes"]["status"] = json!("retired");
    assert!(job_input(&d, &json!({ "id": "J" })).is_ok());
}

#[test]
fn odt_to_pdf_only_through_office() {
    let mut t = template("active", None);
    t["parts"][0]["attributes"]["engine"] = json!("odt");
    t["parts"][0]["attributes"]["pdfRoute"] = json!("worker");
    assert_eq!(
        err_id(
            &request(
                &caller().with("T", t),
                &system(),
                &json!({ "template": "T", "object": "I" }),
                NOW
            )
            .unwrap_err()
        ),
        "tpl.bad_template"
    );
}

#[test]
fn a_complete_run_cannot_start_over() {
    let run = json!({ "id": "RUN", "parts": [{ "type": "tpl:Run", "attributes": { "filter": "@sales:overdue", "total": 3, "cursor": "!complete" } }],
        "references": { "requestedBy": ["U"], "template": ["T"] } });
    let c = caller().with("RUN", run);
    let e = start_run(&c, &system(), &json!({ "template": "T", "type": "sales:Invoice", "filter": "sales:overdue", "run": "RUN" }), NOW).unwrap_err();
    assert_eq!(err_id(&e), "tpl.run_cursor");
    // the last page marks the run complete
    let mut c = caller();
    c.query_items = vec![json!({ "id": "I" })];
    let s = system();
    start_run(
        &c,
        &s,
        &json!({ "template": "T", "type": "sales:Invoice", "filter": "sales:overdue" }),
        NOW,
    )
    .unwrap();
    assert_eq!(
        s.ops().last().unwrap()["types"]["tpl:Run"]["cursor"],
        "!complete"
    );
}

#[test]
fn setting_a_default_does_not_change_the_template_state() {
    let mut d = drone();
    d.views.get_mut("T").unwrap()["parts"][0]["attributes"]["pdfRoute"] = json!("office");
    assert!(job_input(&d, &json!({ "id": "J" })).is_ok());
}

#[test]
fn pdf_standards_must_fit_the_route() {
    let mut t = template("active", None);
    t["parts"][0]["attributes"]["engine"] = json!("docx");
    t["parts"][0]["attributes"]["pdfStandard"] = json!("ua-1");
    assert_eq!(
        err_id(
            &request(
                &caller().with("T", t),
                &system(),
                &json!({ "template": "T", "object": "I" }),
                NOW
            )
            .unwrap_err()
        ),
        "tpl.bad_template"
    );
    let mut t = template("active", None);
    t["parts"][0]["attributes"]["pdfStandard"] = json!("ua-1");
    assert!(
        request(
            &caller().with("T", t),
            &system(),
            &json!({ "template": "T", "object": "I" }),
            NOW
        )
        .is_ok()
    );
}

#[test]
fn a_changed_template_wins_over_a_wrong_media_type() {
    let mut d = drone();
    d.uploads.insert("u".into(), b"x".to_vec());
    let s = sys_with_job("open", None).with("T", {
        let mut t = template("active", None);
        t["parts"][0]["attributes"]["pdfStandard"] = json!("a-2b");
        t
    });
    let e = store(
        &d,
        &s,
        &json!({ "id": "J", "status": "done", "upload": "u", "mediaType": "text/html" }),
    )
    .unwrap_err();
    assert_eq!(err_id(&e), "tpl.template_changed");
}

#[test]
fn docx_to_pdf_in_the_worker_writes_only_a_2b() {
    let mut t = template("active", None);
    for (k, v) in [
        ("engine", "docx"),
        ("pdfRoute", "worker"),
        ("pdfStandard", "a-3b"),
    ] {
        t["parts"][0]["attributes"][k] = json!(v);
    }
    assert_eq!(
        err_id(
            &request(
                &caller().with("T", t),
                &system(),
                &json!({ "template": "T", "object": "I" }),
                NOW
            )
            .unwrap_err()
        ),
        "tpl.bad_template"
    );
}

#[test]
fn a_blank_pdf_standard_is_not_sent() {
    let mut t = template("active", None);
    t["parts"][0]["attributes"]["pdfStandard"] = json!(" ");
    let d = with_hash(drone().with("T", t));
    let a = job_input(&d, &json!({ "id": "J" })).unwrap();
    assert!(a["task"].get("pdfStandard").is_none());
}

#[test]
fn e_invoices_need_typst_pdf_and_pdf_a_3b() {
    let req = |attrs: &[(&str, &str)]| {
        let mut t = template("active", None);
        for (k, v) in attrs {
            t["parts"][0]["attributes"][*k] = json!(v);
        }
        request(
            &caller().with("T", t),
            &system(),
            &json!({ "template": "T", "object": "I" }),
            NOW,
        )
    };
    assert!(req(&[("eInvoice", "factur-x-en16931")]).is_ok());
    assert!(req(&[("eInvoice", "factur-x-basic"), ("pdfStandard", "a-3b")]).is_ok());
    for bad in [
        vec![("eInvoice", "factur-x-en16931"), ("pdfStandard", "a-2b")],
        vec![("eInvoice", "factur-x-en16931"), ("engine", "docx")],
        vec![
            ("eInvoice", "factur-x-en16931"),
            ("engine", "docx"),
            ("output", "docx"),
        ],
        vec![("eInvoice", "xrechnung")],
    ] {
        assert_eq!(
            err_id(&req(&bad).unwrap_err()),
            "tpl.bad_template",
            "{bad:?}"
        );
    }
}

#[test]
fn the_e_invoice_profile_reaches_the_worker_and_the_hash() {
    let d = drone();
    let plain = job_input(&d, &json!({ "id": "J" })).unwrap();
    assert!(plain["task"].get("eInvoice").is_none());
    let mut t = template("active", None);
    t["parts"][0]["attributes"]["eInvoice"] = json!("factur-x-basic");
    let before = template_hash(&d, &d.views["T"]).unwrap();
    let after = template_hash(&d, &t).unwrap();
    assert_ne!(before, after);
    let d = with_hash(drone().with("T", t));
    let a = job_input(&d, &json!({ "id": "J" })).unwrap();
    assert_eq!(a["task"]["eInvoice"], "factur-x-basic");
}

#[test]
fn latex_templates_go_to_their_worker() {
    let req = |attrs: &[(&str, &str)]| {
        let mut t = template("active", None);
        for (k, v) in attrs {
            t["parts"][0]["attributes"][*k] = json!(v);
        }
        request(
            &caller().with("T", t),
            &system(),
            &json!({ "template": "T", "object": "I" }),
            NOW,
        )
    };
    for std in ["", "a-2b", "a-3b"] {
        assert!(
            req(&[("engine", "latex"), ("pdfStandard", std)]).is_ok(),
            "{std}"
        );
    }
    for bad in [
        vec![("engine", "latex"), ("output", "docx")],
        vec![("engine", "latex"), ("pdfStandard", "ua-1")],
        vec![("engine", "latex"), ("eInvoice", "factur-x-en16931")],
    ] {
        assert_eq!(
            err_id(&req(&bad).unwrap_err()),
            "tpl.bad_template",
            "{bad:?}"
        );
    }
}
