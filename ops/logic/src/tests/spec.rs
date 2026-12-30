//! Documents waiting for their rendering, end to end against the stateful test host: request,
//! the drone's operations, failed attempts counted by the kernel and the steward's task, `state`,
//! `retry`, `discard`, the failure list of the kernel, frozen documents and the rights of the
//! profiles. The case names (T01 and on) are local to this file.

use std::panic::{AssertUnwindSafe, catch_unwind};

use serde_json::{Value, json};

use super::catalog::Catalog;
use super::rooms::{KEEPER, Setup, document, err, ok, request, setup, user};
use super::world::{ROOT, World};
use crate::{
    ATTEMPT, DOCUMENT, EDITION, GENERATED, Host, RENDERING, RENDERING_FAILURE, RESOLVE, TASK,
    TEMPLATE, TEXT_DATA,
};

pub(super) const DRONE: &str = "DR";
pub(super) const STEWARD: &str = "ST";
/// An author of templates.
pub(super) const AUTHOR: &str = "AU";
/// A module administrator: resolves failures in the kernel's failure list.
pub(super) const ADMIN: &str = "A";
/// A guardian: writes what no profile may, for test data.
pub(super) const GUARD: &str = "G";
/// The text of a refusal at a limit of the processing.
pub(super) const TEXT_REJECTED: &str = "tpl:rejectedDetail";
/// The message of a failed attempt the drone reports.
pub(super) const MESSAGE: &str = "template.compile_failed: main.typ:3:1: unknown variable";

/// The setup of `rooms`, with a drone, a steward for the room `docs`, an author, a worker of the
/// tasks module and a guardian.
pub(super) fn world(cat: &Catalog) -> Setup {
    let s = setup(cat);
    let w = &s.w;
    w.account(DRONE);
    w.assign(DRONE, "tpl:renderer", None);
    // the steward: once with the profile's rooms (it reads the series in `tpl`; its rows without
    // a room act nowhere then) and at the room where documents are made
    w.account(STEWARD);
    w.assign(STEWARD, "tpl:steward", None);
    w.assign(STEWARD, "tpl:steward", Some(&s.docs));
    w.account(AUTHOR);
    w.assign(AUTHOR, "tpl:author", None);
    // a person working with tasks, who reads documents
    w.account("W");
    w.assign("W", "tasks:worker", None);
    w.assign("W", "dms:reader", None);
    w.guardian(GUARD);
    s
}

pub(super) fn ask(s: &Setup, who: &str, object: &str) -> String {
    document(&ok(request(s, who, object)))
}

pub(super) fn store(w: &World, doc: &str) -> Result<Value, String> {
    let ticket = format!("tk-{doc}-{}", w.calls().len());
    w.put_upload(DRONE, &ticket, b"%PDF-1.7".to_vec());
    w.call(
        DRONE,
        "store",
        json!({ "id": doc, "status": "done", "upload": ticket, "mediaType": "application/pdf",
            "toolVersion": "templates@0.3.0" }),
    )
}

/// A failed attempt the drone reports to the kernel under its lock of the document; `failed`
/// gives up at once (`final`).
pub(super) fn fail(w: &World, doc: &str, status: &str) -> Result<Value, String> {
    w.fail_locked(DRONE, doc, RENDERING, MESSAGE, status == "failed")
}

pub(super) fn input(w: &World, who: &str, doc: &str) -> Result<Value, String> {
    w.call(who, "renderInput", json!({ "id": doc }))
}

pub(super) fn rendering(w: &World, doc: &str) -> Value {
    Value::Object(w.obj(doc).unwrap().parts[RENDERING].clone())
}

pub(super) fn carries(w: &World, doc: &str, t: &str) -> bool {
    w.obj(doc).is_some_and(|o| o.carries(t))
}

/// A failed document: the drone gives up at once, the kernel attaches its failure.
pub(super) fn failed(s: &Setup, who: &str, object: &str) -> String {
    let d = ask(s, who, object);
    ok(fail(&s.w, &d, "failed"));
    d
}

pub(super) fn eid(v: &Value) -> &str {
    v["error_id"].as_str().unwrap_or("")
}

