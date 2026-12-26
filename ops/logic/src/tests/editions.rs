//! Series and editions against the stateful test host: drafts, check, publish, retire, revive,
//! proofs, copies as a new series, and the transaction hooks that hold writes made past the
//! module's operations to the same rules.

use serde_json::{Value, json};

use super::catalog::Catalog;
use super::rooms::{asset_of, edition, err, ok, series};
use super::spec::{AUTHOR, DRONE, GUARD, ask, eid, input, publish_next, store, world};
use super::world::{ROOT, SYSTEM, World};
use crate::{ASSET, EDITION, Host, RENDERING, RETIRED, TEMPLATE};

/// The id an answer names under `key`.
fn id(r: &Value, key: &str) -> String {
    r[key]
        .as_str()
        .unwrap_or_else(|| panic!("no {key} in {r}"))
        .to_string()
}

fn draft(w: &World, series: &str) -> Value {
    ok(w.call(AUTHOR, "draft", json!({ "template": series })))
}

/// The edition a series names as `current`.
fn current(w: &World, series: &str) -> Vec<String> {
    w.obj(series).unwrap().ends("current")
}

/// An empty series in the room tpl, made by the author.
fn new_series(w: &World, name: &str) -> String {
    let r = ok(w.order_as(
        AUTHOR,
        json!([{ "op": "create", "ref": "t", "room": w.room("tpl"),
            "types": { TEMPLATE: { "name": name, "kind": "letter" } } }]),
    ));
    id(&r, "t")
}

/// Uploads a file into an edition with the author's rights.
fn upload(w: &World, edition: &str) {
    let ticket = format!("up-{edition}");
    w.put_upload(AUTHOR, &ticket, b"#let x = 1".to_vec());
    ok(w.order_as(
        AUTHOR,
        json!([{ "op": "content", "id": edition, "ticket": ticket,
            "mediaType": "text/x-typst", "filename": "letter.typ" }]),
    ));
}

/// A draft of the series with two assets of its own, through the author's orders.
fn with_assets(w: &World, edition: &str, names: &[&str]) -> Vec<String> {
    names
        .iter()
        .map(|n| {
            let r = ok(w.order_as(
                AUTHOR,
                json!([
                    { "op": "create", "ref": "a", "room": w.room("tpl"), "types": { ASSET: { "name": n } } },
                    { "op": "link", "reference": "tpl:Asset.edition", "from": "a", "to": edition }
                ]),
            ));
            id(&r, "a")
        })
        .collect()
}

// ----- cases as functions of the catalog -----

