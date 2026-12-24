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
use crate::{ASSET, DOCUMENT, EDITION, Host, RENDERING, RUN, TEMPLATE};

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

/// A run over the objects with `batch = '<batch>'`.
pub(super) fn run(s: &Setup, who: &str, batch: &str) -> Result<Value, String> {
    s.w.call(
        who,
        "startRun",
        json!({ "template": s.t, "type": DOCUMENT, "where": format!("batch = '{batch}'") }),
    )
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

pub(super) fn requester_count(w: &World, account: &str) -> usize {
    w.assignments(account)
        .iter()
        .filter(|(p, _, _)| p == "tpl:requester")
        .count()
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

/// R01: a request makes no room; a first run makes the request room and the assignment, after
/// every read.
pub(super) fn r01(cat: &Catalog) {
    let s = setup(cat);
    let r = ok(request(&s, "N", &s.doc));
    assert!(s.w.rooms_named("N").is_empty(), "a request makes no room");
    assert_eq!(requester_count(&s.w, "N"), 0);
    assert_eq!(s.w.obj(&document(&r)).unwrap().rooms, vec![s.docs.clone()]);

    s.w.clear_calls();
    let r = ok(run(&s, "N", "b"));
    let log = s.w.calls();
    let first_room = log
        .iter()
        .position(|l| l.starts_with("tpl:system query base:Room"))
        .expect("a search for the request room");
    assert!(
        log[..first_room].iter().all(|l| !l.contains(" order ")),
        "nothing written before the room work: {log:?}"
    );
    assert!(
        log[first_room..].iter().all(|l| !l.starts_with("N get")
            && !l.starts_with("N query")
            && !l.starts_with("N text")
            && !l.starts_with("N ends")),
        "no read of the caller after the room work started: {log:?}"
    );
    let orders: Vec<&String> = log.iter().filter(|l| l.contains(" order ")).collect();
    assert_eq!(
        orders.len(),
        2,
        "room, then assignment, run and documents: {orders:?}"
    );
    assert!(orders[0].ends_with("order create:base:Room"));
    assert!(orders[1].contains("create:base:Assignment") && orders[1].contains("create:tpl:Run"));
    let room = the_room(&s.w, "N");
    assert_eq!(
        s.w.assignments("N")
            .into_iter()
            .filter(|a| a.0 == "tpl:requester")
            .collect::<Vec<_>>(),
        vec![("tpl:requester".to_string(), room.clone(), false)]
    );
    let run_id = r["run"].as_str().unwrap().to_string();
    assert_eq!(s.w.obj(&run_id).unwrap().rooms, vec![room]);
    // the documents lie where they go, not in the request room
    for d in r["documents"].as_array().unwrap() {
        assert_eq!(
            s.w.obj(d.as_str().unwrap()).unwrap().rooms,
            vec![s.docs.clone()]
        );
    }
    assert!(s.w.handle("N").get(&run_id).is_ok(), "N reads its run");
    assert!(s.w.handle("M").get(&run_id).is_err(), "M does not");
}

/// R02: later runs reuse room and assignment; paging over a run.
pub(super) fn r02(cat: &Catalog) {
    let s = setup(cat);
    ok(run(&s, "N", "b"));
    let r = ok(run(&s, "N", "b"));
    let room = the_room(&s.w, "N");
    assert_eq!(requester_count(&s.w, "N"), 1, "exactly one assignment");
    assert_eq!(r["documents"].as_array().unwrap().len(), 2);
    assert_eq!(s.w.in_room(&room, RUN).len(), 2);
    // an existing room of that name gets the assignment
    let s = setup(cat);
    let existing = s.w.add_room("N", &s.w.room("tpl/requests"));
    ok(run(&s, "N", "b"));
    assert_eq!(the_room(&s.w, "N"), existing, "no new room");
    assert_eq!(requester_count(&s.w, "N"), 1);

    // Q may file documents only in `docs`; its objects alternate between `docs` and `other`
    let w = &s.w;
    let other = w.add_room("other", ROOT);
    w.account("Q");
    w.assign("Q", "tpl:user", Some(&w.room("tpl")));
    w.assign("Q", "dms:reader", None);
    w.assign("Q", "dms:clerk", Some(&s.docs));
    w.assign("Q", "tpl:issuer", Some(&s.docs));
    let q: Vec<String> = [&other, &s.docs, &other, &s.docs]
        .iter()
        .enumerate()
        .map(|(i, r)| {
            w.object(
                &[(
                    DOCUMENT,
                    json!({ "title": format!("Q{i}"), "number": i.to_string(), "batch": "q" }),
                )],
                &[r],
            )
        })
        .collect();
    let page = |after: Option<&str>, run: Option<&str>| {
        let mut p =
            json!({ "template": s.t, "type": DOCUMENT, "where": "batch = 'q'", "limit": 1 });
        if let Some(a) = after {
            p["after"] = json!(a);
        }
        if let Some(r) = run {
            p["run"] = json!(r);
        }
        w.call("Q", "startRun", p)
    };
    // a page with skipped hits only: no run, no room, no assignment
    let r = ok(page(None, None));
    assert_eq!(r["run"], Value::Null);
    assert_eq!(r["skipped"].as_array().unwrap().len(), 1);
    assert!(w.rooms_named("Q").is_empty());
    assert_eq!(requester_count(w, "Q"), 0);
    // a page with a document: room, assignment, run
    let r = ok(page(Some(&q[0]), None));
    let run_id = r["run"].as_str().unwrap().to_string();
    let room = the_room(w, "Q");
    assert_eq!(requester_count(w, "Q"), 1);
    // continuing a run on a page without a document writes the cursor only
    w.clear_calls();
    let r = ok(page(Some(&q[1]), Some(&run_id)));
    assert_eq!(r["documents"], json!([]));
    let log = w.calls();
    let orders: Vec<&String> = log.iter().filter(|l| l.contains(" order ")).collect();
    assert_eq!(orders.len(), 1, "{log:?}");
    assert!(
        orders[0].starts_with("tpl:system order update") && !orders[0].contains("create:"),
        "{log:?}"
    );
    assert!(
        !log.iter().any(|l| l.contains("query base:Room")),
        "{log:?}"
    );
    // continuing with a new document: document and run update in one order, guarded by version
    w.clear_calls();
    let before = w.obj(&run_id).unwrap().version;
    let r = ok(page(Some(&q[2]), Some(&run_id)));
    assert_eq!(r["documents"].as_array().unwrap().len(), 1);
    let log = w.calls();
    let orders: Vec<&String> = log.iter().filter(|l| l.contains(" order ")).collect();
    assert_eq!(orders.len(), 1, "{log:?}");
    assert!(
        orders[0].contains("create:dms:Document")
            && orders[0].contains(",update")
            && orders[0].ends_with(" expectVersions"),
        "{log:?}"
    );
    assert!(!orders[0].contains("create:base:Room") && !orders[0].contains("Assignment"));
    assert!(w.obj(&run_id).unwrap().version > before);
    assert_eq!(w.obj(&run_id).unwrap().parts[RUN]["total"], 2);
    assert_eq!(w.obj(&run_id).unwrap().ends("renderedDocuments").len(), 2);
    assert_eq!(w.in_room(&room, RUN).len(), 1);
}

/// R03: one request room per account.
pub(super) fn r03(cat: &Catalog) {
    // (a) a room of the same name appears between the first search and the creation
    let s = setup(cat);
    s.w.inject_room_on_create("N");
    let r = ok(run(&s, "N", "b"));
    let room = the_room(&s.w, "N");
    assert_eq!(
        Some(room.clone()),
        s.w.injected_room(),
        "the other room survives, the own one is gone"
    );
    assert_eq!(
        s.w.obj(r["run"].as_str().unwrap()).unwrap().rooms,
        vec![room.clone()]
    );
    // (b) two rooms exist already: the smallest id
    let s = setup(cat);
    let req = s.w.room("tpl/requests");
    let r1 = s.w.add_room("N", &req);
    let r2 = s.w.add_room("N", &req);
    assert!(r1 < r2);
    let r = ok(run(&s, "N", "b"));
    assert_eq!(
        s.w.obj(r["run"].as_str().unwrap()).unwrap().rooms,
        vec![r1.clone()]
    );
    assert_eq!(s.w.rooms_named("N").len(), 2, "no third room");
    // (c) a room found by the search is gone when read: a new one is made
    let s = setup(cat);
    let gone = s.w.add_room("N", &s.w.room("tpl/requests"));
    s.w.fail_get(&gone, Some("object.not_found"));
    let r = ok(run(&s, "N", "b"));
    let rooms = s.w.obj(r["run"].as_str().unwrap()).unwrap().rooms;
    assert_eq!(rooms.len(), 1);
    assert_ne!(rooms[0], gone);
    // (d) any other error of the read ends the call, and nothing is written
    let s = setup(cat);
    let room = s.w.add_room("N", &s.w.room("tpl/requests"));
    s.w.fail_get(&room, Some("order.retry"));
    let before = s.w.snapshot_ids();
    let e = err(run(&s, "N", "b"));
    assert_eq!(e["error_id"], "order.retry");
    assert_eq!(s.w.snapshot_ids(), before, "nothing written");
}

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
    // (d) an active template as first object (rooms tpl and tpl/active), an author who reads rooms
    w.account("AU");
    w.assign("AU", "tpl:author", None);
    w.assign("AU", "dms:clerk", None);
    w.assign("AU", "tpl:issuer", Some(ROOT));
    w.assign("AU", "test:roomReader", None);
    let e = err(request(&s, "AU", &s.t));
    assert_eq!(e["error_id"], "tpl.target_ambiguous");
    assert_eq!(
        room_set(&e),
        room_set(&json!({ "params": { "rooms": [w.room("tpl"), w.room("tpl/active")] } }))
    );
    names_only_readable(w, "AU", &e);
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
    // (f) a run over three objects, one of them as in (c)
    w.object(
        &[(
            DOCUMENT,
            json!({ "title": "D", "number": "4", "batch": "f" }),
        )],
        &[&s.docs],
    );
    w.object(
        &[(
            DOCUMENT,
            json!({ "title": "E", "number": "5", "batch": "f" }),
        )],
        &[&other],
    );
    let r = ok(run(&s, "R2", "f"));
    assert_eq!(r["documents"].as_array().unwrap().len(), 2);
    assert_eq!(
        r["skipped"],
        json!([{ "object": both, "errorId": "tpl.target_ambiguous" }])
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
    let before = s.w.snapshot_ids();
    let e = err(run(&s, "N", "b"));
    assert_eq!(e["error_id"], "tpl.no_module_room");
    assert_eq!(e["status"], 404);
    assert_eq!(e["params"]["room"], "tpl/requests");
    assert_eq!(s.w.snapshot_ids(), before, "nothing written");
    // a request without an object needs the room tpl
    let s = setup(cat);
    s.w.forget_module_room("tpl");
    let e = err(s.w.call("N", "request", json!({ "template": s.t })));
    assert_eq!(e["error_id"], "tpl.no_module_room");
    assert_eq!(e["params"]["room"], "tpl");
}

/// R06: `tpl:requester` assigned by hand reads the runs at that room only.
pub(super) fn r06(cat: &Catalog) {
    let s = setup(cat);
    let w = &s.w;
    w.account("AG");
    w.assign("AG", "tpl:user", Some(&w.room("tpl")));
    w.assign("AG", "dms:clerk", None);
    w.assign("AG", "tpl:issuer", Some(ROOT));
    w.delegated("AG");
    // a request makes no room: an invited agent may ask for documents
    ok(request(&s, "AG", &s.doc));
    let before = w.snapshot_ids();
    let e = err(run(&s, "AG", "b"));
    assert_eq!(e["error_id"], "tpl.requester_reserved");
    assert_eq!(e["status"], 409);
    assert_eq!(w.snapshot_ids(), before, "nothing written, no room");
    // a tenant administrator makes the room and assigns tpl:requester there; then it works
    let room = w.add_room("AG", &w.room("tpl/requests"));
    w.assign("AG", "tpl:requester", Some(&room));
    let r = ok(run(&s, "AG", "b"));
    let run_id = r["run"].as_str().unwrap();
    assert!(w.in_room(&room, RUN).contains(&run_id.to_string()));
    assert!(w.handle("AG").get(run_id).is_ok());
}

#[test]
fn r01_a_first_run_makes_the_room_and_the_assignment() {
    r01(&Catalog::load());
}
#[test]
fn r02_later_runs_reuse_room_and_assignment() {
    r02(&Catalog::load());
}
#[test]
fn r03_one_room_per_account() {
    r03(&Catalog::load());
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
fn r06_an_invited_agent_gets_no_requester_from_the_module() {
    r06(&Catalog::load());
}

#[test]
fn the_carrier_must_hold_what_it_grants() {
    // a requester profile with a right the carrier does not hold
    let mut cat = Catalog::load();
    let p = cat
        .profiles
        .iter_mut()
        .find(|p| p.name == "tpl:requester")
        .unwrap();
    let mut extra = p.rights[0].clone();
    extra.art = vec!["delete".into()];
    extra.types = vec![RUN.into()];
    p.rights.push(extra);
    let s = setup(&cat);
    let before = s.w.snapshot_ids();
    assert_eq!(err(run(&s, "N", "b"))["error_id"], "grant.beyond_own");
    assert_eq!(s.w.snapshot_ids(), before, "nothing written");
}

#[test]
fn a_failing_operation_leaves_nothing_behind() {
    let cat = Catalog::load();
    let k6 = keeper_row(&cat, &["grant"], "base:Assignment");
    let s = setup(&cat.without_row(KEEPER, k6));
    let e = err(run(&s, "N", "b"));
    assert_eq!(e["error_id"], "rights.denied");
    assert!(
        s.w.rooms_named("N").is_empty(),
        "the room created in the first order is gone"
    );
    assert!(s.w.in_room(&s.docs, RENDERING).is_empty());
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
    assert_eq!(cat.rooms, vec!["tpl", "tpl/active", "tpl/requests"]);
    // only the guards and the check of a rendering: no lifecycle hook holds a new version back
    let hooks: Vec<(&str, &str, &str, &str)> = cat
        .hooks
        .iter()
        .map(|h| {
            (
                h.type_.as_deref().unwrap_or(""),
                h.on.as_str(),
                h.phase.as_str(),
                h.op.as_str(),
            )
        })
        .collect();
    assert_eq!(
        hooks,
        [
            (RENDERING, "freeze", "before", "guardFreeze"),
            ("tpl:Attempt", "create", "before", "guardMarker"),
            ("tpl:Resolve", "create", "before", "guardMarker"),
            (RENDERING, "create", "before", "guardRendering"),
            (RENDERING, "create", "commit", "checkRendering"),
        ]
    );
    for p in cat.profiles.iter().filter(|p| p.name.starts_with("tpl:")) {
        for r in &p.rights {
            assert!(r.when.is_none(), "{} has a condition", p.name);
            assert_eq!(r.sign, "+", "{} has a denying row", p.name);
            // only `requester`, `issuer`, `generatedReader` and the steward's rows on renderings
            // and tasks act where they are assigned
            let roomless = ["tpl:requester", "tpl:issuer", "tpl:generatedReader"]
                .contains(&p.name.as_str())
                || (p.name == "tpl:steward" && r.types.iter().any(|t| t != TEMPLATE && t != ASSET));
            assert_eq!(
                r.room.is_empty(),
                roomless,
                "{} and the room of its rows",
                p.name
            );
        }
    }
}
