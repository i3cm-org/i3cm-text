//! Documents asked for with the caller's own rights, against the stateful test host: the caller's
//! order, the profile `tpl:issuer`, the room and data a caller gives, the mark of a module that
//! asks, the hooks that hold a document made past `tpl:request` to the same rules, and `discard`
//! of documents the carrier may not delete.

use serde_json::{Value, json};

use super::catalog::Catalog;
use super::rooms::{KEEPER, Setup, document, err, keeper_row, ok, request, run, user};
use super::spec::{
    DRONE, GUARD, STEWARD, TEXT_REJECTED, ask, carries, eid, fail, input, refused, rendering, store,
    world,
};
use super::world::{NOW, ROOT, SYSTEM, World};
use crate::{DOCUMENT, GENERATED, Host, RENDERING, TASK, TEMPLATE, TEXT_DATA};

const MARK: &str = "fibu:Unsent";
const RECIPIENT: &str = "fibu:Unsent.recipient";

/// Orders in the log, as `<identity> order <kinds>[ expectVersions]`.
fn orders(w: &World) -> Vec<String> {
    w.calls()
        .into_iter()
        .filter(|l| l.split(' ').nth(1) == Some("order"))
        .collect()
}

/// The ids of every object, to see that nothing was written.
fn ids(w: &World) -> Vec<String> {
    w.snapshot_ids().1
}

fn marked(s: &Setup) -> Value {
    json!({ "template": s.t, "object": s.doc,
        "mark": { "type": MARK, "values": { "channel": "mail" }, "links": { RECIPIENT: s.doc2 } } })
}

/// A document over 4 MiB of data.
fn big(s: &Setup) -> String {
    s.w.object(
        &[(
            DOCUMENT,
            json!({ "title": "big", "number": "9", "blob": "x".repeat(5 << 20) }),
        )],
        &[&s.docs],
    )
}

/// An account that asks for documents and attaches the mark (the drone of a module that asks).
fn marker(w: &World, id: &str) {
    user(w, id);
    w.assign(id, "test:marker", None);
}

#[test]
fn a_request_is_written_with_the_callers_rights() {
    let s = world(&Catalog::load());
    let w = &s.w;
    w.clear_calls();
    let d = ask(&s, "N", &s.doc);
    let o = orders(w);
    assert_eq!(o.len(), 1, "{o:?}");
    assert!(
        o[0].starts_with("N order create:dms:Document,link"),
        "{o:?}"
    );
    assert_eq!(w.obj(&d).unwrap().created_by, "N");
    // both hooks ran on it: the check read the data as the carrier
    assert!(
        w.calls().contains(&format!("{SYSTEM} text {d}")),
        "{:?}",
        w.calls()
    );
}

#[test]
fn without_issuer_or_the_right_to_create_documents_nothing_is_written() {
    let s = world(&Catalog::load());
    let w = &s.w;
    // no tpl:issuer; only tpl:generatedReader; no right to create documents
    w.account("X");
    w.assign("X", "tpl:user", Some(&w.room("tpl")));
    w.assign("X", "dms:clerk", None);
    w.account("Y");
    w.assign("Y", "tpl:user", Some(&w.room("tpl")));
    w.assign("Y", "dms:clerk", None);
    w.assign("Y", "tpl:generatedReader", Some(ROOT));
    w.account("Z");
    w.assign("Z", "tpl:user", Some(&w.room("tpl")));
    w.assign("Z", "dms:reader", None);
    w.assign("Z", "tpl:issuer", Some(ROOT));
    let before = ids(w);
    for who in ["X", "Y", "Z"] {
        assert_eq!(
            eid(&err(request(&s, who, &s.doc))),
            "tpl.no_target_rights",
            "{who}"
        );
    }
    assert_eq!(ids(w), before);
}

#[test]
fn the_carrier_needs_no_right_to_create_documents_for_a_request() {
    let cat = Catalog::load();
    let copy = cat.without_row(
        KEEPER,
        keeper_row(&cat, &["read", "create", "write"], DOCUMENT),
    );
    let s = world(&copy);
    let d = ask(&s, "N", &s.doc);
    assert!(carries(&s.w, &d, RENDERING));
}

