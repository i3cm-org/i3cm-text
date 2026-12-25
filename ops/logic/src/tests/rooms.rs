//! Rights through rooms, request rooms and target rooms, against the stateful test host `World`
//! with the rights of the catalog. Unless a case says otherwise, an account has `tpl:user`,
//! `dms:clerk` and `tpl:issuer` (at the root) and reads no room objects; "reads rooms" adds
//! `test:roomReader`.
//!
//! The case names (R01 and on) are local to this file; they only name the cases.

use serde_json::{Value, json};

use super::catalog::Catalog;
use super::world::{ROOT, World};
use crate::view::rooms;
use crate::{ASSET, DOCUMENT, EDITION, Host, RENDERING, TEMPLATE};

pub(super) const KEEPER: &str = "tpl:keeper";

pub(super) fn ok(r: Result<Value, String>) -> Value {
    r.unwrap_or_else(|e| panic!("unexpected error: {e}"))
}

pub(super) fn err(r: Result<Value, String>) -> Value {
    serde_json::from_str(&r.expect_err("an error")).expect("a JSON error")
}

pub(super) struct Setup {
    pub w: World,
    /// a series in the room `tpl` with a published edition in force
    pub t: String,
    /// its edition 1 (frozen, numbered, `current`)
    pub e: String,
    pub asset: String,
    /// a room for documents below `root`
    pub docs: String,
    pub doc: String,
    pub doc2: String,
}

pub(super) fn user(w: &World, id: &str) {
    w.account(id);
    w.assign(id, "tpl:user", Some(&w.room("tpl")));
    w.assign(id, "dms:clerk", None);
    // its right names no room: it acts where the tenant assigns it
    w.assign(id, "tpl:issuer", Some(ROOT));
}

/// An edition of `series` in `room` with the technique given, not frozen; with `number` frozen
/// and numbered.
pub(super) fn edition(
    w: &World,
    series: &str,
    room: &str,
    technique: Value,
    number: Option<i64>,
) -> String {
    let mut values = technique;
    if let Some(n) = number {
        values["number"] = json!(n);
    }
    let e = w.object(&[(EDITION, values)], &[room]);
    w.link(&e, "tpl:Edition.template", series);
    w.set_content(
        &e,
        json!({ "mediaType": "text/x-typst", "filename": "letter.typ", "sha256": format!("sha-{e}") }),
    );
    if number.is_some() {
        w.freeze(&e);
    }
    e
}

/// An asset of an edition.
pub(super) fn asset_of(w: &World, edition: &str, name: &str) -> String {
    let a = w.object(&[(ASSET, json!({ "name": name }))], &[]);
    w.link(&a, "tpl:Asset.edition", edition);
    w.set_whole(&a, edition);
    w.set_content(
        &a,
        json!({ "mediaType": "image/png", "filename": name, "sha256": format!("sha-{a}") }),
    );
    if w.obj(edition).unwrap().frozen {
        w.freeze(&a);
    }
    a
}

/// A series in `room` with a published edition 1 in force: `(series, edition)`.
pub(super) fn series(w: &World, room: &str, name: &str) -> (String, String) {
    let t = w.object(
        &[(TEMPLATE, json!({ "name": name, "kind": "letter" }))],
        &[room],
    );
    let e = edition(
        w,
        &t,
        room,
        json!({ "engine": "typst", "output": "pdf", "titlePattern": format!("{name} {{number}}") }),
        Some(1),
    );
    w.link(&t, "tpl:Template.current", &e);
    (t, e)
}

pub(super) fn setup(cat: &Catalog) -> Setup {
    let w = World::with_catalog(cat.clone());
    let tpl = w.room("tpl");
    let (t, e) = series(&w, &tpl, "Letter");
    let asset = w.object(&[(ASSET, json!({ "name": "logo.png" }))], &[]);
    w.link(&asset, "tpl:Asset.edition", &e);
    w.set_whole(&asset, &e);
    w.freeze(&asset);
    let docs = w.add_room("docs", ROOT);
    let doc = w.object(
        &[(
            DOCUMENT,
            json!({ "title": "A", "number": "1", "batch": "b" }),
        )],
        &[&docs],
    );
    let doc2 = w.object(
        &[(
            DOCUMENT,
            json!({ "title": "B", "number": "2", "batch": "b" }),
        )],
        &[&docs],
    );
    user(&w, "N");
    user(&w, "M");
    // a module administrator
    w.account("A");
    w.assign("A", "tpl:admin", None);
    Setup {
        w,
        t,
        e,
        asset,
        docs,
        doc,
        doc2,
    }
}

pub(super) fn request(s: &Setup, who: &str, object: &str) -> Result<Value, String> {
    s.w.call(who, "request", json!({ "template": s.t, "object": object }))
}

/// The document a request answered.
pub(super) fn document(r: &Value) -> String {
    r["document"].as_str().expect("a document").to_string()
}