/// Draft, check, publish, a second edition, retire and revive.
pub(super) fn lifecycle(cat: &Catalog) {
    let s = world(cat);
    let w = &s.w;
    // a series without an edition: the first draft needs engine and output
    let t = new_series(w, "Invoice");
    let e = err(w.call(AUTHOR, "draft", json!({ "template": t })));
    assert_eq!(eid(&e), "tpl.bad_params");
    let r = ok(w.call(
        AUTHOR,
        "draft",
        json!({ "template": t, "engine": "typst", "output": "pdf" }),
    ));
    assert_eq!(r["created"], true);
    let d1 = id(&r, "edition");
    let o = w.obj(&d1).unwrap();
    assert_eq!(o.created_by, AUTHOR, "the caller's own order");
    assert!(o.parts[EDITION].get("number").is_none());
    // a second call finds the same draft and writes nothing
    w.clear_calls();
    let r = draft(w, &t);
    assert_eq!(r["created"], false);
    assert_eq!(id(&r, "edition"), d1);
    assert!(!w.calls().iter().any(|l| l.contains(" order ")));
    // without a file the draft is not published
    let e = err(w.call(AUTHOR, "publish", json!({ "template": t })));
    assert_eq!(eid(&e), "tpl.check_failed");
    assert!(
        e["params"]["findings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["id"] == "tpl.no_file")
    );
    upload(w, &d1);
    let findings = ok(w.call(AUTHOR, "check", json!({ "edition": d1 })))["findings"].clone();
    assert!(
        !findings
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["level"] == "error"),
        "{findings}"
    );
    // publish: one order of the carrier
    w.clear_calls();
    let r = ok(w.call(AUTHOR, "publish", json!({ "template": t })));
    assert_eq!(r["number"], 1);
    let orders: Vec<String> = w
        .calls()
        .into_iter()
        .filter(|l| l.contains(" order "))
        .collect();
    assert_eq!(orders.len(), 1, "{orders:?}");
    assert!(orders[0].starts_with("tpl:system order hold"), "{orders:?}");
    let o = w.obj(&d1).unwrap();
    assert!(o.frozen);
    assert_eq!(o.parts[EDITION]["number"], 1);
    assert_eq!(current(w, &t), vec![d1.clone()]);
    // publish again with the same draft (an answer lost): answered without writing
    let r = ok(w.call(AUTHOR, "publish", json!({ "template": t, "draft": d1 })));
    assert_eq!(r["already"], true);
    assert_eq!(r["number"], 1);
    let e = err(w.call(AUTHOR, "publish", json!({ "template": t })));
    assert_eq!(eid(&e), "tpl.no_draft");
    // a second edition: a copy of the first with its fields, file and assets
    let a1 = with_assets(w, &id(&draft(w, &t), "edition"), &["logo.png"]);
    let d2 = id(&draft(w, &t), "edition");
    upload(w, &d2);
    let r = ok(w.call(AUTHOR, "publish", json!({ "template": t })));
    assert_eq!(r["number"], 2);
    assert_eq!(current(w, &t), vec![d2.clone()]);
    let o1 = w.obj(&d1).unwrap();
    assert_eq!(o1.parts[EDITION]["number"], 1, "edition 1 stays as it was");
    assert!(o1.frozen);
    assert!(w.obj(&a1[0]).unwrap().frozen, "the assets freeze along");
    // the third draft copies edition 2 with its asset
    let d3 = id(&draft(w, &t), "edition");
    let o3 = w.obj(&d3).unwrap();
    let v3 = w.handle(GUARD).get(&d3).unwrap();
    assert_eq!(crate::view::refs(&v3, "assets").len(), 1);
    assert_eq!(
        o3.content["sha256"],
        w.obj(&d2).unwrap().content["sha256"],
        "the same file, no second blob"
    );
    assert!(!o3.frozen);
    assert!(o3.parts[EDITION].get("number").is_none());
    ok(w.call(AUTHOR, "discardDraft", json!({ "template": t })));
    assert!(w.obj(&d3).is_none());
    // retire and revive; a retired series publishes its draft and stays retired
    let d4 = id(&draft(w, &t), "edition");
    upload(w, &d4);
    ok(w.call(AUTHOR, "retire", json!({ "template": t })));
    let o = w.obj(&t).unwrap();
    assert!(o.carries(RETIRED));
    assert!(o.parts[RETIRED].get("retiredSince").is_some());
    assert_eq!(current(w, &t), vec![d2.clone()], "current stays");
    ok(w.call(AUTHOR, "publish", json!({ "template": t })));
    assert_eq!(current(w, &t), vec![d4.clone()]);
    assert!(w.obj(&t).unwrap().carries(RETIRED), "still retired");
    ok(w.call(AUTHOR, "revive", json!({ "template": t })));
    assert!(!w.obj(&t).unwrap().carries(RETIRED));
    // a person who may not write the series
    let e = err(w.call("N", "draft", json!({ "template": t })));
    assert!(["tpl.not_found", "rights.denied"].contains(&eid(&e)), "{e}");
}