#[test]
fn a_named_room_takes_the_document_where_the_caller_may_create_it() {
    let s = world(&Catalog::load());
    let w = &s.w;
    let other = w.add_room("other", ROOT);
    let r = ok(w.call(
        "N",
        "request",
        json!({ "template": s.t, "object": s.doc, "room": other }),
    ));
    assert_eq!(w.obj(&document(&r)).unwrap().rooms, vec![other.clone()]);
    // Q may create documents only in `docs`
    w.account("Q");
    w.assign("Q", "tpl:user", Some(&w.room("tpl")));
    w.assign("Q", "dms:reader", None);
    w.assign("Q", "dms:clerk", Some(&s.docs));
    w.assign("Q", "tpl:issuer", Some(&s.docs));
    let before = ids(w);
    for room in [other.as_str(), "no-such-room"] {
        let e = err(w.call(
            "Q",
            "request",
            json!({ "template": s.t, "object": s.doc, "room": room }),
        ));
        assert_eq!(eid(&e), "tpl.no_target_rights", "{room}");
    }
    assert_eq!(ids(w), before);
}

#[test]
fn given_data_must_be_an_object() {
    let s = world(&Catalog::load());
    let w = &s.w;
    for bad in [json!([1]), json!("x"), json!(3)] {
        let e = err(w.call(
            "N",
            "request",
            json!({ "template": s.t, "object": s.doc, "data": bad }),
        ));
        assert_eq!(eid(&e), "tpl.bad_params");
        assert_eq!(e["params"]["param"], "data");
    }
    // given data are what the drone gets
    let r = ok(w.call(
        "N",
        "request",
        json!({ "template": s.t, "data": { "number": "G-1" } }),
    ));
    let d = document(&r);
    assert_eq!(r["title"], "Letter G-1");
    assert_eq!(
        ok(input(w, DRONE, &d))["task"]["data"],
        json!({ "number": "G-1" })
    );
}

#[test]
fn a_mark_is_created_with_the_document_in_one_order() {
    let s = world(&Catalog::load());
    let w = &s.w;
    marker(w, "F");
    w.clear_calls();
    let d = document(&ok(w.call("F", "request", marked(&s))));
    assert_eq!(orders(w).len(), 1, "{:?}", orders(w));
    let o = w.obj(&d).unwrap();
    assert!(o.carries(DOCUMENT) && o.carries(RENDERING) && o.carries(MARK));
    assert_eq!(o.parts[MARK]["channel"], "mail");
    assert_eq!(o.ends("recipient"), vec![s.doc2.clone()]);
    // without the right to attach it: the kernel's error, no document
    let before = ids(w);
    let e = err(w.call("N", "request", marked(&s)));
    assert_eq!(eid(&e), "rights.denied");
    assert_eq!(ids(w), before);
}

#[test]
fn a_mark_is_checked_for_its_form_and_its_bans() {
    let s = world(&Catalog::load());
    let w = &s.w;
    marker(w, "F");
    let many: serde_json::Map<String, Value> = (0..21)
        .map(|i| (format!("fibu:Unsent.r{i}"), json!(s.doc2)))
        .collect();
    let bad = [
        // the four bans
        json!({ "type": GENERATED }),
        json!({ "type": DOCUMENT }),
        json!({ "type": TASK }),
        json!({ "type": MARK, "links": many }),
        // its form
        json!({ "type": "Unsent" }),
        json!("fibu:Unsent"),
        json!({ "type": MARK, "other": 1 }),
        json!({ "values": {} }),
        json!({ "type": 3 }),
        json!({ "type": MARK, "values": [] }),
        json!({ "type": MARK, "links": [] }),
        json!({ "type": MARK, "links": { RECIPIENT: 3 } }),
        json!({ "type": MARK, "links": { RECIPIENT: [3] } }),
        json!({ "type": MARK, "links": { RECIPIENT: [] } }),
        // the module's own links
        json!({ "type": MARK, "links": { "tpl:Rendering.requestedBy": s.doc2 } }),
        json!({ "type": MARK, "links": { "tpl:Rendering.template": s.t } }),
    ];
    let before = ids(w);
    for m in bad {
        w.clear_calls();
        let e = err(w.call(
            "F",
            "request",
            json!({ "template": s.t, "object": s.doc, "mark": m }),
        ));
        assert_eq!(eid(&e), "tpl.bad_params", "{m}");
        assert_eq!(e["params"]["param"], "mark", "{m}");
        assert!(orders(w).is_empty(), "{m}");
    }
    assert_eq!(ids(w), before);
}

