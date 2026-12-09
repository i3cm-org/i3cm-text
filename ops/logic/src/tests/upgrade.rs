//! `upgradeStock` against the stateful test host: who may call it, a mixed stock, frozen objects,
//! a failing write, its mark, a failing mark and `retryFailed`.

use serde_json::{Value, json};

use super::catalog::Catalog;
use super::rooms::{
    Setup, err, ok, old, request, requester_count, setup, the_room, total, upgrade_all,
};
use super::world::World;
use crate::{ASSET, DOCUMENT, GENERATED, Host, JOB, RUN, SETTINGS, TEMPLATE, UPGRADE_FAILURE};

fn marks(w: &World) -> Vec<(String, String, Option<String>)> {
    let tpl = w.room("tpl");
    w.in_room(&tpl, UPGRADE_FAILURE)
        .into_iter()
        .map(|id| {
            let p = w.obj(&id).unwrap().parts[UPGRADE_FAILURE].clone();
            (
                p["objectId"].as_str().unwrap().to_string(),
                p["step"].as_str().unwrap().to_string(),
                p.get("cause").and_then(Value::as_str).map(String::from),
            )
        })
        .collect()
}

fn call(w: &World, params: Value) -> Result<Value, String> {
    w.call("A", "upgradeStock", params)
}

#[test]
fn only_module_administrators_call_it() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    old(w, JOB, "done", "N");
    w.account("AU");
    w.assign("AU", "tpl:author", None);
    let before = w.snapshot_ids();
    for who in ["N", "AU"] {
        let e = err(w.call(who, "upgradeStock", json!({})));
        assert_eq!(e["error_id"], "rights.denied", "{who}");
        assert_eq!(e["status"], 404);
    }
    assert_eq!(w.snapshot_ids(), before, "nothing written");
    // tpl:admin assigned at the room tpl itself, and a tenant administrator
    w.account("A2");
    w.assign("A2", "tpl:admin", Some(&w.room("tpl")));
    ok(w.call("A2", "upgradeStock", json!({})));
    w.account("G");
    w.guardian("G");
    ok(w.call("G", "upgradeStock", json!({})));
}

#[test]
fn bad_parameters() {
    let s = setup(&Catalog::load());
    for params in [
        json!({ "next": "jobs" }),
        json!({ "next": { "step": "nowhere" } }),
        json!({ "next": { "step": "jobs", "extra": 1 } }),
        json!({ "next": { "step": "jobs", "skip": "x" } }),
        json!({ "next": { "step": "jobs", "failed": 1, "failedIds": [] } }),
        json!({ "retryFailed": "yes" }),
        json!({ "retryFailed": true, "next": { "step": "jobs", "after": null } }),
        json!({ "limit": 0 }),
        json!({ "limit": 101 }),
        json!({ "limit": "10" }),
        json!({ "next": { "step": "jobs", "causes": { "lock.held": "x" } } }),
        json!({ "next": { "step": "jobs", "seen": "x" } }),
    ] {
        let e = err(call(&s.w, params.clone()));
        assert_eq!(e["error_id"], "tpl.bad_params", "{params}");
        assert_eq!(e["status"], 400);
    }
}

#[test]
fn a_missing_module_room() {
    let s = setup(&Catalog::load());
    s.w.forget_module_room("tpl/requests");
    let e = err(call(&s.w, json!({})));
    assert_eq!(e["error_id"], "tpl.no_module_room");
    assert_eq!(e["params"]["room"], "tpl/requests");
}