pub(super) fn the_room(w: &World, account: &str) -> String {
    let rooms = w.rooms_named(account);
    assert_eq!(rooms.len(), 1, "one request room for {account}");
    assert_eq!(
        rooms[0].parent.as_deref(),
        Some(w.room("tpl/requests").as_str())
    );
    rooms[0].id.clone()
}

/// The index of the keeper row with these arts on this first type.
pub(super) fn keeper_row(cat: &Catalog, art: &[&str], type_: &str) -> usize {
    cat.profile(KEEPER)
        .unwrap()
        .rights
        .iter()
        .position(|r| r.art == art && r.types.first().map(String::as_str) == Some(type_))
        .unwrap_or_else(|| panic!("no keeper row {art:?} on {type_}"))
}

// ----- cases as functions of the catalog (the keeper test runs them against copies) -----

/// Every room an ambiguity names is one the caller reads.
fn names_only_readable(w: &World, who: &str, e: &Value) {
    for r in e["params"]["rooms"].as_array().unwrap() {
        assert!(w.handle(who).may(r.as_str().unwrap(), "read").unwrap());
    }
}

/// The rooms an error names, as a set.
fn room_set(e: &Value) -> std::collections::BTreeSet<String> {
    e["params"]["rooms"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r.as_str().unwrap().to_string())
        .collect()
}

fn rooms_of(w: &World, r: &Value) -> Vec<String> {
    w.obj(&document(r)).unwrap().rooms
}

/// R04: the target room in three steps.
pub(super) fn r04(cat: &Catalog) {
    let s = setup(cat);
    let w = &s.w;
    let other = w.add_room("other", ROOT);
    let both = w.object(
        &[(
            DOCUMENT,
            json!({ "title": "C", "number": "3", "batch": "f" }),
        )],
        &[&s.docs, &other],
    );
    // R reads rooms and may file documents only in `docs`
    w.account("R");
    w.assign("R", "tpl:user", Some(&w.room("tpl")));
    w.assign("R", "dms:reader", None);
    w.assign("R", "test:roomReader", None);
    w.assign("R", "dms:clerk", Some(&s.docs));
    w.assign("R", "tpl:issuer", Some(&s.docs));
    // R2 reads rooms and may file everywhere
    user(w, "R2");
    w.assign("R2", "test:roomReader", None);

    // (a) one room, a caller who reads no rooms: that room
    let r = ok(request(&s, "N", &s.doc));
    assert_eq!(rooms_of(w, &r), vec![s.docs.clone()]);
    // red probe: a choice from the caller's own view finds no room at all
    assert!(rooms(&w.handle("N").get(&s.doc).unwrap()).is_empty());
    // (b) two rooms, may file in one
    let r = ok(request(&s, "R", &both));
    assert_eq!(rooms_of(w, &r), vec![s.docs.clone()]);
    // (c) two rooms, may file in both
    let e = err(request(&s, "R2", &both));
    assert_eq!(e["error_id"], "tpl.target_ambiguous");
    assert_eq!(e["status"], 422);
    assert_eq!(e["params"]["count"], 2);
    assert_eq!(
        room_set(&e),
        room_set(&json!({ "params": { "rooms": [s.docs, other] } }))
    );
    names_only_readable(w, "R2", &e);
    // (d) a series as first object: it lies in the room tpl only
    w.account("AU");
    w.assign("AU", "tpl:author", None);
    w.assign("AU", "dms:clerk", None);
    w.assign("AU", "tpl:issuer", Some(ROOT));
    w.assign("AU", "test:roomReader", None);
    let r = ok(request(&s, "AU", &s.t));
    assert_eq!(rooms_of(w, &r), vec![w.room("tpl")]);
    // (e) no object: the room tpl, without a right on the room object
    for who in ["R2", "N"] {
        let r = ok(w.call(who, "request", json!({ "template": s.t })));
        assert_eq!(rooms_of(w, &r), vec![w.room("tpl")]);
        assert!(w.obj(&document(&r)).unwrap().ends("concerns").is_empty());
    }
    // a caller who may not file in tpl
    w.account("U");
    w.assign("U", "tpl:user", Some(&w.room("tpl")));
    assert_eq!(
        err(w.call("U", "request", json!({ "template": s.t })))["error_id"],
        "tpl.no_target_rights"
    );
    user(w, "P");
    w.account("H");
    w.assign("H", "tpl:user", Some(&w.room("tpl")));
    w.assign("H", "dms:reader", None);
    let secret = w.object(&[("x:Secret", json!({}))], &[&s.docs]);
    let before = w.snapshot_ids();
    // (g) two rooms, a caller who reads no rooms
    let e = err(request(&s, "P", &both));
    assert_eq!(e["error_id"], "tpl.target_ambiguous");
    assert_eq!(e["params"]["rooms"], json!([]));
    assert_eq!(e["params"]["count"], 0);
    // (h) readable, no right to file anywhere
    assert_eq!(
        err(request(&s, "H", &s.doc))["error_id"],
        "tpl.no_target_rights"
    );
    // (i) not readable
    assert_eq!(err(request(&s, "P", &secret))["error_id"], "tpl.not_found");
    assert_eq!(w.snapshot_ids(), before, "nothing written");
}

