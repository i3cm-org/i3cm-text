use serde_json::{Value, json};

use super::fake::{Fake, invoice, rendering, template, with_hash};
use crate::data::{Rule, parse_rule, template_hash, title};
use crate::{fail, render_input, request, start_run, store};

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
        .may("R_SALES", "create@dms:Document+tpl:Rendering")
        // the caller holds its assignment at its request room already
        .may("R_REQ", "read")
        .rooms3()
        // the caller creates the document it asks for
        .creating(json!({ "doc": "D" }))
}

fn system() -> Fake {
    let mut s = Fake::default()
        .me("SYS")
        .creating(json!({ "doc": "D", "run": "RUN", "doc0": "D0", "doc1": "D1" }));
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
    assert_eq!(r["document"], "D");
    assert_eq!(r["state"], "open");
    assert_eq!(r["title"], "Rechnung R-1");
    // the caller writes, the carrier does not
    assert!(s.ops().is_empty());
    let ops = c.ops();
    let create = &ops[0];
    assert_eq!(create["op"], "create");
    // the document lies where it goes from the request on
    assert_eq!(create["room"], "R_SALES");
    assert_eq!(
        create["types"]["dms:Document"],
        json!({ "title": "Rechnung R-1", "documentDate": "2026-11-29" })
    );
    let values = &create["types"]["tpl:Rendering"];
    assert_eq!(values["state"], "open");
    assert_eq!(values["attempts"], 0);
    assert!(
        values["templateHash"]
            .as_str()
            .unwrap()
            .starts_with("sha256:")
    );
    assert!(values["dataHash"].as_str().unwrap().starts_with("sha256:"));
    assert!(create["types"].get("tasks:Task").is_none());
    let text = ops.iter().find(|o| o["op"] == "text").unwrap();
    assert_eq!(text["textType"], "tpl:renderingData");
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
            .any(|l| l["reference"] == "tpl:Rendering.requestedBy" && l["to"] == "U")
    );
    assert!(
        links
            .iter()
            .any(|l| l["reference"] == "dms:Document.concerns" && l["to"] == "I")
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
    Fake::default()
        .me("DRONE")
        .with("J", rendering("open", 0))
        .may("J", "create@tpl:Attempt")
}

fn asset(id: &str, name: &str) -> Value {
    json!({ "id": id, "parts": [{ "type": "tpl:Asset", "attributes": { "name": name } }] })
}

