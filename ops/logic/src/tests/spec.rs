//! Documents waiting for their rendering, end to end against the stateful test host: request,
//! the drone's operations, the failure task, `state`, `retry`, `discard`, `runState`, the freeze
//! guard and the rights of the profiles. The case names T01 and on are local to this file.

use std::panic::{AssertUnwindSafe, catch_unwind};

use serde_json::{Value, json};

use super::catalog::Catalog;
use super::rooms::{KEEPER, Setup, document, err, ok, request, run, setup, user};
use super::world::{ROOT, World};
use crate::{
    ATTEMPT, DOCUMENT, GENERATED, Host, RENDERING, RESOLVE, RUN, TASK, TEMPLATE, TEXT_DATA,
    TEXT_ERROR,
};

const DRONE: &str = "DR";
const STEWARD: &str = "ST";
/// A guardian: writes what no profile may, for test data.
const GUARD: &str = "G";

/// The setup of `rooms`, with a drone, a steward for the room `docs`, a worker of the tasks
/// module and a guardian.
fn world(cat: &Catalog) -> Setup {
    let s = setup(cat);
    let w = &s.w;
    w.account(DRONE);
    w.assign(DRONE, "tpl:renderer", None);
    // the steward: once with the profile's rooms (it reads the templates in `tpl`; its rows without
    // a room act nowhere then) and at the room where documents are made
    w.account(STEWARD);
    w.assign(STEWARD, "tpl:steward", None);
    w.assign(STEWARD, "tpl:steward", Some(&s.docs));
    // a person working with tasks, who reads documents
    w.account("W");
    w.assign("W", "tasks:worker", None);
    w.assign("W", "dms:reader", None);
    w.guardian(GUARD);
    s
}

fn ask(s: &Setup, who: &str, object: &str) -> String {
    document(&ok(request(s, who, object)))
}

fn store(w: &World, doc: &str) -> Result<Value, String> {
    let ticket = format!("tk-{doc}-{}", w.calls().len());
    w.put_upload(DRONE, &ticket, b"%PDF-1.7".to_vec());
    w.call(
        DRONE,
        "store",
        json!({ "id": doc, "status": "done", "upload": ticket, "mediaType": "application/pdf",
            "toolVersion": "templates@0.3.0" }),
    )
}

fn fail(w: &World, doc: &str, status: &str) -> Result<Value, String> {
    w.call(
        DRONE,
        "fail",
        json!({ "id": doc, "status": status, "errorId": "template.compile_failed",
            "description": "main.typ:3:1: unknown variable" }),
    )
}

fn input(w: &World, who: &str, doc: &str) -> Result<Value, String> {
    w.call(who, "renderInput", json!({ "id": doc }))
}

fn rendering(w: &World, doc: &str) -> Value {
    Value::Object(w.obj(doc).unwrap().parts[RENDERING].clone())
}

fn carries(w: &World, doc: &str, t: &str) -> bool {
    w.obj(doc).is_some_and(|o| o.carries(t))
}

/// A failed document: three failures of the drone.
fn failed(s: &Setup, who: &str, object: &str) -> String {
    let d = ask(s, who, object);
    ok(fail(&s.w, &d, "failed"));
    d
}

fn eid(v: &Value) -> &str {
    v["error_id"].as_str().unwrap_or("")
}