#[test]
fn a_mixed_stock() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let tpl = w.room("tpl");
    // N asked for a document under 0.2.0 already: its room and assignment exist
    ok(request(&s, "N", &s.doc));
    let n_room = the_room(w, "N");
    assert_eq!(requester_count(w, "N"), 1);
    // the stock of 0.1.9: jobs and runs, a frozen job, an orphan, settings, a draft template and
    // a document made from a template (filed in tpl because its job concerned no object)
    let j1 = old(w, JOB, "done", "N");
    let frozen = old(w, JOB, "done", "M");
    w.freeze(&frozen);
    let orphan = old(w, RUN, "", "GONE");
    let r1 = old(w, RUN, "", "M");
    let settings = w.object(&[(SETTINGS, json!({}))], &[&tpl]);
    let draft = w.object(&[(TEMPLATE, json!({ "status": "draft" }))], &[&tpl]);
    let generated = w.object(
        &[(DOCUMENT, json!({ "title": "x" })), (GENERATED, json!({}))],
        &[&tpl],
    );
    let answers = upgrade_all(w, json!({}));
    assert_eq!(total(&answers, "jobs", "moved"), 2);
    assert_eq!(total(&answers, "jobs", "frozen"), 1);
    assert_eq!(total(&answers, "runs", "moved"), 1);
    assert_eq!(total(&answers, "runs", "orphans"), 1);
    let last = answers.last().unwrap();
    assert_eq!(last["failed"], 0);
    assert!(last.get("failedIds").is_none());
    // N's old job went into its existing room: still one room and one assignment
    assert_eq!(the_room(w, "N"), n_room);
    assert!(w.in_room(&n_room, JOB).contains(&j1));
    assert_eq!(requester_count(w, "N"), 1);
    // M gets a room, without an assignment; the frozen job moved too
    let m_room = the_room(w, "M");
    assert_eq!(requester_count(w, "M"), 0);
    assert!(w.in_room(&m_room, JOB).contains(&frozen));
    assert!(w.in_room(&m_room, RUN).contains(&r1));
    assert!(w.obj(&frozen).unwrap().frozen);
    // what stays in tpl
    for id in [&settings, &draft, &generated, &orphan, &s.t] {
        assert!(w.obj(id).unwrap().rooms.contains(&tpl), "{id} stays in tpl");
    }
    assert!(w.in_room(&tpl, JOB).is_empty());
    // M reads its job only after its next request
    assert!(w.handle("M").get(&frozen).is_err());
    ok(request(&s, "M", &s.doc));
    assert!(w.handle("M").get(&frozen).is_ok());
}

#[test]
fn the_report_reads_in_a_call_of_its_own() {
    let s = setup(&Catalog::load());
    old(&s.w, JOB, "done", "N");
    let answers = upgrade_all(&s.w, json!({}));
    assert_eq!(answers.len(), 2);
    assert_eq!(answers[0]["next"]["step"], "report");
    assert_eq!(answers[1]["jobs"]["moved"], 0);
    // with nothing to move, one call does it all
    let answers = upgrade_all(&s.w, json!({}));
    assert_eq!(answers.len(), 1);
}

/// A failing write, its mark, passing over in later runs and `retryFailed`. Also a case of the
/// check that every keeper row is needed (K10 writes the mark).
pub(super) fn marks_case(cat: &Catalog) {
    let s: Setup = setup(cat);
    let w = &s.w;
    let a = old(w, JOB, "done", "N");
    let locked = old(w, JOB, "open", "N");
    let c = old(w, JOB, "done", "M");
    w.fail_write(&locked, Some("lock.held"));
    let before = w.snapshot_ids();
    // (1) the write fails: nothing of the call is written, `next` names the object in `skip`
    let e = err(call(w, json!({})));
    assert_eq!(e["error_id"], "tpl.upgrade_object_failed");
    assert_eq!(e["status"], 409);
    assert_eq!(e["params"]["id"], locked);
    assert_eq!(e["params"]["step"], "jobs");
    assert_eq!(e["params"]["cause"]["error_id"], "lock.held");
    // the cause carries the kernel's id and the start of its description, nothing else
    assert_eq!(
        e["params"]["cause"]
            .as_object()
            .unwrap()
            .keys()
            .collect::<Vec<_>>(),
        vec!["description", "error_id"]
    );
    assert_eq!(
        e["params"]["next"],
        json!({ "step": "jobs", "after": null, "skip": [{ "step": "jobs", "id": locked, "cause": "lock.held" }] })
    );
    assert_eq!(w.snapshot_ids(), before, "nothing written");
    // (2) with that next: the object is passed over and marked, the others move
    let r = ok(call(w, json!({ "next": e["params"]["next"] })));
    assert_eq!(r["jobs"]["moved"], 2);
    assert_eq!(r["failed"], 1);
    assert_eq!(r["failedIds"], json!([locked]));
    assert_eq!(r["failures"]["marked"], 1);
    assert_eq!(
        marks(w),
        vec![(locked.clone(), "jobs".into(), Some("lock.held".into()))]
    );
    assert!(w.in_room(&the_room(w, "N"), JOB).contains(&a));
    assert!(w.in_room(&the_room(w, "M"), JOB).contains(&c));
    // the last answer counts the marks
    let last = upgrade_all(w, json!({ "next": r["next"] }));
    let last = last.last().unwrap();
    assert_eq!(last["failed"], 1);
    assert_eq!(last["failedIds"], json!([locked]));
    // (3) a later run passes the marked object over without trying it, and marks it once
    let again = upgrade_all(w, json!({}));
    assert_eq!(total(&again, "jobs", "moved"), 0);
    assert_eq!(again[0]["failed"], 1);
    assert_eq!(again.last().unwrap()["failed"], 1);
    assert_eq!(marks(w).len(), 1);
    assert!(w.in_room(&w.room("tpl"), JOB).contains(&locked));
    // (4) the lock is gone; retryFailed deletes the mark and moves the job
    w.fail_write(&locked, None);
    let retry = upgrade_all(w, json!({ "retryFailed": true }));
    assert_eq!(retry[0]["failures"]["cleared"], 1);
    assert_eq!(total(&retry, "jobs", "moved"), 1);
    assert_eq!(retry.last().unwrap()["failed"], 0);
    assert!(marks(w).is_empty());
    assert!(w.in_room(&the_room(w, "N"), JOB).contains(&locked));
}