/// A proof makes a document from a draft without publishing it; a copy as a new series.
pub(super) fn proofs(cat: &Catalog) {
    let s = world(cat);
    let w = &s.w;
    let d = id(&draft(w, &s.t), "edition");
    w.assign(AUTHOR, "dms:clerk", None);
    w.assign(AUTHOR, "tpl:issuer", Some(ROOT));
    w.assign(AUTHOR, "tpl:user", Some(&w.room("tpl")));
    let r = ok(w.call(
        AUTHOR,
        "proof",
        json!({ "template": s.t, "room": s.docs, "object": s.doc }),
    ));
    let doc = id(&r, "document");
    let p = w.obj(&doc).unwrap().ends("edition");
    assert_eq!(p.len(), 1);
    let proof = w.obj(&p[0]).unwrap();
    assert!(proof.frozen);
    assert_eq!(proof.parts[EDITION]["proof"], true);
    assert!(proof.parts[EDITION].get("number").is_none());
    assert_eq!(current(w, &s.t), vec![s.e.clone()], "not current");
    assert_eq!(w.obj(&doc).unwrap().parts[RENDERING]["proof"], true);
    // the draft stays writable
    ok(w.order_as(
        AUTHOR,
        json!([{ "op": "update", "id": d, "types": { EDITION: { "locale": "de-DE" } } }]),
    ));
    // the drone renders the proof from the proof edition
    assert_eq!(
        ok(input(w, DRONE, &doc))["inputs"][0]["object"],
        json!(p[0])
    );
    ok(store(w, &doc));
    // a copy as a new series: without current, a draft copied from the edition
    let r = ok(w.call(
        AUTHOR,
        "cloneAsNew",
        json!({ "edition": s.e, "name": "Letter copy" }),
    ));
    let t2 = id(&r, "template");
    let e2 = id(&r, "edition");
    assert!(current(w, &t2).is_empty());
    let o = w.obj(&e2).unwrap();
    assert!(!o.frozen);
    assert_eq!(o.ends("template"), vec![t2.clone()]);
    assert!(w.obj(&t2).unwrap().parts[TEMPLATE].get("purpose").is_none());
}

/// Writes made past the module's operations: the hooks of editions and series.
fn checks(cat: &Catalog) {
    let s = world(cat);
    let w = &s.w;
    // a published edition is frozen
    let e = err(w.order_as(
        AUTHOR,
        json!([{ "op": "update", "id": s.e, "types": { EDITION: { "locale": "en-GB" } } }]),
    ));
    assert_eq!(eid(&e), "object.frozen");
    let e = err(w.order_as(AUTHOR, json!([{ "op": "delete", "id": s.e }])));
    assert_eq!(eid(&e), "tpl.edition_frozen");
    // only the module's carrier freezes a draft
    let d = id(&draft(w, &s.t), "edition");
    w.account("E");
    w.assign("E", "test:everything", None);
    let e = err(w.order_as("E", json!([{ "op": "freeze", "id": d }])));
    assert_eq!(eid(&e), "tpl.publish_only");
    // a second draft directly through the API
    let e = err(w.order_as(
        AUTHOR,
        json!([
            { "op": "create", "ref": "x", "room": w.room("tpl"), "types": { EDITION: { "engine": "typst", "output": "pdf" } } },
            { "op": "link", "reference": "tpl:Edition.template", "from": "x", "to": s.t }
        ]),
    ));
    assert_eq!(eid(&e), "tpl.draft_exists");
    // asset names
    let a = with_assets(w, &d, &["a.png", "b.png"]);
    ok(w.order_as(
        AUTHOR,
        json!([
            { "op": "update", "id": a[0], "types": { ASSET: { "name": "b.png" } } },
            { "op": "update", "id": a[1], "types": { ASSET: { "name": "a.png" } } }
        ]),
    ));
    let e = err(w.order_as(
        AUTHOR,
        json!([{ "op": "update", "id": a[0], "types": { ASSET: { "name": "a.png" } } }]),
    ));
    assert_eq!(eid(&e), "tpl.asset_name");
    for bad in ["template", ""] {
        let e = err(w.order_as(
            AUTHOR,
            json!([{ "op": "update", "id": a[0], "types": { ASSET: { "name": bad } } }]),
        ));
        assert_eq!(eid(&e), "tpl.asset_name", "{bad:?}");
    }
    // a technique the edition cannot be made with
    let e = err(w.order_as(
        AUTHOR,
        json!([{ "op": "update", "id": d, "types": { EDITION: { "engine": "docx", "eInvoice": "factur-x-en16931" } } }]),
    ));
    assert_eq!(eid(&e), "tpl.broken_template");
    // current by hand on a draft, an edition of another series
    let (_, foreign) = series(w, &w.room("tpl"), "Other");
    for to in [d.as_str(), foreign.as_str()] {
        let e = err(w.order_as(
            GUARD,
            json!([
                { "op": "unlink", "id": s.t, "end": "current", "reference": "tpl:Template.current", "to": s.e },
                { "op": "link", "reference": "tpl:Template.current", "from": s.t, "to": to }
            ]),
        ));
        assert_eq!(eid(&e), "tpl.broken_template", "{to}");
        assert_eq!(e["params"]["reason"], "current");
    }
    // two series with the same purpose in one room; retired or elsewhere it is free
    w.set_attr(&s.t, TEMPLATE, "purpose", json!("dunning"));
    let e = err(w.order_as(
        AUTHOR,
        json!([{ "op": "create", "ref": "t", "room": w.room("tpl"),
            "types": { TEMPLATE: { "name": "Second", "purpose": "dunning" } } }]),
    ));
    assert_eq!(eid(&e), "tpl.purpose_taken");
    let sub = w.add_room("sub", &w.room("tpl"));
    ok(w.order_as(
        AUTHOR,
        json!([{ "op": "create", "ref": "t", "room": sub,
            "types": { TEMPLATE: { "name": "Elsewhere", "purpose": "dunning" } } }]),
    ));
    // retiredBy names someone else
    let e = err(w.order_as(
        GUARD,
        json!([
            { "op": "attach", "id": s.t, "type": RETIRED, "values": { "retiredSince": "2026-12-07T10:00:00Z" } },
            { "op": "link", "reference": "tpl:Retired.retiredBy", "from": s.t, "to": "N" }
        ]),
    ));
    assert_eq!(eid(&e), "tpl.broken_template");
    assert_eq!(e["params"]["reason"], "retiredBy");
}