#[test]
fn store_leaves_the_mark_and_dates_the_document() {
    let s = world(&Catalog::load());
    let w = &s.w;
    marker(w, "F");
    let d = document(&ok(w.call("F", "request", marked(&s))));
    let mark = w.obj(&d).unwrap().parts[MARK].clone();
    ok(store(w, &d));
    let o = w.obj(&d).unwrap();
    assert_eq!(o.parts[MARK], mark);
    assert_eq!(o.ends("recipient"), vec![s.doc2.clone()]);
    assert!(!o.carries(RENDERING));
    assert_eq!(o.parts[GENERATED]["generatedAt"], NOW);
    assert!(!o.frozen);
}

#[test]
fn the_module_that_asked_finds_its_finished_documents_by_its_filter() {
    let s = world(&Catalog::load());
    let w = &s.w;
    marker(w, "F");
    // the drone of the module that asks: reads documents and its mark, and tpl:Generated
    w.account("FD");
    w.assign("FD", "dms:reader", None);
    w.assign("FD", "test:marker", None);
    w.assign("FD", "tpl:generatedReader", Some(ROOT));
    let find = |who: &str| -> Vec<Value> {
        let r = w
            .handle(who)
            .query(DOCUMENT, &json!({ "where": "@fibu:unsentMade" }))
            .unwrap();
        r["items"].as_array().unwrap().clone()
    };
    let d = document(&ok(w.call("F", "request", marked(&s))));
    assert!(find("FD").is_empty(), "not made yet");
    ok(store(w, &d));
    assert_eq!(find("FD"), vec![json!({ "id": d })]);
    // tpl:issuer does not read tpl:Generated: the condition is never true
    assert!(find("F").is_empty());
}

#[test]
fn a_failed_document_keeps_its_mark() {
    let s = world(&Catalog::load());
    let w = &s.w;
    marker(w, "F");
    let d = document(&ok(w.call("F", "request", marked(&s))));
    ok(fail(w, &d, "failed"));
    assert!(carries(w, &d, MARK));
    assert_eq!(
        ok(w.call("F", "state", json!({ "document": d })))["state"],
        "failed"
    );
    // the module that asked cannot freeze it while it waits
    let d = document(&ok(w.call("F", "request", marked(&s))));
    w.account("E");
    w.assign("E", "test:everything", None);
    let e = err(w.order_as("E", json!([{ "op": "freeze", "id": d }])));
    assert_eq!(eid(&e), "tpl.rendering_pending");
}

#[test]
fn a_limit_gives_a_failed_document_of_the_caller_with_the_carriers_task() {
    let s = world(&Catalog::load());
    let w = &s.w;
    let big = big(&s);
    w.clear_calls();
    let r = ok(request(&s, "N", &big));
    assert_eq!(r["state"], "failed");
    let d = document(&r);
    let o = orders(w);
    assert_eq!(o.len(), 2, "{o:?}");
    assert!(o[0].starts_with("N order create:dms:Document"), "{o:?}");
    assert_eq!(o[1], format!("{SYSTEM} order attach expectVersions"));
    let ob = w.obj(&d).unwrap();
    assert_eq!(ob.created_by, "N");
    assert_eq!(ob.parts[RENDERING]["state"], "failed");
    assert_eq!(ob.parts[TASK]["role"], "tpl:steward");
    assert!(ob.texts.contains_key(TEXT_REJECTED));
    assert!(!ob.texts.contains_key(TEXT_DATA));
    // with the mark of a module that asks
    marker(w, "F");
    let mut p = marked(&s);
    p["object"] = json!(big);
    let d = document(&ok(w.call("F", "request", p)));
    let ob = w.obj(&d).unwrap();
    assert!(ob.carries(MARK) && ob.carries(TASK));
    assert_eq!(ob.parts[RENDERING]["state"], "failed");
}

#[test]
fn a_limit_without_the_carriers_task_writes_nothing() {
    let cat = Catalog::load();
    let copy = cat.without_row(
        KEEPER,
        keeper_row(&cat, &["create", "write", "delete"], TASK),
    );
    let s = world(&copy);
    let big = big(&s);
    let before = ids(&s.w);
    assert_eq!(eid(&err(request(&s, "N", &big))), "rights.denied");
    assert_eq!(ids(&s.w), before);
}