#[test]
fn a_failing_object_is_marked_and_passed_over() {
    marks_case(&Catalog::load());
}

#[test]
fn a_failing_mark() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let locked = old(w, JOB, "done", "N");
    let other = old(w, JOB, "done", "M");
    w.fail_write(&locked, Some("lock.held"));
    let e = err(call(w, json!({})));
    w.fail_create(UPGRADE_FAILURE, Some("integrity.violated"));
    let before = w.snapshot_ids();
    let e = err(call(w, json!({ "next": e["params"]["next"] })));
    assert_eq!(e["error_id"], "tpl.upgrade_mark_failed");
    assert_eq!(e["status"], 409);
    assert_eq!(e["params"]["id"], locked);
    assert_eq!(e["params"]["next"]["skip"][0]["unmarked"], true);
    assert_eq!(w.snapshot_ids(), before, "nothing written");
    // passed over without a mark, and listed
    let r = ok(call(w, json!({ "next": e["params"]["next"] })));
    assert_eq!(r["failures"]["unmarked"], 1);
    assert_eq!(r["unmarkedIds"], json!([locked]));
    assert_eq!(r["failed"], 1);
    assert_eq!(r["jobs"]["moved"], 1);
    assert!(marks(w).is_empty());
    assert!(w.in_room(&the_room(w, "M"), JOB).contains(&other));
    // without a mark, the next run tries it again
    w.fail_create(UPGRADE_FAILURE, None);
    w.fail_write(&locked, None);
    let again = upgrade_all(w, json!({}));
    assert_eq!(total(&again, "jobs", "moved"), 1);
    assert!(w.in_room(&w.room("tpl"), JOB).is_empty());
}

#[test]
fn two_failures_in_one_call() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let first = old(w, JOB, "done", "N");
    let second = old(w, RUN, "", "M");
    w.fail_write(&first, Some("lock.held"));
    w.fail_write(&second, Some("lock.held"));
    let e = err(call(w, json!({})));
    assert_eq!(e["params"]["id"], first);
    // the call after marks the first and fails at the second: nothing written, both in skip
    let e = err(call(w, json!({ "next": e["params"]["next"] })));
    assert_eq!(e["params"]["id"], second);
    assert_eq!(e["params"]["step"], "runs");
    assert!(marks(w).is_empty());
    let skip = e["params"]["next"]["skip"].as_array().unwrap().clone();
    assert_eq!(skip.len(), 2);
    let answers = upgrade_all(w, json!({ "next": e["params"]["next"] }));
    assert_eq!(marks(w).len(), 2);
    assert_eq!(answers.last().unwrap()["failed"], 2);
}

#[test]
fn budget_and_paging() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    for i in 0..230 {
        old(w, JOB, "done", if i % 3 == 0 { "N" } else { "M" });
    }
    for _ in 0..30 {
        old(w, RUN, "", "N");
    }
    w.short_pages(7);
    let answers = upgrade_all(w, json!({}));
    for a in &answers {
        let n = a["jobs"]["moved"].as_u64().unwrap() + a["runs"]["moved"].as_u64().unwrap();
        assert!(n <= crate::upgrade::OBJECTS_PER_CALL as u64);
    }
    assert_eq!(total(&answers, "jobs", "moved"), 230);
    assert_eq!(total(&answers, "runs", "moved"), 30);
    assert!(w.in_room(&w.room("tpl"), JOB).is_empty());
    assert!(w.in_room(&w.room("tpl"), RUN).is_empty());
    // the next of every answer but the last names a step and a position
    for a in &answers[..answers.len() - 1] {
        assert!(a["next"]["step"].is_string());
    }
}