pub(super) fn refused(r: &Value) -> Vec<(String, String)> {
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

/// A new edition of the series, published: a draft copied from the edition in force, with
/// `locale` changed, then `publish`. Its id.
pub(super) fn publish_next(s: &Setup, locale: &str) -> String {
    let w = &s.w;
    let d = ok(w.call(AUTHOR, "draft", json!({ "template": s.t })))["edition"]
        .as_str()
        .unwrap()
        .to_string();
    ok(w.order_as(
        AUTHOR,
        json!([{ "op": "update", "id": d, "types": { EDITION: { "locale": locale } } }]),
    ));
    let r = ok(w.call(AUTHOR, "publish", json!({ "template": s.t })));
    assert_eq!(r["edition"], json!(d));
    d
}

/// The documents a filter of the module gives this account.
pub(super) fn listed(w: &World, who: &str, filter: &str) -> Vec<String> {
    w.handle(who)
        .query(RENDERING, &json!({ "where": format!("@tpl:{filter}") }))
        .unwrap()["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["id"].as_str().unwrap().to_string())
        .collect()
}

// ----- cases as functions of the catalog -----

/// T01, T02: a request creates the document without content where it goes, from the edition in
/// force.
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
    let p = &o.parts[RENDERING];
    assert_eq!(p["worker"], "templates");
    for gone in ["state", "attempts", "templateHash"] {
        assert!(p.get(gone).is_none(), "{gone}");
    }
    assert_eq!(o.ends("concerns"), vec![s.doc.clone()]);
    assert_eq!(o.ends("template"), vec![s.t.clone()]);
    assert_eq!(o.ends("edition"), vec![s.e.clone()]);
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

/// T03, T04: a limit of the data gives a document the drone reports as failed for good.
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
    w.clear_calls();
    let r = ok(request(&s, "N", &big));
    assert_eq!(r["state"], "rejected");
    let orders: Vec<String> = w
        .calls()
        .into_iter()
        .filter(|l| l.split(' ').nth(1) == Some("order"))
        .collect();
    assert_eq!(orders.len(), 1, "only the caller's order: {orders:?}");
    assert!(orders[0].starts_with("N order"), "{orders:?}");
    let d = document(&r);
    let o = w.obj(&d).unwrap();
    assert_eq!(o.parts[RENDERING]["rejectedWith"], "tpl.data_too_large");
    assert!(!o.texts.contains_key(TEXT_DATA));
    assert!(o.texts[TEXT_REJECTED].contains("bytes"));
    assert!(!o.carries(TASK), "the task comes with the kernel's failure");
    assert_eq!(
        ok(w.call("N", "state", json!({ "document": d })))["state"],
        "rejected"
    );
    // the drone gets a final error and reports it
    let e = err(input(w, DRONE, &d));
    assert_eq!(eid(&e), "tpl.rejected");
    assert_eq!(e["params"]["final"], true);
    assert_eq!(e["params"]["rejectedWith"], "tpl.data_too_large");
    let message = format!("tpl.rejected: {}", e["description"].as_str().unwrap());
    assert!(message.len() <= 1000);
    ok(w.fail_locked(DRONE, &d, RENDERING, &message, true));
    let o = w.obj(&d).unwrap();
    assert!(o.carries(RENDERING_FAILURE));
    assert_eq!(o.parts[TASK]["role"], "tpl:steward");
    let st = ok(w.call("N", "state", json!({ "document": d })));
    assert_eq!(st["state"], "failed");
    assert_eq!(st["failure"]["errorId"], "tpl.data_too_large");
    // T04: an end with more than 100 objects
    w.set_attr(
        &s.e,
        EDITION,
        "dataRule",
        json!(r#"{"follow": {"items": "items[]"}}"#),
    );
    let many = w.object(&[(DOCUMENT, json!({ "title": "many" }))], &[&s.docs]);
    for _ in 0..101 {
        let x = w.object(&[(DOCUMENT, json!({ "title": "x" }))], &[&s.docs]);
        w.link(&many, "items", &x);
    }
    let r = ok(request(&s, "N", &many));
    assert_eq!(r["state"], "rejected");
    assert_eq!(
        rendering(w, &document(&r))["rejectedWith"],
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
        (json!({ "template": s.e, "object": s.doc }), "tpl.not_found"),
        (
            json!({ "template": s.t, "object": s.doc, "documentDate": "2026-02-30" }),
            "tpl.bad_params",
        ),
    ] {
        assert_eq!(eid(&err(w.call("N", "request", params))), id);
    }
    // no right to file
    w.account("H");
    w.assign("H", "tpl:user", Some(&w.room("tpl")));
    w.assign("H", "dms:reader", None);
    let before_h = w.snapshot_ids();
    assert_eq!(eid(&err(request(&s, "H", &s.doc))), "tpl.no_target_rights");
    assert_eq!(w.snapshot_ids(), before_h);
    // a series for another type
    w.set_attr(&s.t, TEMPLATE, "forType", json!("sales:Invoice"));
    assert_eq!(eid(&err(request(&s, "N", &s.doc))), "tpl.wrong_type");
    w.set_attr(&s.t, TEMPLATE, "forType", json!(""));
    let (rooms, objects) = w.snapshot_ids();
    assert_eq!(rooms, before.0);
    assert_eq!(
        objects.len(),
        before.1.len() + 3,
        "only the account and its assignments"
    );
}

/// a retired series, one without an edition in force; `tpl:user` only at its room.
fn series_refused(cat: &Catalog) {
    let s = world(cat);
    let w = &s.w;
    let before = w.snapshot_ids();
    ok(w.call(AUTHOR, "retire", json!({ "template": s.t })));
    assert_eq!(eid(&err(request(&s, "N", &s.doc))), "tpl.series_retired");
    ok(w.call(AUTHOR, "revive", json!({ "template": s.t })));
    let (t2, _) = super::rooms::series(w, &w.room("tpl"), "Other");
    w.set_attr(&t2, TEMPLATE, "name", json!("Other"));
    let st = w.obj(&t2).unwrap();
    let current = st.ends("current");
    ok(w.order_as(
        GUARD,
        json!([{ "op": "unlink", "id": t2, "end": "current", "reference": "tpl:Template.current", "to": current[0] }]),
    ));
    assert_eq!(
        eid(&err(w.call(
            "N",
            "request",
            json!({ "template": t2, "object": s.doc })
        ))),
        "tpl.no_current"
    );
    // a series in a room below tpl the account holds no tpl:user at
    let sub = w.add_room("letters", &w.room("tpl"));
    let other = w.add_room("other", &w.room("tpl"));
    let (t3, _) = super::rooms::series(w, &sub, "Sub");
    w.account("SU");
    w.assign("SU", "tpl:user", Some(&other));
    w.assign("SU", "dms:clerk", None);
    w.assign("SU", "tpl:issuer", Some(ROOT));
    assert_eq!(
        eid(&err(w.call(
            "SU",
            "request",
            json!({ "template": t3, "object": s.doc })
        ))),
        "tpl.not_found"
    );
    w.assign("SU", "tpl:user", Some(&sub));
    ok(w.call("SU", "request", json!({ "template": t3, "object": s.doc })));
    assert_eq!(w.snapshot_ids().0.len(), before.0.len() + 2);
}

/// T07: the work lists of the drones; a frozen document is in none.
fn t07(cat: &Catalog) {
    let s = world(cat);
    let w = &s.w;
    let d = ask(&s, "N", &s.doc);
    let lists = |who: &str| -> Vec<&'static str> {
        ["toRender", "toRenderOffice", "toRenderLatex", "rejected"]
            .into_iter()
            .filter(|f| listed(w, who, f).contains(&d))
            .collect()
    };
    assert_eq!(lists(DRONE), vec!["toRender"]);
    // a person does not see the part
    assert!(lists("N").is_empty());
    // frozen before the module made them `@noFreeze`: in no list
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
    // the file and the assets of the edition, by their ids
    assert_eq!(a["inputs"][0]["object"], json!(s.e));
    assert!(
        a["inputs"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["object"] == json!(s.asset) && i["name"] == "logo.png")
    );
    // the drone does not read the document's own part
    let v = w.handle(DRONE).get(&d).unwrap();
    assert!(crate::view::part(&v, DOCUMENT).is_none());
    // T09: whoever may not create tpl:Attempt
    for op in ["renderInput", "store"] {
        let e = err(w.call(
            "N",
            op,
            json!({ "id": d, "status": "done", "upload": "x", "mediaType": "application/pdf" }),
        ));
        assert_eq!(eid(&e), "tpl.not_a_renderer", "{op}");
    }
    // the module's own failure report is gone
    assert!(!cat.operations.iter().any(|o| o.name == "fail"));
}

/// T10: store, also after a failed attempt.
fn t10(cat: &Catalog) {
    let s = world(cat);
    let w = &s.w;
    let d = ask(&s, "N", &s.doc);
    let r = ok(fail(w, &d, "retry"));
    assert_eq!(r["failed"], false);
    assert_eq!(w.attempts(&d, RENDERING), 1);
    let r = ok(store(w, &d));
    assert_eq!(r["document"], json!(d));
    let o = w.obj(&d).unwrap();
    assert_eq!(o.content["mediaType"], "application/pdf");
    assert_eq!(o.content["filename"], "Letter 1.pdf");
    assert!(!o.carries(RENDERING));
    assert_eq!(w.attempts(&d, RENDERING), 0, "the kernel's count goes");
    assert_eq!(o.parts[GENERATED]["toolVersion"], "templates@0.3.0");
    assert_eq!(o.parts[GENERATED]["engine"], "typst");
    assert!(
        o.parts[GENERATED]["dataHash"]
            .as_str()
            .unwrap()
            .starts_with("sha256:")
    );
    assert_eq!(o.ends("edition"), vec![s.e.clone()]);
    assert!(o.refs.contains_key("tpl:Generated.edition"));
    assert!(!o.refs.keys().any(|k| k.starts_with("tpl:Rendering.")));
    assert!(o.texts.is_empty(), "the data ended");
    assert_eq!(o.ends("concerns"), vec![s.doc.clone()]);
    assert!(!o.carries(TASK));
    // a file larger than the module could hold; the code never reads it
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

/// T10d, T33: marker types attached by mistake.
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
    assert_eq!(
        eid(&err(w.call(
            GUARD,
            "guardMarker",
            json!({ "type": RESOLVE })
        ))),
        "module.hook_only"
    );
    // the hook leaves `may` as it is: the drone still passes its check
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
}

/// T11, T13: what store refuses; a new edition never breaks a waiting document.
fn t11(cat: &Catalog) {
    let s = world(cat);
    let w = &s.w;
    let d = ask(&s, "N", &s.doc);
    ok(store(w, &d));
    let before = w.obj(&d).unwrap();
    assert_eq!(eid(&err(store(w, &d))), "tpl.not_found");
    assert!(fail(w, &d, "failed").is_err(), "nothing to fail");
    let after = w.obj(&d).unwrap();
    assert_eq!(after.version, before.version, "nothing written");
    // edition 2 is published while a document of edition 1 waits
    let waiting = ask(&s, "N", &s.doc);
    let e2 = publish_next(&s, "en-GB");
    let a = ok(input(w, DRONE, &waiting));
    assert_eq!(a["inputs"][0]["object"], json!(s.e));
    assert_ne!(a["task"]["locale"], "en-GB");
    ok(store(w, &waiting));
    assert_eq!(w.obj(&waiting).unwrap().ends("edition"), vec![s.e.clone()]);
    let next = ask(&s, "N", &s.doc);
    assert_eq!(w.obj(&next).unwrap().ends("edition"), vec![e2.clone()]);
    assert_eq!(ok(input(w, DRONE, &next))["task"]["locale"], "en-GB");
    // T13: content from elsewhere
    let d = ask(&s, "N", &s.doc);
    w.set_content(
        &d,
        json!({ "mediaType": "text/plain", "filename": "x.txt" }),
    );
    assert_eq!(eid(&err(store(w, &d))), "tpl.content_present");
    assert_eq!(w.obj(&d).unwrap().content["filename"], "x.txt");
}

/// T14: failed attempts are counted by the kernel; the steward's task.
fn t14(cat: &Catalog) {
    let s = world(cat);
    let w = &s.w;
    let d = ask(&s, "N", &s.doc);
    assert!(w.lockable(DRONE, "tpl:toRender").contains(&d));
    ok(fail(w, &d, "retry"));
    // the next lock after the waiting time
    w.advance_ms(60_000);
    let r = ok(fail(w, &d, "retry"));
    assert_eq!(r["failed"], false);
    assert_eq!(r["attempts"], 2);
    assert!(!carries(w, &d, TASK) && !carries(w, &d, RENDERING_FAILURE));
    // in the waiting time the drone's lock passes it over
    assert!(!w.lockable(DRONE, "tpl:toRender").contains(&d));
    assert_eq!(
        ok(w.call("N", "state", json!({ "document": d })))["state"],
        "open"
    );
    w.advance_ms(3_600_000);
    assert!(w.lockable(DRONE, "tpl:toRender").contains(&d));
    let r = ok(fail(w, &d, "retry"));
    assert_eq!(r["failed"], true);
    let o = w.obj(&d).unwrap();
    assert!(o.carries(RENDERING_FAILURE));
    assert_eq!(o.parts[TASK]["subject"], "Letter: template.compile_failed");
    assert_eq!(o.parts[TASK]["role"], "tpl:steward");
    assert!(o.texts.contains_key(TEXT_DATA), "the data stay");
    assert!(!w.lockable(DRONE, "tpl:toRender").contains(&d));
    let st = ok(w.call("N", "state", json!({ "document": d })));
    assert_eq!(st["state"], "failed");
    assert_eq!(st["failure"]["errorId"], "template.compile_failed");
    assert_eq!(st["failure"]["attempts"], 3);
    // T16: a final failure at once
    let d = ask(&s, "N", &s.doc);
    let r = ok(fail(w, &d, "failed"));
    assert_eq!(r["failed"], true);
    assert!(carries(w, &d, TASK));
    // a message without an error id in front
    let d = ask(&s, "N", &s.doc);
    ok(w.fail_locked(DRONE, &d, RENDERING, "the worker crashed", true));
    let st = ok(w.call("N", "state", json!({ "document": d })));
    assert_eq!(st["failure"]["errorId"], "tpl.render_failed");
    assert_eq!(
        w.obj(&d).unwrap().parts[TASK]["subject"],
        "Letter: tpl.render_failed"
    );
}

/// T19: retry.
fn t19(cat: &Catalog) {
    let s = world(cat);
    let w = &s.w;
    // a failed document: the kernel's failure list resolves it, the module writes nothing
    let d = failed(&s, "N", &s.doc);
    let v = w.obj(&d).unwrap().version;
    let e = err(w.call(STEWARD, "retry", json!({ "document": d })));
    assert_eq!(eid(&e), "tpl.kernel_resolves");
    assert_eq!(w.obj(&d).unwrap().version, v);
    // a waiting document stays as it is with the same edition
    let open = ask(&s, "N", &s.doc);
    let r = ok(w.call(STEWARD, "retry", json!({ "document": open })));
    assert_eq!(
        refused(&r),
        vec![(open.clone(), "tpl.rendering_open".to_string())]
    );
    // with the edition in force after a new one is published
    let e2 = publish_next(&s, "en-GB");
    let r = ok(w.call(
        STEWARD,
        "retry",
        json!({ "document": open, "edition": "current" }),
    ));
    assert_eq!(r["retried"], json!([open]));
    assert_eq!(w.obj(&open).unwrap().ends("edition"), vec![e2.clone()]);
    // back to edition 1 by its id; a draft, an edition of another series, an unknown id
    let r = ok(w.call(
        STEWARD,
        "retry",
        json!({ "document": open, "edition": s.e }),
    ));
    assert_eq!(r["retried"], json!([open]));
    assert_eq!(w.obj(&open).unwrap().ends("edition"), vec![s.e.clone()]);
    let draft = ok(w.call(AUTHOR, "draft", json!({ "template": s.t })))["edition"]
        .as_str()
        .unwrap()
        .to_string();
    let (_, foreign) = super::rooms::series(w, &w.room("tpl"), "Other");
    for bad in [draft.as_str(), foreign.as_str(), "nope"] {
        let e = err(w.call(
            STEWARD,
            "retry",
            json!({ "document": open, "edition": bad }),
        ));
        assert_eq!(eid(&e), "tpl.bad_params", "{bad}");
    }
    // a document at a limit has no data to retry with
    let big = w.object(
        &[(
            DOCUMENT,
            json!({ "title": "big", "blob": "x".repeat(5 << 20) }),
        )],
        &[&s.docs],
    );
    let nodata = ask(&s, "N", &big);
    let e = err(w.call(STEWARD, "retry", json!({ "documents": [nodata] })));
    assert_eq!(eid(&e), "tpl.not_retryable");
}

/// the kernel's failure list resolves failed documents; the module follows.
fn failure_list(cat: &Catalog) {
    let s = world(cat);
    let w = &s.w;
    w.account(ADMIN);
    w.assign(ADMIN, "tpl:admin", None);
    let d = failed(&s, "N", &s.doc);
    // the steward holds no right on the failure type at the root
    assert!(w.resolve(STEWARD, &d, RENDERING_FAILURE, "retry").is_err());
    ok(w.resolve(ADMIN, &d, RENDERING_FAILURE, "retry"));
    let o = w.obj(&d).unwrap();
    assert!(!o.carries(RENDERING_FAILURE));
    assert!(o.carries(RENDERING), "the rendering stays");
    assert!(!o.carries(TASK), "onResolve took the task off");
    assert!(w.lockable(DRONE, "tpl:toRender").contains(&d));
    ok(store(w, &d));
    // discard in the failure list: the empty document stays (nothing is deleted inside the
    // kernel's order, whose later hooks still read it), and the task tells what to do
    let d = failed(&s, "N", &s.doc);
    ok(w.resolve(ADMIN, &d, RENDERING_FAILURE, "discard"));
    let o = w.obj(&d).expect("the empty document stays");
    assert!(!o.carries(RENDERING) && !o.carries(RENDERING_FAILURE));
    assert_eq!(o.parts[TASK]["subject"], crate::hooks::EMPTY_DOCUMENT);
    assert!(
        !o.texts.contains_key(TEXT_DATA),
        "the rendering's data ended"
    );
    // whoever may delete documents there deletes it, outside that order
    ok(w.order_as(GUARD, json!([{ "op": "delete", "id": d }])));
    assert!(w.obj(&d).is_none());
    // the carrier may not delete it (a type of another module on it): the same
    let d = ask(&s, "N", &s.doc);
    ok(w.order_as(
        GUARD,
        json!([{ "op": "attach", "id": d, "type": "x:Tag", "values": {} }]),
    ));
    ok(fail(w, &d, "failed"));
    ok(w.resolve(ADMIN, &d, RENDERING_FAILURE, "discard"));
    let o = w.obj(&d).unwrap();
    assert!(!o.carries(RENDERING) && !o.carries(RENDERING_FAILURE));
    assert_eq!(o.parts[TASK]["subject"], crate::hooks::EMPTY_DOCUMENT);
    // the kernel detaches the rendering alone: its links and texts ended before (a link left
    // would fail the end state with reference.type_lost)
    assert!(
        !o.texts.contains_key(TEXT_DATA),
        "the rendering's data ended"
    );
    // the same with the data checked before: the text ends with the discard
    let d = ask(&s, "N", &s.doc);
    ok(w.order_as(
        GUARD,
        json!([{ "op": "attach", "id": d, "type": "x:Tag", "values": {} }]),
    ));
    ok(fail(w, &d, "failed"));
    assert!(w.obj(&d).unwrap().texts.contains_key(TEXT_DATA));
    ok(w.resolve(ADMIN, &d, RENDERING_FAILURE, "discard"));
    let o = w.obj(&d).unwrap();
    assert!(!o.carries(RENDERING) && o.carries(TASK));
}

/// A tenant administrator (a guardian, who passes every right) asks for a document and changes
/// the document's own parts; a change of the rendering is held to its rules. A drone writes
/// nothing of it: it holds no write right.
fn guardian_writes(cat: &Catalog) {
    let s = world(cat);
    let w = &s.w;
    // a person, so that the document can name who asked
    w.account(GUARD);
    let d = ask(&s, GUARD, &s.doc);
    assert!(w.obj(&d).unwrap().carries(RENDERING));
    ok(w.order_as(
        GUARD,
        json!([{ "op": "update", "id": d, "types": { DOCUMENT: { "title": "Renamed" } } }]),
    ));
    ok(w.order_as(
        GUARD,
        json!([{ "op": "attach", "id": d, "type": "x:Tag", "values": {} }]),
    ));
    // the worker of the edition is an invariant of the rendering
    let e = err(w.order_as(
        GUARD,
        json!([{ "op": "update", "id": d, "types": { RENDERING: { "worker": "templates-latex" } } }]),
    ));
    assert_eq!(eid(&e), "tpl.broken_rendering");
    // the kernel refuses the drone, before any hook, in every form of the id it reads as a UUID
    let simple = d.replace('-', "");
    for addr in [
        d.clone(),
        simple.clone(),
        simple.to_uppercase(),
        d.to_uppercase(),
        format!("{{{d}}}"),
        format!("urn:uuid:{d}"),
        format!("URN:UUID:{}", d.to_uppercase()),
    ] {
        for op in [
            json!({ "op": "update", "id": addr, "types": { RENDERING: { "worker": "templates-latex" } } }),
            json!({ "op": "text", "id": addr, "textType": TEXT_DATA, "content": "{}" }),
            json!({ "op": "link", "reference": "tpl:Rendering.template", "from": addr, "to": s.t }),
            json!({ "op": "unlink", "id": addr, "end": "template", "reference": "tpl:Rendering.template", "to": s.t }),
        ] {
            w.clear_calls();
            let e = err(w.order_as(DRONE, json!([op])));
            assert_eq!(eid(&e), "rights.denied", "{addr}: {op}: {e}");
            assert!(
                !w.calls().iter().any(|c| c.contains(" hook ")),
                "no hook ran: {:?}",
                w.calls()
            );
        }
    }
    assert_eq!(w.obj(&d).unwrap().parts[RENDERING]["worker"], "templates");
    assert!(
        w.obj(&d)
            .unwrap()
            .texts
            .get(TEXT_DATA)
            .is_some_and(|t| t != "{}")
    );
}

/// The drone locks documents by its filter through the right to create `tpl:Attempt`, and
/// reports one counted failure per lock without any write right.
fn drone_locks_and_reports(cat: &Catalog) {
    let s = world(cat);
    let w = &s.w;
    let d = ask(&s, "N", &s.doc);
    assert!(
        !w.handle(DRONE)
            .may(&d, &format!("write@{RENDERING}"))
            .unwrap()
    );
    let (lock, taken) = w.lock(DRONE, "tpl:toRender");
    assert!(taken.contains(&d));
    let r = ok(w.fail(DRONE, &d, RENDERING, MESSAGE, false));
    assert_eq!(
        (r["counted"].clone(), r["attempts"].clone()),
        (json!(true), json!(1))
    );
    let r = ok(w.fail(DRONE, &d, RENDERING, MESSAGE, true));
    assert_eq!(r["counted"], false, "one counted attempt per lock");
    assert!(!carries(w, &d, RENDERING_FAILURE));
    // another account's report while the lock holds: lock.held
    w.guardian("D2");
    assert_eq!(
        eid(&err(w.fail("D2", &d, RENDERING, MESSAGE, false))),
        "lock.held"
    );
    w.unlock(&lock);
    // without a lock and without write: refused
    assert_eq!(
        eid(&err(w.fail(DRONE, &d, RENDERING, MESSAGE, false))),
        "rights.denied"
    );
}
/// T21, T22: who ends what.
fn t21(cat: &Catalog) {
    let s = world(cat);
    let w = &s.w;
    let d = ask(&s, "N", &s.doc);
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
    // a failed document is ended in the kernel's failure list
    let bad = failed(&s, "N", &s.doc);
    let r = ok(w.call(STEWARD, "discard", json!({ "document": bad })));
    assert_eq!(
        refused(&r),
        vec![(bad.clone(), "tpl.kernel_resolves".to_string())]
    );
    assert!(w.obj(&bad).is_some());
    // T22: waiting documents go; whoever asked may discard as well
    let open = ask(&s, "N", &s.doc);
    let r = ok(w.call(STEWARD, "discard", json!({ "documents": [d, open] })));
    assert_eq!(r["discarded"], json!([d, open]));
    let own = ask(&s, "N", &s.doc);
    ok(w.call("N", "discard", json!({ "document": own })));
    assert!(w.obj(&own).is_none());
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
    // T22c: no profile but the carrier's deletes tpl:Rendering
    let e = err(w.order_as("N", json!([{ "op": "delete", "id": free }])));
    assert_eq!(eid(&e), "rights.denied");
}

/// T23: a task of someone else on a failed document stays; the module attaches none.
fn t23(cat: &Catalog) {
    let s = world(cat);
    let w = &s.w;
    let d = ask(&s, "N", &s.doc);
    ok(w.order_as(
        GUARD,
        json!([{ "op": "attach", "id": d, "type": TASK, "values": { "subject": "check", "status": "open", "role": "dms:archivist" } }]),
    ));
    ok(fail(w, &d, "failed"));
    let o = w.obj(&d).unwrap();
    assert_eq!(o.parts[TASK]["role"], "dms:archivist");
    assert_eq!(o.parts[TASK]["subject"], "check");
    w.account(ADMIN);
    w.assign(ADMIN, "tpl:admin", None);
    ok(w.resolve(ADMIN, &d, RENDERING_FAILURE, "retry"));
    assert_eq!(w.obj(&d).unwrap().parts[TASK]["subject"], "check");
    // the module's own task, closed earlier: a new failure gives it the new subject and opens it
    let d = ask(&s, "N", &s.doc);
    ok(w.order_as(
        GUARD,
        json!([{ "op": "attach", "id": d, "type": TASK,
            "values": { "subject": "old", "status": "done", "role": "tpl:steward" } }]),
    ));
    w.set_attr(&s.t, TEMPLATE, "name", json!("Letter B"));
    ok(fail(w, &d, "failed"));
    let o = w.obj(&d).unwrap();
    assert_eq!(o.parts[TASK]["status"], "open");
    assert_eq!(
        o.parts[TASK]["subject"],
        "Letter B: template.compile_failed"
    );
}

/// T24: state.
fn t24(cat: &Catalog) {
    let s = world(cat);
    let w = &s.w;
    let st = |d: &str| w.call("N", "state", json!({ "document": d }));
    let open = ask(&s, "N", &s.doc);
    let r = ok(st(&open));
    assert_eq!(r["state"], "open");
    assert!(r.get("attempts").is_none());
    assert_eq!(r["frozen"], false);
    assert_eq!(r["template"], json!(s.t));
    assert_eq!(r["edition"], json!(s.e));
    assert_eq!(r["number"], 1);
    assert!(r.get("data").is_none());
    let bad = failed(&s, "N", &s.doc);
    let r = ok(st(&bad));
    assert_eq!(r["state"], "failed");
    assert_eq!(r["failure"]["errorId"], "template.compile_failed");
    assert_eq!(r["failure"]["message"], MESSAGE);
    let done = ask(&s, "N", &s.doc);
    ok(store(w, &done));
    let r = ok(st(&done));
    assert_eq!(r["state"], "done");
    assert_eq!(r["edition"], json!(s.e));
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

/// T28, T29: what the profiles read.
fn t28(cat: &Catalog) {
    // no profile of the module but the carrier's reads the tickets upgradeStock keeps: a ticket
    // gives the file to whoever holds it
    for p in cat
        .profiles
        .iter()
        .filter(|p| p.name.starts_with("tpl:") && p.name != KEEPER)
    {
        for r in &p.rights {
            assert!(
                !(r.art.iter().any(|a| a == "read" || a == "history")
                    && r.types
                        .iter()
                        .any(|t| t == crate::UPGRADE_TICKET || t == "*")),
                "{} reads {}",
                p.name,
                crate::UPGRADE_TICKET
            );
        }
    }
    let s = world(cat);
    let w = &s.w;
    let d = failed(&s, "N", &s.doc);
    let st = w.handle(STEWARD);
    let v = st.get(&d).unwrap();
    assert!(crate::view::part(&v, RENDERING).is_some());
    assert!(crate::view::part(&v, RENDERING_FAILURE).is_some());
    assert!(crate::view::part(&v, TASK).is_some());
    assert!(crate::view::part(&v, DOCUMENT).is_none());
    assert!(st.text(&d, TEXT_DATA).is_ok());
    assert!(st.get(&s.t).is_ok() && st.get(&s.e).is_ok() && st.get(&s.asset).is_ok());
    // writes nothing directly
    let e = err(w.order_as(
        STEWARD,
        json!([{ "op": "update", "id": d, "types": { RENDERING: { "worker": "x" } } }]),
    ));
    assert_eq!(eid(&e), "rights.denied");
    // the failed documents of its rooms, by the named filter
    let open = ask(&s, "N", &s.doc);
    assert_eq!(listed(w, STEWARD, "failedRenderings"), vec![d.clone()]);
    assert!(!listed(w, STEWARD, "failedRenderings").contains(&open));
    // a failed document in a room the steward is not assigned at
    let other = w.add_room("other", ROOT);
    let x = w.object(
        &[(DOCUMENT, json!({ "title": "X", "number": "7" }))],
        &[&other],
    );
    let far = failed(&s, "N", &x);
    assert!(!listed(w, STEWARD, "failedRenderings").contains(&far));
    assert!(st.get(&far).is_err());
    // assigned there too, it acts there
    w.assign(STEWARD, "tpl:steward", Some(&other));
    assert!(listed(w, STEWARD, "failedRenderings").contains(&far));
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
    assert!(listed(w, "N", "failedRenderings").is_empty());
}

/// T34: a file someone else put into a waiting document: store refuses, discard releases it.
fn t34(cat: &Catalog) {
    let s = world(cat);
    let w = &s.w;
    let d = ask(&s, "N", &s.doc);
    w.set_content(
        &d,
        json!({ "mediaType": "text/plain", "filename": "x.txt" }),
    );
    assert_eq!(eid(&err(store(w, &d))), "tpl.content_present");
    let r = ok(w.call(STEWARD, "retry", json!({ "document": d })));
    assert_eq!(
        refused(&r),
        vec![(d.clone(), "tpl.content_present".to_string())]
    );
    let r = ok(w.call(STEWARD, "discard", json!({ "document": d })));
    assert_eq!(r["discarded"], json!([]));
    assert_eq!(r["released"], json!([d]));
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
    // an error of the kernel in the delete check of discard fails the call
    let d = ask(&s, "N", &s.doc);
    w.fail_may(&d, "delete", Some("module.timeout"));
    let e = err(w.call(STEWARD, "discard", json!({ "document": d })));
    assert_eq!(eid(&e), "module.timeout");
    assert!(w.obj(&d).is_some());
    w.fail_may(&d, "delete", None);
    // an id the kernel cannot read is refused like an unknown one
    let r = ok(w.call(STEWARD, "discard", json!({ "document": "not an id" })));
    assert_eq!(
        refused(&r),
        vec![("not an id".to_string(), "tpl.not_found".to_string())]
    );
}

/// T31: the fallback title.
fn t31(cat: &Catalog) {
    let s = world(cat);
    let w = &s.w;
    w.set_attr(&s.e, EDITION, "titlePattern", json!("{missing}"));
    assert_eq!(ok(request(&s, "N", &s.doc))["title"], "Letter");
    w.set_attr(&s.e, EDITION, "titlePattern", Value::Null);
    w.set_attr(&s.t, TEMPLATE, "name", json!(""));
    assert_eq!(ok(request(&s, "N", &s.doc))["title"], "Document");
}

/// T32: a waiting document cannot be frozen; frozen documents of the stock.
fn t32(cat: &Catalog) {
    let s = world(cat);
    let w = &s.w;
    let d = ask(&s, "N", &s.doc);
    w.account("E");
    w.assign("E", "test:everything", None);
    for who in ["E", GUARD] {
        let e = err(w.order_as(who, json!([{ "op": "freeze", "id": d }])));
        assert_eq!(eid(&e), "object.no_freeze", "{who}");
    }
    assert!(!w.obj(&d).unwrap().frozen);
    // once made, it freezes
    ok(store(w, &d));
    ok(w.order_as("E", json!([{ "op": "freeze", "id": d }])));
    assert!(w.obj(&d).unwrap().frozen);
    // frozen before the module made renderings `@noFreeze`
    let open = ask(&s, "N", &s.doc);
    w.freeze(&open);
    assert_eq!(eid(&err(store(w, &open))), "tpl.document_frozen");
    let r = ok(w.call(STEWARD, "discard", json!({ "document": open })));
    assert_eq!(
        refused(&r),
        vec![(open.clone(), "tpl.document_frozen".to_string())]
    );
    assert_eq!(
        ok(w.call("N", "state", json!({ "document": open })))["frozen"],
        true
    );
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
        ("T19", t19),
        ("T21", t21),
        ("T28", t28),
        ("T32", t32),
        ("T34", t34),
        ("failure list", failure_list),
        ("guardian", guardian_writes),
        ("drone locks", drone_locks_and_reports),
        ("editions", super::editions::lifecycle),
        ("proofs", super::editions::proofs),
        ("run", super::runs::run_lifecycle),
        ("run failure", super::runs::run_failure),
        ("U01", super::upgrade::u01),
        ("U02", super::upgrade::u02),
        ("U-marks", super::upgrade::marks_case),
        ("U08", super::upgrade::u08),
        ("U09", super::upgrade::u09),
        ("U-runs", super::upgrade::runs_case),
        ("U-request-rooms", super::upgrade::request_rooms_case),
        ("U-stock", super::upgrade::stock_case),
        ("U-tx", super::upgrade::tx_case),
        ("U-active-room", super::upgrade::active_room_case),
    ]
}

/// A waiting document with the module's task: the carrier takes the task off before it deletes
/// the document (the marker of tasks 0.8 goes with it; the carrier holds no right on it).
fn discard_with_task(cat: &Catalog) {
    for marker in [true, false] {
        let s = world(cat);
        let w = &s.w;
        w.tasks_open_marker(marker);
        let d = ask(&s, "N", &s.doc);
        ok(w.order_as(
            GUARD,
            json!([{ "op": "attach", "id": d, "type": TASK,
                "values": { "subject": "Waiting", "status": "open", "role": "tpl:steward" } }]),
        ));
        assert_eq!(w.obj(&d).unwrap().carries("tasks:Open"), marker);
        let r = ok(w.call(STEWARD, "discard", json!({ "document": d })));
        assert_eq!(r["discarded"], json!([d]), "marker {marker}: {r}");
        assert!(w.obj(&d).is_none());
    }
    // a task with another module's role is not the module's to take off (the tasks module would
    // refuse it and fail the whole call): the document is refused on its own, as before
    let s = world(cat);
    let w = &s.w;
    let d = ask(&s, "N", &s.doc);
    let plain = ask(&s, "N", &s.doc);
    ok(w.order_as(
        GUARD,
        json!([{ "op": "attach", "id": d, "type": TASK,
            "values": { "subject": "Theirs", "status": "open", "role": "dms:clerk" } }]),
    ));
    assert!(w.obj(&d).unwrap().carries("tasks:Open"));
    let r = ok(w.call(STEWARD, "discard", json!({ "documents": [d, plain] })));
    assert_eq!(r["discarded"], json!([plain]), "{r}");
    assert_eq!(refused(&r)[0], (d.clone(), "tpl.foreign_type".to_string()));
    assert!(w.obj(&d).unwrap().carries(TASK));
}

#[test]
fn a_document_with_a_task_is_discarded_with_its_task() {
    discard_with_task(&Catalog::load());
}

#[test]
fn a_request_creates_the_document_from_the_edition_in_force() {
    t01(&Catalog::load());
}
#[test]
fn a_limit_gives_a_document_the_drone_reports_as_failed() {
    t03(&Catalog::load());
}
#[test]
fn refused_requests_write_nothing() {
    t05(&Catalog::load());
}
#[test]
fn retired_series_and_series_without_an_edition_in_force_are_refused() {
    series_refused(&Catalog::load());
}
#[test]
fn the_work_lists() {
    t07(&Catalog::load());
}
#[test]
fn render_input() {
    t08(&Catalog::load());
}
#[test]
fn store_ends_the_rendering_and_the_kernels_count() {
    t10(&Catalog::load());
}
#[test]
fn marker_types() {
    t10d(&Catalog::load());
}
#[test]
fn what_store_refuses_and_a_new_edition_never_breaks_a_waiting_document() {
    t11(&Catalog::load());
}
#[test]
fn failed_attempts_and_the_task() {
    t14(&Catalog::load());
}
#[test]
fn retry() {
    t19(&Catalog::load());
}
#[test]
fn the_kernels_failure_list_resolves_failed_documents() {
    failure_list(&Catalog::load());
}
#[test]
fn a_tenant_administrator_asks_for_documents_the_rendering_stays_the_modules() {
    guardian_writes(&Catalog::load());
}
#[test]
fn who_ends_what() {
    t21(&Catalog::load());
}
#[test]
fn tasks_of_others() {
    t23(&Catalog::load());
}
#[test]
fn state() {
    t24(&Catalog::load());
}
#[test]
fn what_the_profiles_read() {
    t28(&Catalog::load());
}
#[test]
fn the_fallback_title() {
    t31(&Catalog::load());
}
#[test]
fn a_file_from_elsewhere_ends_the_rendering() {
    t34(&Catalog::load());
}
#[test]
fn waiting_documents_cannot_be_frozen() {
    t32(&Catalog::load());
}

#[test]
fn every_keeper_row_is_needed() {
    let cat = Catalog::load();
    let rows = cat.profile(KEEPER).unwrap().rights.len();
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
    let d = ask(&s, "N", &s.doc);
    assert!(w.handle("B").may(&d, "read").unwrap());
    let r = ok(w.call("B", "discard", json!({ "document": d })));
    assert_eq!(refused(&r), vec![(d, "tpl.not_found".to_string())]);
}

#[test]
fn request_does_not_ask_again_for_an_existing_document() {
    let s = world(&Catalog::load());
    let w = &s.w;
    for d in [failed(&s, "N", &s.doc), ask(&s, "N", &s.doc)] {
        let v = w.obj(&d).unwrap().version;
        w.clear_calls();
        let e = err(w.call("N", "request", json!({ "template": s.t, "document": d })));
        assert_eq!(eid(&e), "tpl.bad_params");
        assert_eq!(e["params"]["param"], "document");
        let hint = e["params"]["hint"].as_str().unwrap();
        assert!(
            hint.contains("tpl:retry") && hint.contains("tpl:discard"),
            "{hint}"
        );
        assert_eq!(w.obj(&d).unwrap().version, v);
        assert!(
            !w.calls().iter().any(|l| l.contains(" order")),
            "nothing written"
        );
    }
}