/// The values, links and data of a document as `tpl:request` writes them, for an order of the
/// account `who` past the module, created (`attach: None`) or attached to an existing document.
fn own_order(s: &Setup, who: &str, attach: Option<&str>, f: impl Fn(&mut Value)) -> Value {
    let w = &s.w;
    let model = ask(s, who, &s.doc);
    let mut values = rendering(w, &model);
    f(&mut values);
    let target = attach.unwrap_or("d");
    let mut ops = vec![match attach {
        None => json!({ "op": "create", "ref": "d", "room": s.docs,
            "types": { DOCUMENT: { "title": "own", "documentDate": "2026-12-07" }, RENDERING: values } }),
        Some(id) => json!({ "op": "attach", "id": id, "type": RENDERING, "values": values }),
    }];
    ops.push(
        json!({ "op": "link", "reference": "tpl:Rendering.template", "from": target, "to": s.t }),
    );
    ops.push(json!({ "op": "link", "reference": "tpl:Rendering.requestedBy", "from": target, "to": who }));
    ops.push(json!({ "op": "text", "id": target, "textType": TEXT_DATA, "content": "{\"number\":\"own\"}" }));
    json!(ops)
}

/// Takes one op (by its kind and reference or text type) out of an order.
fn without(ops: &mut Value, what: &str) {
    ops.as_array_mut()
        .unwrap()
        .retain(|o| o["reference"] != what && o["textType"] != what);
}

#[test]
fn a_document_made_past_the_module_is_held_to_the_same_rules() {
    let s = world(&Catalog::load());
    let w = &s.w;
    // all fields right: accepted, and the drone gets its task
    let r = ok(w.order_as("N", own_order(&s, "N", None, |_| {})));
    let d = r["d"].as_str().unwrap().to_string();
    assert_eq!(ok(input(w, DRONE, &d))["task"]["data"]["number"], "own");
    let before = ids(w);
    let refused = |ops: Value| err(w.order_as("N", ops));
    // the wrong worker
    let e = refused(own_order(&s, "N", None, |v| {
        v["worker"] = json!("templates-office");
    }));
    assert_eq!(
        (eid(&e), e["params"]["reason"].clone()),
        ("tpl.broken_rendering", json!("worker"))
    );
    // another state of the template
    let e = refused(own_order(&s, "N", None, |v| {
        v["templateHash"] = json!("sha256:00");
    }));
    assert_eq!(eid(&e), "tpl.template_changed");
    // no template
    let mut ops = own_order(&s, "N", None, |_| {});
    without(&mut ops, "tpl:Rendering.template");
    let e = refused(ops);
    assert_eq!(
        (eid(&e), e["params"]["reason"].clone()),
        ("tpl.broken_rendering", json!("template"))
    );
    // no requester, another requester
    let mut ops = own_order(&s, "N", None, |_| {});
    without(&mut ops, "tpl:Rendering.requestedBy");
    let e = refused(ops);
    assert_eq!(
        (eid(&e), e["params"]["reason"].clone()),
        ("tpl.broken_rendering", json!("requestedBy"))
    );
    // another account than the order's (a guardian, who reads every account, names N)
    let e = err(w.order_as(GUARD, own_order(&s, "N", None, |_| {})));
    assert_eq!(
        (eid(&e), e["params"]["reason"].clone()),
        ("tpl.broken_rendering", json!("requestedBy"))
    );
    // no data, too much data
    let mut ops = own_order(&s, "N", None, |_| {});
    without(&mut ops, TEXT_DATA);
    assert_eq!(eid(&refused(ops)), "tpl.no_data");
    let mut ops = own_order(&s, "N", None, |_| {});
    ops.as_array_mut().unwrap().last_mut().unwrap()["content"] =
        json!(format!("{{\"x\":\"{}\"}}", "x".repeat(5 << 20)));
    assert_eq!(eid(&refused(ops)), "tpl.data_too_large");
    // of the documents made past the module only the first one stays (the others are the
    // documents asked for to copy their values from)
    let own: Vec<String> = ids(w)
        .into_iter()
        .filter(|i| !before.contains(i))
        .filter(|i| {
            w.obj(i)
                .unwrap()
                .parts
                .get(DOCUMENT)
                .is_some_and(|p| p["title"] == "own")
        })
        .collect();
    assert!(own.is_empty(), "{own:?}");
}

#[test]
fn the_template_of_a_document_made_past_the_module_is_checked() {
    let s = world(&Catalog::load());
    let w = &s.w;
    let other = |status: &str, rooms: &[&str]| {
        let t = w.object(
            &[(
                TEMPLATE,
                json!({ "name": "Other", "kind": "letter", "engine": "typst", "output": "pdf", "status": status }),
            )],
            rooms,
        );
        w.set_content(
            &t,
            json!({ "mediaType": "text/x-typst", "filename": "o.typ" }),
        );
        t
    };
    let tpl = w.room("tpl");
    let active = w.room("tpl/active");
    // a template the caller does not read (the kernel refuses the link to it before the hook,
    // whose own check stays as a second line); one it reads that is not active
    let hidden = other("active", &[&tpl]);
    let draft = other("draft", &[&tpl, &active]);
    for (t, expected) in [
        (hidden, "object.not_found"),
        (draft, "tpl.template_inactive"),
    ] {
        let mut ops = own_order(&s, "N", None, |_| {});
        for o in ops.as_array_mut().unwrap() {
            if o["reference"] == "tpl:Rendering.template" {
                o["to"] = json!(t);
            }
        }
        assert_eq!(eid(&err(w.order_as("N", ops))), expected);
    }
}