#[test]
fn a_transient_error_is_passed_on() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let job = old(w, JOB, "done", "N");
    w.fail_write(&job, Some("order.retry"));
    let e = err(call(w, json!({})));
    assert_eq!(e["error_id"], "order.retry");
    assert!(e.get("params").and_then(|p| p.get("next")).is_none());
    // repeated unchanged once the lock is free: moved, nothing marked
    w.fail_write(&job, None);
    let answers = upgrade_all(w, json!({}));
    assert_eq!(total(&answers, "jobs", "moved"), 1);
    assert!(marks(w).is_empty());
}

#[test]
fn systemic_errors_are_passed_on_and_never_marked() {
    for id in [
        "rights.denied",
        "placement.denied",
        "room.unknown",
        "module.upgrade_pending",
        "grant.beyond_own",
    ] {
        let s = setup(&Catalog::load());
        let w = &s.w;
        let job = old(w, JOB, "done", "N");
        w.fail_write(&job, Some(id));
        let e = err(call(w, json!({})));
        assert_eq!(e["error_id"], id);
        assert!(marks(w).is_empty());
    }
}

#[test]
fn the_same_error_three_times_stops_the_run() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let jobs: Vec<String> = (0..4).map(|_| old(w, JOB, "done", "N")).collect();
    for j in &jobs {
        w.fail_write(j, Some("version.changed"));
    }
    let e = err(call(w, json!({})));
    assert_eq!(e["error_id"], "tpl.upgrade_object_failed");
    let e = err(call(w, json!({ "next": e["params"]["next"] })));
    assert_eq!(e["error_id"], "tpl.upgrade_object_failed");
    assert_eq!(e["params"]["next"]["causes"]["version.changed"], 2);
    let before = w.snapshot_ids();
    let e = err(call(w, json!({ "next": e["params"]["next"] })));
    assert_eq!(e["error_id"], "tpl.upgrade_systemic");
    assert_eq!(e["status"], 409);
    assert_eq!(e["params"]["cause"]["error_id"], "version.changed");
    assert_eq!(e["params"]["count"], 3);
    assert!(e["params"].get("next").is_none());
    assert!(e["hint"].as_str().unwrap().contains("without retryFailed"));
    assert_eq!(w.snapshot_ids(), before, "nothing written");
    // the cause fixed: a new run without next and without retryFailed moves them all
    for j in &jobs {
        w.fail_write(j, None);
    }
    let answers = upgrade_all(w, json!({}));
    assert_eq!(total(&answers, "jobs", "moved"), 4);
    assert_eq!(answers.last().unwrap()["failed"], 0);
}

#[test]
fn held_locks_never_stop_the_run() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let jobs: Vec<String> = (0..4).map(|_| old(w, JOB, "open", "N")).collect();
    for j in &jobs {
        w.fail_write(j, Some("lock.held"));
    }
    let mut next = Value::Null;
    for n in 1..=4 {
        let e = err(call(w, json!({ "next": next })));
        assert_eq!(e["error_id"], "tpl.upgrade_object_failed", "failure {n}");
        assert!(e["params"]["next"].get("causes").is_none());
        next = e["params"]["next"].clone();
    }
    // the fifth call marks all four and goes on
    let answers = upgrade_all(w, json!({ "next": next }));
    assert_eq!(marks(w).len(), 4);
    assert_eq!(answers.last().unwrap()["failed"], 4);
}

#[test]
fn limit_lowers_the_objects_per_call() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    for _ in 0..60 {
        old(w, JOB, "done", "N");
    }
    // default 50
    let first = ok(call(w, json!({})));
    assert_eq!(first["jobs"]["moved"], 50);
    let answers = upgrade_all(w, json!({ "limit": 3 }));
    assert_eq!(answers[0]["jobs"]["moved"], 3);
    assert_eq!(total(&answers, "jobs", "moved"), 10);
}

#[test]
fn one_call_creates_the_rooms_of_several_accounts() {
    // local references hold for the whole module order: each new room needs its own
    let s = setup(&Catalog::load());
    let w = &s.w;
    for a in ["A1", "A2", "A3"] {
        w.account(a);
        old(w, JOB, "done", a);
    }
    let first = ok(call(w, json!({})));
    assert_eq!(first["jobs"]["moved"], 3);
    assert!(w.in_room(&w.room("tpl"), JOB).is_empty());
}

#[test]
fn at_most_twenty_request_rooms_per_call() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    for i in 0..25 {
        let a = format!("P{i:02}");
        w.account(&a);
        old(w, JOB, "done", &a);
    }
    let first = ok(call(w, json!({})));
    assert_eq!(first["jobs"]["moved"], 20);
    assert_eq!(first["more"], true);
    let rest = upgrade_all(w, json!({ "next": first["next"] }));
    assert_eq!(total(&rest, "jobs", "moved"), 5);
    assert!(w.in_room(&w.room("tpl"), JOB).is_empty());
}