/// Documents made past `tpl:request`: the hook holds them to the same rules.
fn renderings(cat: &Catalog) {
    let s = world(cat);
    let w = &s.w;
    let create = |who: &str, edition: Option<&str>, extra: Value, requester: &str| {
        let mut ops = vec![
            json!({ "op": "create", "ref": "d", "room": s.docs, "types": {
                "dms:Document": { "title": "x" },
                RENDERING: { "worker": "templates", "requestedAt": "2026-12-07T10:00:00Z" } } }),
            json!({ "op": "link", "reference": "tpl:Rendering.template", "from": "d", "to": s.t }),
            json!({ "op": "link", "reference": "tpl:Rendering.requestedBy", "from": "d", "to": requester }),
            json!({ "op": "text", "id": "d", "textType": crate::TEXT_DATA, "content": "{\"number\":\"1\"}" }),
        ];
        if let Some(e) = edition {
            ops.push(
                json!({ "op": "link", "reference": "tpl:Rendering.edition", "from": "d", "to": e }),
            );
        }
        if let Some(o) = extra.as_object() {
            ops[0]["types"][RENDERING]
                .as_object_mut()
                .unwrap()
                .extend(o.clone());
        }
        w.order_as(who, Value::Array(ops))
    };
    // the edition in force passes
    ok(create("N", Some(&s.e), json!({}), "N"));
    // an older edition, none, a draft
    let e2 = publish_next(&s, "en-GB");
    let d = id(&draft(w, &s.t), "edition");
    assert_eq!(
        eid(&err(create("N", Some(&s.e), json!({}), "N"))),
        "tpl.edition_not_current"
    );
    assert_eq!(
        eid(&err(create("N", None, json!({}), "N"))),
        "tpl.broken_rendering"
    );
    assert_eq!(
        eid(&err(create("N", Some(&d), json!({}), "N"))),
        "tpl.edition_not_current"
    );
    // requestedBy is not the writer (written by a guardian, who reads every account)
    let e = err(create(GUARD, Some(&e2), json!({}), "N"));
    assert_eq!(eid(&e), "tpl.broken_rendering");
    assert_eq!(e["params"]["reason"], "requestedBy");
    // proof, a legacy hash, rejectedWith
    for (extra, reason) in [
        (json!({ "proof": true }), "proof"),
        (json!({ "templateHash": "sha256:x" }), "legacy"),
        (json!({ "rejectedWith": "x" }), "rejectedWith"),
    ] {
        let e = err(create("N", Some(&e2), extra.clone(), "N"));
        assert_eq!(eid(&e), "tpl.broken_rendering", "{extra}");
        assert_eq!(e["params"]["reason"], reason, "{extra}");
    }
    // edition 3 is published; later writes to a document of edition 2 pass
    let waiting = ask(&s, "N", &s.doc);
    publish_next(&s, "fr-FR");
    ok(w.order_as(
        "N",
        json!([{ "op": "update", "id": waiting, "types": { "dms:Document": { "title": "new title" } } }]),
    ));
    // the drone holds no write on renderings: the kernel refuses it
    let e = err(w.order_as(
        DRONE,
        json!([{ "op": "update", "id": waiting, "types": { RENDERING: { "worker": "templates-office" } } }]),
    ));
    assert_eq!(eid(&e), "rights.denied");
}