/// The carrier's host with the document `J` waiting for its rendering, its template and data.
fn sys_with(state: &str, attempts: i64) -> Fake {
    let mut s = system()
        .with("T", template("active", None))
        .with("A1", asset("A1", "logo.png"))
        .with("A2", asset("A2", "fonts/Brand.otf"))
        .text("J", "tpl:renderingData", r#"{"number":"R-1"}"#);
    s.views.insert("J".into(), rendering(state, attempts));
    with_hash(s)
}

/// The same, with the template changed after the request.
fn changed(f: impl Fn(&mut Value)) -> Fake {
    let mut s = sys_with("open", 0);
    f(s.views.get_mut("T").unwrap());
    s
}

#[test]
fn render_input_is_stable_and_complete() {
    let (d, s) = (drone(), sys_with("open", 0));
    let a = render_input(&d, &s, &json!({ "id": "J" })).unwrap();
    assert_eq!(a, render_input(&d, &s, &json!({ "id": "J" })).unwrap());
    assert_eq!(a["worker"], "templates");
    // name and day come from the document, which the drone does not read
    assert_eq!(
        a["task"],
        json!({ "engine": "typst", "output": "pdf", "data": { "number": "R-1" }, "locale": "de-DE",
        "today": "2026-11-29", "name": "Rechnung R-1", "pdfStandard": "a-3b" })
    );
    assert_eq!(
        a["inputs"],
        json!([{ "name": "template", "object": "T", "sha256": null }, { "name": "fonts/Brand.otf", "object": "A2", "sha256": null }, { "name": "logo.png", "object": "A1", "sha256": null }])
    );
    assert!(s.ops().is_empty());
    assert_eq!(
        err_id(&render_input(&d, &sys_with("failed", 3), &json!({ "id": "J" })).unwrap_err()),
        "tpl.rendering_closed"
    );
}

#[test]
fn store_sets_the_content_and_takes_the_part_off() {
    let s = sys_with("open", 0);
    let r = store(
        &drone(),
        &s,
        &json!({ "id": "J", "status": "done", "upload": "upl_d", "mediaType": "application/pdf",
        "toolVersion": "templates@0.1.0", "metrics": { "pages": 1 } }),
        NOW,
    )
    .unwrap();
    assert_eq!(r, json!({ "document": "J", "metrics": { "pages": 1 } }));
    let ops = s.ops();
    // the drone's ticket goes into the order unchanged
    assert_eq!(
        ops[0],
        json!({ "op": "content", "id": "J", "mediaType": "application/pdf", "filename": "Rechnung R-1.pdf", "ticket": "upl_d" })
    );
    assert_eq!(s.orders.borrow()[0]["expectVersions"], json!({ "J": 12 }));
    let kinds: Vec<&str> = ops.iter().map(|o| o["op"].as_str().unwrap()).collect();
    // texts before the part goes, the links of the part with their reference, the new link last
    assert_eq!(
        kinds,
        [
            "content", "text", "unlink", "unlink", "detach", "attach", "link"
        ]
    );
    assert_eq!(ops[1]["textType"], "tpl:renderingData");
    assert!(ops[1]["content"].is_null());
    assert_eq!(ops[2]["reference"], "tpl:Rendering.template");
    assert_eq!(ops[3]["reference"], "tpl:Rendering.requestedBy");
    assert_eq!(ops[4]["type"], "tpl:Rendering");
    assert_eq!(
        ops[5]["values"],
        json!({ "templateHash": s.views["J"]["parts"][1]["attributes"]["templateHash"], "dataHash": "sha256:ab", "engine": "typst (templates@0.1.0)", "generatedAt": NOW })
    );
    assert_eq!(ops[6]["reference"], "tpl:Generated.template");
    // the objects it concerns stay
    assert!(
        !ops.iter()
            .any(|o| o["reference"] == "dms:Document.concerns")
    );

    // a second call finds no rendering: not found, nothing written
    let mut s = sys_with("open", 0);
    s.views.get_mut("J").unwrap()["types"] = json!([{ "type": "dms:Document" }]);
    s.views.get_mut("J").unwrap()["parts"] =
        json!([{ "type": "dms:Document", "attributes": { "title": "Rechnung R-1" } }]);
    let e = store(
        &drone(),
        &s,
        &json!({ "id": "J", "status": "done", "upload": "upl_d", "mediaType": "application/pdf" }),
        NOW,
    )
    .unwrap_err();
    assert_eq!(err_id(&e), "tpl.not_found");
    assert!(s.ops().is_empty());
    // a failed one, a wrong status
    let s = sys_with("failed", 3);
    assert_eq!(
        err_id(
            &store(
                &drone(),
                &s,
                &json!({ "id": "J", "status": "done", "upload": "upl_d", "mediaType": "application/pdf" }), NOW
            )
            .unwrap_err()
        ),
        "tpl.rendering_closed"
    );
    assert_eq!(
        err_id(&store(&drone(), &s, &json!({ "id": "J", "status": "failed" }), NOW).unwrap_err()),
        "tpl.bad_params"
    );
}

#[test]
fn fail_retries_until_the_third_attempt() {
    let d = drone();
    let s = sys_with("open", 0);
    let r = fail(&d, &s, &json!({ "id": "J", "status": "retry", "errorId": "worker.budget", "description": "too slow" })).unwrap();
    assert_eq!(
        r,
        json!({ "document": "J", "state": "open", "attempts": 1 })
    );
    assert!(!s.ops().iter().any(|o| o["type"] == "tasks:Task"));
    let s = sys_with("open", 2);
    let r = fail(&d, &s, &json!({ "id": "J", "status": "retry", "errorId": "worker.budget", "description": "too slow" })).unwrap();
    assert_eq!(r["state"], "failed");
    let task = s
        .ops()
        .into_iter()
        .find(|o| o["type"] == "tasks:Task")
        .unwrap();
    // the template's name and the error, not the document's title
    assert_eq!(
        task["values"],
        json!({ "subject": "Rechnung: worker.budget", "status": "open", "role": "tpl:steward" })
    );
    let s = sys_with("open", 0);
    let r = fail(&d, &s, &json!({ "id": "J", "status": "failed", "errorId": "template.compile_failed", "description": "main.typ:3:1: unknown variable", "hint": "fix line 3" })).unwrap();
    assert_eq!(r["state"], "failed");
    let text = s.ops().into_iter().find(|o| o["op"] == "text").unwrap();
    assert_eq!(text["textType"], "tpl:renderingError");
    assert_eq!(
        text["content"],
        "template.compile_failed: main.typ:3:1: unknown variable\nfix line 3"
    );
    // the data stay, for retry
    assert!(!s.ops().iter().any(|o| o["textType"] == "tpl:renderingData"));
    let s = sys_with("failed", 3);
    assert_eq!(
        err_id(
            &fail(
                &d,
                &s,
                &json!({ "id": "J", "status": "failed", "errorId": "x", "description": "y" })
            )
            .unwrap_err()
        ),
        "tpl.rendering_closed"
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
fn reports_are_guarded_by_the_document_version() {
    let s = sys_with("open", 0);
    fail(
        &drone(),
        &s,
        &json!({ "id": "J", "status": "failed", "errorId": "x", "description": "y" }),
    )
    .unwrap();
    assert_eq!(s.orders.borrow()[0]["expectVersions"], json!({ "J": 12 }));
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
    assert_eq!(r["documents"], json!(["D0"]));
    assert_eq!(r["failed"], json!([]));
    assert_eq!(
        r["skipped"],
        json!([{ "object": "I2", "errorId": "tpl.no_target_rights" }])
    );
    let ops = s.ops();
    assert_eq!(ops[0]["types"]["tpl:Run"]["filter"], "@sales:overdue");
    assert!(
        ops.iter()
            .any(|o| o["reference"] == "tpl:Run.renderedDocuments"
                && o["from"].as_str().unwrap().ends_with("-run")
                && o["to"].as_str().unwrap().ends_with("-doc0"))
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
    // the requester can read the document, but holds no right on tpl:Attempt
    let requester = Fake::default().me("U").with("J", rendering("open", 0));
    let s = sys_with("open", 0);
    let e = store(
        &requester,
        &s,
        &json!({ "id": "J", "status": "done", "upload": "u", "mediaType": "application/pdf" }),
        NOW,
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
    let e = render_input(&requester, &s, &json!({ "id": "J" })).unwrap_err();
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
    let s = changed(|t| t["parts"][0]["attributes"]["pdfStandard"] = json!("a-2b"));
    assert_eq!(
        err_id(&render_input(&drone(), &s, &json!({ "id": "J" })).unwrap_err()),
        "tpl.template_changed"
    );
    let e = store(
        &drone(),
        &s,
        &json!({ "id": "J", "status": "done", "upload": "u", "mediaType": "application/pdf" }),
        NOW,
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
fn linking_documents_to_a_template_does_not_count_as_a_change() {
    // the kernel moves the template's version when a document is linked to it
    let s = changed(|t| t["_version"] = json!(99));
    assert!(render_input(&drone(), &s, &json!({ "id": "J" })).is_ok());
    // a new file of an asset does count
    let mut s = sys_with("open", 0);
    s.views.get_mut("A1").unwrap()["content"] = json!({ "sha256": "other" });
    assert_eq!(
        err_id(&render_input(&drone(), &s, &json!({ "id": "J" })).unwrap_err()),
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
    // no document, only the cursor moves on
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
        let c = caller().with("T", t);
        request(
            &c,
            &system(),
            &json!({ "template": "T", "object": "I" }),
            NOW,
        )
        .unwrap();
        c.ops()[0]["types"]["tpl:Rendering"]["worker"].clone()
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
    // renderInput names the document's worker, and refuses one its template does not give
    let s = sys_with("open", 0);
    assert_eq!(
        render_input(&drone(), &s, &json!({ "id": "J" })).unwrap()["worker"],
        "templates"
    );
    let mut s = sys_with("open", 0);
    s.views.get_mut("J").unwrap()["parts"][1]["attributes"]["worker"] = json!("templates-office");
    assert_eq!(
        err_id(&render_input(&drone(), &s, &json!({ "id": "J" })).unwrap_err()),
        "tpl.broken_rendering"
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
    let c = caller();
    request(
        &c,
        &system(),
        &json!({ "template": "T", "object": "I", "documentDate": "2026-12-01" }),
        NOW,
    )
    .unwrap();
    assert_eq!(
        c.ops()[0]["types"]["dms:Document"]["documentDate"],
        "2026-12-01"
    );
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
    let s = sys_with("open", 0);
    let e = store(
        &drone(),
        &s,
        &json!({ "id": "J", "status": "done", "upload": "u", "mediaType": "text/html" }),
        NOW,
    )
    .unwrap_err();
    assert_eq!(err_id(&e), "tpl.bad_params");
    store(
        &drone(),
        &s,
        &json!({ "id": "J", "status": "done", "upload": "u", "mediaType": "application/pdf" }),
        NOW,
    )
    .unwrap();
    assert!(s.ops().iter().any(|o| o["op"] == "text"
        && o["textType"] == "tpl:renderingData"
        && o["content"].is_null()));
    // the error text too, where there is one
    let mut s = sys_with("open", 1);
    s.views.get_mut("J").unwrap()["texts"] = json!(["tpl:renderingData", "tpl:renderingError"]);
    store(
        &drone(),
        &s,
        &json!({ "id": "J", "status": "done", "upload": "u", "mediaType": "application/pdf" }),
        NOW,
    )
    .unwrap();
    assert!(
        s.ops()
            .iter()
            .any(|o| o["textType"] == "tpl:renderingError" && o["content"].is_null())
    );
}

#[test]
fn render_input_names_the_sha256_of_each_input() {
    let mut s = sys_with("open", 0);
    s.views.get_mut("T").unwrap()["content"]["sha256"] = json!("aa");
    s.views.get_mut("A1").unwrap()["content"] = json!({ "sha256": "bb" });
    let s = with_hash(s);
    let a = render_input(&drone(), &s, &json!({ "id": "J" })).unwrap();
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
    let s = changed(|t| {
        t["parts"][0]["attributes"]["name"] = json!("Neu");
        t["parts"][0]["attributes"]["status"] = json!("retired");
    });
    assert!(render_input(&drone(), &s, &json!({ "id": "J" })).is_ok());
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
    let s = changed(|t| t["parts"][0]["attributes"]["pdfRoute"] = json!("office"));
    assert!(render_input(&drone(), &s, &json!({ "id": "J" })).is_ok());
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
    let s = changed(|t| t["parts"][0]["attributes"]["pdfStandard"] = json!("a-2b"));
    let e = store(
        &drone(),
        &s,
        &json!({ "id": "J", "status": "done", "upload": "u", "mediaType": "text/html" }),
        NOW,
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
    let s = with_hash(changed(|t| {
        t["parts"][0]["attributes"]["pdfStandard"] = json!(" ")
    }));
    let a = render_input(&drone(), &s, &json!({ "id": "J" })).unwrap();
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
    let s = sys_with("open", 0);
    let plain = render_input(&drone(), &s, &json!({ "id": "J" })).unwrap();
    assert!(plain["task"].get("eInvoice").is_none());
    let mut t = template("active", None);
    t["parts"][0]["attributes"]["eInvoice"] = json!("factur-x-basic");
    let before = template_hash(&s, &s.views["T"]).unwrap();
    let after = template_hash(&s, &t).unwrap();
    assert_ne!(before, after);
    let s = with_hash(changed(|x| *x = t.clone()));
    let a = render_input(&drone(), &s, &json!({ "id": "J" })).unwrap();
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

#[test]
fn given_data_replace_the_templates_data_rule() {
    let c = caller().with(
        "T",
        template(
            "active",
            Some(r#"{"op": "sales:invoiceData", "params": {"invoice": "$id"}}"#),
        ),
    );
    let given = json!({ "number": "G-7", "lines": [1, 2] });
    let r = request(
        &c,
        &system(),
        &json!({ "template": "T", "object": "I", "data": given }),
        NOW,
    )
    .unwrap();
    // no data operation ran, the object is what the document concerns
    assert!(c.calls.borrow().is_empty());
    assert_eq!(r["title"], "Rechnung G-7");
    let ops = c.ops();
    let text = ops.iter().find(|o| o["op"] == "text").unwrap();
    let data: Value = serde_json::from_str(text["content"].as_str().unwrap()).unwrap();
    assert_eq!(data, given);
    let (_, hash) = crate::data::serialize(&given).unwrap();
    assert_eq!(r["dataHash"], hash);
    assert!(
        ops.iter()
            .any(|l| l["reference"] == "dms:Document.concerns" && l["to"] == "I")
    );
}
