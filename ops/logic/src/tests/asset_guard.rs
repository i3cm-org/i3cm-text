//! A series, an edition, a run or a document is never an asset (`guardAsset`, and the end of the
//! order in `checkEdition` and `checkTemplate`). An asset is a part of the edition (or series of
//! 0.4) its ends `edition` and `template` name, and the kernel deletes the parts of a whole with
//! it without running their hooks: a series or a run made an asset of an author's own draft would
//! go with that draft, past `guardTemplateDelete` and `guardRunDelete`.

use serde_json::{Value, json};

use super::catalog::Catalog;
use super::rooms::{Setup, err, ok};
use super::spec::{AUTHOR, eid, world};
use super::world::{SYSTEM, World};
use crate::{ASSET, CONFIG, DOCUMENT, EDITION, GENERATED, RENDERING, RUN, TEMPLATE};

/// An account that holds every right: the hooks decide, not the rights.
const EVERYONE: &str = "E";

fn setup() -> Setup {
    let s = world(&Catalog::load());
    s.w.account(EVERYONE);
    s.w.assign(EVERYONE, "test:everything", None);
    s
}

/// The author's own draft of the series (which has a published edition 1).
fn own_draft(w: &World, series: &str) -> String {
    ok(w.call(AUTHOR, "draft", json!({ "template": series })))["edition"]
        .as_str()
        .expect("a draft")
        .to_string()
}

/// An empty series of the author's own in the room `tpl`.
fn own_series(w: &World) -> String {
    let r = ok(w.order_as(
        AUTHOR,
        json!([{ "op": "create", "ref": "t", "room": w.room("tpl"),
            "types": { TEMPLATE: { "name": "Own", "kind": "letter" } } }]),
    ));
    r["t"].as_str().expect("a series").to_string()
}

fn attach_asset(id: &str) -> Value {
    json!({ "op": "attach", "id": id, "type": ASSET, "values": { "name": "logo.png" } })
}

fn link_to(from: &str, end: &str, to: &str) -> Value {
    json!({ "op": "link", "reference": format!("{ASSET}.{end}"), "from": from, "to": to })
}

fn delete(id: &str) -> Value {
    json!({ "op": "delete", "id": id })
}

fn refused(r: Result<Value, String>, object: &str) {
    let e = err(r);
    assert_eq!(eid(&e), "tpl.asset_protected", "{e}");
    assert_eq!(e["status"], 409, "{e}");
    assert_eq!(e["params"]["object"], json!(object), "{e}");
}

/// A run of the carrier over the two documents of the setup, started by `N` in the room `docs`.
fn run(s: &Setup) -> String {
    s.w.assign("N", "tpl:runner", Some(&s.docs));
    let r = ok(s.w.call(
        "N",
        "startRun",
        json!({ "template": s.t, "room": s.docs, "type": DOCUMENT, "where": "batch = 'b'" }),
    ));
    r["run"].as_str().expect("a run").to_string()
}

#[test]
fn without_the_guard_a_series_goes_with_the_draft_it_was_made_an_asset_of() {
    // what the guards close, shown on the test host: the series goes with the draft, past
    // guardTemplateDelete, and its published edition is left without it
    let s = setup();
    let w = &s.w;
    for op in [
        "guardAsset",
        "checkAsset",
        "checkTemplate",
        "guardEditionDelete",
    ] {
        w.hook_on(op, false);
    }
    let d = own_draft(w, &s.t);
    ok(w.order_as(
        AUTHOR,
        json!([attach_asset(&s.t), link_to(&s.t, "edition", &d), delete(&d)]),
    ));
    assert!(w.obj(&s.t).is_none(), "the series went with the draft");
    assert!(w.obj(&s.e).is_some(), "the published edition stays");
}