/// Assets and editions of a series: an asset is part of its edition.
fn parts(cat: &Catalog) {
    let s = world(cat);
    let w = &s.w;
    let d = id(&draft(w, &s.t), "edition");
    let a = asset_of(w, &d, "extra.png");
    // the author reads the asset through its edition
    assert!(w.handle(AUTHOR).get(&a).is_ok());
    // a published edition takes no new asset
    let e = err(w.order_as(
        AUTHOR,
        json!([
            { "op": "create", "ref": "a", "room": w.room("tpl"), "types": { ASSET: { "name": "late.png" } } },
            { "op": "link", "reference": "tpl:Asset.edition", "from": "a", "to": s.e }
        ]),
    ));
    assert_eq!(eid(&e), "object.frozen");
    // an edition made by hand for another series in the test data
    let other = edition(
        w,
        &s.t,
        &w.room("tpl"),
        json!({ "engine": "typst", "output": "pdf" }),
        Some(9),
    );
    assert!(w.obj(&other).unwrap().frozen);
}

#[test]
fn a_published_edition_is_deleted_by_nobody_but_the_carrier() {
    // the kernel lets a frozen object be deleted as a whole: the module's hook keeps it
    let s = world(&Catalog::load());
    let w = &s.w;
    let a = asset_of(w, &s.e, "seal.png");
    let e = err(w.order_as(AUTHOR, json!([{ "op": "delete", "id": s.e }])));
    assert_eq!(eid(&e), "tpl.edition_frozen");
    assert_eq!(e["status"], 409);
    assert!(w.obj(&s.e).is_some());
    // an asset of the published edition stays as well: a part of a frozen whole
    let e = err(w.order_as(AUTHOR, json!([{ "op": "delete", "id": a }])));
    assert_eq!(eid(&e), "object.frozen");
    // nor taken off its object: a frozen object takes no write
    let e = err(w.order_as(
        AUTHOR,
        json!([{ "op": "detach", "id": s.e, "type": EDITION }]),
    ));
    assert!(
        ["object.frozen", "type.last"].contains(&eid(&e)),
        "refused by the kernel: {e}"
    );
    // nor inside an explicit transaction
    let h = w.handle(AUTHOR);
    let e = err(w.operation_as(AUTHOR, || {
        let tx = ok(h.begin_transaction(&json!({})))["id"]
            .as_str()
            .unwrap()
            .to_string();
        h.order(&json!({ "ops": [{ "op": "delete", "id": s.e }], "transaction": tx }))
    }));
    assert_eq!(eid(&e), "tpl.edition_frozen");
    assert!(w.obj(&s.e).is_some());
    // a proof neither; the carrier deletes it
    let p = edition(
        w,
        &s.t,
        &w.room("tpl"),
        json!({ "engine": "typst", "output": "pdf", "proof": true }),
        None,
    );
    w.freeze(&p);
    let e = err(w.order_as(AUTHOR, json!([{ "op": "delete", "id": p }])));
    assert_eq!(eid(&e), "tpl.edition_frozen");
    ok(w.order_as(SYSTEM, json!([{ "op": "delete", "id": p }])));
    assert!(w.obj(&p).is_none());
    // a draft goes as before
    let d = id(&draft(w, &s.t), "edition");
    ok(w.order_as(AUTHOR, json!([{ "op": "delete", "id": d }])));
    assert!(w.obj(&d).is_none());
}