#[test]
fn what_changes_after_the_request_the_drone_finds() {
    let s = world(&Catalog::load());
    let w = &s.w;
    // the worker set wrong afterwards
    let d = ask(&s, "N", &s.doc);
    w.set_attr(&d, RENDERING, "worker", json!("templates-office"));
    assert_eq!(eid(&err(input(w, DRONE, &d))), "tpl.broken_rendering");
    // the template changed: the drone fails it for good, with the task
    let d = ask(&s, "N", &s.doc);
    w.set_attr(&s.t, TEMPLATE, "locale", json!("en-GB"));
    assert_eq!(eid(&err(input(w, DRONE, &d))), "tpl.template_changed");
    ok(fail(w, &d, "failed"));
    assert!(carries(w, &d, TASK));
    w.set_attr(&s.t, TEMPLATE, "locale", Value::Null);
    // a template retired after the request, its state otherwise unchanged: still made
    let d = ask(&s, "N", &s.doc);
    w.set_attr(&s.t, TEMPLATE, "status", json!("retired"));
    ok(input(w, DRONE, &d));
}

#[test]
fn attaching_a_rendering_asks_for_an_empty_document_the_caller_writes() {
    let s = world(&Catalog::load());
    let w = &s.w;
    // a document with content, one with tpl:Generated
    let with_content = w.object(&[(DOCUMENT, json!({ "title": "c" }))], &[&s.docs]);
    w.set_content(
        &with_content,
        json!({ "mediaType": "text/plain", "filename": "c.txt" }),
    );
    let generated = w.object(&[(DOCUMENT, json!({ "title": "g" }))], &[&s.docs]);
    w.attach_raw(&generated, GENERATED);
    for d in [&with_content, &generated] {
        let e = err(w.order_as(
            "N",
            json!([{ "op": "attach", "id": d, "type": RENDERING, "values": {} }]),
        ));
        assert_eq!(eid(&e), "tpl.content_present");
    }
    // an empty document: with write on tpl:Rendering accepted; without it the links and the text
    // need a right tpl:issuer does not give
    user(w, "RK");
    w.assign("RK", "test:renderingKeeper", None);
    let empty = |n: &str| {
        w.object(
            &[(
                DOCUMENT,
                json!({ "title": n, "documentDate": "2026-12-07" }),
            )],
            &[&s.docs],
        )
    };
    let d = empty("e1");
    ok(w.order_as("RK", own_order(&s, "RK", Some(&d), |_| {})));
    assert!(carries(w, &d, RENDERING));
    ok(input(w, DRONE, &d));
    let d = empty("e2");
    let e = err(w.order_as("N", own_order(&s, "N", Some(&d), |_| {})));
    assert_eq!(eid(&e), "rights.denied");
    assert!(!carries(w, &d, RENDERING));
    // an account that does not read the document
    w.account("X");
    w.assign("X", "tpl:user", Some(&w.room("tpl")));
    w.assign("X", "tpl:issuer", Some(ROOT));
    let e = err(w.order_as(
        "X",
        json!([{ "op": "attach", "id": d, "type": RENDERING, "values": {} }]),
    ));
    assert_eq!(eid(&e), "tpl.not_found");
    // reads, does not write, attaches: refused by the hook, though attaching asks only for create
    w.account("RO");
    w.assign("RO", "tpl:user", Some(&w.room("tpl")));
    w.assign("RO", "dms:reader", None);
    w.assign("RO", "tpl:issuer", Some(ROOT));
    w.assign("RO", "test:marker", None);
    let e = err(w.order_as(
        "RO",
        json!([{ "op": "attach", "id": d, "type": RENDERING, "values": {} }]),
    ));
    assert_eq!(eid(&e), "tpl.no_target_rights");
    assert!(!carries(w, &d, RENDERING));
    // a type without such a hook it attaches all the same
    ok(w.order_as(
        "RO",
        json!([{ "op": "attach", "id": d, "type": MARK, "values": { "channel": "mail" } }]),
    ));
}