#[test]
fn a_series_with_a_published_edition_is_never_made_an_asset() {
    let s = setup();
    let w = &s.w;
    let d = own_draft(w, &s.t);
    // separate orders: the first step is refused
    refused(w.order_as(AUTHOR, json!([attach_asset(&s.t)])), &s.t);
    // one order: attach, link and delete
    refused(
        w.order_as(
            AUTHOR,
            json!([attach_asset(&s.t), link_to(&s.t, "edition", &d), delete(&d)]),
        ),
        &s.t,
    );
    // nor through the end of 0.4 to a series of the author's own, by an account with every right
    let own = own_series(w);
    refused(
        w.order_as(
            EVERYONE,
            json!([
                attach_asset(&s.t),
                link_to(&s.t, "template", &own),
                delete(&own)
            ]),
        ),
        &s.t,
    );
    assert!(w.obj(&own).is_some());
    let o = w.obj(&s.t).expect("the series stays");
    assert!(!o.carries(ASSET));
    assert!(w.obj(&d).is_some());
    // nor a published edition or the author's draft
    refused(w.order_as(AUTHOR, json!([attach_asset(&s.e)])), &s.e);
    refused(w.order_as(AUTHOR, json!([attach_asset(&d)])), &d);
    // the delete the guard of the series decides stays refused
    let e = err(w.order_as(AUTHOR, json!([delete(&s.t)])));
    assert_eq!(eid(&e), "tpl.series_published");
}

#[test]
fn a_run_is_never_made_an_asset() {
    let s = setup();
    let w = &s.w;
    let r = run(&s);
    let d = own_draft(w, &s.t);
    refused(w.order_as(EVERYONE, json!([attach_asset(&r)])), &r);
    refused(
        w.order_as(
            EVERYONE,
            json!([attach_asset(&r), link_to(&r, "edition", &d), delete(&d)]),
        ),
        &r,
    );
    let o = w.obj(&r).expect("the run stays");
    assert!(o.carries(RUN) && !o.carries(ASSET));
    // a document waiting for its rendering is no asset either
    let doc = w.object(
        &[
            (DOCUMENT, json!({ "title": "Waiting" })),
            (RENDERING, json!({ "status": "pending", "proof": false })),
        ],
        &[&s.docs],
    );
    refused(w.order_as(EVERYONE, json!([attach_asset(&doc)])), &doc);
}

#[test]
fn an_asset_never_becomes_a_series_or_an_edition() {
    let s = setup();
    let w = &s.w;
    let d = own_draft(w, &s.t);
    let r = ok(w.order_as(
        AUTHOR,
        json!([
            { "op": "create", "ref": "a", "room": w.room("tpl"), "types": { ASSET: { "name": "x.png" } } },
            link_to("a", "edition", &d)
        ]),
    ));
    let a = r["a"].as_str().unwrap().to_string();
    refused(
        w.order_as(
            AUTHOR,
            json!([{ "op": "attach", "id": a, "type": TEMPLATE,
                "values": { "name": "Hidden", "kind": "letter" } }]),
        ),
        &a,
    );
    refused(
        w.order_as(
            AUTHOR,
            json!([{ "op": "attach", "id": a, "type": EDITION,
                "values": { "engine": "typst", "output": "pdf" } }]),
        ),
        &a,
    );
    // created with both at once: no attach hook runs, the end of the order refuses it
    let e = err(w.order_as(
        AUTHOR,
        json!([{ "op": "create", "ref": "x", "room": w.room("tpl"), "types": {
            TEMPLATE: { "name": "Both", "kind": "letter" }, ASSET: { "name": "y.png" } } }]),
    ));
    assert_eq!(eid(&e), "tpl.asset_protected", "{e}");
}

#[test]
fn an_object_that_is_both_already_is_linked_to_no_edition() {
    // a series that carries tpl:Asset from before the guard: its ends edition and template are
    // not linked past the carrier
    let s = setup();
    let w = &s.w;
    let d = own_draft(w, &s.t);
    w.attach_raw(&s.t, ASSET);
    w.set_attr(&s.t, ASSET, "name", json!("logo.png"));
    refused(
        w.order_as(AUTHOR, json!([link_to(&s.t, "edition", &d), delete(&d)])),
        &s.t,
    );
    let own = own_series(w);
    refused(
        w.order_as(
            EVERYONE,
            json!([link_to(&s.t, "template", &own), delete(&own)]),
        ),
        &s.t,
    );
    let o = w.obj(&s.t).expect("the series stays");
    assert!(o.ends("edition").is_empty() && o.ends("template").is_empty());
}

