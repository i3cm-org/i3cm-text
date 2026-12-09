//! Rights through rooms, request rooms, the delete hook and moving the stock, against the stateful
//! test host `World` with the rights of the catalog. Unless a case says otherwise, an account
//! has `tpl:user` and `dms:clerk` and reads no room objects; "reads rooms" adds
//! `test:roomReader`.
//!
//! The case numbers (T04 to T18, V3, V4) and the row names K1 to K10 of `tpl:keeper` are local to
//! this file and to the comments in `i3cm/module.ts`; they only name the cases.

use std::panic::{AssertUnwindSafe, catch_unwind};

use serde_json::{Value, json};

use super::catalog::Catalog;
use super::world::{ROOT, World};
use crate::view::rooms;
use crate::{ASSET, DOCUMENT, Host, JOB, RUN, TEMPLATE, UPGRADE_FAILURE};

pub(super) const KEEPER: &str = "tpl:keeper";

/// A case of T04 to T15 by name, as a function of the catalog.
type Case = (&'static str, fn(&Catalog));

pub(super) fn ok(r: Result<Value, String>) -> Value {
    r.unwrap_or_else(|e| panic!("unexpected error: {e}"))
}

pub(super) fn err(r: Result<Value, String>) -> Value {
    serde_json::from_str(&r.expect_err("an error")).expect("a JSON error")
}

pub(super) struct Setup {
    pub w: World,
    /// an active template, lying in `tpl` and `tpl/active`
    pub t: String,
    pub asset: String,
    /// a room for documents below `root`
    pub docs: String,
    pub doc: String,
    pub doc2: String,
}

fn user(w: &World, id: &str) {
    w.account(id);
    w.assign(id, "tpl:user", None);
    w.assign(id, "dms:clerk", None);
}

pub(super) fn setup(cat: &Catalog) -> Setup {
    let w = World::with_catalog(cat.clone());
    let (tpl, act) = (w.room("tpl"), w.room("tpl/active"));
    let t = w.object(
        &[(
            TEMPLATE,
            json!({ "name": "Letter", "kind": "letter", "engine": "typst", "output": "pdf",
            "status": "active", "titlePattern": "Letter {number}" }),
        )],
        &[&tpl],
    );
    // the active template lies in tpl/active through the rule, as the kernel would place it
    w.placed_by_rule(&t, &act);
    w.set_content(
        &t,
        json!({ "mediaType": "text/x-typst", "filename": "letter.typ" }),
    );
    let asset = w.part_of(&t, "assets", &[(ASSET, json!({ "name": "logo.png" }))]);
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
        asset,
        docs,
        doc,
        doc2,
    }
}

pub(super) fn request(s: &Setup, who: &str, object: &str) -> Result<Value, String> {
    s.w.call(who, "request", json!({ "template": s.t, "object": object }))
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

/// `upgradeStock` as the administrator `A`, call after call until the answer has no `more`;
/// returns the answers.
pub(super) fn upgrade_all(w: &World, first: Value) -> Vec<Value> {
    let mut params = first;
    let mut answers = vec![];
    loop {
        let r = ok(w.call("A", "upgradeStock", params.clone()));
        answers.push(r.clone());
        if r.get("more").is_none() {
            return answers;
        }
        assert!(answers.len() < 50, "upgradeStock does not end");
        let limit = params.get("limit").cloned();
        params = json!({ "next": r["next"] });
        if let Some(l) = limit {
            params["limit"] = l;
        }
    }
}

/// The sum of one counter over all answers, e.g. `("jobs", "moved")`.
pub(super) fn total(answers: &[Value], step: &str, counter: &str) -> u64 {
    answers
        .iter()
        .map(|a| a[step][counter].as_u64().unwrap_or(0))
        .sum()
}

/// A job or run as earlier versions left it: in the room `tpl`.
pub(super) fn old(w: &World, type_: &str, state: &str, by: &str) -> String {
    let tpl = w.room("tpl");
    let id = w.object(
        &[(type_, json!({ "state": state, "worker": "templates" }))],
        &[&tpl],
    );
    w.link(&id, "requestedBy", by);
    id
}

// ----- T04 to T16 as functions of the catalog (T17 runs them against copies) -----

fn t04(cat: &Catalog) {
    let s = setup(cat);
    s.w.clear_calls();
    let r = ok(request(&s, "N", &s.doc));
    let job = r["job"].as_str().unwrap().to_string();
    // the room work comes after every read of the caller and of the data, right before the job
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
            && !l.starts_with("N ends")
            && !l.starts_with("N upload")),
        "no read of the caller after the room work started: {log:?}"
    );
    // the carrier only looks for rooms, reads them and writes after that
    assert!(
        log[first_room..]
            .iter()
            .all(|l| !l.starts_with("tpl:system ")
                || l.starts_with("tpl:system query base:Room")
                || l.starts_with("tpl:system get ")
                || l.starts_with("tpl:system order ")
                || l.starts_with("tpl:system me ")),
        "no other carrier call after the room work started: {log:?}"
    );
    let orders: Vec<&String> = log.iter().filter(|l| l.contains(" order ")).collect();
    assert_eq!(orders.len(), 2, "room, then assignment and job: {orders:?}");
    assert!(orders[0].ends_with("order create:base:Room"));
    assert!(orders[1].contains("create:base:Assignment") && orders[1].contains("create:tpl:Job"));
    assert_eq!(r["title"], "Letter 1");
    assert!(r["dataHash"].as_str().unwrap().starts_with("sha256:"));
    let room = the_room(&s.w, "N");
    assert_eq!(
        s.w.assignments("N")
            .into_iter()
            .filter(|a| a.0 == "tpl:requester")
            .collect::<Vec<_>>(),
        vec![("tpl:requester".to_string(), room.clone(), false)]
    );
    let j = s.w.obj(&job).unwrap();
    assert_eq!(j.rooms, vec![room]);
    assert_eq!(j.parts[JOB]["targetRoom"], json!(s.docs));
    assert!(s.w.handle("N").get(&job).is_ok(), "N reads its job");
    assert!(s.w.handle("M").get(&job).is_err(), "M does not");
}