#[test]
fn discard_draft_takes_a_task_on_the_draft_off_first() {
    // a task with the module's role and one without a role; the tasks module marks both
    for role in [Some("tpl:author"), None] {
        let s = world(&Catalog::load());
        let w = &s.w;
        let t = new_series(w, "Tasked");
        let d = id(
            &ok(w.call(
                AUTHOR,
                "draft",
                json!({ "template": t, "engine": "typst", "output": "pdf" }),
            )),
            "edition",
        );
        let mut values = json!({ "subject": "Look at the draft", "status": "open" });
        if let Some(r) = role {
            values["role"] = json!(r);
        }
        // a task without a role names a person
        let mut ops =
            vec![json!({ "op": "attach", "id": d, "type": crate::TASK, "values": values })];
        if role.is_none() {
            ops.push(json!({ "op": "link", "reference": "tasks:Task.assignees",
                "from": d, "to": AUTHOR }));
        }
        ok(w.order_as(GUARD, json!(ops)));
        assert!(w.obj(&d).unwrap().carries("tasks:Open"), "{role:?}");
        // the author holds no right on the task or the marker: the carrier takes them off first
        ok(w.call(AUTHOR, "discardDraft", json!({ "template": t })));
        assert!(w.obj(&d).is_none(), "{role:?}");
    }
}

#[test]
fn discard_draft_leaves_a_task_of_another_module_and_is_refused() {
    let s = world(&Catalog::load());
    let w = &s.w;
    let t = new_series(w, "Theirs");
    let d = id(
        &ok(w.call(
            AUTHOR,
            "draft",
            json!({ "template": t, "engine": "typst", "output": "pdf" }),
        )),
        "edition",
    );
    ok(w.order_as(
        GUARD,
        json!([
            { "op": "attach", "id": d, "type": "x:Tag", "values": {} },
            { "op": "attach", "id": d, "type": crate::TASK,
                "values": { "subject": "Theirs", "status": "open", "role": "x:owner" } }
        ]),
    ));
    let before = w.obj(&d).unwrap().version;
    err(w.call(AUTHOR, "discardDraft", json!({ "template": t })));
    let o = w.obj(&d).expect("the draft stays");
    assert!(o.carries(crate::TASK) && o.carries("tasks:Open"));
    assert_eq!(o.version, before, "nothing written");
}

#[test]
fn a_letterhead_series_is_made_drafted_and_published_like_any_other() {
    let s = world(&Catalog::load());
    let w = &s.w;
    let r = ok(w.order_as(
        AUTHOR,
        json!([{ "op": "create", "ref": "t", "room": w.room("tpl"),
            "types": { TEMPLATE: { "name": "Letterhead", "kind": "letterhead" } } }]),
    ));
    let t = id(&r, "t");
    let d = id(
        &ok(w.call(
            AUTHOR,
            "draft",
            json!({ "template": t, "engine": "typst", "output": "pdf" }),
        )),
        "edition",
    );
    upload(w, &d);
    let r = ok(w.call(AUTHOR, "publish", json!({ "template": t })));
    assert_eq!(r["number"], 1);
    assert_eq!(current(w, &t), vec![d.clone()]);
    assert_eq!(w.obj(&t).unwrap().parts[TEMPLATE]["kind"], "letterhead");
    // a kind the type does not know is refused by the kernel
    let e = err(w.order_as(
        AUTHOR,
        json!([{ "op": "create", "ref": "x", "room": w.room("tpl"),
            "types": { TEMPLATE: { "name": "Unknown", "kind": "poster" } } }]),
    ));
    assert_eq!(eid(&e), "value.invalid");
    assert!(
        e["params"]["allowed"]
            .as_str()
            .unwrap()
            .contains("letterhead"),
        "{e}"
    );
}