#[test]
fn assets_of_a_draft_and_the_carrier_keep_working() {
    let s = setup();
    let w = &s.w;
    let d = own_draft(w, &s.t);
    // an author's new asset, linked to the draft in the same order and in a later one
    let r = ok(w.order_as(
        AUTHOR,
        json!([
            { "op": "create", "ref": "a", "room": w.room("tpl"), "types": { ASSET: { "name": "a.png" } } },
            link_to("a", "edition", &d)
        ]),
    ));
    let a = r["a"].as_str().unwrap().to_string();
    let r = ok(w.order_as(
        AUTHOR,
        json!([{ "op": "create", "ref": "b", "room": w.room("tpl"), "types": { ASSET: { "name": "b.png" } } }]),
    ));
    let b = r["b"].as_str().unwrap().to_string();
    ok(w.order_as(AUTHOR, json!([link_to(&b, "edition", &d)])));
    assert_eq!(w.obj(&a).unwrap().ends("edition"), vec![d.clone()]);
    // a copy as a new series takes the assets of the edition along (the carrier's clone)
    let r = ok(w.call(
        AUTHOR,
        "cloneAsNew",
        json!({ "edition": s.e, "name": "Letter copy" }),
    ));
    let e2 = r["edition"].as_str().unwrap().to_string();
    let copied = w
        .snapshot_ids()
        .1
        .into_iter()
        .filter(|id| {
            w.obj(id)
                .is_some_and(|o| o.carries(ASSET) && o.ends("edition") == vec![e2.clone()])
        })
        .count();
    assert_eq!(copied, 1);
    // the draft goes with its assets, the series stays
    ok(w.order_as(AUTHOR, json!([delete(&d)])));
    assert!(w.obj(&a).is_none() && w.obj(&b).is_none());
    assert!(w.obj(&s.t).is_some());
    // the module's carrier is not held by the guard (its rights decide)
    w.assign(SYSTEM, "test:everything", None);
    ok(w.order_as(SYSTEM, json!([attach_asset(&s.t)])));
    assert!(w.obj(&s.t).unwrap().carries(ASSET));
}

/// Makes `object` an asset of `whole` at `end` past every hook, as one made before the guard.
fn made_asset_before(w: &World, object: &str, end: &str, whole: &str) {
    w.attach_raw(object, ASSET);
    w.set_attr(object, ASSET, "name", json!("old.png"));
    w.link(object, &format!("{ASSET}.{end}"), whole);
    w.set_whole(object, whole);
}

fn refused_along(r: Result<Value, String>, object: &str, whole: &str) {
    let e = err(r);
    assert_eq!(eid(&e), "tpl.asset_protected", "{e}");
    assert_eq!(e["params"]["object"], json!(object), "{e}");
    assert_eq!(e["params"]["whole"], json!(whole), "{e}");
}

#[test]
fn a_draft_with_a_run_among_its_assets_is_deleted_by_nobody() {
    // made an asset before the guard and linked already: deleting the draft would take it along
    let s = setup();
    let w = &s.w;
    let r = run(&s);
    let d = own_draft(w, &s.t);
    made_asset_before(w, &r, "edition", &d);
    refused_along(w.order_as(AUTHOR, json!([delete(&d)])), &r, &d);
    // discardDraft, which deletes as the carrier, refuses as well
    refused_along(
        w.call(AUTHOR, "discardDraft", json!({ "template": s.t })),
        &r,
        &d,
    );
    // nor does the carrier take it along with every right
    w.assign(SYSTEM, "test:everything", None);
    refused_along(w.order_as(SYSTEM, json!([delete(&d)])), &r, &d);
    assert!(w.obj(&r).is_some() && w.obj(&d).is_some());
}