fn t05(cat: &Catalog) {
    let s = setup(cat);
    ok(request(&s, "N", &s.doc));
    ok(request(&s, "N", &s.doc));
    let r = ok(s.w.call(
        "N",
        "startRun",
        json!({ "template": s.t, "type": DOCUMENT, "where": "batch = 'b'" }),
    ));
    let room = the_room(&s.w, "N");
    assert_eq!(requester_count(&s.w, "N"), 1, "exactly one assignment");
    let jobs = r["jobs"].as_array().unwrap();
    assert_eq!(jobs.len(), 2);
    for j in jobs {
        assert_eq!(
            s.w.obj(j.as_str().unwrap()).unwrap().rooms,
            vec![room.clone()]
        );
    }
    assert_eq!(
        s.w.obj(r["run"].as_str().unwrap()).unwrap().rooms,
        vec![room.clone()]
    );
    assert_eq!(s.w.in_room(&room, JOB).len(), 4);

    // Q may file documents only in `docs`; its objects alternate between `docs` and `other`
    let w = &s.w;
    let other = w.add_room("other", ROOT);
    w.account("Q");
    w.assign("Q", "tpl:user", None);
    w.assign("Q", "dms:reader", None);
    w.assign("Q", "dms:clerk", Some(&s.docs));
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
    // (a) a page with skipped hits only: no run, no room, no assignment
    let r = ok(page(None, None));
    assert_eq!(r["run"], Value::Null);
    assert_eq!(r["skipped"].as_array().unwrap().len(), 1);
    assert!(w.rooms_named("Q").is_empty());
    assert_eq!(requester_count(w, "Q"), 0);
    // a page with a job: room, assignment, run
    let r = ok(page(Some(&q[0]), None));
    let run = r["run"].as_str().unwrap().to_string();
    let room = the_room(w, "Q");
    assert_eq!(requester_count(w, "Q"), 1);
    // (b) continuing a run on a page without a job writes the cursor only
    w.clear_calls();
    let r = ok(page(Some(&q[1]), Some(&run)));
    assert_eq!(r["jobs"], json!([]));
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
    // (c) continuing a run with a new job: job and run update in one order, guarded by version
    w.clear_calls();
    let before = w.obj(&run).unwrap().version;
    let r = ok(page(Some(&q[2]), Some(&run)));
    assert_eq!(r["jobs"].as_array().unwrap().len(), 1);
    let log = w.calls();
    let orders: Vec<&String> = log.iter().filter(|l| l.contains(" order ")).collect();
    assert_eq!(orders.len(), 1, "{log:?}");
    assert!(
        orders[0].contains("create:tpl:Job")
            && orders[0].contains(",update")
            && orders[0].ends_with(" expectVersions"),
        "{log:?}"
    );
    assert!(!orders[0].contains("create:base:Room") && !orders[0].contains("Assignment"));
    assert!(w.obj(&run).unwrap().version > before);
    assert_eq!(w.obj(&run).unwrap().parts[RUN]["total"], 2);
    assert_eq!(w.in_room(&room, JOB).len(), 2);
    assert_eq!(requester_count(w, "Q"), 1);
}

fn t06(cat: &Catalog) {
    let s = setup(cat);
    let room = s.w.add_room("N", &s.w.room("tpl/requests"));
    ok(request(&s, "N", &s.doc));
    assert_eq!(the_room(&s.w, "N"), room, "no new room");
    assert_eq!(requester_count(&s.w, "N"), 1);
}