#[test]
fn the_hooks_on_a_rendering_run_only_as_hooks() {
    let s = world(&Catalog::load());
    let w = &s.w;
    for op in ["guardRendering", "checkRendering"] {
        assert_eq!(
            eid(&err(w.call(GUARD, op, json!({ "id": s.doc })))),
            "module.hook_only",
            "{op}"
        );
    }
    // on a new object the guard reads nothing and refuses nothing
    w.clear_calls();
    let r = crate::guard_rendering(
        &w.hook_handle("N"),
        &w.hook_handle(SYSTEM),
        &json!({ "phase": "before", "on": "create", "type": RENDERING,
            "op": { "op": "create", "ref": "d", "types": { RENDERING: {} } } }),
    );
    assert!(r.is_ok());
    assert!(w.calls().is_empty(), "{:?}", w.calls());
    // hooks read only: a write through their handles is refused
    let e = err(w
        .hook_handle(SYSTEM)
        .order(&json!([{ "op": "update", "id": s.doc, "types": { DOCUMENT: { "title": "x" } } }])));
    assert_eq!(eid(&e), "module.read_only");
}

#[test]
fn the_carriers_own_documents_are_not_checked_again() {
    let s = world(&Catalog::load());
    let w = &s.w;
    w.clear_calls();
    let r = ok(run(&s, "N", "b"));
    let docs: Vec<String> = r["documents"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d.as_str().unwrap().to_string())
        .collect();
    assert!(!docs.is_empty());
    // the check reads the document's view only, never its data
    for d in &docs {
        assert!(
            !w.calls().iter().any(|l| l.ends_with(&format!(" text {d}"))),
            "{:?}",
            w.calls()
        );
    }
}

#[test]
fn a_rendering_attached_and_taken_off_in_one_order_is_not_checked() {
    let s = world(&Catalog::load());
    let w = &s.w;
    user(w, "RK");
    w.assign("RK", "test:renderingKeeper", None);
    let d = w.object(&[(DOCUMENT, json!({ "title": "e" }))], &[&s.docs]);
    ok(w.order_as(
        "RK",
        json!([{ "op": "attach", "id": d, "type": RENDERING, "values": {} },
            { "op": "detach", "id": d, "type": RENDERING }]),
    ));
    assert!(!carries(w, &d, RENDERING));
}

#[test]
fn two_requests_in_one_operation_hold_together() {
    let s = world(&Catalog::load());
    let w = &s.w;
    let before = ids(w);
    // a module's operation asking twice; the second fails, so neither document stays
    let r = w.transaction(|| {
        w.call("N", "request", json!({ "template": s.t, "object": s.doc }))?;
        w.call(
            "N",
            "request",
            json!({ "template": s.t, "object": "no-such-object" }),
        )
    });
    assert!(r.is_err());
    assert_eq!(ids(w), before);
}

#[test]
fn a_run_skips_objects_where_the_caller_may_not_ask() {
    let s = world(&Catalog::load());
    let w = &s.w;
    w.account("Q");
    w.assign("Q", "tpl:user", Some(&w.room("tpl")));
    w.assign("Q", "dms:clerk", None);
    w.assign("Q", "tpl:issuer", Some(&s.docs));
    let other = w.add_room("other", ROOT);
    let o = w.object(
        &[(
            DOCUMENT,
            json!({ "title": "Q", "number": "7", "batch": "q" }),
        )],
        &[&other],
    );
    let r = ok(w.call(
        "Q",
        "startRun",
        json!({ "template": s.t, "type": DOCUMENT, "where": "batch = 'q'" }),
    ));
    assert_eq!(r["skipped"][0]["object"], json!(o));
    assert_eq!(r["skipped"][0]["errorId"], "tpl.no_target_rights");
}

#[test]
fn a_stock_document_gets_its_date_only_when_it_is_made() {
    let s = world(&Catalog::load());
    let w = &s.w;
    // made before the date existed
    let old = w.object(
        &[
            (DOCUMENT, json!({ "title": "old" })),
            (
                GENERATED,
                json!({ "templateHash": "sha256:1", "dataHash": "sha256:2", "engine": "typst" }),
            ),
            (MARK, json!({ "channel": "mail" })),
        ],
        &[&s.docs],
    );
    let v = w.obj(&old).unwrap().version;
    let d = ask(&s, "N", &s.doc);
    ok(store(w, &d));
    assert_eq!(w.obj(&d).unwrap().parts[GENERATED]["generatedAt"], NOW);
    ok(w.call("A", "upgradeStock", json!({})));
    assert_eq!(w.obj(&old).unwrap().version, v);
    w.account("FD");
    w.assign("FD", "dms:reader", None);
    w.assign("FD", "test:marker", None);
    w.assign("FD", "tpl:generatedReader", Some(ROOT));
    let found = w
        .handle("FD")
        .query(DOCUMENT, &json!({ "where": "@fibu:unsentMade" }))
        .unwrap();
    assert_eq!(found["items"], json!([]));
}