#[test]
fn a_call_stops_after_its_time() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let orphan = old(w, JOB, "done", "GONE");
    for _ in 0..30 {
        old(w, JOB, "done", "N");
    }
    // each reading of the clock moves it on by one second: a few objects per call
    w.tick_ms(1_000);
    let answers = upgrade_all(w, json!({}));
    assert!(answers.len() > 3, "{}", answers.len());
    for a in &answers {
        assert!(a["jobs"]["moved"].as_u64().unwrap() <= 6);
    }
    assert_eq!(total(&answers, "jobs", "moved"), 30);
    // the orphan stays and is counted once, although calls stopped within its page
    assert_eq!(total(&answers, "jobs", "orphans"), 1);
    assert_eq!(w.in_room(&w.room("tpl"), JOB), vec![orphan]);
}

/// The stock of 0.1.9 as the kernel's rules run finds it after the upgrade: templates in every
/// status, some frozen, with assets, all only in `tpl`.
fn old_templates(w: &World) -> Vec<(String, String, &'static str)> {
    let tpl = w.room("tpl");
    let mut out = vec![];
    for (i, status) in ["draft", "active", "retired", "active", "active"]
        .into_iter()
        .enumerate()
    {
        let t = w.object(
            &[(
                TEMPLATE,
                json!({ "name": format!("T{i}"), "status": status }),
            )],
            &[&tpl],
        );
        let a = w.part_of(&t, "assets", &[(ASSET, json!({ "name": "logo.png" }))]);
        if i >= 3 {
            w.freeze(&t);
        }
        out.push((t, a, status));
    }
    out
}

#[test]
fn the_rules_run_places_the_active_templates_of_the_old_stock() {
    let w = World::with_catalog(Catalog::load());
    let old = old_templates(&w);
    w.rules_run().expect("the rules run goes through");
    let active = w.room("tpl/active");
    for (t, a, status) in &old {
        let there = w.in_room(&active, TEMPLATE).contains(t);
        assert_eq!(there, *status == "active", "{t} {status}");
        // assets follow their template as parts
        assert_eq!(w.in_room(&active, ASSET).contains(a), there);
        assert!(w.obj(t).unwrap().rooms.contains(&w.room("tpl")));
    }
    // a user reads the active ones, also the frozen ones
    w.account("U");
    w.assign("U", "tpl:user", None);
    for (t, _, status) in &old {
        assert_eq!(w.handle("U").get(t).is_ok(), *status == "active");
    }
    // the rule takes its placement back without `remove`
    let (t, _, _) = &old[1];
    w.set_attr(t, TEMPLATE, "status", json!("retired"));
    w.rules_run().unwrap();
    assert!(!w.in_room(&active, TEMPLATE).contains(t));
    // a second run changes nothing
    let before = w.snapshot_ids();
    w.rules_run().unwrap();
    assert_eq!(w.snapshot_ids(), before);
}

#[test]
fn an_active_template_with_a_type_of_another_module_holds_the_rules_run() {
    let w = World::with_catalog(Catalog::load());
    old_templates(&w);
    let tpl = w.room("tpl");
    // a template that carries a second explicit type: the carrier has `place` in `tpl/active`
    // for `tpl:Template` only
    w.object(
        &[
            (TEMPLATE, json!({ "name": "Tagged", "status": "active" })),
            ("x:Tag", json!({})),
        ],
        &[&tpl],
    );
    let e: Value = serde_json::from_str(&w.rules_run().unwrap_err()).unwrap();
    assert_eq!(e["error_id"], "placement.denied");
    // nothing of the run is kept
    assert!(w.in_room(&w.room("tpl/active"), TEMPLATE).is_empty());
}

#[test]
fn seen_stays_within_one_page_over_many_stops() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    for _ in 0..130 {
        old(w, JOB, "done", "N");
    }
    // five objects per call, all in the first page of 100: many stops within one page
    w.tick_ms(1_000);
    let mut params = json!({ "limit": 100 });
    let mut calls = 0;
    loop {
        let r = ok(call(w, params.clone()));
        calls += 1;
        let Some(next) = r.get("next") else { break };
        let seen = next
            .get("seen")
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        assert!(seen <= 100, "seen {seen} after call {calls}");
        params = json!({ "next": next, "limit": 100 });
        assert!(calls < 60);
    }
    assert!(calls > 21, "{calls}");
    assert!(w.in_room(&w.room("tpl"), JOB).is_empty());
}