/// R05: a missing module room.
pub(super) fn r05(cat: &Catalog) {
    // a request needs no request room
    let s = setup(cat);
    s.w.forget_module_room("tpl/requests");
    ok(request(&s, "N", &s.doc));
    // a request without an object needs the room tpl
    let s = setup(cat);
    s.w.forget_module_room("tpl");
    let e = err(s.w.call("N", "request", json!({ "template": s.t })));
    assert_eq!(e["error_id"], "tpl.no_module_room");
    assert_eq!(e["params"]["room"], "tpl");
}

#[test]
fn r04_target_room_in_three_steps() {
    r04(&Catalog::load());
}
#[test]
fn r05_a_missing_module_room() {
    r05(&Catalog::load());
}
#[test]
fn visibility_of_rooms() {
    // World::new reads TPL_CATALOG itself
    let _ = World::new();
    let s = setup(&Catalog::load());
    let n = s.w.handle("N");
    let v = n.get(&s.doc).unwrap();
    assert_eq!(v["rooms"], json!([]));
    assert!(v["room"].is_null());
    // `may` on a room answers `create@` without a right on the room object
    assert!(n.may(&s.docs, "create@dms:Document").unwrap());
    assert!(!n.may(&s.docs, "read").unwrap());
    ok(s.w.order_as("N", json!([{ "op": "create", "ref": "d", "room": s.docs, "types": { DOCUMENT: { "title": "new" } } }])));
}

/// No object of a type of this module has two ends of the same name: one its type holds and one
/// as the target of a reference that may point at it (a reference to `AnyObject` reaches every
/// object). The kernel refuses such a catalog from 0.12.9 on.
#[test]
fn no_end_name_twice() {
    let cat = Catalog::load();
    for t in cat.types.iter().filter(|t| t.name.starts_with("tpl:")) {
        let chain = cat.chain(&t.name);
        for (_, holder, end) in &cat.references {
            if !chain.contains(holder) {
                continue;
            }
            let clash: Vec<&String> = cat
                .targets
                .iter()
                .filter(|(_, tt, e)| e == end && (tt == "*" || chain.contains(tt)))
                .map(|(n, _, _)| n)
                .collect();
            assert!(
                clash.is_empty(),
                "{} holds the end {end}, which {clash:?} also name at it",
                t.name
            );
        }
    }
}

#[test]
fn the_catalog_has_no_conditions() {
    let cat = Catalog::load();
    assert_eq!(cat.module, "tpl");
    // the module version in i3cm/module.ts and the crate version move together
    assert_eq!(cat.version, env!("CARGO_PKG_VERSION"));
    assert_eq!(cat.rooms, vec!["tpl", "tpl/requests"]);
    // no hook of the phase `commit`, no guard of `freeze`: a waiting document is `@noFreeze`
    for h in &cat.hooks {
        assert_ne!(h.phase, "commit", "{}", h.op);
        assert_ne!(h.op, "guardFreeze");
    }
    assert!(cat.no_freeze(RENDERING));
    for p in cat.profiles.iter().filter(|p| p.name.starts_with("tpl:")) {
        for r in &p.rights {
            assert!(r.when.is_none(), "{} has a condition", p.name);
            assert_eq!(r.sign, "+", "{} has a denying row", p.name);
            // a row names no room, or one of the module's rooms
            assert!(
                r.room.is_empty() || r.room == "root" || cat.rooms.contains(&r.room),
                "{} names the room {}",
                p.name,
                r.room
            );
        }
    }
}

#[test]
fn refusals_at_a_room_the_caller_cannot_read() {
    // as the kernel since 0.13.0-alpha.2: a refusal at a room the caller cannot read is
    // `room.unknown`, a room it cannot read is not there for it
    let s = setup(&Catalog::load());
    let w = &s.w;
    let create = json!([{ "op": "create", "room": s.docs,
        "types": { DOCUMENT: { "title": "Letter" } } }]);
    w.account("Z");
    assert_eq!(
        err(w.order_as("Z", create.clone()))["error_id"],
        "room.unknown"
    );
    assert_eq!(
        err(w.order_as("Z", json!([{ "op": "delete", "id": s.docs }])))["error_id"],
        "object.not_found"
    );
    // who reads the room learns that the right is missing
    w.account("ZR");
    w.assign("ZR", "test:roomReader", None);
    assert_eq!(err(w.order_as("ZR", create))["error_id"], "rights.denied");
}