// ----- discard -----

#[test]
fn the_requester_deletes_a_document_the_carrier_may_not() {
    let s = world(&Catalog::load());
    let w = &s.w;
    marker(w, "F");
    w.assign("F", "test:renderingKeeper", None);
    let d = document(&ok(w.call("F", "request", marked(&s))));
    w.clear_calls();
    let r = ok(w.call("F", "discard", json!({ "document": d })));
    assert_eq!(r["discarded"], json!([d]));
    assert!(w.obj(&d).is_none());
    assert_eq!(orders(w), vec!["F order delete expectVersions".to_string()]);
    // nobody may: refused, nothing written
    marker(w, "F2");
    let d = document(&ok(w.call("F2", "request", marked(&s))));
    w.clear_calls();
    let r = ok(w.call("F2", "discard", json!({ "document": d })));
    assert_eq!(
        refused(&r),
        vec![(d.clone(), "tpl.foreign_type".to_string())]
    );
    assert!(r["refused"][0]["hint"].as_str().unwrap().contains("delete"));
    assert!(orders(w).is_empty());
    assert!(w.obj(&d).is_some());
}

/// A document of a run, failed, with the mark of a module (`marked`).
fn run_document(s: &Setup, marked: bool) -> (String, String) {
    let w = &s.w;
    let r = ok(run(s, "N", "b"));
    let run_id = r["run"].as_str().unwrap().to_string();
    let d = r["documents"][0].as_str().unwrap().to_string();
    ok(fail(w, &d, "failed"));
    if marked {
        ok(w.order_as(
            GUARD,
            json!([{ "op": "attach", "id": d, "type": MARK, "values": { "channel": "mail" } }]),
        ));
    }
    (run_id, d)
}

fn run_links(w: &World, run: &str) -> Vec<String> {
    w.obj(run).unwrap().ends("renderedDocuments")
}

#[test]
fn discard_ends_the_runs_link_first() {
    let s = world(&Catalog::load());
    let w = &s.w;
    // the carrier deletes: one order
    let (run_id, d) = run_document(&s, false);
    w.clear_calls();
    ok(w.call(STEWARD, "discard", json!({ "document": d })));
    assert_eq!(
        orders(w),
        vec![format!("{SYSTEM} order unlink,delete expectVersions")]
    );
    assert!(w.obj(&d).is_none());
    assert!(!run_links(w, &run_id).contains(&d));
    let st = ok(w.call("N", "runState", json!({ "run": run_id })));
    assert_eq!(st["gone"], 1, "{st}");
    // the requester deletes: the carrier's unlink first, then the requester's delete
    // the requester may delete every type of the document but the carrier may not delete the mark
    w.assign("N", "test:marker", None);
    w.assign("N", "test:renderingKeeper", None);
    w.assign("N", "tasks:worker", None);
    let (run_id, d) = run_document(&s, true);
    w.clear_calls();
    ok(w.call("N", "discard", json!({ "document": d })));
    assert_eq!(
        orders(w),
        vec![
            format!("{SYSTEM} order unlink expectVersions"),
            "N order delete expectVersions".to_string()
        ]
    );
    assert!(w.obj(&d).is_none());
    assert!(!run_links(w, &run_id).contains(&d));
    // the requester's delete fails: the run's link stands again
    let (run_id, d) = run_document(&s, true);
    w.fail_write(&d, Some("object.version_conflict"));
    let e = err(w.call("N", "discard", json!({ "document": d })));
    assert_eq!(eid(&e), "object.version_conflict");
    assert!(w.obj(&d).is_some());
    assert!(run_links(w, &run_id).contains(&d));
}

#[test]
fn discard_of_a_run_document_nobody_may_delete_writes_nothing() {
    let s = world(&Catalog::load());
    let w = &s.w;
    let (run_id, d) = run_document(&s, true);
    w.clear_calls();
    let r = ok(w.call(STEWARD, "discard", json!({ "document": d })));
    assert_eq!(
        refused(&r),
        vec![(d.clone(), "tpl.foreign_type".to_string())]
    );
    assert!(orders(w).is_empty());
    assert!(run_links(w, &run_id).contains(&d));
}