fn t07(cat: &Catalog) {
    // (a) a room of the same name appears between the first search and the creation
    let s = setup(cat);
    s.w.inject_room_on_create("N");
    let job = ok(request(&s, "N", &s.doc))["job"]
        .as_str()
        .unwrap()
        .to_string();
    let room = the_room(&s.w, "N");
    assert_eq!(
        Some(room.clone()),
        s.w.injected_room(),
        "the other room survives, the own one is gone"
    );
    assert_eq!(s.w.obj(&job).unwrap().rooms, vec![room.clone()]);
    assert_eq!(
        s.w.assignments("N")
            .iter()
            .filter(|a| a.0 == "tpl:requester")
            .map(|a| a.1.clone())
            .collect::<Vec<_>>(),
        vec![room]
    );
    // (b) two rooms exist already: the smallest id
    let s = setup(cat);
    let req = s.w.room("tpl/requests");
    let r1 = s.w.add_room("N", &req);
    let r2 = s.w.add_room("N", &req);
    assert!(r1 < r2);
    let job = ok(request(&s, "N", &s.doc))["job"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(s.w.obj(&job).unwrap().rooms, vec![r1.clone()]);
    assert_eq!(
        s.w.assignments("N")
            .iter()
            .filter(|a| a.0 == "tpl:requester")
            .map(|a| a.1.clone())
            .collect::<Vec<_>>(),
        vec![r1]
    );
    assert_eq!(s.w.rooms_named("N").len(), 2, "no third room");
    // (c) a room found by the search is gone when read: skipped, a new one is made
    let s = setup(cat);
    let gone = s.w.add_room("N", &s.w.room("tpl/requests"));
    s.w.fail_get(&gone, Some("object.not_found"));
    let job = ok(request(&s, "N", &s.doc))["job"]
        .as_str()
        .unwrap()
        .to_string();
    let rooms = s.w.obj(&job).unwrap().rooms;
    assert_eq!(rooms.len(), 1);
    assert_ne!(rooms[0], gone);
    // (d) any other error of the read ends the call, and nothing is written
    let s = setup(cat);
    let room = s.w.add_room("N", &s.w.room("tpl/requests"));
    s.w.fail_get(&room, Some("order.retry"));
    let before = s.w.snapshot_ids();
    let e = err(request(&s, "N", &s.doc));
    assert_eq!(e["error_id"], "order.retry");
    assert_eq!(s.w.snapshot_ids(), before, "nothing written");
}

fn t08(cat: &Catalog) {
    let s = setup(cat);
    s.w.guardian("G");
    let room = s.w.add_room("N", &s.w.room("tpl/requests"));
    for (state, deleted) in [
        ("open", false),
        ("done", true),
        ("failed", true),
        ("paused", false),
    ] {
        let j = s.w.object(&[(JOB, json!({ "state": state }))], &[&room]);
        let r = s.w.order_as("G", json!([{ "op": "delete", "id": j }]));
        if deleted {
            ok(r);
            assert!(s.w.obj(&j).is_none());
        } else {
            let e = err(r);
            assert_eq!(e["error_id"], "tpl.job_open");
            assert_eq!(e["status"], 409);
            assert!(s.w.obj(&j).is_some());
        }
    }
    // the handler runs only as a hook
    assert_eq!(
        err(s.w.call("G", "guardJobDelete", json!({ "id": "x" })))["error_id"],
        "module.hook_only"
    );
}

/// Every room an ambiguity names is one the caller reads.
fn names_only_readable(w: &World, who: &str, e: &Value) {
    for r in e["params"]["rooms"].as_array().unwrap() {
        assert!(w.handle(who).may(r.as_str().unwrap(), "read").unwrap());
    }
}

fn t09(cat: &Catalog) {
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
    w.assign("R", "tpl:user", None);
    w.assign("R", "dms:reader", None);
    w.assign("R", "test:roomReader", None);
    w.assign("R", "dms:clerk", Some(&s.docs));
    // R2 reads rooms and may file everywhere
    user(w, "R2");
    w.assign("R2", "test:roomReader", None);

    // (a) one room, a caller who reads no rooms: that room, as before
    let job = ok(request(&s, "N", &s.doc))["job"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(w.obj(&job).unwrap().parts[JOB]["targetRoom"], json!(s.docs));
    // red probe: a choice from the caller's own view finds no room at all
    assert!(rooms(&w.handle("N").get(&s.doc).unwrap()).is_empty());
    // (b) two rooms, may file in one
    let job = ok(request(&s, "R", &both))["job"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(w.obj(&job).unwrap().parts[JOB]["targetRoom"], json!(s.docs));
    // R reads its request room through reading rooms: a room, no requester assignment
    the_room(w, "R");
    assert_eq!(requester_count(w, "R"), 0);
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
    w.assign("AU", "test:roomReader", None);
    let e = err(request(&s, "AU", &s.t));
    assert_eq!(e["error_id"], "tpl.target_ambiguous");
    assert_eq!(e["params"]["count"], 2);
    assert_eq!(
        room_set(&e),
        room_set(&json!({ "params": { "rooms": [w.room("tpl"), w.room("tpl/active")] } }))
    );
    names_only_readable(w, "AU", &e);
    // (e1) no object, a caller who reads rooms and may file in tpl
    let job = ok(w.call("R2", "request", json!({ "template": s.t })))["job"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(
        w.obj(&job).unwrap().parts[JOB]["targetRoom"],
        json!(w.room("tpl"))
    );
    // R2 reads room objects, so it reads its request room already and is not given
    // `tpl:requester` (the documented remaining case)
    assert_eq!(requester_count(w, "R2"), 0);
    // (e2) no object, a caller who reads no rooms: asking whether it may file in tpl needs no
    // right on the room object
    let job = ok(w.call("N", "request", json!({ "template": s.t })))["job"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(
        w.obj(&job).unwrap().parts[JOB]["targetRoom"],
        json!(w.room("tpl"))
    );
    // (e3) no object, a caller who may not file in tpl
    w.account("U");
    w.assign("U", "tpl:user", None);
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
    let r = ok(w.call(
        "R2",
        "startRun",
        json!({ "template": s.t, "type": DOCUMENT, "where": "batch = 'f'" }),
    ));
    assert_eq!(r["jobs"].as_array().unwrap().len(), 2);
    assert_eq!(
        r["skipped"],
        json!([{ "object": both, "errorId": "tpl.target_ambiguous" }])
    );
    // (g) two rooms, a caller who reads no rooms; a failing request leaves no room
    user(w, "P");
    w.clear_calls();
    let e = err(request(&s, "P", &both));
    assert_eq!(e["error_id"], "tpl.target_ambiguous");
    assert_eq!(e["params"]["rooms"], json!([]));
    assert_eq!(e["params"]["count"], 0);
    // (h) readable, no right to file anywhere
    w.account("H");
    w.assign("H", "tpl:user", None);
    w.assign("H", "dms:reader", None);
    assert_eq!(
        err(request(&s, "H", &s.doc))["error_id"],
        "tpl.no_target_rights"
    );
    // (i) not readable
    let secret = w.object(&[("x:Secret", json!({}))], &[&s.docs]);
    assert_eq!(err(request(&s, "P", &secret))["error_id"], "tpl.not_found");
    for failed in ["P", "H"] {
        assert!(w.rooms_named(failed).is_empty(), "no room for {failed}");
        assert_eq!(requester_count(w, failed), 0);
    }
    // the rolled-back transactions would hide early room work; the calls do not
    let calls = w.calls();
    assert!(
        !calls
            .iter()
            .any(|c| c.contains("create:base:Room") || c.contains("query base:Room")),
        "no room work for a failing request: {calls:?}"
    );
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

fn t10(cat: &Catalog) {
    let s = setup(cat);
    s.w.forget_module_room("tpl/requests");
    let before = s.w.snapshot_ids();
    let e = err(request(&s, "N", &s.doc));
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

/// Five jobs and two runs of two accounts in the room `tpl`, one job open, one without a
/// readable account. Returns (open job, orphan).
fn t11_data(s: &Setup) -> (String, String) {
    let w = &s.w;
    let open = old(w, JOB, "open", "N");
    old(w, JOB, "done", "N");
    old(w, JOB, "failed", "N");
    old(w, JOB, "done", "M");
    let orphan = old(w, JOB, "done", "GONE");
    old(w, RUN, "", "N");
    old(w, RUN, "", "M");
    (open, orphan)
}

fn t11(cat: &Catalog) {
    let s = setup(cat);
    let w = &s.w;
    let (open, orphan) = t11_data(&s);
    let answers = upgrade_all(w, json!({}));
    assert_eq!(total(&answers, "jobs", "moved"), 4);
    assert_eq!(total(&answers, "jobs", "orphans"), 1);
    assert_eq!(total(&answers, "runs", "moved"), 2);
    let last = answers.last().unwrap();
    assert_eq!(last["failed"], 0);
    let tpl = w.room("tpl");
    for account in ["N", "M"] {
        let room = the_room(w, account);
        assert_eq!(requester_count(w, account), 0, "no assignment");
        assert!(!w.in_room(&room, JOB).is_empty());
        assert_eq!(w.in_room(&room, RUN).len(), 1);
    }
    assert_eq!(w.in_room(&tpl, JOB), vec![orphan.clone()]);
    assert!(w.in_room(&tpl, RUN).is_empty());
    assert_eq!(w.obj(&open).unwrap().parts[JOB]["state"], "open");
    // a drone finds the open job through its filter
    w.account("D");
    w.assign("D", "tpl:renderer", None);
    let found = ok(w
        .handle("D")
        .query(JOB, &json!({ "where": "@tpl:openJobs" })));
    assert_eq!(found["items"], json!([{ "id": open }]));
}

fn t12(cat: &Catalog) {
    let s = setup(cat);
    let w = &s.w;
    // in tpl: a draft template with its asset and 450 jobs (the active one lies elsewhere)
    let tpl = w.room("tpl");
    let t2 = w.object(&[(TEMPLATE, json!({ "status": "draft" }))], &[&tpl]);
    w.part_of(&t2, "assets", &[(ASSET, json!({ "name": "a" }))]);
    w.move_to(&s.t, &[&w.room("tpl/active")]);
    for i in 0..450 {
        old(w, JOB, "done", if i % 2 == 0 { "N" } else { "M" });
    }
    let answers = upgrade_all(w, json!({ "limit": 100 }));
    // 100 objects per call: five calls for the jobs (the last also looks for runs), one for the
    // report
    assert_eq!(answers.len(), 6);
    for a in &answers[..5] {
        assert_eq!(a["more"], true);
        assert!(a["jobs"]["moved"].as_u64().unwrap() <= 100);
    }
    assert_eq!(total(&answers, "jobs", "moved"), 450);
    assert!(w.in_room(&tpl, JOB).is_empty());
    // the template and its asset stay
    assert_eq!(w.in_room(&tpl, TEMPLATE), vec![t2]);
    // a failing call leaves the work of the calls before in place
    let s = setup(cat);
    let w = &s.w;
    for i in 0..250 {
        old(w, JOB, "done", if i % 2 == 0 { "N" } else { "M" });
    }
    let first = ok(w.call("A", "upgradeStock", json!({ "limit": 100 })));
    assert_eq!(first["jobs"]["moved"], 100);
    let k8 = keeper_row(cat, &["place"], "tpl/requests");
    w.set_catalog(cat.without_row(KEEPER, k8));
    // a right the carrier lacks is no fault of one object: passed on, nothing marked
    let e = err(w.call(
        "A",
        "upgradeStock",
        json!({ "next": first["next"], "limit": 100 }),
    ));
    assert_eq!(e["error_id"], "rights.denied");
    assert!(w.in_room(&w.room("tpl"), UPGRADE_FAILURE).is_empty());
    assert_eq!(w.in_room(&w.room("tpl"), JOB).len(), 150);
}

fn t13(cat: &Catalog) {
    let s = setup(cat);
    t11_data(&s);
    upgrade_all(&s.w, json!({}));
    let before = s.w.snapshot_ids();
    let versions: Vec<i64> = before
        .1
        .iter()
        .map(|id| s.w.obj(id).unwrap().version)
        .collect();
    s.w.clear_calls();
    let again = upgrade_all(&s.w, json!({}));
    assert_eq!(total(&again, "jobs", "moved"), 0);
    assert_eq!(total(&again, "jobs", "orphans"), 1);
    assert_eq!(total(&again, "runs", "moved"), 0);
    assert_eq!(s.w.snapshot_ids(), before);
    let after: Vec<i64> = before
        .1
        .iter()
        .map(|id| s.w.obj(id).unwrap().version)
        .collect();
    assert_eq!(versions, after, "nothing written");
    assert!(
        !s.w.calls().iter().any(|c| c.contains(" order ")),
        "no order: {:?}",
        s.w.calls()
    );
    // an empty tenant
    let w = World::with_catalog(cat.clone());
    w.account("A");
    w.assign("A", "tpl:admin", None);
    let before = w.snapshot_ids();
    let r = upgrade_all(&w, json!({}));
    assert_eq!(r.len(), 1);
    assert_eq!(r[0]["jobs"]["moved"], 0);
    assert_eq!(w.snapshot_ids(), before);
}

fn t14(cat: &Catalog) {
    let s = setup(cat);
    let w = &s.w;
    let tpl = w.room("tpl");
    let draft = w.object(
        &[(TEMPLATE, json!({ "name": "Draft", "status": "draft" }))],
        &[&tpl],
    );
    w.account("AU");
    w.assign("AU", "tpl:author", None);
    let open = ok(request(&s, "N", &s.doc))["job"]
        .as_str()
        .unwrap()
        .to_string();
    let done = ok(request(&s, "N", &s.doc2))["job"]
        .as_str()
        .unwrap()
        .to_string();
    w.set_attr(&done, JOB, "state", json!("done"));
    for who in ["N", "M"] {
        let h = w.handle(who);
        assert!(h.get(&draft).is_err(), "{who} does not read a draft");
        assert!(h.get(&s.t).is_ok(), "{who} reads an active template");
        assert!(h.get(&s.asset).is_ok(), "{who} reads its asset");
    }
    for j in [&open, &done] {
        assert!(w.handle("N").get(j).is_ok());
        assert!(w.handle("M").get(j).is_err());
    }
    // M cannot delete N's job: not found
    let e = err(w.order_as("M", json!([{ "op": "delete", "id": done }])));
    assert_eq!(e["error_id"], "tpl.not_found");
    // N: the open job stays, the done one goes
    let e = err(w.order_as("N", json!([{ "op": "delete", "id": open }])));
    assert_eq!(e["error_id"], "tpl.job_open");
    assert_eq!(e["status"], 409);
    assert!(w.obj(&open).is_some());
    ok(w.order_as("N", json!([{ "op": "delete", "id": done }])));
    assert!(w.obj(&done).is_none());
    // retired: nobody but authors reads it
    ok(w.order_as(
        "AU",
        json!([{ "op": "update", "id": s.t, "types": { TEMPLATE: { "status": "retired" } } }]),
    ));
    assert_eq!(w.obj(&s.t).unwrap().rooms, vec![tpl.clone()]);
    for who in ["N", "M"] {
        assert!(w.handle(who).get(&s.t).is_err());
        assert!(w.handle(who).get(&s.asset).is_err());
    }
    // and active again
    ok(w.order_as(
        "AU",
        json!([{ "op": "update", "id": s.t, "types": { TEMPLATE: { "status": "active" } } }]),
    ));
    assert!(w.handle("N").get(&s.t).is_ok());
    // known behaviour: an author who creates a draft directly in tpl/active makes it readable
    // to users in every status; the rule only manages the placement it made itself
    let active = w.room("tpl/active");
    let r = ok(w.order_as(
        "AU",
        json!([{ "op": "create", "ref": "t", "room": "tpl/active",
        "types": { TEMPLATE: { "name": "Early", "status": "draft" } } }]),
    ));
    let early = r["t"].as_str().unwrap();
    let early_asset = w.part_of(early, "assets", &[(ASSET, json!({ "name": "e.png" }))]);
    assert_eq!(w.obj(early).unwrap().rooms, vec![active.clone()]);
    for status in ["draft", "active", "draft"] {
        ok(w.order_as(
            "AU",
            json!([{ "op": "update", "id": early, "types": { TEMPLATE: { "status": status } } }]),
        ));
        assert!(w.handle("N").get(early).is_ok(), "N reads it ({status})");
        assert!(
            w.handle("N").get(&early_asset).is_ok(),
            "N reads its asset ({status})"
        );
    }
    assert_eq!(w.obj(early).unwrap().rooms, vec![active.clone()]);
    // but a user cannot ask for documents with it
    w.set_content(
        early,
        json!({ "mediaType": "text/x-typst", "filename": "early.typ" }),
    );
    assert_eq!(
        err(w.call(
            "N",
            "request",
            json!({ "template": early, "object": s.doc })
        ))["error_id"],
        "tpl.template_inactive"
    );
    // an object keeps its last room; the rule's own placement is not removed by hand
    w.guardian("G");
    let e = err(w.order_as(
        "G",
        json!([{ "op": "remove", "id": early, "room": "tpl/active" }]),
    ));
    assert_eq!(e["error_id"], "object.last_room");
    let e = err(w.order_as(
        "G",
        json!([{ "op": "remove", "id": s.t, "room": "tpl/active" }]),
    ));
    assert_eq!(e["error_id"], "placement.owned");
    // a second draft placed by hand in tpl and tpl/active: writing its status leaves the
    // placement made by hand where it is
    let second = w.object(
        &[(TEMPLATE, json!({ "name": "Second", "status": "draft" }))],
        &[&tpl, &active],
    );
    ok(w.order_as(
        "AU",
        json!([{ "op": "update", "id": second, "types": { TEMPLATE: { "status": "draft" } } }]),
    ));
    let rooms = w.obj(&second).unwrap().rooms;
    assert!(rooms.contains(&tpl) && rooms.contains(&active), "{rooms:?}");
    // an asset an author creates with the room tpl/active is readable to users, though its
    // template is a draft they cannot read
    let third = w.object(
        &[(TEMPLATE, json!({ "name": "Third", "status": "draft" }))],
        &[&tpl],
    );
    let r = ok(w.order_as(
        "AU",
        json!([{ "op": "create", "ref": "a", "room": "tpl/active",
                 "types": { ASSET: { "name": "x.png" } } },
               { "op": "link", "reference": "tpl:Asset.template", "from": "a", "to": third }]),
    ));
    let loose = r["a"].as_str().unwrap();
    assert!(w.handle("N").get(&third).is_err());
    assert!(w.handle("N").get(loose).is_ok());
    // remove from a room the object is not in
    let e = err(w.order_as(
        "G",
        json!([{ "op": "remove", "id": second, "room": s.docs }]),
    ));
    assert_eq!(e["error_id"], "object.not_in_room");
    // a placement by hand next to the rule's own: removing it by hand works, and the object
    // stays in tpl/active through the rule
    ok(w.order_as(
        "G",
        json!([{ "op": "place", "id": s.t, "room": "tpl/active" }]),
    ));
    ok(w.order_as(
        "G",
        json!([{ "op": "remove", "id": s.t, "room": "tpl/active" }]),
    ));
    assert!(w.obj(&s.t).unwrap().rooms.contains(&active));
    let e = err(w.order_as(
        "G",
        json!([{ "op": "remove", "id": s.t, "room": "tpl/active" }]),
    ));
    assert_eq!(e["error_id"], "placement.owned");
}

fn t15(cat: &Catalog) {
    let s = setup(cat);
    let w = &s.w;
    w.account("D");
    w.assign("D", "tpl:renderer", None);
    let job = |obj: &str| {
        ok(request(&s, "N", obj))["job"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let (a1, a2) = (job(&s.doc), job(&s.doc2));
    let (b1, b2) = (job(&s.doc), job(&s.doc2));
    let tpl = w.room("tpl");
    // b1 and b2 lie where earlier versions left jobs
    w.move_to(&b1, &[&tpl]);
    w.move_to(&b2, &[&tpl]);
    w.put_upload("D", "upl_d", b"%PDF-1.7".to_vec());
    w.put_upload("D", "upl_big", vec![0; (16 << 20) + 1]);
    w.put_upload("N", "upl_n", b"%PDF-1.7".to_vec());
    for j in [&a1, &a2, &b1, &b2] {
        let input = ok(w.call("D", "jobInput", json!({ "id": j })));
        assert_eq!(input["worker"], "templates");
    }
    // the requester reads the inputs of its own open job, as in 0.1.9
    let own = ok(w.call("N", "jobInput", json!({ "id": a2 })));
    assert_eq!(own, ok(w.call("D", "jobInput", json!({ "id": a2 }))));
    // too large
    let e = err(w.call(
        "D",
        "store",
        json!({ "id": a2, "status": "done", "upload": "upl_big", "mediaType": "application/pdf" }),
    ));
    assert_eq!(e["error_id"], "tpl.result_too_large");
    // the requester cannot report
    let e = err(w.call(
        "N",
        "store",
        json!({ "id": a2, "status": "done", "upload": "upl_n", "mediaType": "application/pdf" }),
    ));
    assert_eq!(e["error_id"], "tpl.not_a_renderer");
    let e = err(w.call(
        "N",
        "fail",
        json!({ "id": a2, "status": "failed", "errorId": "x", "description": "y" }),
    ));
    assert_eq!(e["error_id"], "tpl.not_a_renderer");
    // an old job in the room tpl: the requester does not read it at all
    for (op, params) in [
        ("jobInput", json!({ "id": b2 })),
        (
            "store",
            json!({ "id": b2, "status": "done", "upload": "upl_n", "mediaType": "application/pdf" }),
        ),
        (
            "fail",
            json!({ "id": b2, "status": "failed", "errorId": "x", "description": "y" }),
        ),
    ] {
        assert_eq!(
            err(w.call("N", op, params))["error_id"],
            "tpl.not_found",
            "{op}"
        );
    }
    for (stored, failed) in [(&a1, &a2), (&b1, &b2)] {
        let r = ok(w.call("D", "store", json!({ "id": stored, "status": "done", "upload": "upl_d", "mediaType": "application/pdf" })));
        let doc = w.obj(r["document"].as_str().unwrap()).unwrap();
        assert_eq!(doc.rooms, vec![s.docs.clone()]);
        assert!(doc.types.iter().any(|t| t == "tpl:Generated"));
        assert_eq!(w.obj(stored).unwrap().parts[JOB]["state"], "done");
        let r = ok(w.call(
            "D",
            "fail",
            json!({ "id": failed, "status": "failed", "errorId": "x", "description": "y" }),
        ));
        assert_eq!(r["state"], "failed");
    }
    // counter-check: rights at tpl reach only rooms below it
    let outside = w.add_room("N", ROOT);
    let c = job(&s.doc);
    w.move_to(&c, &[&outside]);
    assert!(w.handle("D").get(&c).is_err());
}

fn t16(cat: &Catalog) {
    let s = setup(cat);
    let w = &s.w;
    ok(request(&s, "N", &s.doc));
    ok(request(&s, "M", &s.doc));
    let all = |who: &str| {
        ok(w.handle(who).query(JOB, &json!({ "where": "" })))["items"]
            .as_array()
            .unwrap()
            .len()
    };
    // (a) assigned the usual way, with the profile's rooms: nothing
    w.account("Q");
    w.assign("Q", "tpl:requester", None);
    assert_eq!(all("Q"), 0);
    assert!(w.in_room(&w.room("tpl/active"), JOB).is_empty());
    // (b) the hole the documentation warns about: assigned at a room above the request rooms
    for (i, room) in [w.room("tpl/requests"), w.room("tpl"), ROOT.to_string()]
        .iter()
        .enumerate()
    {
        let q = format!("Q2{i}");
        w.account(&q);
        w.assign(&q, "tpl:requester", Some(room));
        assert_eq!(all(&q), 2, "{q} at {room}");
    }
}

/// The index of the keeper row with these arts at this room.
pub(super) fn keeper_row(cat: &Catalog, art: &[&str], room: &str) -> usize {
    cat.profile(KEEPER)
        .unwrap()
        .rights
        .iter()
        .position(|r| r.art == art && r.room == room)
        .unwrap()
}

#[test]
fn t04_a_first_request_makes_the_room_and_the_assignment() {
    t04(&Catalog::load());
}
#[test]
fn t05_later_calls_reuse_room_and_assignment() {
    t05(&Catalog::load());
}
#[test]
fn t06_an_existing_room_gets_the_assignment() {
    t06(&Catalog::load());
}
#[test]
fn t07_one_room_per_account() {
    t07(&Catalog::load());
}
#[test]
fn t08_only_done_or_failed_jobs_go() {
    t08(&Catalog::load());
}
#[test]
fn t09_target_room_in_three_steps() {
    t09(&Catalog::load());
}
#[test]
fn t10_a_missing_module_room() {
    t10(&Catalog::load());
}
#[test]
fn t11_upgrade_stock_moves_jobs_and_runs() {
    t11(&Catalog::load());
}
#[test]
fn t12_upgrade_stock_in_budgeted_calls() {
    t12(&Catalog::load());
}
#[test]
fn t13_upgrade_stock_is_repeatable() {
    t13(&Catalog::load());
}
#[test]
fn t14_profile_rows_replace_the_old_conditions() {
    t14(&Catalog::load());
}
#[test]
fn t15_the_drone_reaches_request_rooms() {
    t15(&Catalog::load());
}
#[test]
fn t16_requester_assigned_by_hand() {
    t16(&Catalog::load());
}

#[test]
fn t17_every_keeper_row_is_needed() {
    let cat = Catalog::load();
    let cases: [Case; 13] = [
        ("T04", t04),
        ("T05", t05),
        ("T06", t06),
        ("T07", t07),
        ("T08", t08),
        ("T09", t09),
        ("T10", t10),
        ("T11", t11),
        ("T12", t12),
        ("T13", t13),
        ("T14", t14),
        ("T15", t15),
        ("U-marks", super::upgrade::marks_case),
    ];
    let kernel = [
        "rights.denied",
        "placement.denied",
        "grant.beyond_own",
        "object.not_found",
    ];
    let rows = cat.profile(KEEPER).unwrap().rights.len();
    assert_eq!(rows, 10, "K1 to K10");
    for k in 0..rows {
        let copy = cat.without_row(KEEPER, k);
        let mut failed = vec![];
        for (name, case) in cases {
            if let Err(p) = catch_unwind(AssertUnwindSafe(|| case(&copy))) {
                let msg = p
                    .downcast_ref::<String>()
                    .cloned()
                    .or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string()))
                    .unwrap_or_default();
                if kernel.iter().any(|e| msg.contains(e)) {
                    failed.push(name);
                }
            }
        }
        assert!(
            !failed.is_empty(),
            "no case notices the missing keeper row K{}",
            k + 1
        );
    }
}

#[test]
fn t18_the_carrier_must_hold_what_it_grants() {
    let cat = Catalog::load();
    let k7 = keeper_row(&cat, &["delete"], "tpl/requests");
    let s = setup(&cat.without_row(KEEPER, k7));
    let before = s.w.snapshot_ids();
    assert_eq!(
        err(request(&s, "N", &s.doc))["error_id"],
        "grant.beyond_own"
    );
    assert_eq!(s.w.snapshot_ids(), before, "nothing written");
}

#[test]
fn v3_a_failing_operation_leaves_nothing_behind() {
    let cat = Catalog::load();
    let k6 = keeper_row(&cat, &["grant"], "tpl/requests");
    let s = setup(&cat.without_row(KEEPER, k6));
    let e = err(request(&s, "N", &s.doc));
    assert_eq!(e["error_id"], "rights.denied");
    assert!(
        s.w.rooms_named("N").is_empty(),
        "the room created in the first order is gone"
    );
    assert!(s.w.in_room(&s.w.room("tpl/requests"), JOB).is_empty());
}

#[test]
fn v4_visibility_of_rooms() {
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

#[test]
fn the_catalog_has_no_conditions() {
    let cat = Catalog::load();
    assert_eq!(cat.module, "tpl");
    // the module version in i3cm/module.ts and the crate version move together
    assert_eq!(cat.version, env!("CARGO_PKG_VERSION"));
    assert_eq!(cat.rooms, vec!["tpl", "tpl/active", "tpl/requests"]);
    // only the delete hook: no lifecycle hook holds a new version back
    assert_eq!(cat.hooks.len(), 1);
    assert!(cat.hooks.iter().all(|h| h.type_.is_some()));
    for p in cat.profiles.iter().filter(|p| p.name.starts_with("tpl:")) {
        for r in &p.rights {
            assert!(r.when.is_none(), "{} has a condition", p.name);
            assert_eq!(r.sign, "+", "{} has a denying row", p.name);
            // only `requester` acts where it is assigned
            assert_eq!(
                r.room.is_empty(),
                p.name == "tpl:requester",
                "{} and the room of its rows",
                p.name
            );
        }
    }
}

#[test]
fn an_invited_agent_gets_no_requester_from_the_module() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    user(w, "AG");
    w.delegated("AG");
    let before = w.snapshot_ids();
    let e = err(request(&s, "AG", &s.doc));
    assert_eq!(e["error_id"], "tpl.requester_reserved");
    assert_eq!(e["status"], 409);
    assert_eq!(w.snapshot_ids(), before, "nothing written, no room");
    let e = err(w.call(
        "AG",
        "startRun",
        json!({ "template": s.t, "type": DOCUMENT, "where": "batch = 'b'" }),
    ));
    assert_eq!(e["error_id"], "tpl.requester_reserved");
    // a tenant administrator makes the room and assigns tpl:requester there; then it works
    let room = w.add_room("AG", &w.room("tpl/requests"));
    w.assign("AG", "tpl:requester", Some(&room));
    let job = ok(request(&s, "AG", &s.doc))["job"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(w.in_room(&room, JOB).contains(&job));
    assert!(w.handle("AG").get(&job).is_ok());
}