#[test]
fn a_published_edition_is_not_hidden_so_its_series_is_kept() {
    // a hidden edition is in no list the carrier reads (the ends of its series among them): the
    // series guard would not see it, so a published edition or a proof is not hidden
    let s = world(&Catalog::load());
    let w = &s.w;
    w.account("H");
    w.assign("H", "test:hider", None);
    let e = err(w.order_as("H", json!([{ "op": "hide", "id": s.e }])));
    assert_eq!(eid(&e), "tpl.edition_frozen");
    assert!(!w.obj(&s.e).unwrap().hidden);
    // the series is then kept as before
    let e = err(w.order_as(AUTHOR, json!([{ "op": "delete", "id": s.t }])));
    assert_eq!(eid(&e), "tpl.series_published");
    // a draft may be hidden
    let d = id(&draft(w, &s.t), "edition");
    ok(w.order_as("H", json!([{ "op": "hide", "id": d }])));
    assert!(w.obj(&d).unwrap().hidden);
    // a hidden series is not there for the carrier: its delete is refused
    ok(w.order_as("H", json!([{ "op": "hide", "id": s.t }])));
    w.assign(AUTHOR, "test:hider", None);
    let e = err(w.order_as(AUTHOR, json!([{ "op": "delete", "id": s.t }])));
    assert_eq!(eid(&e), "object.not_found", "{e}");
    assert!(w.obj(&s.t).is_some() && w.obj(&s.e).is_some());
}

#[test]
fn a_hidden_edition_is_in_no_list_of_the_carrier() {
    // what the hook above prevents: hidden past it, the series guard does not see the edition
    let s = world(&Catalog::load());
    let w = &s.w;
    w.hide(&s.e);
    let v = ok(w.handle(SYSTEM).get(&s.t));
    assert!(v["references"]["editions"].is_null(), "{v}");
    ok(w.order_as(AUTHOR, json!([{ "op": "delete", "id": s.t }])));
    assert!(w.obj(&s.t).is_none() && w.obj(&s.e).is_some());
}