#[test]
fn discard_fails_where_the_kernel_protects_a_link() {
    let s = world(&Catalog::load());
    let w = &s.w;
    let (run_id, d) = run_document(&s, false);
    // a link of someone else to the document
    w.link(&s.doc2, "dms:Document.concerns", &d);
    w.protect_references(true);
    let e = err(w.call(STEWARD, "discard", json!({ "document": d })));
    assert_eq!(eid(&e), "reference.protected");
    assert!(w.obj(&d).is_some());
    assert!(run_links(w, &run_id).contains(&d));
}

#[test]
fn a_module_asks_with_its_carrier_inside_a_persons_operation() {
    let s = world(&Catalog::load());
    let w = &s.w;
    // the carrier of a module that asks, and a person who has no right of this module at all
    marker(w, "FC");
    w.account("P");
    // two requests that differ in their parameters
    let r = ok(w.operation_as("P", || {
        w.call("FC", "request", marked(&s))?;
        let mut other = marked(&s);
        other["title"] = json!("Second");
        w.call("FC", "request", other)
    }));
    let d = document(&r);
    let o = w.obj(&d).unwrap();
    assert_eq!(o.created_by, "FC");
    assert_eq!(o.ends("requestedBy"), vec!["FC".to_string()]);
    assert!(o.carries(MARK));
    // an order of that carrier past the module, in the person's operation: the same checks
    let r = ok(w.operation_as("P", || {
        w.handle("FC").order(&own_order(&s, "FC", None, |_| {}))
    }));
    assert!(carries(w, r["d"].as_str().unwrap(), RENDERING));
    let e = err(w.operation_as("P", || {
        w.handle("FC").order(&own_order(&s, "FC", None, |v| {
            v["worker"] = json!("templates-office");
        }))
    }));
    assert_eq!(e["params"]["reason"], "worker");
}

#[test]
fn the_carriers_own_orders_are_not_checked() {
    let s = world(&Catalog::load());
    let w = &s.w;
    // the carrier writes as itself: checked by the operation that wrote, not by the hook
    let ops = own_order(&s, "N", None, |v| {
        v["worker"] = json!("templates-office");
    });
    let r = ok(w.order_as(SYSTEM, ops));
    assert!(carries(w, r["d"].as_str().unwrap(), RENDERING));
}

#[test]
fn a_document_of_the_carrier_with_content_takes_no_rendering() {
    let s = world(&Catalog::load());
    let w = &s.w;
    let r = ok(run(&s, "N", "b"));
    let d = r["documents"][0].as_str().unwrap().to_string();
    ok(store(w, &d));
    let e = err(w.order_as(
        "N",
        json!([{ "op": "attach", "id": d, "type": RENDERING, "values": {} }]),
    ));
    assert_eq!(eid(&e), "tpl.content_present");
    assert!(!carries(w, &d, RENDERING));
}

#[test]
fn discard_of_several_documents_of_one_run() {
    let s = world(&Catalog::load());
    let w = &s.w;
    let r = ok(run(&s, "N", "b"));
    let run_id = r["run"].as_str().unwrap().to_string();
    let docs: Vec<String> = r["documents"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d.as_str().unwrap().to_string())
        .collect();
    assert_eq!(docs.len(), 2);
    for d in &docs {
        ok(fail(w, d, "failed"));
    }
    // a second run holds the first document too
    let other = ok(run(&s, "N", "b"))["run"].as_str().unwrap().to_string();
    ok(w.order_as(
        GUARD,
        json!([{ "op": "link", "reference": "tpl:Run.renderedDocuments", "from": other, "to": docs[0] }]),
    ));
    let r = ok(w.call(STEWARD, "discard", json!({ "documents": docs })));
    assert_eq!(r["discarded"], json!(docs));
    for d in &docs {
        assert!(w.obj(d).is_none());
        assert!(!run_links(w, &run_id).contains(d));
        assert!(!run_links(w, &other).contains(d));
    }
}

#[test]
fn two_equal_requests_in_one_operation_fail_as_a_whole() {
    let s = world(&Catalog::load());
    let w = &s.w;
    marker(w, "FC");
    w.account("P");
    let before = ids(w);
    let e = err(w.operation_as("P", || {
        w.call("FC", "request", marked(&s))?;
        w.call("FC", "request", marked(&s))
    }));
    assert_eq!(e["error_id"], "order.duplicate_ref");
    assert_eq!(ids(w), before);
}