#[test]
fn a_draft_with_a_series_among_its_assets_is_deleted_by_nobody() {
    let s = setup();
    let w = &s.w;
    let d = own_draft(w, &s.t);
    let own = own_series(w);
    made_asset_before(w, &own, "edition", &d);
    refused_along(w.order_as(AUTHOR, json!([delete(&d)])), &own, &d);
    refused_along(
        w.call(AUTHOR, "discardDraft", json!({ "template": s.t })),
        &own,
        &d,
    );
    assert!(w.obj(&own).is_some() && w.obj(&d).is_some());
}

#[test]
fn a_series_with_a_run_among_its_assets_of_0_4_is_deleted_by_nobody() {
    let s = setup();
    let w = &s.w;
    let r = run(&s);
    let own = own_series(w);
    made_asset_before(w, &r, "template", &own);
    refused_along(w.order_as(AUTHOR, json!([delete(&own)])), &r, &own);
    assert!(w.obj(&r).is_some() && w.obj(&own).is_some());
}

#[test]
fn a_document_waiting_for_its_rendering_is_not_created_as_an_asset() {
    let s = setup();
    let w = &s.w;
    // checkRendering refuses it on its own, without the transaction hook of the asset
    w.hook_on("checkAsset", false);
    let e = err(w.order_as(
        EVERYONE,
        json!([
            { "op": "create", "ref": "d", "room": s.docs, "types": {
                DOCUMENT: { "title": "x" },
                RENDERING: { "worker": "templates", "requestedAt": "2026-12-07T10:00:00Z" },
                ASSET: { "name": "x.png" } } },
            { "op": "link", "reference": "tpl:Rendering.template", "from": "d", "to": s.t },
            { "op": "link", "reference": "tpl:Rendering.edition", "from": "d", "to": s.e },
            { "op": "link", "reference": "tpl:Rendering.requestedBy", "from": "d", "to": EVERYONE },
            { "op": "text", "id": "d", "textType": crate::TEXT_DATA, "content": "{\"number\":\"1\"}" }
        ]),
    ));
    assert_eq!(eid(&e), "tpl.asset_protected", "{e}");
}

#[test]
fn the_configuration_of_the_module_is_never_an_asset() {
    let s = setup();
    let w = &s.w;
    let tpl = w.room("tpl");
    // created with both at once: the transaction hook of the asset refuses it
    let e = err(w.order_as(
        EVERYONE,
        json!([{ "op": "create", "ref": "c", "room": tpl, "types": {
            CONFIG: { "dataOperations": [] }, ASSET: { "name": "c.png" } } }]),
    ));
    assert_eq!(eid(&e), "tpl.asset_protected", "{e}");
    let cfg = w.object(&[(CONFIG, json!({ "dataOperations": [] }))], &[&tpl]);
    // an account that reads it and may create assets in its room
    refused(w.order_as(EVERYONE, json!([attach_asset(&cfg)])), &cfg);
    assert!(!w.obj(&cfg).unwrap().carries(ASSET));
    // a made document neither
    let made = w.object(
        &[
            (DOCUMENT, json!({ "title": "Made" })),
            (GENERATED, json!({ "engine": "typst" })),
        ],
        &[&s.docs],
    );
    refused(w.order_as(EVERYONE, json!([attach_asset(&made)])), &made);
}

#[test]
fn a_type_attached_to_an_asset_is_judged_on_the_types_the_object_ends_up_with() {
    // an asset that carries a protected type from before: attaching any further type is refused
    let s = setup();
    let w = &s.w;
    let own = own_series(w);
    w.attach_raw(&own, ASSET);
    w.set_attr(&own, ASSET, "name", json!("old.png"));
    refused(
        w.order_as(
            EVERYONE,
            json!([{ "op": "attach", "id": own, "type": crate::TASK,
                "values": { "subject": "look", "role": "tpl:steward" } }]),
        ),
        &own,
    );
}