fn refused(r: &Value) -> Vec<(String, String)> {
    r["refused"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| {
            (
                x["document"].as_str().unwrap().to_string(),
                x["errorId"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

// ----- cases as functions of the catalog -----

/// T01, T02: a request creates the document without content where it goes.
fn t01(cat: &Catalog) {
    let s = world(cat);
    let w = &s.w;
    let r = ok(request(&s, "N", &s.doc));
    assert_eq!(r["state"], "open");
    assert_eq!(r["title"], "Letter 1");
    assert!(r["dataHash"].as_str().unwrap().starts_with("sha256:"));
    let d = document(&r);
    let o = w.obj(&d).unwrap();
    assert_eq!(o.rooms, vec![s.docs.clone()]);
    assert!(o.content.is_null());
    assert_eq!(o.parts[DOCUMENT]["title"], "Letter 1");
    assert_eq!(o.parts[DOCUMENT]["documentDate"], "2026-12-07");
    assert_eq!(o.parts[RENDERING]["state"], "open");
    assert_eq!(o.parts[RENDERING]["attempts"], 0);
    assert_eq!(o.ends("concerns"), vec![s.doc.clone()]);
    assert_eq!(o.ends("template"), vec![s.t.clone()]);
    assert_eq!(o.ends("requestedBy"), vec!["N".to_string()]);
    assert!(o.texts.contains_key(TEXT_DATA));
    assert!(!o.carries(TASK));
    assert!(w.rooms_named("N").is_empty(), "no request room");
    // the requester reads the document, not its rendering part
    let v = w.handle("N").get(&d).unwrap();
    assert!(crate::view::part(&v, RENDERING).is_none());
    // T02: without objects, in the room tpl with empty concerns
    let d = document(&ok(w.call("N", "request", json!({ "template": s.t }))));
    let o = w.obj(&d).unwrap();
    assert_eq!(o.rooms, vec![w.room("tpl")]);
    assert!(o.ends("concerns").is_empty());
}

/// T03, T04: a limit of the data gives a failed document with its task, without data.
fn t03(cat: &Catalog) {
    let s = world(cat);
    let w = &s.w;
    let big = w.object(
        &[(
            DOCUMENT,
            json!({ "title": "big", "number": "9", "blob": "x".repeat(5 << 20) }),
        )],
        &[&s.docs],
    );
    let r = ok(request(&s, "N", &big));
    assert_eq!(r["state"], "failed");
    let d = document(&r);
    let o = w.obj(&d).unwrap();
    assert_eq!(o.parts[RENDERING]["state"], "failed");
    assert_eq!(o.parts[RENDERING]["errorId"], "tpl.data_too_large");
    assert!(!o.texts.contains_key(TEXT_DATA));
    assert!(o.texts.contains_key(TEXT_ERROR));
    assert_eq!(o.parts[TASK]["role"], "tpl:steward");
    assert_eq!(o.parts[TASK]["status"], "open");
    // T04: an end with more than 100 objects
    w.set_attr(
        &s.t,
        TEMPLATE,
        "dataRule",
        json!(r#"{"follow": {"items": "items[]"}}"#),
    );
    let many = w.object(&[(DOCUMENT, json!({ "title": "many" }))], &[&s.docs]);
    for _ in 0..101 {
        let x = w.object(&[(DOCUMENT, json!({ "title": "x" }))], &[&s.docs]);
        w.link(&many, "items", &x);
    }
    let r = ok(request(&s, "N", &many));
    assert_eq!(r["state"], "failed");
    assert_eq!(
        rendering(w, &document(&r))["errorId"],
        "tpl.too_many_objects"
    );
}

/// T05, T06: refused requests write nothing.
fn t05(cat: &Catalog) {
    let s = world(cat);
    let w = &s.w;
    let before = w.snapshot_ids();
    let many: Vec<String> = (0..51).map(|i| format!("o{i}")).collect();
    let e = err(w.call("N", "request", json!({ "template": s.t, "objects": many })));
    assert_eq!(eid(&e), "tpl.too_many_objects");
    for (params, id) in [
        (
            json!({ "template": "nope", "object": s.doc }),
            "tpl.not_found",
        ),
        (
            json!({ "template": s.t, "object": s.doc, "documentDate": "2026-02-30" }),
            "tpl.bad_params",
        ),
    ] {
        assert_eq!(eid(&err(w.call("N", "request", params))), id);
    }
    // no right to file
    w.account("H");
    w.assign("H", "tpl:user", None);
    w.assign("H", "dms:reader", None);
    let before_h = w.snapshot_ids();
    assert_eq!(eid(&err(request(&s, "H", &s.doc))), "tpl.no_target_rights");
    assert_eq!(w.snapshot_ids(), before_h);
    // a template for another type, and one that cannot be made
    w.set_attr(&s.t, TEMPLATE, "forType", json!("sales:Invoice"));
    assert_eq!(eid(&err(request(&s, "N", &s.doc))), "tpl.wrong_type");
    w.set_attr(&s.t, TEMPLATE, "forType", json!(""));
    w.set_attr(&s.t, TEMPLATE, "output", json!("docx"));
    assert_eq!(eid(&err(request(&s, "N", &s.doc))), "tpl.bad_template");
    let (rooms, objects) = w.snapshot_ids();
    assert_eq!(rooms, before.0);
    assert_eq!(
        objects.len(),
        before.1.len() + 3,
        "only the account and its assignments"
    );
}

/// T07: the work lists of the drones; a frozen document is in none.
fn t07(cat: &Catalog) {
    let s = world(cat);
    let w = &s.w;
    let d = ask(&s, "N", &s.doc);
    let lists = |who: &str| -> Vec<&'static str> {
        [
            "openRenderings",
            "openOfficeRenderings",
            "openLatexRenderings",
        ]
        .into_iter()
        .filter(|f| {
            w.handle(who)
                .query(RENDERING, &json!({ "where": format!("@tpl:{f}") }))
                .unwrap()["items"]
                .as_array()
                .unwrap()
                .iter()
                .any(|i| i["id"] == json!(d))
        })
        .collect()
    };
    assert_eq!(lists(DRONE), vec!["openRenderings"]);
    // a person does not see the part
    assert!(lists("N").is_empty());
    // frozen before the guard existed: in no list
    w.freeze(&d);
    assert!(lists(DRONE).is_empty());
}

/// T08, T09: renderInput.
fn t08(cat: &Catalog) {
    let s = world(cat);
    let w = &s.w;
    let d = ask(&s, "N", &s.doc);
    let a = ok(input(w, DRONE, &d));
    assert_eq!(a, ok(input(w, DRONE, &d)));
    assert_eq!(a["worker"], "templates");
    assert_eq!(a["task"]["name"], "Letter 1");
    assert_eq!(a["task"]["today"], "2026-12-07");
    assert_eq!(a["task"]["data"]["number"], "1");
    // the drone does not read the document's own part
    let v = w.handle(DRONE).get(&d).unwrap();
    assert!(crate::view::part(&v, DOCUMENT).is_none());
    // T09: whoever may not create tpl:Attempt
    for op in ["renderInput", "store", "fail"] {
        let e = err(w.call(
            "N",
            op,
            json!({ "id": d, "status": if op == "fail" { "failed" } else { "done" },
                "upload": "x", "mediaType": "application/pdf", "errorId": "x", "description": "y" }),
        ));
        assert_eq!(eid(&e), "tpl.not_a_renderer", "{op}");
    }
}

/// T10, T10a, T10b, T10c: store.
fn t10(cat: &Catalog) {
    let s = world(cat);
    let w = &s.w;
    let d = ask(&s, "N", &s.doc);
    ok(fail(w, &d, "retry"));
    ok(fail(w, &d, "retry"));
    assert_eq!(rendering(w, &d)["attempts"], 2);
    let hash = rendering(w, &d)["templateHash"].clone();
    let r = ok(store(w, &d));
    assert_eq!(r["document"], json!(d));
    let o = w.obj(&d).unwrap();
    assert_eq!(o.content["mediaType"], "application/pdf");
    assert_eq!(o.content["filename"], "Letter 1.pdf");
    assert!(!o.carries(RENDERING));
    assert_eq!(o.parts[GENERATED]["templateHash"], hash);
    assert_eq!(o.parts[GENERATED]["engine"], "typst (templates@0.3.0)");
    assert!(
        o.parts[GENERATED]["dataHash"]
            .as_str()
            .unwrap()
            .starts_with("sha256:")
    );
    assert_eq!(o.ends("template"), vec![s.t.clone()]);
    assert!(o.refs.contains_key("tpl:Generated.template"));
    assert!(!o.refs.keys().any(|k| k.starts_with("tpl:Rendering.")));
    assert!(o.texts.is_empty(), "data and error ended");
    assert_eq!(o.ends("concerns"), vec![s.doc.clone()]);
    assert!(!o.carries(TASK));
    // T10a: without an error text
    let d = ask(&s, "N", &s.doc2);
    ok(store(w, &d));
    // T10c: a file larger than the module could hold; the code never reads it
    let d = ask(&s, "N", &s.doc2);
    w.put_upload(DRONE, "huge", vec![0u8; 17 << 20]);
    w.clear_calls();
    ok(w.call(
        DRONE,
        "store",
        json!({ "id": d, "status": "done", "upload": "huge", "mediaType": "application/pdf" }),
    ));
    assert!(w.calls().iter().all(|c| !c.contains("upload")));
    // a ticket nobody left
    let d = ask(&s, "N", &s.doc2);
    let e = err(w.call(
        DRONE,
        "store",
        json!({ "id": d, "status": "done", "upload": "nothing", "mediaType": "application/pdf" }),
    ));
    assert_eq!(eid(&e), "ticket.invalid");
    assert!(carries(w, &d, RENDERING));
}

/// T10d, T17c, T33: marker types attached by mistake.
fn t10d(cat: &Catalog) {
    let s = world(cat);
    let w = &s.w;
    let d = ask(&s, "N", &s.doc);
    // nobody attaches a marker type, nor creates an object with one
    w.account("E");
    w.assign("E", "test:everything", None);
    for who in [GUARD, "E"] {
        for m in [RESOLVE, ATTEMPT] {
            let e = err(w.order_as(
                who,
                json!([{ "op": "attach", "id": d, "type": m, "values": {} }]),
            ));
            assert_eq!(eid(&e), "tpl.marker_type", "{who} {m}");
            assert_eq!(e["status"], 409);
        }
    }
    let e = err(w.order_as(
        "E",
        json!([{ "op": "create", "ref": "x", "room": s.docs,
            "types": { DOCUMENT: { "title": "x" }, RENDERING: { "state": "failed" }, RESOLVE: {} } }]),
    ));
    assert_eq!(eid(&e), "tpl.marker_type");
    assert_eq!(
        eid(&err(w.call(
            GUARD,
            "guardMarker",
            json!({ "type": RESOLVE })
        ))),
        "module.hook_only"
    );
    // the hook leaves `may` as it is: the drone and the steward still pass their checks
    assert!(
        w.handle(DRONE)
            .may(&d, &format!("create@{ATTEMPT}"))
            .unwrap()
    );
    // stock from before the hook: a marker attached all the same is taken off
    w.attach_raw(&d, RESOLVE);
    ok(store(w, &d));
    assert!(!carries(w, &d, RESOLVE) && !carries(w, &d, RENDERING));
    // T33: an attached tpl:Attempt blocks the drone; discard ends it
    let d = ask(&s, "N", &s.doc);
    w.attach_raw(&d, ATTEMPT);
    assert_eq!(eid(&err(input(w, DRONE, &d))), "tpl.not_a_renderer");
    let r = ok(w.call(STEWARD, "discard", json!({ "document": d })));
    assert_eq!(r["discarded"], json!([d]));
    assert!(w.obj(&d).is_none());
    // T17c: asked for again with another template by someone else, with a tpl:Attempt on it
    let d = failed(&s, "N", &s.doc);
    w.attach_raw(&d, ATTEMPT);
    let t2 = w.object(
        &[(
            TEMPLATE,
            json!({ "name": "Other", "kind": "letter", "engine": "typst", "output": "pdf", "status": "active" }),
        )],
        &[&w.room("tpl"), &w.room("tpl/active")],
    );
    w.set_content(
        &t2,
        json!({ "mediaType": "text/x-typst", "filename": "o.typ" }),
    );
    ok(w.call("M", "request", json!({ "template": t2, "document": d })));
    let o = w.obj(&d).unwrap();
    assert_eq!(o.ends("template"), vec![t2.clone()]);
    assert_eq!(o.ends("requestedBy"), vec!["M".to_string()]);
    assert!(!o.carries(ATTEMPT));
    assert_eq!(o.parts[RENDERING]["state"], "open");
}

/// T11, T11a, T12, T13: what store and fail refuse.
fn t11(cat: &Catalog) {
    let s = world(cat);
    let w = &s.w;
    let d = ask(&s, "N", &s.doc);
    ok(store(w, &d));
    let before = w.obj(&d).unwrap();
    assert_eq!(eid(&err(store(w, &d))), "tpl.not_found");
    assert_eq!(eid(&err(fail(w, &d, "failed"))), "tpl.not_found");
    let after = w.obj(&d).unwrap();
    assert_eq!(after.version, before.version, "nothing written");
    // T12: the template changed
    let d = ask(&s, "N", &s.doc);
    w.set_attr(&s.t, TEMPLATE, "locale", json!("en-GB"));
    assert_eq!(eid(&err(store(w, &d))), "tpl.template_changed");
    w.set_attr(&s.t, TEMPLATE, "locale", Value::Null);
    // T13: content from elsewhere
    let d = ask(&s, "N", &s.doc);
    w.set_content(
        &d,
        json!({ "mediaType": "text/plain", "filename": "x.txt" }),
    );
    assert_eq!(eid(&err(store(w, &d))), "tpl.content_present");
    assert_eq!(w.obj(&d).unwrap().content["filename"], "x.txt");
}

/// T14, T15, T16: failures and the task.
fn t14(cat: &Catalog) {
    let s = world(cat);
    let w = &s.w;
    let d = ask(&s, "N", &s.doc);
    ok(fail(w, &d, "retry"));
    let r = ok(fail(w, &d, "retry"));
    assert_eq!(r["state"], "open");
    assert_eq!(r["attempts"], 2);
    assert!(!carries(w, &d, TASK));
    let r = ok(fail(w, &d, "retry"));
    assert_eq!(r["state"], "failed");
    let o = w.obj(&d).unwrap();
    assert_eq!(o.parts[TASK]["subject"], "Letter: template.compile_failed");
    assert_eq!(o.parts[TASK]["role"], "tpl:steward");
    assert!(o.texts.contains_key(TEXT_DATA), "the data stay for retry");
    assert!(o.texts[TEXT_ERROR].starts_with("template.compile_failed: "));
    // T16: a final failure at once
    let d = ask(&s, "N", &s.doc);
    let r = ok(fail(w, &d, "failed"));
    assert_eq!(r["state"], "failed");
    assert!(carries(w, &d, TASK));
}

/// T17, T17a, T17b, T18: asking for a failed document again.
fn t17(cat: &Catalog) {
    let s = world(cat);
    let w = &s.w;
    let d = failed(&s, "N", &s.doc);
    let r = ok(w.call(
        "N",
        "request",
        json!({ "template": s.t, "document": d, "object": s.doc2 }),
    ));
    assert_eq!(r["document"], json!(d));
    assert_eq!(r["state"], "open");
    let o = w.obj(&d).unwrap();
    assert_eq!(o.parts[RENDERING]["state"], "open");
    assert_eq!(o.parts[RENDERING]["attempts"], 0);
    assert_eq!(o.parts[DOCUMENT]["title"], "Letter 2");
    assert!(!o.carries(TASK));
    assert!(!o.texts.contains_key(TEXT_ERROR));
    assert_eq!(o.ends("concerns"), vec![s.doc2.clone()]);
    assert_eq!(o.ends("requestedBy"), vec!["N".to_string()]);
    // T18: an open one
    let e = err(w.call("N", "request", json!({ "template": s.t, "document": d })));
    assert_eq!(eid(&e), "tpl.rendering_open");
    // T17a: a failed one without its error text
    let d = failed(&s, "N", &s.doc);
    ok(w.order_as(
        GUARD,
        json!([{ "op": "text", "id": d, "textType": TEXT_ERROR, "content": null }]),
    ));
    ok(w.call("N", "request", json!({ "template": s.t, "document": d })));
    // T17b: may file documents there, may not write this one
    let d = failed(&s, "N", &s.doc);
    w.account("F");
    w.assign("F", "tpl:user", None);
    w.assign("F", "test:filer", None);
    let v = w.obj(&d).unwrap().version;
    let e = err(w.call("F", "request", json!({ "template": s.t, "document": d })));
    assert_eq!(eid(&e), "tpl.no_target_rights");
    assert_eq!(w.obj(&d).unwrap().version, v);
}

/// T19, T19a, T20: retry.
fn t19(cat: &Catalog) {
    let s = world(cat);
    let w = &s.w;
    let d = ask(&s, "N", &s.doc);
    // the template is fixed after the request: the drone fails
    w.set_attr(&s.t, TEMPLATE, "locale", json!("en-GB"));
    assert_eq!(eid(&err(input(w, DRONE, &d))), "tpl.template_changed");
    ok(fail(w, &d, "failed"));
    let old = rendering(w, &d)["templateHash"].clone();
    // T19a: a person takes the task, sets its concerns and gives it a deadline
    ok(w.order_as(
        "W",
        json!([
            { "op": "link", "reference": "tasks:Task.assignees", "from": d, "to": "W" },
            { "op": "link", "reference": "tasks:Task.concerns", "from": d, "to": s.doc2 },
            { "op": "attach", "id": d, "type": "tasks:Deadline", "values": { "due": "2026-12-31" } }
        ]),
    ));
    let r = ok(w.call(STEWARD, "retry", json!({ "document": d })));
    assert_eq!(r["retried"], json!([d]));
    let o = w.obj(&d).unwrap();
    assert_eq!(o.parts[RENDERING]["state"], "open");
    assert_ne!(o.parts[RENDERING]["templateHash"], old);
    assert!(!o.carries(TASK) && !o.carries("tasks:Deadline"));
    assert_eq!(o.refs["dms:Document.concerns"], vec![s.doc.clone()]);
    assert!(!o.refs.keys().any(|k| k.starts_with("tasks:")));
    ok(store(w, &d));
    // T20: one without data; the others go on
    let big = w.object(
        &[(
            DOCUMENT,
            json!({ "title": "big", "blob": "x".repeat(5 << 20) }),
        )],
        &[&s.docs],
    );
    let nodata = ask(&s, "N", &big);
    let other = failed(&s, "N", &s.doc);
    let r = ok(w.call(STEWARD, "retry", json!({ "documents": [nodata, other] })));
    assert_eq!(r["retried"], json!([other]));
    assert_eq!(
        refused(&r),
        vec![(nodata.clone(), "tpl.no_data".to_string())]
    );
}

/// T21, T22, T22a, T22b, T22c: who ends what.
fn t21(cat: &Catalog) {
    let s = world(cat);
    let w = &s.w;
    let d = failed(&s, "N", &s.doc);
    let done = ask(&s, "N", &s.doc);
    ok(store(w, &done));
    let before = w.snapshot_ids();
    // without tpl:Resolve, on a finished document, on one never requested
    for (who, op, id) in [
        ("M", "retry", d.as_str()),
        ("M", "discard", d.as_str()),
        (STEWARD, "retry", done.as_str()),
        (STEWARD, "discard", done.as_str()),
        (STEWARD, "discard", s.doc.as_str()),
    ] {
        let r = ok(w.call(who, op, json!({ "document": id })));
        assert_eq!(
            refused(&r),
            vec![(id.to_string(), "tpl.not_found".to_string())],
            "{who} {op}"
        );
    }
    assert_eq!(w.snapshot_ids(), before, "nothing written");
    // T22: failed and open documents go; whoever asked may discard as well
    let open = ask(&s, "N", &s.doc);
    let r = ok(w.call(STEWARD, "discard", json!({ "documents": [d, open] })));
    assert_eq!(r["discarded"], json!([d, open]));
    let own = ask(&s, "N", &s.doc);
    ok(w.call("N", "discard", json!({ "document": own })));
    assert!(w.obj(&own).is_none());
    // with content from elsewhere: see t34
    // T22a: a type of another module on one of them
    let tagged = ask(&s, "N", &s.doc);
    let plain = ask(&s, "N", &s.doc);
    ok(w.order_as(
        GUARD,
        json!([{ "op": "attach", "id": tagged, "type": "x:Tag", "values": {} }]),
    ));
    let r = ok(w.call(STEWARD, "discard", json!({ "documents": [tagged, plain] })));
    assert_eq!(r["discarded"], json!([plain]));
    assert_eq!(
        refused(&r),
        vec![(tagged.clone(), "tpl.foreign_type".to_string())]
    );
    // T22b: a drone holds the lock: the whole call fails
    let locked = ask(&s, "N", &s.doc);
    let free = ask(&s, "N", &s.doc);
    w.fail_write(&locked, Some("lock.held"));
    let e = err(w.call(STEWARD, "discard", json!({ "documents": [free, locked] })));
    assert_eq!(eid(&e), "lock.held");
    assert!(w.obj(&free).is_some() && w.obj(&locked).is_some());
    w.fail_write(&locked, None);
    // T22c: deleting it directly needs delete on tpl:Rendering too
    let e = err(w.order_as("N", json!([{ "op": "delete", "id": free }])));
    assert_eq!(eid(&e), "rights.denied");
    w.account("E");
    w.assign("E", "test:everything", None);
    ok(w.order_as("E", json!([{ "op": "delete", "id": free }])));
}

/// T23, T23a: tasks of others.
fn t23(cat: &Catalog) {
    let s = world(cat);
    let w = &s.w;
    let d = ask(&s, "N", &s.doc);
    ok(w.order_as(
        GUARD,
        json!([{ "op": "attach", "id": d, "type": TASK, "values": { "subject": "check", "status": "open", "role": "dms:archivist" } }]),
    ));
    ok(fail(w, &d, "failed"));
    assert_eq!(w.obj(&d).unwrap().parts[TASK]["role"], "dms:archivist");
    ok(w.call(STEWARD, "retry", json!({ "document": d })));
    assert_eq!(w.obj(&d).unwrap().parts[TASK]["subject"], "check");
    // T23a: the module's task taken off by someone else
    let d = failed(&s, "N", &s.doc);
    ok(w.order_as("W", json!([{ "op": "detach", "id": d, "type": TASK }])));
    ok(w.call(STEWARD, "retry", json!({ "document": d })));
    let d = failed(&s, "N", &s.doc);
    ok(w.order_as("W", json!([{ "op": "detach", "id": d, "type": TASK }])));
    ok(w.call("N", "request", json!({ "template": s.t, "document": d })));
}

/// T24: state.
fn t24(cat: &Catalog) {
    let s = world(cat);
    let w = &s.w;
    let st = |d: &str| w.call("N", "state", json!({ "document": d }));
    let open = ask(&s, "N", &s.doc);
    let r = ok(st(&open));
    assert_eq!(r["state"], "open");
    assert_eq!(r["attempts"], 0);
    assert_eq!(r["frozen"], false);
    assert_eq!(r["template"], json!(s.t));
    assert!(r.get("data").is_none());
    let bad = failed(&s, "N", &s.doc);
    let r = ok(st(&bad));
    assert_eq!(r["state"], "failed");
    assert_eq!(r["errorId"], "template.compile_failed");
    let done = ask(&s, "N", &s.doc);
    ok(store(w, &done));
    assert_eq!(ok(st(&done))["state"], "done");
    assert_eq!(ok(st(&s.doc))["state"], "none");
    // a foreign task changes nothing
    ok(w.order_as(
        GUARD,
        json!([{ "op": "attach", "id": open, "type": TASK, "values": { "subject": "x", "status": "open", "role": "dms:archivist" } }]),
    ));
    assert_eq!(ok(st(&open))["state"], "open");
    // whoever reads only the task learns nothing
    w.account("TR");
    w.assign("TR", "tasks:reader", None);
    assert!(w.handle("TR").get(&open).is_ok());
    assert_eq!(
        eid(&err(w.call("TR", "state", json!({ "document": open })))),
        "tpl.not_found"
    );
}

/// T25, T26: runs.
fn t25(cat: &Catalog) {
    let s = world(cat);
    let w = &s.w;
    let big = w.object(
        &[(
            DOCUMENT,
            json!({ "title": "big", "batch": "r", "blob": "x".repeat(5 << 20) }),
        )],
        &[&s.docs],
    );
    let gone = w.object(
        &[(DOCUMENT, json!({ "title": "gone", "batch": "r" }))],
        &[&s.docs],
    );
    w.set_attr(&s.doc, DOCUMENT, "batch", json!("r"));
    w.fail_get(&gone, Some("object.not_found"));
    let r = ok(run(&s, "N", "r"));
    w.fail_get(&gone, None);
    let docs: Vec<String> = r["documents"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d.as_str().unwrap().to_string())
        .collect();
    assert_eq!(docs.len(), 2);
    assert_eq!(r["failed"].as_array().unwrap().len(), 1);
    assert_eq!(r["failed"][0]["object"], json!(big));
    assert!(docs.contains(&r["failed"][0]["document"].as_str().unwrap().to_string()));
    assert_eq!(r["skipped"].as_array().unwrap().len(), 1);
    let run_id = r["run"].as_str().unwrap().to_string();
    let o = w.obj(&run_id).unwrap();
    assert_eq!(o.parts[RUN]["total"], 2);
    assert_eq!(o.ends("renderedDocuments"), docs);
    // straight after startRun: one waiting, one failed at the request
    let r0 = ok(w.call("N", "runState", json!({ "run": run_id })));
    assert_eq!(
        (
            r0["total"].clone(),
            r0["open"].clone(),
            r0["failed"].clone(),
            r0["done"].clone(),
            r0["gone"].clone()
        ),
        (json!(2), json!(1), json!(1), json!(0), json!(0))
    );
    let made = docs
        .iter()
        .find(|d| **d != r["failed"][0]["document"])
        .unwrap();
    ok(store(w, made));
    // T26: one made, one failed for good, one discarded
    w.set_attr(&s.doc, DOCUMENT, "batch", json!("b"));
    let r2 = ok(run(&s, "N", "b"));
    let run2 = r2["run"].as_str().unwrap().to_string();
    let d2: Vec<String> = r2["documents"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d.as_str().unwrap().to_string())
        .collect();
    ok(store(w, &d2[0]));
    ok(fail(w, &d2[1], "failed"));
    let d3 = ask(&s, "N", &s.doc);
    ok(w.order_as(
        GUARD,
        json!([{ "op": "link", "reference": "tpl:Run.renderedDocuments", "from": run2, "to": d3 }]),
    ));
    w.set_attr(&run2, RUN, "total", json!(3));
    ok(w.call("N", "discard", json!({ "document": d3 })));
    // a document someone put a file into: released, still linked
    let d4 = ask(&s, "N", &s.doc);
    ok(w.order_as(
        GUARD,
        json!([{ "op": "link", "reference": "tpl:Run.renderedDocuments", "from": run2, "to": d4 }]),
    ));
    w.set_content(&d4, json!({ "mediaType": "text/plain" }));
    assert_eq!(ok(fail(w, &d4, "retry"))["state"], "released");
    w.set_attr(&run2, RUN, "total", json!(4));
    let r = ok(w.call("N", "runState", json!({ "run": run2 })));
    assert_eq!(r["total"], 4);
    assert_eq!(r["done"], 1);
    assert_eq!(r["failed"], 1);
    assert_eq!(r["open"], 0);
    assert_eq!(r["released"], 1);
    assert_eq!(r["gone"], 1);
    assert!(r["next"].is_null());
    // the owner of the run does not read tpl:Rendering, the counts come anyway; a stranger gets
    // nothing
    assert!(crate::view::part(&w.handle("N").get(&d2[1]).unwrap(), RENDERING).is_none());
    assert_eq!(
        eid(&err(w.call("M", "runState", json!({ "run": run2 })))),
        "tpl.not_found"
    );
}

/// T27: discarded under the drone.
fn t27(cat: &Catalog) {
    let s = world(cat);
    let w = &s.w;
    let d = ask(&s, "N", &s.doc);
    ok(input(w, DRONE, &d));
    ok(w.call(STEWARD, "discard", json!({ "document": d })));
    assert_eq!(eid(&err(input(w, DRONE, &d))), "tpl.not_found");
    assert_eq!(eid(&err(store(w, &d))), "tpl.not_found");
    // nothing is left of it
    assert!(w.obj(&d).is_none());
    assert!(w.in_room(&s.docs, RENDERING).is_empty() && w.in_room(&s.docs, TASK).is_empty());
}

/// T28, T29 and the steward's rooms: what the profiles read.
fn t28(cat: &Catalog) {
    let s = world(cat);
    let w = &s.w;
    let d = failed(&s, "N", &s.doc);
    let st = w.handle(STEWARD);
    let v = st.get(&d).unwrap();
    assert!(crate::view::part(&v, RENDERING).is_some());
    assert!(crate::view::part(&v, TASK).is_some());
    assert!(crate::view::part(&v, DOCUMENT).is_none());
    assert!(st.text(&d, TEXT_ERROR).is_ok());
    assert!(st.text(&d, TEXT_DATA).is_ok());
    assert!(st.get(&s.t).is_ok() && st.get(&s.asset).is_ok());
    // writes nothing directly
    let e = err(w.order_as(
        STEWARD,
        json!([{ "op": "update", "id": d, "types": { RENDERING: { "state": "open" } } }]),
    ));
    assert_eq!(eid(&e), "rights.denied");
    // the failed documents of its rooms, by the named filter
    let failed_list = |who: &str| -> Vec<String> {
        w.handle(who)
            .query(RENDERING, &json!({ "where": "@tpl:failedRenderings" }))
            .unwrap()["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["id"].as_str().unwrap().to_string())
            .collect()
    };
    let open = ask(&s, "N", &s.doc);
    assert_eq!(failed_list(STEWARD), vec![d.clone()]);
    assert!(!failed_list(STEWARD).contains(&open));
    // a failed document in a room the steward is not assigned at
    let other = w.add_room("other", ROOT);
    let x = w.object(
        &[(DOCUMENT, json!({ "title": "X", "number": "7" }))],
        &[&other],
    );
    let far = failed(&s, "N", &x);
    assert!(!failed_list(STEWARD).contains(&far));
    assert!(st.get(&far).is_err());
    let r = ok(w.call(STEWARD, "retry", json!({ "document": far })));
    assert_eq!(
        refused(&r),
        vec![(far.clone(), "tpl.not_found".to_string())]
    );
    // assigned there too, it acts there
    w.assign(STEWARD, "tpl:steward", Some(&other));
    assert!(failed_list(STEWARD).contains(&far));
    // T29: tpl:user reads no rendering, not even on its own document
    let n = w.handle("N");
    let v = n.get(&d).unwrap();
    assert!(crate::view::part(&v, RENDERING).is_none());
    assert!(
        !v["texts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t == TEXT_DATA)
    );
    assert!(n.text(&d, TEXT_DATA).is_err());
    assert!(!n.may(&d, "read@tpl:Rendering").unwrap());
    assert!(failed_list("N").is_empty());
}

/// T34: a file someone else put into a waiting document ends its rendering; the module takes off
/// only its own parts and leaves the document.
fn t34(cat: &Catalog) {
    let s = world(cat);
    let w = &s.w;
    // the drone reports it: the module takes its parts off at once, no task
    let d = ask(&s, "N", &s.doc);
    w.set_content(
        &d,
        json!({ "mediaType": "text/plain", "filename": "x.txt" }),
    );
    assert_eq!(eid(&err(store(w, &d))), "tpl.content_present");
    let r = ok(fail(w, &d, "retry"));
    assert_eq!(r["state"], "released");
    let o = w.obj(&d).unwrap();
    assert_eq!(o.types, vec![DOCUMENT.to_string()]);
    assert_eq!(o.content["filename"], "x.txt");
    assert!(o.texts.is_empty());
    assert!(o.ends("template").is_empty() && o.ends("requestedBy").is_empty());
    assert_eq!(
        o.ends("concerns"),
        vec![s.doc.clone()],
        "the document's own links stay"
    );
    assert_eq!(
        ok(w.call("N", "state", json!({ "document": d })))["state"],
        "none"
    );
    // before the drone comes: retry is refused, discard releases it
    let d = failed(&s, "N", &s.doc);
    w.set_content(&d, json!({ "mediaType": "text/plain" }));
    let r = ok(w.call(STEWARD, "retry", json!({ "document": d })));
    assert_eq!(
        refused(&r),
        vec![(d.clone(), "tpl.content_present".to_string())]
    );
    let r = ok(w.call(STEWARD, "discard", json!({ "document": d })));
    assert_eq!(r["discarded"], json!([]));
    assert_eq!(r["released"], json!([d]));
    assert_eq!(w.obj(&d).unwrap().types, vec![DOCUMENT.to_string()]);
    // a failed one with its task, filled afterwards, by whoever asked for it: the task goes too
    let d = failed(&s, "N", &s.doc);
    w.attach_raw(&d, RESOLVE);
    w.set_content(&d, json!({ "mediaType": "text/plain" }));
    let r = ok(w.call("N", "discard", json!({ "document": d })));
    assert_eq!(r["released"], json!([d]));
    assert_eq!(w.obj(&d).unwrap().types, vec![DOCUMENT.to_string()]);
    // a task of someone else stays
    let d = ask(&s, "N", &s.doc);
    ok(w.order_as(
        GUARD,
        json!([{ "op": "attach", "id": d, "type": TASK, "values": { "subject": "check", "status": "open", "role": "dms:archivist" } }]),
    ));
    w.set_content(&d, json!({ "mediaType": "text/plain" }));
    ok(w.call(STEWARD, "discard", json!({ "document": d })));
    let o = w.obj(&d).unwrap();
    assert!(o.carries(TASK) && !o.carries(RENDERING));
}

/// T35: the module's task where a person linked it with other tasks; the subject of a task that
/// stays follows the new failure.
fn t35(cat: &Catalog) {
    let s = world(cat);
    let w = &s.w;
    let task = |subject: &str| {
        w.object(
            &[(
                TASK,
                json!({ "subject": subject, "status": "open", "role": "dms:archivist" }),
            )],
            &[&s.docs],
        )
    };
    // links held at the module's task: a whole, a series, the current one of a series
    let d = failed(&s, "N", &s.doc);
    let (whole, series) = (task("whole"), task("series"));
    w.link(&d, "tasks:Task.parent", &whole);
    w.link(&d, "tasks:Task.series", &series);
    w.link(&d, "tasks:Task.current", &series);
    w.link(&d, "tasks:Task.editor", "W");
    ok(w.call(STEWARD, "retry", json!({ "document": d })));
    let o = w.obj(&d).unwrap();
    assert!(!o.carries(TASK));
    assert!(
        !o.refs
            .iter()
            .any(|(k, v)| k.starts_with("tasks:") && !v.is_empty())
    );
    // links held at other tasks (an occurrence of a series it heads): taking it off would break
    // them, and nobody closes a task with a role, so it stays as it is
    let d = failed(&s, "N", &s.doc);
    let occurrence = task("occurrence");
    w.link(&occurrence, "tasks:Task.series", &d);
    let v = w.handle(GUARD).get(&d).unwrap();
    assert_eq!(
        crate::view::refs(&v, "occurrences"),
        vec![occurrence.clone()]
    );
    ok(w.call(STEWARD, "retry", json!({ "document": d })));
    let o = w.obj(&d).unwrap();
    assert_eq!(o.parts[TASK]["status"], "open");
    assert_eq!(o.parts[RENDERING]["state"], "open");
    // the rules of the tasks module: a person neither closes it nor changes its role
    for values in [
        json!({ "status": "done" }),
        json!({ "status": "cancelled" }),
    ] {
        let e = err(w.order_as(
            "W",
            json!([{ "op": "update", "id": d, "types": { TASK: values } }]),
        ));
        assert_eq!(eid(&e), "tasks.status_reserved");
    }
    let e = err(w.order_as(
        "W",
        json!([{ "op": "update", "id": d, "types": { TASK: { "role": "tpl:steward" } } }]),
    ));
    assert_eq!(eid(&e), "tasks.role_reserved");
    // linked into a series before the tasks module refused it: every change of it is refused,
    // so the module leaves it as it is when the document fails again
    let e = err(w.order_as(
        "W",
        json!([{ "op": "update", "id": d, "types": { TASK: { "status": "in_progress" } } }]),
    ));
    assert_eq!(eid(&e), "tasks.role_not_allowed");
    w.set_attr(&s.t, TEMPLATE, "name", json!("Letter B"));
    ok(fail(w, &d, "failed"));
    let o = w.obj(&d).unwrap();
    assert_eq!(o.parts[RENDERING]["state"], "failed");
    assert_eq!(o.parts[TASK]["subject"], "Letter: template.compile_failed");
    let big = w.object(
        &[(
            DOCUMENT,
            json!({ "title": "big", "number": "9", "blob": "x".repeat(5 << 20) }),
        )],
        &[&s.docs],
    );
    let r = ok(w.call(
        "N",
        "request",
        json!({ "template": s.t, "document": d, "object": big }),
    ));
    assert_eq!(r["state"], "failed");
    assert_eq!(
        w.obj(&d).unwrap().parts[TASK]["subject"],
        "Letter: template.compile_failed"
    );
    // the module's own task, not linked so (closed on an earlier version of tasks): a new failure
    // gives it the new subject and opens it, without writing the role
    let d = ask(&s, "N", &s.doc);
    ok(w.order_as(
        GUARD,
        json!([{ "op": "attach", "id": d, "type": TASK,
            "values": { "subject": "old", "status": "done", "role": "tpl:steward" } }]),
    ));
    ok(fail(w, &d, "failed"));
    let o = w.obj(&d).unwrap();
    assert_eq!(o.parts[TASK]["status"], "open");
    assert_eq!(
        o.parts[TASK]["subject"],
        "Letter B: template.compile_failed"
    );
    assert_eq!(o.parts[TASK]["role"], "tpl:steward");
    // asked for again and failing at a limit: the task stays and names the new error
    let r = ok(w.call(
        "N",
        "request",
        json!({ "template": s.t, "document": d, "object": big }),
    ));
    assert_eq!(r["state"], "failed");
    let o = w.obj(&d).unwrap();
    assert_eq!(o.parts[TASK]["subject"], "Letter B: tpl.data_too_large");
    // a task left on by retry: store makes one more attempt, and leaves it while the link stays
    let left = |d: &str| {
        let occurrence = task("occurrence");
        w.link(&occurrence, "tasks:Task.series", d);
        ok(w.call(STEWARD, "retry", json!({ "document": d })));
        assert!(carries(w, d, TASK));
        occurrence
    };
    let d = failed(&s, "N", &s.doc);
    left(&d);
    ok(store(w, &d));
    let o = w.obj(&d).unwrap();
    assert!(o.carries(GENERATED) && o.carries(TASK) && !o.carries(RENDERING));
    assert_eq!(o.parts[TASK]["status"], "open");
    // without the link by then, store takes it off
    let d = failed(&s, "N", &s.doc);
    let occurrence = left(&d);
    ok(w.order_as(
        GUARD,
        json!([{ "op": "unlink", "id": occurrence, "end": "series", "reference": "tasks:Task.series" }]),
    ));
    ok(store(w, &d));
    let o = w.obj(&d).unwrap();
    assert!(o.carries(GENERATED) && !o.carries(TASK));
    // a file put in: fail releases the document and leaves a linked task of the module as it is
    let d = failed(&s, "N", &s.doc);
    left(&d);
    w.set_content(&d, json!({ "mediaType": "text/plain" }));
    assert_eq!(ok(fail(w, &d, "retry"))["state"], "released");
    let o = w.obj(&d).unwrap();
    assert_eq!(o.types, vec![DOCUMENT.to_string(), TASK.to_string()]);
    assert_eq!(o.parts[TASK]["role"], "tpl:steward");
    // and a task of someone else as well
    let d = ask(&s, "N", &s.doc);
    ok(w.order_as(
        GUARD,
        json!([{ "op": "attach", "id": d, "type": TASK, "values": { "subject": "check", "status": "open", "role": "dms:archivist" } }]),
    ));
    w.set_content(&d, json!({ "mediaType": "text/plain" }));
    assert_eq!(ok(fail(w, &d, "failed"))["state"], "released");
    let o = w.obj(&d).unwrap();
    assert_eq!(o.types, vec![DOCUMENT.to_string(), TASK.to_string()]);
    assert_eq!(o.parts[TASK]["subject"], "check");
    // an error of the kernel in the delete check of discard fails the call
    let d = ask(&s, "N", &s.doc);
    w.fail_may(&d, "delete", Some("module.timeout"));
    let e = err(w.call(STEWARD, "discard", json!({ "document": d })));
    assert_eq!(eid(&e), "module.timeout");
    assert!(w.obj(&d).is_some());
    w.fail_may(&d, "delete", None);
    // an id the kernel cannot read is refused like an unknown one
    let r = ok(w.call(STEWARD, "retry", json!({ "document": "not an id" })));
    assert_eq!(
        refused(&r),
        vec![("not an id".to_string(), "tpl.not_found".to_string())]
    );
}

/// T31: the fallback title.
fn t31(cat: &Catalog) {
    let s = world(cat);
    let w = &s.w;
    w.set_attr(&s.t, TEMPLATE, "titlePattern", json!("{missing}"));
    assert_eq!(ok(request(&s, "N", &s.doc))["title"], "Letter");
    w.set_attr(&s.t, TEMPLATE, "name", json!(""));
    assert_eq!(ok(request(&s, "N", &s.doc))["title"], "Document");
}

/// T32 and the freeze guard.
fn t32(cat: &Catalog) {
    let s = world(cat);
    let w = &s.w;
    let d = ask(&s, "N", &s.doc);
    // the guard refuses to freeze a document waiting for its rendering
    w.account("E");
    w.assign("E", "test:everything", None);
    for who in ["E", GUARD] {
        let e = err(w.order_as(who, json!([{ "op": "freeze", "id": d }])));
        assert_eq!(eid(&e), "tpl.rendering_pending", "{who}");
        assert_eq!(e["status"], 409);
    }
    assert!(!w.obj(&d).unwrap().frozen);
    assert_eq!(
        eid(&err(w.call(GUARD, "guardFreeze", json!({ "id": d })))),
        "module.hook_only"
    );
    // once made, it freezes
    ok(store(w, &d));
    ok(w.order_as("E", json!([{ "op": "freeze", "id": d }])));
    assert!(w.obj(&d).unwrap().frozen);
    // frozen before the guard existed
    let open = ask(&s, "N", &s.doc);
    let bad = failed(&s, "N", &s.doc);
    w.freeze(&open);
    w.freeze(&bad);
    assert_eq!(eid(&err(store(w, &open))), "tpl.document_frozen");
    assert_eq!(eid(&err(fail(w, &open, "failed"))), "tpl.document_frozen");
    for op in ["retry", "discard"] {
        let r = ok(w.call(STEWARD, op, json!({ "document": bad })));
        assert_eq!(
            refused(&r),
            vec![(bad.clone(), "tpl.document_frozen".to_string())]
        );
    }
    let e = err(w.call("N", "request", json!({ "template": s.t, "document": bad })));
    assert_eq!(eid(&e), "tpl.document_frozen");
    assert_eq!(
        ok(w.call("N", "state", json!({ "document": open })))["frozen"],
        true
    );
}

/// An author activates a template: the placement rule puts it into `tpl/active`.
fn activation(cat: &Catalog) {
    let s = world(cat);
    let w = &s.w;
    let draft = w.object(
        &[(TEMPLATE, json!({ "name": "Draft", "status": "draft" }))],
        &[&w.room("tpl")],
    );
    w.account("AU");
    w.assign("AU", "tpl:author", None);
    ok(w.order_as(
        "AU",
        json!([{ "op": "update", "id": draft, "types": { TEMPLATE: { "status": "active" } } }]),
    ));
    assert!(w.in_room(&w.room("tpl/active"), TEMPLATE).contains(&draft));
}

/// The cases the keeper test runs against copies of the catalog.
/// A case by name, as a function of the catalog.
type Case = (&'static str, fn(&Catalog));

fn cases() -> Vec<Case> {
    vec![
        ("T01", t01),
        ("T03", t03),
        ("T08", t08),
        ("T10", t10),
        ("T10d", t10d),
        ("T14", t14),
        ("T17", t17),
        ("T19", t19),
        ("T21", t21),
        ("T25", t25),
        ("T28", t28),
        ("T32", t32),
        ("T34", t34),
        ("T35", t35),
        ("activation", activation),
        ("R01", super::rooms::r01),
        ("R02", super::rooms::r02),
        ("U01", super::upgrade::u01),
        ("U02", super::upgrade::u02),
        ("U-marks", super::upgrade::marks_case),
        ("U08", super::upgrade::u08),
        ("U09", super::upgrade::u09),
        ("U-runs", super::upgrade::runs_case),
    ]
}

#[test]
fn t01_t02_a_request_creates_the_document_without_content() {
    t01(&Catalog::load());
}
#[test]
fn t03_t04_a_limit_gives_a_failed_document() {
    t03(&Catalog::load());
}
#[test]
fn t05_t06_refused_requests_write_nothing() {
    t05(&Catalog::load());
}
#[test]
fn t07_the_work_lists() {
    t07(&Catalog::load());
}
#[test]
fn t08_t09_render_input() {
    t08(&Catalog::load());
}
#[test]
fn t10_store() {
    t10(&Catalog::load());
}
#[test]
fn t10d_t17c_t33_marker_types() {
    t10d(&Catalog::load());
}
#[test]
fn t11_t13_what_store_refuses() {
    t11(&Catalog::load());
}
#[test]
fn t14_t16_failures_and_the_task() {
    t14(&Catalog::load());
}
#[test]
fn t17_t18_asking_again() {
    t17(&Catalog::load());
}
#[test]
fn t19_t20_retry() {
    t19(&Catalog::load());
}
#[test]
fn t21_t22_who_ends_what() {
    t21(&Catalog::load());
}
#[test]
fn t23_tasks_of_others() {
    t23(&Catalog::load());
}
#[test]
fn t24_state() {
    t24(&Catalog::load());
}
#[test]
fn t25_t26_runs() {
    t25(&Catalog::load());
}
/// runState right after startRun counts the waiting documents through the run's own end, which
/// must not share its name with an end every object has.
#[test]
fn run_state_counts_open_documents_after_start_run() {
    let s = world(&Catalog::load());
    let w = &s.w;
    for i in 0..3 {
        w.object(
            &[(
                DOCUMENT,
                json!({ "title": format!("o{i}"), "number": "1", "batch": "q" }),
            )],
            &[&s.docs],
        );
    }
    let r = ok(run(&s, "N", "q"));
    let run_id = r["run"].as_str().unwrap().to_string();
    assert_eq!(r["documents"].as_array().unwrap().len(), 3);
    let st = ok(w.call("N", "runState", json!({ "run": run_id })));
    assert_eq!(st["total"], 3);
    assert_eq!(st["open"], 3);
    assert_eq!(st["failed"], 0);
    assert_eq!(st["done"], 0);
    assert_eq!(st["released"], 0);
    assert_eq!(st["gone"], 0);
    assert!(st["next"].is_null());
}

#[test]
fn t27_discarded_under_the_drone() {
    t27(&Catalog::load());
}
#[test]
fn t28_t29_what_the_profiles_read() {
    t28(&Catalog::load());
}
#[test]
fn t31_the_fallback_title() {
    t31(&Catalog::load());
}
#[test]
fn t34_a_file_from_elsewhere_ends_the_rendering() {
    t34(&Catalog::load());
}

#[test]
fn t35_task_links_and_subjects() {
    t35(&Catalog::load());
}

#[test]
fn t32_frozen_documents_and_the_freeze_guard() {
    t32(&Catalog::load());
}

#[test]
fn t30_every_keeper_row_is_needed() {
    let cat = Catalog::load();
    let rows = cat.profile(KEEPER).unwrap().rights.len();
    assert_eq!(rows, 17);
    // every case passes with all rows: only then does a failure without one row say something
    for (name, case) in cases() {
        if catch_unwind(AssertUnwindSafe(|| case(&cat))).is_err() {
            panic!("the case {name} fails with every keeper row");
        }
    }
    // the expected failures below would fill the output
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let mut unnoticed = vec![];
    for k in 0..rows {
        let copy = cat.without_row(KEEPER, k);
        let noticed: Vec<&str> = cases()
            .into_iter()
            .filter(|(_, case)| catch_unwind(AssertUnwindSafe(|| case(&copy))).is_err())
            .map(|(n, _)| n)
            .collect();
        if noticed.is_empty() {
            let row = &cat.profile(KEEPER).unwrap().rights[k];
            unnoticed.push(format!(
                "{k}: {:?} on {:?} in {}",
                row.art, row.types, row.room
            ));
        }
    }
    std::panic::set_hook(hook);
    assert!(
        unnoticed.is_empty(),
        "no case notices these missing keeper rows: {unnoticed:?}"
    );
}

#[test]
fn a_user_and_a_steward_together() {
    // a person with both profiles: the user's rights do not widen the steward's rooms
    let s = world(&Catalog::load());
    let w = &s.w;
    user(w, "B");
    let d = failed(&s, "N", &s.doc);
    assert!(w.handle("B").may(&d, "read").unwrap());
    let r = ok(w.call("B", "retry", json!({ "document": d })));
    assert_eq!(refused(&r), vec![(d, "tpl.not_found".to_string())]);
}