#[test]
fn a_series_with_a_published_edition_is_deleted_by_nobody_but_the_carrier() {
    // a frozen edition no longer holds the series it needs (kernel 0.13.0-alpha.2): the module's
    // hook keeps the series
    let s = world(&Catalog::load());
    let w = &s.w;
    let e = err(w.order_as(AUTHOR, json!([{ "op": "delete", "id": s.t }])));
    assert_eq!(eid(&e), "tpl.series_published");
    assert_eq!(e["status"], 409);
    assert_eq!(e["params"]["edition"], json!(s.e));
    assert!(w.obj(&s.t).is_some());
    // inside an explicit transaction as well
    let h = w.handle(AUTHOR);
    let e = err(w.operation_as(AUTHOR, || {
        let tx = ok(h.begin_transaction(&json!({})))["id"]
            .as_str()
            .unwrap()
            .to_string();
        h.order(&json!({ "ops": [{ "op": "delete", "id": s.t }], "transaction": tx }))
    }));
    assert_eq!(eid(&e), "tpl.series_published");
    // a series without editions goes; one with a draft only is held by its draft (the draft
    // needs its series)
    let empty = new_series(w, "Empty");
    ok(w.order_as(AUTHOR, json!([{ "op": "delete", "id": empty }])));
    assert!(w.obj(&empty).is_none());
    let drafted = new_series(w, "Drafted");
    let d = id(
        &ok(w.call(
            AUTHOR,
            "draft",
            json!({ "template": drafted, "engine": "typst", "output": "pdf" }),
        )),
        "edition",
    );
    let e = err(w.order_as(AUTHOR, json!([{ "op": "delete", "id": drafted }])));
    assert_eq!(eid(&e), "object.referenced", "{e}");
    assert_eq!(e["params"]["blockers"][0]["object"], json!(d), "{e}");
    assert_eq!(e["params"]["blockers"][0]["field"], "template", "{e}");
    assert!(w.obj(&d).is_some());
    // nor whoever holds every right: the hook decides, not the rights
    let (t2, e2) = series(w, &w.room("tpl"), "Second");
    w.account("E");
    w.assign("E", "test:everything", None);
    let e = err(w.order_as("E", json!([{ "op": "delete", "id": t2 }])));
    assert_eq!(eid(&e), "tpl.series_published");
    assert!(w.obj(&t2).is_some() && w.obj(&e2).is_some());
    // the hook lets the carrier pass: its profile holds no delete on a series, the kernel's rights
    // refuse; given the right, the series goes and its published edition stays
    let e = err(w.order_as(SYSTEM, json!([{ "op": "delete", "id": t2 }])));
    assert_eq!(eid(&e), "rights.denied");
    w.assign(SYSTEM, "test:everything", None);
    ok(w.order_as(SYSTEM, json!([{ "op": "delete", "id": t2 }])));
    assert!(w.obj(&t2).is_none());
    assert!(w.obj(&e2).is_some());
}

#[test]
fn drafts_are_checked_published_retired_and_revived() {
    lifecycle(&Catalog::load());
}
#[test]
fn proofs_and_copies_as_a_new_series() {
    proofs(&Catalog::load());
}
#[test]
fn hooks_hold_editions_and_series_to_the_rules() {
    checks(&Catalog::load());
}
#[test]
fn documents_made_past_the_module_are_held_to_the_same_rules() {
    renderings(&Catalog::load());
}
#[test]
fn assets_are_parts_of_their_edition() {
    parts(&Catalog::load());
}

#[test]
fn the_names_of_fields_of_earlier_versions_stay_in_one_place() {
    // the field names of 0.4 appear only where the stock is read and brought over
    let sources: &[(&str, &str)] = &[
        ("lib.rs", include_str!("../lib.rs")),
        ("blocked.rs", include_str!("../blocked.rs")),
        ("data.rs", include_str!("../data.rs")),
        ("drone.rs", include_str!("../drone.rs")),
        ("edition.rs", include_str!("../edition.rs")),
        ("hooks.rs", include_str!("../hooks.rs")),
        ("manage.rs", include_str!("../manage.rs")),
        ("parts.rs", include_str!("../parts.rs")),
        ("request.rs", include_str!("../request.rs")),
        ("rooms.rs", include_str!("../rooms.rs")),
        ("run.rs", include_str!("../run.rs")),
        ("series.rs", include_str!("../series.rs")),
        ("tx.rs", include_str!("../tx.rs")),
        ("view.rs", include_str!("../view.rs")),
    ];
    let exempt = ["legacy.rs", "upgrade.rs", "tests.rs"];
    // every source file is either checked or exempt: a new file without an entry fails here
    let listed: Vec<&str> = sources.iter().map(|(n, _)| *n).chain(exempt).collect();
    for f in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/src")).unwrap() {
        let name = f.unwrap().file_name().into_string().unwrap();
        if name.ends_with(".rs") {
            assert!(listed.contains(&name.as_str()), "{name} is not in the list");
        }
    }
    for (name, text) in sources {
        for field in [
            "\"templateHash\"",
            "\"renderingError\"",
            "\"renderedDocuments\"",
        ] {
            assert!(!text.contains(field), "{name} names {field}");
        }
    }
}
