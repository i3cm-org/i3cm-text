//! `upgradeStock` against the stateful test host: who may call it, the settings, the runs of 0.1,
//! the jobs of 0.2, the marks, a failing write, its mark, a failing mark and `retryFailed`.
//!
//! The case names U01 and on are local to this file; they only name the cases.

use serde_json::{Value, json};

use super::catalog::Catalog;
use super::rooms::{Setup, err, ok, setup, the_room};
use super::world::{ROOT, World};
use crate::{
    ASSET, CONFIG, DOCUMENT, EDITION, GENERATED, Host, JOB, RENDERING, RENDERING_FAILURE, RETIRED,
    RUN, RUN_REPORT, SETTINGS, TASK, TEMPLATE, UPGRADE_FAILURE,
};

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
        assert!(answers.len() < 80, "upgradeStock does not end");
        let limit = params.get("limit").cloned();
        params = json!({ "next": r["next"] });
        if let Some(l) = limit {
            params["limit"] = l;
        }
    }
}

/// The sum of one counter over all answers, e.g. `"jobs.converted"` or `"jobs.dropped.failed"`.
pub(super) fn total(answers: &[Value], path: &str) -> u64 {
    answers
        .iter()
        .map(|a| path.split('.').fold(a, |v, k| &v[k]).as_u64().unwrap_or(0))
        .sum()
}

/// A run of 0.1: in the room `tpl`.
pub(super) fn old_run(w: &World, by: &str) -> String {
    let tpl = w.room("tpl");
    let id = w.object(&[(RUN, json!({ "filter": "@x:all", "total": 1 }))], &[&tpl]);
    w.link(&id, "requestedBy", by);
    id
}

/// A job of 0.2 as `request` left it, with its data; `state` open, done or failed.
pub(super) fn job(s: &Setup, state: &str, by: &str) -> String {
    let w = &s.w;
    let tpl = w.room("tpl");
    let id = w.object(
        &[(
            JOB,
            json!({ "state": state, "worker": "templates", "requestedAt": "2026-11-01T09:00:00Z",
                "documentDate": "2026-11-02", "templateHash": "sha256:t", "dataHash": "sha256:d",
                "attempts": 1, "title": "Old letter", "targetRoom": s.docs }),
        )],
        &[&tpl],
    );
    w.link(&id, "template", &s.t);
    w.link(&id, "requestedBy", by);
    w.link(&id, "subjects", &s.doc);
    w.set_text(&id, "tpl:data", r#"{"number":"1"}"#);
    id
}

/// The documents waiting for their rendering in a room.
fn waiting(w: &World, room: &str) -> Vec<String> {
    w.in_room(room, RENDERING)
}

fn jobs_left(w: &World) -> usize {
    w.in_room(&w.room("tpl"), JOB).len()
}

#[test]
fn u11_only_module_administrators_call_it() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    job(&s, "done", "N");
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

pub(super) fn u01(cat: &Catalog) {
    let s = setup(cat);
    let w = &s.w;
    // the template hash of the job is that of edition 1 as the step `templates` recorded it
    w.set_attr(&s.e, EDITION, "legacyHash", json!("sha256:t"));
    let j = job(&s, "open", "N");
    w.set_text(&j, "tpl:error", "worker.budget: too slow");
    let answers = upgrade_all(w, json!({}));
    assert_eq!(total(&answers, "jobs.converted"), 1);
    assert!(w.obj(&j).is_none(), "the job is gone");
    let docs = waiting(w, &s.docs);
    assert_eq!(docs.len(), 1);
    let d = w.obj(&docs[0]).unwrap();
    assert_eq!(
        d.parts[DOCUMENT],
        json!({ "title": "Old letter", "documentDate": "2026-11-02" })
            .as_object()
            .unwrap()
            .clone()
    );
    // the step `documents` brought it on to its edition: the fields of 0.4 are gone, the
    // attempts start anew with the kernel
    let r = &d.parts[RENDERING];
    for k in ["state", "templateHash", "attempts", "errorId"] {
        assert!(r.get(k).is_none_or(Value::is_null), "{k}");
    }
    assert_eq!(r["dataHash"], "sha256:d");
    assert_eq!(d.ends("edition"), vec![s.e.clone()]);
    assert_eq!(d.texts["tpl:renderingData"], r#"{"number":"1"}"#);
    assert!(!d.texts.contains_key("tpl:renderingError"));
    assert_eq!(total(&answers, "documents.linked"), 1);
    assert_eq!(d.ends("concerns"), vec![s.doc.clone()]);
    assert_eq!(d.ends("template"), vec![s.t.clone()]);
    assert_eq!(d.ends("requestedBy"), vec!["N".to_string()]);
    assert!(d.content.is_null());
    // a drone takes it like a new one
    assert!(
        w.handle("tpl:system")
            .query(RENDERING, &json!({ "where": "@tpl:toRender" }))
            .unwrap()["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["id"] == json!(docs[0]))
    );
}

#[test]
fn u01_an_open_job_becomes_a_document_waiting_for_its_rendering() {
    u01(&Catalog::load());
}

pub(super) fn u02(cat: &Catalog) {
    let s = setup(cat);
    let w = &s.w;
    let req = w.add_room("N", &w.room("tpl/requests"));
    let run = w.object(&[(RUN, json!({ "filter": "@x:all", "total": 2 }))], &[&req]);
    let made: Vec<String> = (0..2)
        .map(|i| {
            let d = w.object(
                &[(DOCUMENT, json!({ "title": format!("made {i}") }))],
                &[&s.docs],
            );
            let j = job(&s, "done", "N");
            w.link(&j, "result", &d);
            w.link(&j, "run", &run);
            (d, j)
        })
        .map(|(d, _)| d)
        .collect();
    // the second document is frozen: the link lies at the run, so it still works
    w.freeze(&made[1]);
    let versions: Vec<i64> = made.iter().map(|d| w.obj(d).unwrap().version).collect();
    let answers = upgrade_all(w, json!({}));
    assert_eq!(total(&answers, "jobs.finished"), 2);
    assert_eq!(answers.last().unwrap()["failed"], 0);
    assert!(marks(w).is_empty());
    assert_eq!(jobs_left(w), 0);
    assert_eq!(w.obj(&run).unwrap().ends("renderedDocuments"), made);
    for (d, v) in made.iter().zip(versions) {
        assert_eq!(w.obj(d).unwrap().version, v, "the document is unchanged");
    }
}

#[test]
fn u02_a_done_job_links_its_document_to_its_run() {
    u02(&Catalog::load());
}

#[test]
fn u03_u16_failed_and_incomplete_jobs_are_deleted() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    job(&s, "failed", "N");
    let no_data = job(&s, "open", "N");
    w.set_text(&no_data, "tpl:data", "not json");
    // a job whose template is gone: built without the link
    let tpl = w.room("tpl");
    let bare = w.object(&[(JOB, json!({ "state": "open" }))], &[&tpl]);
    w.set_text(&bare, "tpl:data", "{}");
    let answers = upgrade_all(w, json!({}));
    assert_eq!(total(&answers, "jobs.dropped.failed"), 1);
    assert_eq!(total(&answers, "jobs.dropped.incomplete"), 2);
    assert_eq!(total(&answers, "jobs.converted"), 0);
    assert_eq!(jobs_left(w), 0);
}

#[test]
fn u04_a_second_run_writes_nothing() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    job(&s, "open", "N");
    job(&s, "done", "N");
    old_run(w, "M");
    w.object(
        &[(SETTINGS, json!({ "dataOperations": ["sales:invoiceData"] }))],
        &[&w.room("tpl")],
    );
    upgrade_all(w, json!({}));
    let before = w.snapshot_ids();
    w.clear_calls();
    let answers = upgrade_all(w, json!({}));
    assert_eq!(w.snapshot_ids(), before);
    assert!(
        !w.calls().iter().any(|c| c.contains(" order ")),
        "no order: {:?}",
        w.calls()
    );
    for path in [
        "config.merged",
        "runs.moved",
        "jobs.converted",
        "jobs.finished",
        "marks.tasked",
    ] {
        assert_eq!(total(&answers, path), 0, "{path}");
    }
}

#[test]
fn the_report_reads_in_a_call_of_its_own() {
    let s = setup(&Catalog::load());
    job(&s, "done", "N");
    let answers = upgrade_all(&s.w, json!({}));
    assert_eq!(answers.len(), 2);
    assert_eq!(answers[0]["next"]["step"], "report");
    assert_eq!(answers[1]["jobs"]["finished"], 0);
    // with nothing to do: the series are read, nothing is written
    s.w.clear_calls();
    let answers = upgrade_all(&s.w, json!({}));
    assert!(answers.len() <= 2, "{}", answers.len());
    assert!(!s.w.calls().iter().any(|c| c.contains(" order ")));
}

/// U05, U06: a failing write, its mark with its task, passing over in later runs and
/// `retryFailed`.
pub(super) fn marks_case(cat: &Catalog) {
    let s: Setup = setup(cat);
    let w = &s.w;
    let a = job(&s, "done", "N");
    let locked = job(&s, "open", "N");
    let c = job(&s, "done", "M");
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
    assert_eq!(e["params"]["next"]["skip"][0]["id"], locked);
    assert_eq!(w.snapshot_ids(), before, "nothing written");
    // (2) with that next: the object is passed over and marked, with a task for tpl:admin
    let r = ok(call(w, json!({ "next": e["params"]["next"] })));
    assert_eq!(r["jobs"]["finished"], 2);
    assert_eq!(r["failed"], 1);
    assert_eq!(r["failedIds"], json!([locked]));
    assert_eq!(r["failures"]["marked"], 1);
    assert_eq!(
        marks(w),
        vec![(locked.clone(), "jobs".into(), Some("lock.held".into()))]
    );
    let mark = w.in_room(&w.room("tpl"), UPGRADE_FAILURE)[0].clone();
    let task = w.obj(&mark).unwrap().parts[TASK].clone();
    assert_eq!(task["role"], "tpl:admin");
    assert_eq!(task["status"], "open");
    // the tasks module keeps its marker on it, on which the carrier holds no right
    assert!(w.obj(&mark).unwrap().carries("tasks:Open"));
    assert!(w.obj(&a).is_none() && w.obj(&c).is_none());
    // the administrator sees the mark and its task
    assert!(w.handle("A").get(&mark).is_ok());
    // the last answer counts the marks
    let last = upgrade_all(w, json!({ "next": r["next"] }));
    let last = last.last().unwrap();
    assert_eq!(last["failed"], 1);
    assert_eq!(last["failedIds"], json!([locked]));
    // (3) a later run passes the marked object over without trying it, and marks it once
    let again = upgrade_all(w, json!({}));
    assert_eq!(total(&again, "jobs.converted"), 0);
    assert_eq!(again.last().unwrap()["failed"], 1);
    assert_eq!(marks(w).len(), 1);
    assert!(w.obj(&locked).is_some());
    // (4) the lock is gone; retryFailed deletes the mark with its task and converts the job
    w.fail_write(&locked, None);
    let retry = upgrade_all(w, json!({ "retryFailed": true }));
    assert_eq!(retry[0]["failures"]["cleared"], 1);
    assert_eq!(total(&retry, "jobs.converted"), 1);
    assert_eq!(retry.last().unwrap()["failed"], 0);
    assert!(marks(w).is_empty());
    assert!(w.obj(&locked).is_none());
}

#[test]
fn u05_u06_a_failing_object_is_marked_and_passed_over() {
    marks_case(&Catalog::load());
}

#[test]
fn a_failing_mark() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let locked = job(&s, "done", "N");
    let other = job(&s, "done", "M");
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
    assert_eq!(r["jobs"]["finished"], 1);
    assert!(marks(w).is_empty());
    assert!(w.obj(&other).is_none());
    // without a mark, the next run tries it again
    w.fail_create(UPGRADE_FAILURE, None);
    w.fail_write(&locked, None);
    let again = upgrade_all(w, json!({}));
    assert_eq!(total(&again, "jobs.finished"), 1);
    assert_eq!(jobs_left(w), 0);
}

#[test]
fn two_failures_in_one_call() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    // runs come before jobs
    let first = old_run(w, "M");
    let second = job(&s, "done", "N");
    w.fail_write(&first, Some("lock.held"));
    w.fail_write(&second, Some("lock.held"));
    let e = err(call(w, json!({})));
    assert_eq!(e["params"]["id"], first);
    // the call after marks the first and fails at the second: nothing written, both in skip
    let e = err(call(w, json!({ "next": e["params"]["next"] })));
    assert_eq!(e["params"]["id"], second);
    assert_eq!(e["params"]["step"], "jobs");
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
    for i in 0..130 {
        job(&s, "done", if i % 3 == 0 { "N" } else { "M" });
    }
    for _ in 0..30 {
        old_run(w, "N");
    }
    w.short_pages(7);
    let answers = upgrade_all(w, json!({}));
    for a in &answers {
        let n = a["jobs"]["finished"].as_u64().unwrap() + a["runs"]["moved"].as_u64().unwrap();
        assert!(n <= crate::upgrade::OBJECTS_PER_CALL as u64);
    }
    assert_eq!(total(&answers, "jobs.finished"), 130);
    assert_eq!(total(&answers, "runs.moved"), 30);
    assert_eq!(jobs_left(w), 0);
    assert!(w.in_room(&w.room("tpl"), RUN).is_empty());
    assert_eq!(w.in_room(&the_room(w, "N"), RUN).len(), 30);
    for a in &answers[..answers.len() - 1] {
        assert!(a["next"]["step"].is_string());
    }
}

#[test]
fn a_transient_error_is_passed_on() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let j = job(&s, "done", "N");
    w.fail_write(&j, Some("order.retry"));
    let e = err(call(w, json!({})));
    assert_eq!(e["error_id"], "order.retry");
    assert!(e.get("params").and_then(|p| p.get("next")).is_none());
    w.fail_write(&j, None);
    let answers = upgrade_all(w, json!({}));
    assert_eq!(total(&answers, "jobs.finished"), 1);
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
        "config.exists",
    ] {
        let s = setup(&Catalog::load());
        let w = &s.w;
        let j = job(&s, "done", "N");
        w.fail_write(&j, Some(id));
        let e = err(call(w, json!({})));
        assert_eq!(e["error_id"], id);
        assert!(marks(w).is_empty());
    }
}

#[test]
fn u07_the_same_error_three_times_stops_the_run() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let jobs: Vec<String> = (0..4).map(|_| job(&s, "done", "N")).collect();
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
    assert_eq!(w.snapshot_ids(), before, "nothing written");
    for j in &jobs {
        w.fail_write(j, None);
    }
    let answers = upgrade_all(w, json!({}));
    assert_eq!(total(&answers, "jobs.finished"), 4);
    assert_eq!(answers.last().unwrap()["failed"], 0);
}

#[test]
fn held_locks_never_stop_the_run() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let jobs: Vec<String> = (0..4).map(|_| job(&s, "open", "N")).collect();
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
    let answers = upgrade_all(w, json!({ "next": next }));
    assert_eq!(marks(w).len(), 4);
    assert_eq!(answers.last().unwrap()["failed"], 4);
}

pub(super) fn u08(cat: &Catalog) {
    let s = setup(cat);
    let w = &s.w;
    let tpl = w.room("tpl");
    let s1 = w.object(
        &[(SETTINGS, json!({ "dataOperations": ["sales:invoiceData"] }))],
        &[&tpl],
    );
    let s2 = w.object(
        &[(
            SETTINGS,
            json!({ "dataOperations": ["crm:contactData", "sales:invoiceData"] }),
        )],
        &[&tpl],
    );
    // the operations of the settings count before the step ...
    let allowed = || crate::request::allowed_operations(&w.handle("tpl:system")).unwrap();
    assert_eq!(allowed().len(), 3);
    let answers = upgrade_all(w, json!({}));
    assert_eq!(total(&answers, "config.merged"), 2);
    assert_eq!(total(&answers, "config.removed"), 2);
    assert!(w.obj(&s1).is_none() && w.obj(&s2).is_none());
    let cfg = w.in_room(&tpl, CONFIG);
    assert_eq!(cfg.len(), 1);
    assert_eq!(
        w.obj(&cfg[0]).unwrap().parts[CONFIG]["dataOperations"],
        json!(["sales:invoiceData", "crm:contactData"])
    );
    // ... and those of the configuration after it
    let mut after = allowed();
    after.sort();
    assert_eq!(after, ["crm:contactData", "sales:invoiceData"]);
    // settings found later are merged into the configuration that exists
    w.object(
        &[(SETTINGS, json!({ "dataOperations": ["fibu:entryData"] }))],
        &[&tpl],
    );
    upgrade_all(w, json!({}));
    assert_eq!(w.in_room(&tpl, CONFIG), cfg);
    assert_eq!(
        w.obj(&cfg[0]).unwrap().parts[CONFIG]["dataOperations"],
        json!(["sales:invoiceData", "crm:contactData", "fibu:entryData"])
    );
}

#[test]
fn u08_the_settings_become_the_configuration() {
    u08(&Catalog::load());
}

#[test]
fn u08_a_configuration_made_at_the_same_time_fails_the_call() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let tpl = w.room("tpl");
    let set = w.object(
        &[(SETTINGS, json!({ "dataOperations": ["sales:invoiceData"] }))],
        &[&tpl],
    );
    w.fail_create(CONFIG, Some("config.exists"));
    let before = w.snapshot_ids();
    let e = err(call(w, json!({})));
    assert_eq!(e["error_id"], "config.exists");
    assert_eq!(w.snapshot_ids(), before, "nothing written");
    w.fail_create(CONFIG, None);
    upgrade_all(w, json!({}));
    assert!(w.obj(&set).is_none());
    assert_eq!(w.in_room(&tpl, CONFIG).len(), 1);
}

pub(super) fn u09(cat: &Catalog) {
    let s = setup(cat);
    let w = &s.w;
    let tpl = w.room("tpl");
    // a mark of 0.2: no task yet
    let mark = w.object(
        &[(
            UPGRADE_FAILURE,
            json!({ "objectId": "gone", "step": "jobs", "cause": "lock.held" }),
        )],
        &[&tpl],
    );
    let answers = upgrade_all(w, json!({}));
    assert_eq!(total(&answers, "marks.tasked"), 1);
    let task = w.obj(&mark).unwrap().parts[TASK].clone();
    assert_eq!(task["role"], "tpl:admin");
    assert_eq!(task["subject"], "upgradeStock: jobs \u{2013} lock.held");
    // a person takes the task and gives it a deadline
    w.account("W");
    w.assign("W", "tasks:worker", None);
    w.assign("W", "tpl:admin", None);
    ok(w.order_as(
        "W",
        json!([
            { "op": "link", "reference": "tasks:Task.assignees", "from": mark, "to": "W" },
            { "op": "attach", "id": mark, "type": "tasks:Deadline", "values": { "due": "2026-12-31" } }
        ]),
    ));
    // a second run does not task it again; retryFailed deletes it with task and deadline
    let again = upgrade_all(w, json!({}));
    assert_eq!(total(&again, "marks.tasked"), 0);
    let retry = upgrade_all(w, json!({ "retryFailed": true }));
    assert_eq!(retry[0]["failures"]["cleared"], 1);
    assert!(w.obj(&mark).is_none());
}

#[test]
fn u09_marks_of_earlier_versions_get_their_task() {
    u09(&Catalog::load());
}

#[test]
fn u10_limit_lowers_the_objects_per_call() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    for _ in 0..60 {
        job(&s, "done", "N");
    }
    // default 50
    let first = ok(call(w, json!({})));
    assert_eq!(first["jobs"]["finished"], 50);
    let answers = upgrade_all(w, json!({ "limit": 3 }));
    assert_eq!(answers[0]["jobs"]["finished"], 3);
    assert_eq!(total(&answers, "jobs.finished"), 10);
}

#[test]
fn u10_the_data_of_one_call_are_bounded() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let big = format!(r#"{{"blob":"{}"}}"#, "x".repeat(5 << 20));
    for _ in 0..3 {
        let j = job(&s, "open", "N");
        w.set_text(&j, "tpl:data", &big);
    }
    let first = ok(call(w, json!({})));
    assert_eq!(
        first["jobs"]["converted"], 2,
        "the second starts below 8 MiB"
    );
    assert_eq!(first["more"], true);
    let rest = upgrade_all(w, json!({ "next": first["next"] }));
    assert_eq!(total(&rest, "jobs.converted"), 1);
    assert_eq!(jobs_left(w), 0);
}

#[test]
fn u10_a_call_stops_after_its_time() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    for _ in 0..30 {
        job(&s, "done", "N");
    }
    // each reading of the clock moves it on by one second: a few objects per call
    w.tick_ms(1_000);
    let answers = upgrade_all(w, json!({}));
    assert!(answers.len() > 3, "{}", answers.len());
    for a in &answers {
        assert!(a["jobs"]["finished"].as_u64().unwrap() <= 6);
    }
    assert_eq!(total(&answers, "jobs.finished"), 30);
}

#[test]
fn u12_u14_u15_conversion_without_account_title_or_room() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    // U12: an account that cannot be read
    job(&s, "open", "GONE");
    // U14: no title
    let b = job(&s, "open", "N");
    w.set_attr(&b, JOB, "title", Value::Null);
    // U15: the target room is gone
    let gone = w.add_room("old", super::world::ROOT);
    let c = job(&s, "open", "N");
    w.set_attr(&c, JOB, "targetRoom", json!(gone));
    w.delete_room(&gone);
    let answers = upgrade_all(w, json!({}));
    assert_eq!(total(&answers, "jobs.converted"), 3);
    assert_eq!(total(&answers, "jobs.rehomed"), 1);
    assert_eq!(answers[0]["rehomedIds"], json!([c]));
    let docs = waiting(w, &s.docs);
    assert_eq!(docs.len(), 2);
    let titles: Vec<(Value, usize)> = docs
        .iter()
        .map(|d| {
            let o = w.obj(d).unwrap();
            (
                o.parts[DOCUMENT]["title"].clone(),
                o.ends("requestedBy").len(),
            )
        })
        .collect();
    assert!(titles.contains(&(json!("Old letter"), 0)), "{titles:?}");
    assert!(titles.contains(&(json!("Letter"), 1)), "{titles:?}");
    let rehomed = waiting(w, &w.room("tpl"));
    assert_eq!(rehomed.len(), 1);
}

#[test]
fn u13_two_open_jobs_in_one_call() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    job(&s, "open", "N");
    job(&s, "open", "M");
    let first = ok(call(w, json!({})));
    assert_eq!(first["jobs"]["converted"], 2);
    assert_eq!(waiting(w, &s.docs).len(), 2);
}

pub(super) fn runs_case(cat: &Catalog) {
    let s = setup(cat);
    let w = &s.w;
    let r1 = old_run(w, "M");
    let orphan = old_run(w, "GONE");
    let answers = upgrade_all(w, json!({}));
    assert_eq!(total(&answers, "runs.moved"), 1);
    assert_eq!(total(&answers, "runs.orphans"), 1);
    let room = the_room(w, "M");
    assert!(w.in_room(&room, RUN).contains(&r1));
    assert!(w.obj(&orphan).unwrap().rooms.contains(&w.room("tpl")));
}

#[test]
fn the_runs_of_0_1_move_into_request_rooms() {
    runs_case(&Catalog::load());
}

#[test]
fn one_call_creates_the_rooms_of_several_accounts() {
    // local references hold for the whole module order: each new room needs its own
    let s = setup(&Catalog::load());
    let w = &s.w;
    for a in ["A1", "A2", "A3"] {
        w.account(a);
        old_run(w, a);
    }
    let first = ok(call(w, json!({})));
    assert_eq!(first["runs"]["moved"], 3);
    assert!(w.in_room(&w.room("tpl"), RUN).is_empty());
}

#[test]
fn at_most_twenty_request_rooms_per_call() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    for i in 0..25 {
        let a = format!("P{i:02}");
        w.account(&a);
        old_run(w, &a);
    }
    let first = ok(call(w, json!({})));
    assert_eq!(first["runs"]["moved"], 20);
    assert_eq!(first["more"], true);
    let rest = upgrade_all(w, json!({ "next": first["next"] }));
    assert_eq!(total(&rest, "runs.moved"), 5);
    assert!(w.in_room(&w.room("tpl"), RUN).is_empty());
}

#[test]
fn seen_stays_within_one_page_over_many_stops() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    for _ in 0..130 {
        old_run(w, "N");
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
        assert!(calls < 200);
    }
    assert!(calls > 21, "{calls}");
    assert!(w.in_room(&w.room("tpl"), RUN).is_empty());
}

// ----- what is left of the stock, request rooms, the form of `next` -----

/// `upgradeStock` until the answer has no `more`, passing every failing object over with the
/// `next` of its error; returns the answers.
fn upgrade_through(w: &World, first: Value) -> Vec<Value> {
    let mut params = first;
    let mut answers = vec![];
    loop {
        assert!(answers.len() < 80, "upgradeStock does not end");
        match w.call("A", "upgradeStock", params.clone()) {
            Ok(r) => {
                answers.push(r.clone());
                if r.get("more").is_none() {
                    return answers;
                }
                assert_eq!(r["next"]["v"], 4, "every next carries its form");
                params = json!({ "next": r["next"] });
            }
            Err(e) => {
                let e: Value = serde_json::from_str(&e).unwrap();
                assert_eq!(e["error_id"], "tpl.upgrade_object_failed", "{e}");
                assert_eq!(e["params"]["next"]["v"], 4);
                answers.push(e.clone());
                params = json!({ "next": e["params"]["next"] });
            }
        }
    }
}

fn last(answers: &[Value]) -> &Value {
    answers.last().unwrap()
}

/// The report alone: a `next` at the step `report`.
fn report_only(w: &World) -> Value {
    let r = ok(call(
        w,
        json!({ "next": { "v": 4, "step": "report", "after": null } }),
    ));
    assert!(r.get("more").is_none(), "{r}");
    r
}

#[test]
fn the_report_says_the_job_type_can_go_without_jobs_or_marks() {
    let s = setup(&Catalog::load());
    let r = upgrade_through(&s.w, json!({}));
    let r = last(&r);
    assert_eq!(r["jobs"]["left"], 0);
    assert_eq!(r["jobs"]["frozen"], 0);
    assert_eq!(r["jobs"]["marked"], 0);
    assert!(r["jobs"].get("more").is_none());
    assert_eq!(r["jobType"], "free");
    assert_eq!(r["renderingRooms"], json!({ "rooms": [] }));
}

#[test]
fn a_frozen_job_goes_like_any_other() {
    // the kernel lets a frozen object be deleted as a whole since 0.13.0-alpha.2: a frozen job
    // no longer holds the type tpl:Job
    let s = setup(&Catalog::load());
    let w = &s.w;
    w.guardian("G");
    let j = job(&s, "failed", "N");
    // with a task: the kernel takes nothing off a frozen object but deletes it whole, and the
    // tasks module keeps no marker on a frozen task
    w.tasks_open_marker(false);
    ok(w.order_as(
        "G",
        json!([{ "op": "attach", "id": j, "type": TASK,
            "values": { "subject": "Job", "status": "open", "role": "tpl:admin" } }]),
    ));
    w.freeze(&j);
    w.tasks_open_marker(true);
    let answers = upgrade_through(w, json!({}));
    assert!(marks(w).is_empty());
    assert!(w.obj(&j).is_none());
    let r = last(&answers);
    assert_eq!(
        (&r["jobs"]["left"], &r["jobs"]["frozen"]),
        (&json!(0), &json!(0))
    );
    assert_eq!(r["jobType"], "free");
}

#[test]
fn a_job_with_a_task_goes_with_its_task_taken_off_first() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    w.guardian("G");
    let j = job(&s, "failed", "N");
    ok(w.order_as(
        "G",
        json!([{ "op": "attach", "id": j, "type": TASK,
            "values": { "subject": "Job", "status": "open", "role": "tpl:admin" } }]),
    ));
    assert!(w.obj(&j).unwrap().carries("tasks:Open"));
    upgrade_through(w, json!({}));
    assert!(marks(w).is_empty());
    assert!(w.obj(&j).is_none());
}

#[test]
fn retry_failed_clears_at_most_twenty_five_marks_per_call() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let tpl = w.room("tpl");
    for i in 0..30 {
        w.object(
            &[(
                UPGRADE_FAILURE,
                json!({ "objectId": format!("gone{i}"), "step": "jobs", "cause": "lock.held" }),
            )],
            &[&tpl],
        );
    }
    let answers = upgrade_all(w, json!({}));
    assert_eq!(total(&answers, "marks.tasked"), 30);
    let retry = upgrade_all(w, json!({ "retryFailed": true }));
    assert_eq!(retry[0]["failures"]["cleared"], 25);
    assert!(retry[0].get("more").is_some());
    assert_eq!(total(&retry, "failures.cleared"), 30);
    assert!(w.in_room(&tpl, UPGRADE_FAILURE).is_empty());
}

#[test]
fn a_job_a_link_of_someone_else_protects_is_marked_in_the_same_call_until_the_link_ends() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    w.guardian("G");
    let j = job(&s, "failed", "N");
    let k = job(&s, "failed", "N");
    w.link(&s.doc2, "dms:Document.concerns", &j);
    // the kernel would refuse the whole call at its end: the module asks first, passes the job
    // over with its mark in the same call (no failed call, no `next` with `skip`) and takes the
    // other job apart
    let first = call(w, json!({})).expect("the call does not fail");
    assert_eq!(first["failures"]["marked"], 1, "{first}");
    assert_eq!(first["failed"], 1, "{first}");
    assert!(w.obj(&k).is_none());
    assert!(w.obj(&j).is_some());
    let answers = upgrade_through(w, json!({}));
    assert_eq!(
        marks(w),
        vec![(j.clone(), "jobs".into(), Some("tpl.referenced".into()))]
    );
    assert_eq!(last(&answers)["jobType"], "held");
    // a run with retryFailed while the link stands: the mark goes, the job is marked again
    upgrade_through(w, json!({ "retryFailed": true }));
    assert_eq!(marks(w).len(), 1);
    assert!(w.obj(&j).is_some());
    // whoever holds the link ends it; then the job goes
    ok(w.order_as(
        "G",
        json!([{ "op": "unlink", "id": s.doc2, "end": "concerns",
            "reference": "dms:Document.concerns", "target": j }]),
    ));
    let answers = upgrade_through(w, json!({ "retryFailed": true }));
    assert!(w.obj(&j).is_none());
    assert_eq!(last(&answers)["jobType"], "free");
}

#[test]
fn a_job_the_kernels_trial_refuses_is_marked_with_that_cause() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let j = job(&s, "failed", "N");
    w.fail_blockers(&j, Some("blockers.unavailable"));
    let answers = upgrade_through(w, json!({}));
    assert_eq!(
        marks(w),
        vec![(
            j.clone(),
            "jobs".into(),
            Some("blockers.unavailable".into())
        )]
    );
    assert!(w.obj(&j).is_some());
    assert_eq!(last(&answers)["jobType"], "held");
}

#[test]
fn a_locked_job_is_marked_and_order_retry_stops_the_call() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let j = job(&s, "failed", "N");
    w.fail_blockers(&j, Some("order.retry"));
    let e = call(w, json!({})).unwrap_err();
    assert_eq!(crate::error_id(&e).as_deref(), Some("order.retry"), "{e}");
    assert!(marks(w).is_empty());
    w.fail_blockers(&j, Some("lock.held"));
    upgrade_through(w, json!({}));
    assert_eq!(
        marks(w),
        vec![(j.clone(), "jobs".into(), Some("lock.held".into()))]
    );
    assert!(w.obj(&j).is_some());
}

#[test]
fn a_mark_a_live_reference_holds_stays_and_the_others_are_cleared() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let tpl = w.room("tpl");
    let mut ids = vec![];
    for i in 0..3 {
        ids.push(w.object(
            &[(
                UPGRADE_FAILURE,
                json!({ "objectId": format!("gone{i}"), "step": "jobs", "cause": "lock.held" }),
            )],
            &[&tpl],
        ));
    }
    upgrade_all(w, json!({}));
    w.link(&s.doc2, "dms:Document.concerns", &ids[1]);
    let retry = upgrade_all(w, json!({ "retryFailed": true }));
    assert_eq!(total(&retry, "failures.cleared"), 2, "{retry:?}");
    assert_eq!(total(&retry, "held.count"), 1, "{retry:?}");
    let item = retry
        .iter()
        .find_map(|a| a["held"]["items"].as_array().map(|i| i[0].clone()))
        .unwrap();
    assert_eq!(item["id"], json!(ids[1]));
    assert_eq!(item["step"], "clearFailures");
    assert_eq!(item["errorId"], "tpl.referenced");
    assert!(!format!("{retry:?}").contains(&s.doc2));
    assert_eq!(w.in_room(&tpl, UPGRADE_FAILURE), vec![ids[1].clone()]);
}

#[test]
fn a_request_room_the_kernels_trial_refuses_is_kept_without_failing_the_call() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let (_, assignment) = empty_request_room(&s, "M");
    w.fail_blockers(&assignment, Some("blockers.unavailable"));
    let answers = upgrade_all(w, json!({}));
    assert_eq!(total(&answers, "requestRooms.removed"), 0);
    assert!(total(&answers, "requestRooms.kept") >= 1);
    assert_eq!(total(&answers, "held.count"), 1, "{answers:?}");
    assert!(w.obj(&assignment).is_some());
    w.fail_blockers(&assignment, None);
    let answers = upgrade_all(w, json!({}));
    assert_eq!(total(&answers, "requestRooms.removed"), 1);
    assert!(w.obj(&assignment).is_none());
}

/// A request room of an account with its assignment and nothing else.
fn empty_request_room(s: &Setup, account: &str) -> (String, String) {
    let w = &s.w;
    let room = w.add_room(account, &w.room("tpl/requests"));
    let a = w.assign(account, "tpl:requester", Some(&room));
    (room, a)
}

pub(super) fn request_rooms_case(cat: &Catalog) {
    let s = setup(cat);
    let w = &s.w;
    // a request room of 0.4 that still holds a run stays
    let (kept, _) = empty_request_room(&s, "N");
    let r = w.object(
        &[(RUN, json!({ "filter": "@x:all", "total": 1 }))],
        &[&kept],
    );
    w.link(&r, "requestedBy", "N");
    let (room, assignment) = empty_request_room(&s, "M");
    let answers = upgrade_through(w, json!({}));
    assert_eq!(total(&answers, "requestRooms.removed"), 1);
    assert_eq!(total(&answers, "requestRooms.kept"), 1);
    assert!(w.rooms_named("M").is_empty());
    assert!(w.obj(&assignment).is_none());
    assert_eq!(the_room(w, "N"), kept);
    assert!(room != kept);
    // a second run over all of it writes nothing
    w.clear_calls();
    upgrade_through(w, json!({}));
    let ordered: Vec<String> = w
        .calls()
        .into_iter()
        .filter(|l| l.contains(" order "))
        .collect();
    assert!(ordered.is_empty(), "{ordered:?}");
}

#[test]
fn an_empty_request_room_goes_with_its_assignment() {
    request_rooms_case(&Catalog::load());
}

#[test]
fn without_the_carriers_rows_on_rooms_no_request_room_goes() {
    let cat = Catalog::load();
    // the row on rooms below `tpl/requests` and the one on rooms below `tpl` (for `tpl/active`)
    // both let the carrier delete a request room: only without both does none go
    let requests = super::rooms::keeper_row(&cat, &["create", "delete"], "base:Room");
    let tpl = super::rooms::keeper_row(&cat, &["delete"], "base:Room");
    let (hi, lo) = (requests.max(tpl), requests.min(tpl));
    let without_rooms = cat
        .without_row(super::rooms::KEEPER, hi)
        .without_row(super::rooms::KEEPER, lo);
    let without_grant = cat.without_row(
        super::rooms::KEEPER,
        super::rooms::keeper_row(&cat, &["grant"], "base:Assignment"),
    );
    for c in [without_rooms, without_grant] {
        let s = setup(&c);
        let w = &s.w;
        let (room, assignment) = empty_request_room(&s, "M");
        let e = err(call(w, json!({})));
        assert_eq!(e["error_id"], "rights.denied");
        let left = w.rooms_named("M");
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].id, room);
        assert!(w.obj(&assignment).is_some());
    }
}

#[test]
fn a_next_of_an_earlier_form_is_refused() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let before = w.snapshot_ids();
    for next in [
        json!({ "step": "jobs", "after": null }),
        json!({ "v": 1, "step": "jobs", "after": null }),
        json!({ "v": 2, "step": "jobs", "after": null }),
        json!({ "v": 3, "step": "jobs", "after": null }),
        json!({ "v": "4", "step": "jobs", "after": null }),
    ] {
        let e = err(call(w, json!({ "next": next })));
        assert_eq!(e["error_id"], "tpl.bad_params", "{next}");
    }
    assert_eq!(w.snapshot_ids(), before);
}

/// The report alone, call after call; every reading of the clock moves it on by `tick` ms.
fn report_through(w: &World, tick: u64) -> Vec<Value> {
    w.tick_ms(tick);
    let mut next = json!({ "v": 4, "step": "report", "after": null });
    let mut answers = vec![];
    loop {
        let r = ok(call(w, json!({ "next": next })));
        answers.push(r.clone());
        if r.get("more").is_none() {
            w.tick_ms(0);
            return answers;
        }
        assert!(answers.len() < 2000, "the report does not end");
        next = r["next"].clone();
    }
}

#[test]
fn the_report_counts_in_sections_without_a_limit() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let tpl = w.room("tpl");
    for i in 0..2500 {
        w.object(
            &[(
                UPGRADE_FAILURE,
                json!({ "objectId": format!("o{i}"), "step": "jobs", "cause": "x" }),
            )],
            &[&tpl],
        );
    }
    for _ in 0..1200 {
        w.object(&[(JOB, json!({ "state": "failed" }))], &[&tpl]);
    }
    for _ in 0..1500 {
        w.object(
            &[(
                RENDERING,
                json!({ "worker": "templates", "dataHash": "sha256:d" }),
            )],
            &[&s.docs],
        );
    }
    let answers = report_through(w, 300);
    assert!(answers.len() > 3, "{}", answers.len());
    let r = last(&answers);
    assert_eq!(r["failed"], 2500);
    assert_eq!(r["jobs"]["left"], 1200);
    assert_eq!(r["jobs"]["marked"], 2500);
    assert!(r["jobs"].get("more").is_none());
    assert_eq!(r["documents"]["left"], 1500, "{r}");
    assert_eq!(r["jobType"], "held");
    assert_eq!(r["stock"], "open");
    assert!(r.get("series").is_none());
}

#[test]
fn a_large_converted_stock_is_reported_converted() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    for _ in 0..2500 {
        let d = w.object(
            &[(
                RENDERING,
                json!({ "worker": "templates", "dataHash": "sha256:d" }),
            )],
            &[&s.docs],
        );
        w.link(&d, "tpl:Rendering.edition", &s.e);
    }
    let answers = report_through(w, 300);
    let r = last(&answers);
    assert_eq!(r["documents"]["converted"], 2500, "{r}");
    assert_eq!(r["documents"]["left"], 0);
    assert_eq!(r["stock"], "converted");
}

#[test]
fn the_report_names_the_rooms_where_documents_wait() {
    let s = super::spec::world(&Catalog::load());
    let w = &s.w;
    let other = w.add_room("other", super::world::ROOT);
    super::spec::ask(&s, "N", &s.doc);
    let failed = super::spec::ask(&s, "N", &s.doc);
    ok(w.fail_locked(
        super::spec::DRONE,
        &failed,
        RENDERING,
        "template.compile_failed: unknown variable",
        true,
    ));
    assert!(w.obj(&failed).unwrap().carries(RENDERING_FAILURE));
    ok(w.call(
        "N",
        "request",
        json!({ "template": s.t, "object": s.doc, "room": other }),
    ));
    w.clear_calls();
    let r = report_only(w);
    let mut rooms = r["renderingRooms"]["rooms"].as_array().unwrap().clone();
    rooms.sort_by_key(|x| x["room"].as_str().unwrap().to_string());
    let mut expected = vec![
        json!({ "room": s.docs, "open": 1, "failed": 1 }),
        json!({ "room": other, "open": 1, "failed": 0 }),
    ];
    expected.sort_by_key(|x| x["room"].as_str().unwrap().to_string());
    assert_eq!(rooms, expected);
    assert!(r["renderingRooms"].get("more").is_none());
    assert!(!w.calls().iter().any(|l| l.contains(" order ")));
    // more rooms than it names
    for i in 0..50 {
        let room = w.add_room(&format!("r{i}"), super::world::ROOT);
        ok(w.call(
            "N",
            "request",
            json!({ "template": s.t, "object": s.doc, "room": room }),
        ));
    }
    let r = report_only(w);
    assert_eq!(r["renderingRooms"]["rooms"].as_array().unwrap().len(), 50);
    assert_eq!(r["renderingRooms"]["more"], true);
}

#[test]
fn a_refusal_at_the_parent_of_the_request_rooms_is_passed_on() {
    // the kernel answers `room.unknown` for a refusal at a room the carrier cannot read: that
    // is the parent of every request room, so the step stops and nothing is passed over
    let s = setup(&Catalog::load());
    let w = &s.w;
    let (room, _) = empty_request_room(&s, "M");
    w.fail_write(&room, Some("room.unknown"));
    let mut params = json!({});
    let e = loop {
        match call(w, params.clone()) {
            Ok(r) => {
                assert!(
                    r.get("more").is_some(),
                    "the step goes on past the refusal: {r}"
                );
                params = json!({ "next": r["next"] });
            }
            Err(e) => break serde_json::from_str::<Value>(&e).unwrap(),
        }
    };
    let e = &e;
    assert_eq!(e["error_id"], "room.unknown");
    assert!(e.get("params").and_then(|p| p.get("next")).is_none());
    assert_eq!(w.rooms_named("M").len(), 1);
    w.fail_write(&room, None);
    let answers = upgrade_through(w, json!({}));
    assert_eq!(total(&answers, "requestRooms.removed"), 1);
    assert!(w.rooms_named("M").is_empty());
}

#[test]
fn the_cursor_of_the_runs_is_the_kernels() {
    // `room-children` pages by an opaque cursor: the module passes on what the kernel handed
    // out and never builds one from an id
    let s = setup(&Catalog::load());
    let w = &s.w;
    let runs: Vec<String> = (0..12).map(|_| old_run(w, "N")).collect();
    w.short_pages(5);
    let answers = upgrade_all(w, json!({ "limit": 5 }));
    let mut cursors = 0;
    for a in &answers {
        if a["next"]["step"] == "runs"
            && let Some(c) = a["next"]["after"].as_str()
        {
            assert!(w.obj(c).is_none() && !runs.iter().any(|r| r == c), "{c}");
            cursors += 1;
        }
    }
    assert!(cursors > 0, "the runs went over several pages");
    assert_eq!(total(&answers, "runs.moved"), 12);
    // a cursor made from an id is not one of `room-children`
    let s = setup(&Catalog::load());
    let w = &s.w;
    let run = old_run(w, "N");
    let e = err(call(
        w,
        json!({ "next": { "v": 4, "step": "runs", "after": run } }),
    ));
    assert_eq!(e["error_id"], "query.bad_after");
    assert!(w.obj(&run).is_some());
}

#[test]
fn a_request_room_that_cannot_go_is_passed_over_and_kept() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let (room, assignment) = empty_request_room(&s, "M");
    // an assignment the carrier cannot end: someone else holds a delete lock on it
    w.fail_write(&assignment, Some("lock.held"));
    let answers = upgrade_through(w, json!({}));
    let e = &answers[0];
    assert_eq!(e["error_id"], "tpl.upgrade_object_failed");
    assert_eq!(e["params"]["step"], "requestRooms");
    assert_eq!(e["params"]["id"], room);
    assert_eq!(total(&answers, "requestRooms.kept"), 1);
    assert_eq!(total(&answers, "requestRooms.removed"), 0);
    assert!(marks(w).is_empty(), "no mark for a room");
    assert_eq!(w.rooms_named("M").len(), 1);
}

// ----- series, editions, documents, runs and the room `tpl/active` of 0.4 -----

/// The room `tpl/active` of 0.4: no longer declared, it lies below `tpl` by its name.
fn active_room(w: &World) -> String {
    w.add_room("active", &w.room("tpl"))
}

/// A template of 0.4 with its file and two assets, in `tpl` (and, when given, `active`): as the
/// kernel's rules run leaves it after the update (the placement of the dropped rule stays as an
/// ordinary one where it was the last).
fn old_template(
    w: &World,
    name: &str,
    status: &str,
    active: Option<&str>,
) -> (String, Vec<String>) {
    let tpl = w.room("tpl");
    let mut rooms = vec![tpl.as_str()];
    if let Some(a) = active {
        rooms.push(a);
    }
    let t = w.object(
        &[(
            TEMPLATE,
            json!({ "name": name, "kind": "letter", "status": status, "engine": "typst",
                "output": "pdf", "titlePattern": format!("{name} {{number}}") }),
        )],
        &rooms,
    );
    w.set_content(
        &t,
        json!({ "mediaType": "text/x-typst", "filename": "letter.typ", "sha256": format!("sha-{t}") }),
    );
    let assets = ["logo.png", "fonts/Brand.otf"]
        .iter()
        .map(|n| {
            // 0.4 made assets in a room of their own (`tpl`), then linked them to their template
            let a = w.object(&[(ASSET, json!({ "name": n }))], &[&tpl]);
            w.link(&a, "tpl:Asset.template", &t);
            w.set_whole(&a, &t);
            w.set_content(
                &a,
                json!({ "mediaType": "image/png", "filename": n, "sha256": format!("sha-{a}") }),
            );
            a
        })
        .collect();
    (t, assets)
}

/// The template hash of 0.4 of a template as the carrier reads it now.
fn hash_of(w: &World, t: &str) -> String {
    let sys = w.handle("tpl:system");
    crate::legacy::template_hash(&sys, &sys.get(t).unwrap()).unwrap()
}

/// The editions of a series, as the carrier reads them.
fn editions(w: &World, t: &str) -> Vec<String> {
    crate::view::refs(&w.handle("tpl:system").get(t).unwrap(), "editions")
}

/// A document of 0.4 waiting for its rendering from `t`, made with the template hash `hash`.
fn old_waiting(s: &Setup, t: &str, hash: &str, state: &str) -> String {
    let w = &s.w;
    let d = w.object(
        &[
            (
                DOCUMENT,
                json!({ "title": "Old", "documentDate": "2026-11-02" }),
            ),
            (
                RENDERING,
                json!({ "worker": "templates", "requestedAt": "2026-11-01T09:00:00Z",
                    "state": state, "attempts": if state == "failed" { 3 } else { 1 },
                    "templateHash": hash, "dataHash": "sha256:d" }),
            ),
        ],
        &[&s.docs],
    );
    w.link(&d, "tpl:Rendering.template", t);
    w.link(&d, "tpl:Rendering.requestedBy", "N");
    w.set_text(&d, "tpl:renderingData", r#"{"number":"1"}"#);
    d
}

/// A document of 0.4 made from `t` with the template hash `hash`.
fn old_made(s: &Setup, t: &str, hash: &str, frozen: bool) -> String {
    let w = &s.w;
    let d = w.object(
        &[
            (DOCUMENT, json!({ "title": "Made" })),
            (
                GENERATED,
                json!({ "templateHash": hash, "dataHash": "sha256:d", "engine": "typst",
                    "generatedAt": "2026-11-01T10:00:00Z" }),
            ),
        ],
        &[&s.docs],
    );
    w.link(&d, "tpl:Generated.template", t);
    w.set_content(
        &d,
        json!({ "mediaType": "application/pdf", "filename": "Made.pdf" }),
    );
    if frozen {
        w.freeze(&d);
    }
    d
}

/// A run of 0.4 in a request room of `by`, over `t`, with its documents and, when it was not
/// through, its cursor.
fn old_run_of(s: &Setup, by: &str, t: &str, documents: &[&str], cursor: Option<&str>) -> String {
    let w = &s.w;
    let (room, _) = empty_request_room(s, by);
    let mut values = json!({ "filter": "@x:all", "total": documents.len() });
    if let Some(c) = cursor {
        values["cursor"] = json!(c);
    }
    let r = w.object(&[(RUN, values)], &[&room]);
    w.link(&r, "tpl:Run.requestedBy", by);
    w.link(&r, "tpl:Run.template", t);
    for d in documents {
        w.link(&r, "tpl:Run.renderedDocuments", d);
    }
    r
}

/// The whole stock of 0.4: templates in every status, documents in every state, runs and the
/// room `tpl/active`, brought over in one run, and a second run that writes nothing. Exercises
/// the carrier's rows on editions, assets, series, `tpl:Retired`, documents, runs and rooms.
pub(super) fn stock_case(cat: &Catalog) {
    let s = setup(cat);
    let w = &s.w;
    let active = active_room(w);
    let (t_active, assets) = old_template(w, "Active", "active", Some(&active));
    let (t_retired, _) = old_template(w, "Retired", "retired", None);
    let (t_draft, _) = old_template(w, "Draft", "draft", None);
    let hash = hash_of(w, &t_active);
    let content_before = w.obj(&t_active).unwrap().content.clone();
    let waiting = old_waiting(&s, &t_active, &hash, "open");
    let made = old_made(&s, &t_active, &hash, false);
    let run = old_run_of(&s, "M", &t_active, &[&made], None);
    let answers = upgrade_through(w, json!({}));
    let last = last(&answers);
    assert_eq!(total(&answers, "templates.converted"), 3, "{answers:?}");
    // the active template: edition 1, frozen, in force, with the file and the assets
    let e = editions(w, &t_active);
    assert_eq!(e.len(), 1);
    let ed = w.obj(&e[0]).unwrap();
    assert_eq!(ed.parts[EDITION]["number"], 1);
    assert_eq!(ed.parts[EDITION]["legacyHash"], json!(hash));
    assert!(ed.frozen);
    assert_eq!(ed.content["sha256"], content_before["sha256"]);
    assert_eq!(w.obj(&t_active).unwrap().ends("current"), e);
    for a in &assets {
        let o = w.obj(a).unwrap();
        assert_eq!(o.ends("edition"), e);
        assert!(o.ends("template").is_empty());
        assert!(o.frozen, "the parts freeze along");
    }
    assert!(w.obj(&t_retired).unwrap().carries(RETIRED));
    assert_eq!(w.obj(&t_retired).unwrap().ends("current").len(), 1);
    // the draft: an edition without a number, not in force
    let d = editions(w, &t_draft);
    assert_eq!(d.len(), 1);
    assert!(w.obj(&d[0]).unwrap().parts[EDITION].get("number").is_none());
    assert!(!w.obj(&d[0]).unwrap().frozen);
    assert!(w.obj(&t_draft).unwrap().ends("current").is_empty());
    // documents and runs name their edition; the room tpl/active is gone
    assert_eq!(w.obj(&waiting).unwrap().ends("edition"), e);
    assert_eq!(w.obj(&made).unwrap().ends("edition"), e);
    let r = w.obj(&run).unwrap();
    assert!(r.carries(RUN_REPORT));
    assert_eq!(r.ends("edition"), e);
    assert!(w.rooms_named("active").is_empty());
    assert_eq!(last["activeRoom"], json!({ "removed": true }));
    assert_eq!(last["stock"], "converted", "{last}");
    // a second run over all of it writes nothing
    w.clear_calls();
    upgrade_through(w, json!({}));
    let ordered: Vec<String> = w
        .calls()
        .into_iter()
        .filter(|l| l.contains(" order "))
        .collect();
    assert!(ordered.is_empty(), "{ordered:?}");
}

#[test]
fn templates_become_series_with_edition_one_and_a_second_run_writes_nothing() {
    stock_case(&Catalog::load());
}

#[test]
fn a_template_held_by_a_lock_is_marked_and_refused_until_it_is_brought_over() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let (locked, _) = old_template(w, "Locked", "active", None);
    let (other, _) = old_template(w, "Other", "active", None);
    w.fail_write(&locked, Some("lock.held"));
    upgrade_through(w, json!({}));
    assert_eq!(
        marks(w),
        vec![(locked.clone(), "templates".into(), Some("lock.held".into()))]
    );
    let mark = w.in_room(&w.room("tpl"), UPGRADE_FAILURE)[0].clone();
    assert_eq!(w.obj(&mark).unwrap().parts[TASK]["role"], "tpl:admin");
    assert!(editions(w, &locked).is_empty());
    assert_eq!(editions(w, &other).len(), 1);
    let e = err(w.call(
        "N",
        "request",
        json!({ "template": locked, "object": s.doc }),
    ));
    assert_eq!(e["error_id"], "tpl.not_converted");
    // the lock is gone: retryFailed brings it over
    w.fail_write(&locked, None);
    upgrade_through(w, json!({ "retryFailed": true }));
    assert!(marks(w).is_empty());
    assert_eq!(editions(w, &locked).len(), 1);
    ok(w.call(
        "N",
        "request",
        json!({ "template": locked, "object": s.doc }),
    ));
}

#[test]
fn a_template_whose_order_fails_midway_keeps_its_assets_and_gets_no_edition() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let (t, assets) = old_template(w, "Broken", "active", None);
    w.fail_write(&assets[1], Some("object.frozen"));
    // the request of its transaction fails: the transaction is aborted and the template marked
    // in the same call
    take_tickets(w);
    ok(call(w, json!({})));
    assert_eq!(
        marks(w),
        vec![(t.clone(), "templates".into(), Some("object.frozen".into()))]
    );
    assert!(editions(w, &t).is_empty());
    assert!(
        w.in_room(&w.room("tpl"), EDITION).len() == 1,
        "only the series of the setup"
    );
    for a in &assets {
        assert_eq!(w.obj(a).unwrap().ends("template"), vec![t.clone()]);
    }
}

#[test]
fn documents_of_0_4_name_their_edition_or_get_their_rejection() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let (t, _) = old_template(w, "Letter4", "active", None);
    let hash = hash_of(w, &t);
    let matching = old_waiting(&s, &t, &hash, "open");
    let changed = old_waiting(&s, &t, "sha256:other", "open");
    let failed = old_waiting(&s, &t, &hash, "failed");
    w.set_attr(
        &failed,
        RENDERING,
        "errorId",
        json!("template.compile_failed"),
    );
    w.set_text(
        &failed,
        "tpl:renderingError",
        "template.compile_failed: line 3",
    );
    w.attach_raw(&failed, TASK);
    w.set_attr(
        &failed,
        TASK,
        "subject",
        json!("Letter4: template.compile_failed"),
    );
    w.set_attr(&failed, TASK, "status", json!("open"));
    w.set_attr(&failed, TASK, "role", json!("tpl:steward"));
    let made_open = old_made(&s, &t, &hash, false);
    let made_frozen = old_made(&s, &t, &hash, true);
    let made_other = old_made(&s, &t, "sha256:other", false);
    let answers = upgrade_through(w, json!({}));
    let e = editions(w, &t);
    // waiting, the hash fits: linked, the fields of 0.4 gone
    let o = w.obj(&matching).unwrap();
    assert_eq!(o.ends("edition"), e);
    assert!(
        o.parts[RENDERING]
            .get("templateHash")
            .is_none_or(Value::is_null)
    );
    assert!(
        o.parts[RENDERING]
            .get("rejectedWith")
            .is_none_or(Value::is_null)
    );
    // waiting, another hash: rejected with a fixed text, no edition
    let o = w.obj(&changed).unwrap();
    assert_eq!(o.parts[RENDERING]["rejectedWith"], "tpl.template_changed");
    assert_eq!(o.texts["tpl:rejectedDetail"], crate::upgrade::TEXT_CHANGED);
    assert!(o.ends("edition").is_empty());
    // failed in 0.4: the old id, the old text with the attempts, its task stays
    let o = w.obj(&failed).unwrap();
    assert_eq!(
        o.parts[RENDERING]["rejectedWith"],
        "template.compile_failed"
    );
    assert_eq!(
        o.texts["tpl:rejectedDetail"],
        "template.compile_failed: line 3 (attempts before the update: 3)"
    );
    assert!(!o.texts.contains_key("tpl:renderingError"));
    assert_eq!(o.ends("edition"), e);
    assert_eq!(o.parts[TASK]["role"], "tpl:steward");
    // made: linked when open and fitting; frozen or another hash untouched
    assert_eq!(w.obj(&made_open).unwrap().ends("edition"), e);
    for d in [&made_frozen, &made_other] {
        let o = w.obj(d).unwrap();
        assert!(o.ends("edition").is_empty());
        assert!(o.parts[GENERATED]["templateHash"].is_string());
    }
    assert_eq!(total(&answers, "documents.linked"), 3);
    assert_eq!(total(&answers, "documents.rejected"), 1);
    assert_eq!(total(&answers, "documents.kept"), 1);
    assert_eq!(total(&answers, "documents.frozen"), 1);
    assert_eq!(last(&answers)["stock"], "converted");
}

/// The kernel freezes at the end of the operation: edition 1, made by the step `templates` of a
/// call, reads unfrozen to the step `documents` of the same call. A waiting document whose
/// template was active still names edition 1, and one of a template that was a draft is rejected.
#[test]
fn documents_brought_over_in_the_call_that_made_edition_one_name_it() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let (t, _) = old_template(w, "Same call", "active", None);
    let (t_draft, _) = old_template(w, "Same call draft", "draft", None);
    let hash = hash_of(w, &t);
    let waiting = old_waiting(&s, &t, &hash, "open");
    let draft_hash = hash_of(w, &t_draft);
    let waiting_draft = old_waiting(&s, &t_draft, &draft_hash, "open");
    take_tickets(w);
    let first = ok(call(w, json!({})));
    assert_eq!(first["templates"]["converted"], 2, "{first}");
    assert_eq!(first["documents"]["linked"], 1, "{first}");
    let e = editions(w, &t);
    assert!(w.obj(&e[0]).unwrap().frozen);
    let o = w.obj(&waiting).unwrap();
    assert_eq!(o.ends("edition"), e);
    assert!(
        o.parts[RENDERING]
            .get("rejectedWith")
            .is_none_or(Value::is_null)
    );
    let o = w.obj(&waiting_draft).unwrap();
    assert_eq!(o.parts[RENDERING]["rejectedWith"], "tpl.no_current");
    assert!(o.ends("edition").is_empty());
}

/// `tpl:user` of 0.4 was assigned at the root with the profile's rooms (it named `tpl/active`);
/// such an assignment still reads the series in `tpl`: before the upgrade `request` says the
/// template is not brought over, after it the document is made.
#[test]
fn a_user_assigned_at_the_root_with_the_profiles_rooms_uses_the_series_of_tpl() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    w.account("U4");
    w.assign("U4", "tpl:user", None);
    w.assign("U4", "dms:clerk", None);
    w.assign("U4", "tpl:issuer", Some(super::world::ROOT));
    let (t, _) = old_template(w, "Root user", "active", None);
    let e = err(w.call("U4", "request", json!({ "template": t, "object": s.doc })));
    assert_eq!(e["error_id"], "tpl.not_converted", "{e}");
    upgrade_through(w, json!({}));
    ok(w.call("U4", "request", json!({ "template": t, "object": s.doc })));
    // the series of the set-up, in `tpl` as well
    ok(w.call(
        "U4",
        "request",
        json!({ "template": s.t, "object": s.doc2 }),
    ));
}

#[test]
fn a_document_failed_in_0_4_fails_for_good_with_its_old_error() {
    let s = super::spec::world(&Catalog::load());
    let w = &s.w;
    let (t, _) = old_template(w, "Letter4", "active", None);
    let hash = hash_of(w, &t);
    let failed = old_waiting(&s, &t, &hash, "failed");
    w.set_attr(
        &failed,
        RENDERING,
        "errorId",
        json!("template.compile_failed"),
    );
    w.set_text(
        &failed,
        "tpl:renderingError",
        "template.compile_failed: line 3",
    );
    // the module reports it once the transaction of its series ended, without a drone
    upgrade_through(w, json!({}));
    let view = w.handle("tpl:system").get(&failed).unwrap();
    let f = crate::parts::failure(&view, RENDERING_FAILURE).expect("the kernel's failure");
    assert_eq!(f.error_id, "template.compile_failed", "{}", f.message);
    assert_eq!(f.message, "template.compile_failed: rejected by the module");
    let e = err(w.call(super::spec::DRONE, "renderInput", json!({ "id": failed })));
    assert_eq!(e["error_id"], "tpl.rendering_closed");
}

#[test]
fn a_document_of_a_draft_template_waits_for_the_edition_in_force() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let (t, _) = old_template(w, "Drafted", "draft", None);
    let hash = hash_of(w, &t);
    let d = old_waiting(&s, &t, &hash, "open");
    let answers = upgrade_through(w, json!({}));
    let o = w.obj(&d).unwrap();
    assert_eq!(o.parts[RENDERING]["rejectedWith"], "tpl.no_current");
    assert_eq!(
        o.texts["tpl:rejectedDetail"],
        crate::upgrade::TEXT_WAS_DRAFT
    );
    assert!(o.ends("edition").is_empty());
    assert_eq!(total(&answers, "documents.rejected"), 1);
}

/// More tickets than a page, the held ones on the first: the pages after it are still dropped; a
/// ticket the trial refuses for another reason than references stays as it is.
#[test]
fn tickets_over_more_than_a_page_go_but_the_held_ones() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let tpl = w.room("tpl");
    let mut tickets: Vec<String> = (0..130)
        .map(|i| {
            w.object(
                &[(
                    crate::UPGRADE_TICKET,
                    json!({ "template": format!("t{i}"), "ticket": format!("k{i}"), "version": 1, "tries": 0 }),
                )],
                &[&tpl],
            )
        })
        .collect();
    tickets.sort();
    for t in &tickets[..3] {
        w.link(&s.doc2, "dms:Document.concerns", t);
    }
    w.fail_blockers(&tickets[3], Some("lock.held"));
    let answers = upgrade_all(w, json!({}));
    assert_eq!(total(&answers, "held.count"), 4, "{answers:?}");
    let left = w.in_room(&tpl, crate::UPGRADE_TICKET);
    assert_eq!(left.len(), 4, "{left:?}");
    for t in &tickets[..3] {
        assert_eq!(w.obj(t).unwrap().parts[crate::UPGRADE_TICKET]["ticket"], "");
    }
    let locked = w.obj(&tickets[3]).unwrap();
    assert_ne!(
        locked.parts[crate::UPGRADE_TICKET]["ticket"],
        "",
        "not emptied"
    );
    let item = answers
        .iter()
        .flat_map(|a| a["held"]["items"].as_array().cloned().unwrap_or_default())
        .find(|i| i["id"] == json!(tickets[3]))
        .expect("the locked ticket is named");
    assert_eq!(item["errorId"], "lock.held");
}

#[test]
fn held_settings_are_merged_and_stay() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let tpl = w.room("tpl");
    let s1 = w.object(
        &[(SETTINGS, json!({ "dataOperations": ["sales:invoiceData"] }))],
        &[&tpl],
    );
    let s2 = w.object(
        &[(SETTINGS, json!({ "dataOperations": ["crm:contactData"] }))],
        &[&tpl],
    );
    w.link(&s.doc2, "dms:Document.concerns", &s2);
    let answers = upgrade_all(w, json!({}));
    assert_eq!(total(&answers, "config.merged"), 2);
    assert_eq!(total(&answers, "config.removed"), 1);
    assert_eq!(total(&answers, "held.count"), 1, "{answers:?}");
    assert!(w.obj(&s1).is_none() && w.obj(&s2).is_some());
    let cfg = w.in_room(&tpl, CONFIG);
    assert_eq!(
        w.obj(&cfg[0]).unwrap().parts[CONFIG]["dataOperations"],
        json!(["sales:invoiceData", "crm:contactData"])
    );
}

#[test]
fn the_room_tpl_active_the_kernels_trial_refuses_is_kept_as_held() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let active = active_room(w);
    w.fail_blockers(&active, Some("blockers.unavailable"));
    let answers = upgrade_through(w, json!({}));
    assert_eq!(w.rooms_named("active").len(), 1);
    let kept = answers
        .iter()
        .find_map(|a| a.get("activeRoom").filter(|v| v.get("kept").is_some()))
        .expect("a call names the kept room");
    assert_eq!(kept["held"], true, "{kept}");
    assert_eq!(total(&answers, "held.count"), 1, "{answers:?}");
}

#[test]
fn fail_rejected_keeps_a_held_state_and_its_reporting_survives_an_error_of_the_question() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let tpl = w.room("tpl");
    let states: Vec<String> = (0..3)
        .map(|_| w.object(&[(crate::UPGRADE_STATE, json!({}))], &[&tpl]))
        .collect();
    let mut sorted = states.clone();
    sorted.sort();
    w.link(&s.doc2, "dms:Document.concerns", &sorted[2]);
    let r = ok(w.call(super::world::SYSTEM, "failRejected", json!({})));
    assert_eq!(r["held"], 1, "{r}");
    assert!(w.obj(&sorted[0]).is_some(), "the oldest counts");
    assert!(w.obj(&sorted[1]).is_none());
    assert!(w.obj(&sorted[2]).is_some());
    // an error of the whole question: the run of the schedule does not fail, the state stays
    w.fail_blockers(&sorted[2], Some("order.retry"));
    let r = ok(w.call(super::world::SYSTEM, "failRejected", json!({})));
    assert_eq!(r["held"], 1, "{r}");
    assert!(w.obj(&sorted[2]).is_some());
}

#[test]
fn the_room_tpl_active_goes_when_empty_and_its_user_moves_to_tpl() {
    // empty: deleted
    let s = setup(&Catalog::load());
    let w = &s.w;
    active_room(w);
    let last_answer = upgrade_through(w, json!({}));
    assert!(w.rooms_named("active").is_empty());
    assert_eq!(last(&last_answer)["activeRoom"], json!({ "removed": true }));
    // with an assignment of tpl:user: it moves to tpl, and the room goes
    let s = setup(&Catalog::load());
    let w = &s.w;
    let active = active_room(w);
    w.account("U");
    let a = w.assign("U", "tpl:user", Some(&active));
    let answers = upgrade_through(w, json!({}));
    assert!(w.rooms_named("active").is_empty());
    assert!(w.obj(&a).is_none());
    assert_eq!(
        users_at(w, &w.room("tpl"), "U"),
        vec![(None, "module:tpl".to_string())]
    );
    let removed = answers
        .iter()
        .find_map(|a| a.get("activeRoom").filter(|v| v.get("removed").is_some()))
        .expect("a call names the deleted room");
    assert_eq!(removed["moved"], 1, "{removed}");
}

#[test]
fn open_runs_of_0_4_get_their_report() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let (t, _) = old_template(w, "Runs", "active", None);
    let hash = hash_of(w, &t);
    let d1 = old_made(&s, &t, &hash, false);
    let d2 = old_made(&s, &t, &hash, false);
    let open = old_run_of(&s, "M", &t, &[&d1, &d2], Some("x000100"));
    let done = old_run_of(&s, "N", &t, &[&d1], None);
    let answers = upgrade_through(w, json!({}));
    let o = w.obj(&open).unwrap();
    assert_eq!(o.parts[RUN_REPORT]["outcome"], "closed");
    assert_eq!(o.parts[RUN_REPORT]["created"], 2);
    assert!(o.parts[RUN].get("cursor").is_none_or(Value::is_null));
    assert_eq!(o.ends("edition"), editions(w, &t));
    assert_eq!(
        w.obj(&done).unwrap().parts[RUN_REPORT]["outcome"],
        "created"
    );
    assert_eq!(total(&answers, "runs.reported"), 2);
    // one key for runs: the last answer names all closed runs of the tenant
    let last = last(&answers);
    assert_eq!(last["runs"]["closed"], 1);
    assert_eq!(last["runs"]["ids"], json!([open]));
    assert!(last.get("openRuns").is_none());
}

#[test]
fn the_report_counts_documents_left_before_and_after_the_documents_step() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let (t, _) = old_template(w, "Count", "active", None);
    let hash = hash_of(w, &t);
    let frozen = old_made(&s, &t, &hash, true);
    let other = old_made(&s, &t, "sha256:other", false);
    old_made(&s, &t, &hash, false);
    old_waiting(&s, &t, &hash, "open");
    take_tickets(w);
    // the templates only: the series of the setup and the template of 0.4
    ok(call(
        w,
        json!({ "next": { "v": 4, "step": "templates", "after": null }, "limit": 2 }),
    ));
    assert_eq!(editions(w, &t).len(), 1);
    let before = report_only(w);
    // the waiting document went over with its series, in its transaction
    assert_eq!(before["documents"]["left"], 1, "{before}");
    assert_eq!(before["stock"], "open");
    let answers = upgrade_through(w, json!({}));
    let after = last(&answers);
    assert_eq!(after["documents"]["left"], 0);
    assert_eq!(after["documents"]["converted"], 4);
    assert_eq!(after["stock"], "converted");
    for d in [&frozen, &other] {
        let o = w.obj(d).unwrap();
        assert!(o.ends("edition").is_empty());
        assert_eq!(o.ends("template"), vec![t.clone()]);
    }
}

#[test]
fn templates_go_on_after_the_deadline_and_a_shared_purpose_is_marked() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let ts: Vec<String> = (0..6)
        .map(|i| old_template(w, &format!("T{i}"), "active", None).0)
        .collect();
    w.set_attr(&ts[0], TEMPLATE, "purpose", json!("invoice"));
    w.set_attr(&ts[1], TEMPLATE, "purpose", json!("invoice"));
    // an active template without a file
    w.set_content(&ts[2], Value::Null);
    w.tick_ms(1_000);
    let answers = upgrade_through(w, json!({}));
    assert!(answers.len() > 3);
    for t in &ts[2..] {
        assert_eq!(editions(w, t).len(), 1, "{t} once");
    }
    assert_eq!(editions(w, &ts[0]).len(), 1);
    assert!(editions(w, &ts[1]).is_empty());
    assert_eq!(
        marks(w),
        vec![(
            ts[1].clone(),
            "templates".into(),
            Some("tpl.purpose_taken".into())
        )]
    );
    let dup = last(&answers)["templates"]["duplicatePurpose"].clone();
    for t in &ts[..2] {
        assert!(dup.as_array().unwrap().contains(&json!(t)), "{dup}");
    }
    let e = w.obj(&editions(w, &ts[2])[0]).unwrap();
    assert!(e.content.is_null());
    assert!(e.frozen);
}

#[test]
fn a_template_changed_before_its_order_is_brought_over_from_its_new_state() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let (t, _) = old_template(w, "Moving", "active", None);
    w.fail_write(&t, Some("version.changed"));
    take_tickets(w);
    ok(call(w, json!({})));
    assert_eq!(
        marks(w),
        vec![(
            t.clone(),
            "templates".into(),
            Some("version.changed".into())
        )]
    );
    assert!(editions(w, &t).is_empty());
    // someone changed it in between; a run with retryFailed reads and hashes the new state
    w.fail_write(&t, None);
    w.set_attr(&t, TEMPLATE, "titlePattern", json!("Moved {number}"));
    let hash = hash_of(w, &t);
    upgrade_through(w, json!({ "retryFailed": true }));
    let e = editions(w, &t);
    assert_eq!(
        w.obj(&e[0]).unwrap().parts[EDITION]["legacyHash"],
        json!(hash)
    );
}

#[test]
fn a_template_with_two_assets_of_one_name_is_marked() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let (t, assets) = old_template(w, "Twice", "active", None);
    w.set_attr(&assets[1], ASSET, "name", json!("logo.png"));
    upgrade_through(w, json!({}));
    assert_eq!(
        marks(w),
        vec![(t.clone(), "templates".into(), Some("tpl.asset_name".into()))]
    );
    assert!(editions(w, &t).is_empty());
}

#[test]
fn a_template_with_a_technique_no_edition_may_have_is_marked_and_the_others_go_on() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let (bad, _) = old_template(w, "Typst to Word", "draft", None);
    w.set_attr(&bad, TEMPLATE, "output", json!("docx"));
    let (good, _) = old_template(w, "Letter", "active", None);
    upgrade_through(w, json!({}));
    assert_eq!(
        marks(w),
        vec![(
            bad.clone(),
            "templates".into(),
            Some("tpl.broken_template".into())
        )]
    );
    assert!(editions(w, &bad).is_empty());
    assert_eq!(editions(w, &good).len(), 1);
    // a second run writes nothing new
    upgrade_through(w, json!({}));
    assert_eq!(editions(w, &good).len(), 1);
    assert!(editions(w, &bad).is_empty());
}

// ----- one transaction per series -----

/// The ends of the carrier's transactions so far (without dry runs).
fn ends_of_tx(w: &World) -> usize {
    w.calls()
        .iter()
        .filter(|c| c.starts_with("tpl:system end_transaction ") && !c.ends_with(" dry_run"))
        .count()
}

/// The state of `upgradeStock` at the server: its objects and the transaction each names.
fn upgrade_states(w: &World) -> Vec<Option<String>> {
    w.in_room(&w.room("tpl"), crate::UPGRADE_STATE)
        .iter()
        .map(|id| {
            w.obj(id).unwrap().parts[crate::UPGRADE_STATE]
                .get("tx")
                .and_then(Value::as_str)
                .map(String::from)
        })
        .collect()
}

/// A series of 0.4 with `n` waiting documents made with its template hash.
fn series_waiting(s: &Setup, name: &str, n: usize) -> (String, Vec<String>) {
    let (t, _) = old_template(&s.w, name, "active", None);
    let hash = hash_of(&s.w, &t);
    let docs = (0..n).map(|_| old_waiting(s, &t, &hash, "open")).collect();
    (t, docs)
}

/// The call that takes the tickets for the files of the templates of 0.4: as in the kernel, a
/// request of a transaction finds a ticket only once the call that took it is committed, so the
/// transactions begin in the next call.
pub(super) fn take_tickets(w: &World) {
    let r = ok(call(
        w,
        json!({ "next": { "v": 4, "step": "templates", "after": null } }),
    ));
    assert_eq!(r["next"]["tx"]["id"], "", "no transaction began: {r}");
}

/// A call of the step `templates` that stops right after the first request of the transaction
/// of the first series of 0.4: the second reading of the clock in the step passes the deadline.
fn call_until_first_request(w: &World, params: Value) -> Value {
    let mut params = params;
    if params.get("next").is_none() {
        params["next"] = json!({ "v": 4, "step": "templates", "after": null });
    }
    if w.in_room(&w.room("tpl"), crate::UPGRADE_TICKET).is_empty() {
        take_tickets(w);
    }
    w.tick_ms(crate::upgrade::DEADLINE_MS / 2 + 1);
    let r = ok(call(w, params));
    w.tick_ms(0);
    r
}

/// The case for the keeper rows of the transaction: edition 1 in every room of the template.
pub(super) fn tx_case(cat: &Catalog) {
    let s = setup(cat);
    let w = &s.w;
    let other = w.add_room("letters", &w.room("tpl"));
    let (t, _) = old_template(w, "Placed", "active", Some(&other));
    let hash = hash_of(w, &t);
    let d = old_waiting(&s, &t, &hash, "open");
    let first = call_until_first_request(w, json!({}));
    assert!(first["more"] == true, "{first}");
    assert_eq!(upgrade_states(w).len(), 1, "the call notes its transaction");
    upgrade_all(w, json!({ "next": first["next"] }));
    assert!(marks(w).is_empty(), "{:?}", marks(w));
    let e = editions(w, &t);
    assert_eq!(e.len(), 1);
    let rooms = &w.obj(&e[0]).unwrap().rooms;
    assert!(
        rooms.contains(&w.room("tpl")) && rooms.contains(&other),
        "{rooms:?}"
    );
    assert_eq!(w.obj(&d).unwrap().ends("edition"), e);
    assert_eq!(
        upgrade_states(w),
        vec![None],
        "the state names no transaction"
    );
}

#[test]
fn edition_one_lies_in_every_room_of_its_template() {
    tx_case(&Catalog::load());
}

#[test]
fn a_series_and_its_waiting_documents_go_over_in_one_end() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let (t, docs) = series_waiting(&s, "Three", 3);
    let answers = upgrade_all(w, json!({}));
    assert_eq!(ends_of_tx(w), 1);
    let e = editions(w, &t);
    for d in &docs {
        assert_eq!(w.obj(d).unwrap().ends("edition"), e);
    }
    assert_eq!(total(&answers, "documents.linked"), 3);
    assert_eq!(total(&answers, "templates.converted"), 1);
    // nothing of it before the end: one stop after the first request writes nothing outside
    let s = setup(&Catalog::load());
    let w = &s.w;
    let (t, docs) = series_waiting(&s, "Three", 3);
    call_until_first_request(w, json!({}));
    assert!(editions(w, &t).is_empty());
    assert!(w.obj(&docs[0]).unwrap().ends("edition").is_empty());
    assert!(w.obj(&t).unwrap().parts[TEMPLATE]["status"].is_string());
}

#[test]
fn an_end_refused_marks_the_series_in_the_same_call_and_the_next_one_goes_on() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let (a, _) = series_waiting(&s, "Changed", 2);
    let (b, _) = series_waiting(&s, "Fine", 1);
    let first = call_until_first_request(w, json!({}));
    // someone changes the template while its transaction is open: the end refuses it
    w.set_attr(&a, TEMPLATE, "titlePattern", json!("Other {number}"));
    let r = ok(call(w, json!({ "next": first["next"] })));
    assert_eq!(
        marks(w),
        vec![(
            a.clone(),
            "templates".into(),
            Some("version.changed".into())
        )]
    );
    assert!(editions(w, &a).is_empty());
    assert_eq!(r["failures"]["marked"], 1, "{r}");
    upgrade_all(w, json!({ "next": r["next"] }));
    assert_eq!(editions(w, &b).len(), 1);
}

#[test]
fn an_end_that_meets_a_lock_is_repeated_with_the_open_transaction() {
    // the kernel leaves the transaction open when its end answers `order.retry`: the next call
    // ends the same transaction, nothing is marked
    let s = setup(&Catalog::load());
    let w = &s.w;
    let (t, docs) = series_waiting(&s, "Locked", 2);
    w.end_meets_locks(1);
    let answers = upgrade_all(w, json!({}));
    assert!(marks(w).is_empty(), "{:?}", marks(w));
    assert_eq!(ends_of_tx(w), 2, "the end is repeated once");
    let e = editions(w, &t);
    assert_eq!(e.len(), 1);
    for d in &docs {
        assert_eq!(w.obj(d).unwrap().ends("edition"), e);
    }
    assert_eq!(total(&answers, "templates.converted"), 1);
    assert!(
        answers
            .iter()
            .any(|a| a["waiting"]["errorId"] == "order.retry"),
        "{answers:?}"
    );
    assert_eq!(upgrade_states(w), vec![None]);
}

#[test]
fn an_end_that_meets_locks_three_times_marks_the_series_and_rolls_back() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let (t, docs) = series_waiting(&s, "Stuck", 2);
    w.end_meets_locks(3);
    let answers = upgrade_all(w, json!({}));
    assert_eq!(ends_of_tx(w), 3, "{answers:?}");
    assert_eq!(
        marks(w),
        vec![(t.clone(), "templates".into(), Some("order.retry".into()))]
    );
    assert!(
        editions(w, &t).is_empty(),
        "nothing of the transaction stays"
    );
    for d in &docs {
        assert!(w.obj(d).unwrap().ends("edition").is_empty());
    }
    assert!(w.open_txs("tpl:system").is_empty(), "rolled back");
    assert_eq!(upgrade_states(w), vec![None]);
}

#[test]
fn a_held_lock_at_the_end_aborts_and_marks_at_once() {
    // the kernel aborts a transaction whose end meets a lock: it is not ended again
    let s = setup(&Catalog::load());
    let w = &s.w;
    let (t, _) = series_waiting(&s, "Held at the end", 2);
    w.end_meets_held_lock();
    let answers = upgrade_all(w, json!({}));
    assert_eq!(ends_of_tx(w), 1, "{answers:?}");
    assert_eq!(
        marks(w),
        vec![(t.clone(), "templates".into(), Some("lock.held".into()))]
    );
    assert!(editions(w, &t).is_empty());
    assert!(w.open_txs("tpl:system").is_empty());
}

#[test]
fn a_transaction_that_expires_between_two_stalled_ends_is_begun_again() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let (t, docs) = series_waiting(&s, "Expiring", 2);
    w.end_meets_locks(1);
    let mut r = ok(call(w, json!({})));
    for _ in 0..20 {
        if r["waiting"]["errorId"] == "order.retry" {
            break;
        }
        r = ok(call(w, json!({ "next": r["next"] })));
    }
    assert_eq!(r["waiting"]["errorId"], "order.retry", "{r}");
    let open = w.open_txs("tpl:system");
    assert_eq!(open.len(), 1);
    w.expire_tx(&open[0]);
    upgrade_all(w, json!({ "next": r["next"] }));
    assert!(marks(w).is_empty(), "{:?}", marks(w));
    let e = editions(w, &t);
    assert_eq!(e.len(), 1);
    for d in &docs {
        assert_eq!(w.obj(d).unwrap().ends("edition"), e);
    }
    assert!(w.open_txs("tpl:system").is_empty());
    assert_eq!(upgrade_states(w), vec![None]);
}

#[test]
fn an_end_that_finds_the_transaction_expired_begins_the_series_again() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let (t, docs) = series_waiting(&s, "Late", 2);
    w.end_finds_expired(1);
    let mut r = ok(call(w, json!({})));
    for _ in 0..20 {
        if r["waiting"]["errorId"] == "tx.expired" || r.get("more").is_none() {
            break;
        }
        r = ok(call(w, json!({ "next": r["next"] })));
    }
    assert_eq!(r["waiting"]["errorId"], "tx.expired", "{r}");
    assert!(marks(w).is_empty(), "{:?}", marks(w));
    let answers = upgrade_all(w, json!({ "next": r["next"] }));
    assert!(marks(w).is_empty(), "{:?}", marks(w));
    let e = editions(w, &t);
    assert_eq!(e.len(), 1);
    for d in &docs {
        assert_eq!(w.obj(d).unwrap().ends("edition"), e);
    }
    assert_eq!(total(&answers, "templates.converted"), 1);
    assert!(w.open_txs("tpl:system").is_empty());
}

#[test]
fn three_ends_that_find_the_transaction_expired_mark_the_series_as_lost() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let (t, _) = series_waiting(&s, "Lost", 2);
    w.end_finds_expired(3);
    upgrade_all(w, json!({}));
    assert_eq!(ends_of_tx(w), 3);
    assert_eq!(
        marks(w),
        vec![(
            t.clone(),
            "templates".into(),
            Some("tpl.upgrade_tx_lost".into())
        )]
    );
    assert!(editions(w, &t).is_empty());
    assert!(w.open_txs("tpl:system").is_empty());
}

#[test]
fn a_dry_end_that_meets_a_lock_is_repeated_as_the_real_one() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let (t, _) = series_waiting(&s, "Dry", 2);
    w.end_meets_locks(1);
    let answers = upgrade_all(w, json!({ "dryRun": true }));
    let dry_ends = w
        .calls()
        .iter()
        .filter(|c| c.starts_with("tpl:system end_transaction ") && c.ends_with(" dry_run"))
        .count();
    assert_eq!(dry_ends, 2, "{answers:?}");
    assert!(
        answers
            .iter()
            .any(|a| a["waiting"]["errorId"] == "order.retry"),
        "{answers:?}"
    );
    assert_eq!(last(&answers)["count"], 0, "nothing would fail");
    assert!(marks(w).is_empty());
    assert!(editions(w, &t).is_empty());
    assert!(w.open_txs("tpl:system").is_empty());
}

fn tickets_taken(w: &World) -> usize {
    w.calls()
        .iter()
        .filter(|c| c.starts_with("tpl:system content_ticket "))
        .count()
}

#[test]
fn the_file_of_a_template_goes_over_by_a_ticket_taken_in_the_call_before() {
    // a ticket module code takes is a row of the open order: a request of the transaction finds
    // it only once that call is committed
    let s = setup(&Catalog::load());
    let w = &s.w;
    let (t, docs) = series_waiting(&s, "File", 2);
    let r1 = ok(call(w, json!({})));
    assert!(w.open_txs("tpl:system").is_empty(), "{r1}");
    assert_eq!(w.in_room(&w.room("tpl"), crate::UPGRADE_TICKET).len(), 1);
    assert_eq!(tickets_taken(w), 1);
    let answers = upgrade_all(w, json!({ "next": r1["next"] }));
    assert!(marks(w).is_empty(), "{:?}", marks(w));
    let e = editions(w, &t);
    assert_eq!(e.len(), 1);
    assert!(
        !w.obj(&e[0]).unwrap().content.is_null(),
        "the file went over"
    );
    for d in &docs {
        assert_eq!(w.obj(d).unwrap().ends("edition"), e);
    }
    assert_eq!(total(&answers, "templates.converted"), 1);
    assert_eq!(tickets_taken(w), 1, "one ticket");
    assert!(w.in_room(&w.room("tpl"), crate::UPGRADE_TICKET).is_empty());
}

#[test]
fn a_ticket_a_live_reference_holds_is_emptied_and_named_in_held() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let (t, _) = series_waiting(&s, "File", 2);
    let r1 = ok(call(w, json!({})));
    let tickets = w.in_room(&w.room("tpl"), crate::UPGRADE_TICKET);
    assert_eq!(tickets.len(), 1);
    w.link(&s.doc2, "dms:Document.concerns", &tickets[0]);
    let answers = upgrade_all(w, json!({ "next": r1["next"] }));
    assert_eq!(editions(w, &t).len(), 1, "the series went over");
    assert_eq!(total(&answers, "held.count"), 1, "{answers:?}");
    let item = answers
        .iter()
        .find_map(|a| a["held"]["items"].as_array().map(|i| i[0].clone()))
        .unwrap();
    assert_eq!(item["id"], json!(tickets[0]));
    assert_eq!(item["step"], "templates");
    assert_eq!(item["errorId"], "tpl.referenced");
    let left = w.obj(&tickets[0]).unwrap();
    assert_eq!(left.parts[crate::UPGRADE_TICKET]["ticket"], "", "emptied");
    // a later run asks again, names it again, and does not write the emptied ticket again
    let answers = upgrade_all(w, json!({}));
    assert_eq!(total(&answers, "held.count"), 1, "{answers:?}");
    assert_eq!(w.obj(&tickets[0]).unwrap().version, left.version);
    // once the reference is gone, it goes
    w.unlink(&s.doc2, "dms:Document.concerns", &tickets[0]);
    upgrade_all(w, json!({}));
    assert!(w.obj(&tickets[0]).is_none());
}

#[test]
fn one_call_takes_the_tickets_of_the_templates_ahead() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let ts: Vec<String> = (0..4)
        .map(|i| old_template(w, &format!("Ahead {i}"), "active", None).0)
        .collect();
    take_tickets(w);
    assert_eq!(w.in_room(&w.room("tpl"), crate::UPGRADE_TICKET).len(), 4);
    upgrade_all(w, json!({}));
    assert!(marks(w).is_empty(), "{:?}", marks(w));
    for t in &ts {
        assert_eq!(editions(w, t).len(), 1);
    }
    assert_eq!(tickets_taken(w), 4);
    assert!(w.in_room(&w.room("tpl"), crate::UPGRADE_TICKET).is_empty());
}

#[test]
fn a_lapsed_ticket_is_taken_again_and_after_three_the_template_is_marked() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let (t, _) = series_waiting(&s, "Lapsed", 1);
    take_tickets(w);
    w.expire_tickets();
    // the request finds the ticket no more: a fresh one, for the next call
    let r = ok(call(w, json!({})));
    assert!(marks(w).is_empty());
    assert!(w.open_txs("tpl:system").is_empty(), "{r}");
    assert_eq!(tickets_taken(w), 2);
    upgrade_all(w, json!({ "next": r["next"] }));
    assert_eq!(editions(w, &t).len(), 1);
    assert!(marks(w).is_empty());
    // every ticket lapses: the third refusal marks the template
    let s = setup(&Catalog::load());
    let w = &s.w;
    let (t, _) = series_waiting(&s, "Always lapsed", 1);
    let mut r = ok(call(w, json!({})));
    for _ in 0..10 {
        if r.get("more").is_none() {
            break;
        }
        w.expire_tickets();
        r = ok(call(w, json!({ "next": r["next"] })));
    }
    assert_eq!(
        marks(w),
        vec![(t.clone(), "templates".into(), Some("ticket.invalid".into()))]
    );
    assert_eq!(tickets_taken(w), 3);
    assert!(editions(w, &t).is_empty());
    assert!(w.open_txs("tpl:system").is_empty());
    assert!(w.in_room(&w.room("tpl"), crate::UPGRADE_TICKET).is_empty());
}

#[test]
fn a_transaction_begun_again_uses_the_kept_ticket() {
    // the kernel gives a held ticket back when the transaction is lost: the module keeps its
    // record until the end commits and sends it again
    let s = setup(&Catalog::load());
    let w = &s.w;
    let (t, _) = series_waiting(&s, "Again", 150);
    let first = call_until_first_request(w, json!({}));
    let open = w.open_txs("tpl:system");
    assert_eq!(open.len(), 1, "{first}");
    w.expire_tx(&open[0]);
    upgrade_all(w, json!({ "next": first["next"] }));
    assert!(marks(w).is_empty(), "{:?}", marks(w));
    assert_eq!(editions(w, &t).len(), 1);
    assert_eq!(tickets_taken(w), 1, "the ticket given back is used again");
    assert!(w.in_room(&w.room("tpl"), crate::UPGRADE_TICKET).is_empty());
}

#[test]
fn a_ticket_ahead_that_fails_ends_the_search_and_a_full_account_waits() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let ts: Vec<String> = (0..3)
        .map(|i| old_template(w, &format!("Ahead {i}"), "active", None).0)
        .collect();
    // the ticket of the second fails: the call keeps the first one, the third is not taken
    w.fail_ticket(&ts[1], Some("ticket.too_many"));
    take_tickets(w);
    assert_eq!(w.in_room(&w.room("tpl"), crate::UPGRADE_TICKET).len(), 1);
    assert!(marks(w).is_empty());
    // at the second itself the call waits, it marks nothing
    let mut r = ok(call(w, json!({})));
    for _ in 0..20 {
        if r["waiting"]["errorId"] == "ticket.too_many" || r.get("more").is_none() {
            break;
        }
        r = ok(call(w, json!({ "next": r["next"] })));
    }
    assert_eq!(
        r["waiting"],
        json!({ "id": ts[1], "errorId": "ticket.too_many" }),
        "{r}"
    );
    assert_eq!(editions(w, &ts[0]).len(), 1);
    assert!(marks(w).is_empty());
    w.fail_ticket(&ts[1], None);
    upgrade_all(w, json!({ "next": r["next"] }));
    assert!(marks(w).is_empty(), "{:?}", marks(w));
    for t in &ts {
        assert_eq!(editions(w, t).len(), 1);
    }
    assert!(w.in_room(&w.room("tpl"), crate::UPGRADE_TICKET).is_empty());
}

#[test]
fn a_marked_template_ahead_gets_no_ticket_and_none_is_left() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let (a, _) = old_template(w, "First", "active", None);
    let (b, _) = old_template(w, "Marked", "active", None);
    w.object(
        &[(
            UPGRADE_FAILURE,
            json!({ "objectId": b, "step": "templates", "cause": "x" }),
        )],
        &[&w.room("tpl")],
    );
    take_tickets(w);
    let kept = w.in_room(&w.room("tpl"), crate::UPGRADE_TICKET);
    assert_eq!(kept.len(), 1);
    assert_eq!(
        w.obj(&kept[0]).unwrap().parts[crate::UPGRADE_TICKET]["template"],
        json!(a)
    );
    upgrade_all(w, json!({}));
    assert_eq!(editions(w, &a).len(), 1);
    assert!(editions(w, &b).is_empty());
    assert!(w.in_room(&w.room("tpl"), crate::UPGRADE_TICKET).is_empty());
}

#[test]
fn a_dry_run_keeps_its_tickets_for_the_real_run() {
    // a dry run rolls back: the tickets are valid again, and the real run sends them
    let s = setup(&Catalog::load());
    let w = &s.w;
    let (a, _) = series_waiting(&s, "Dry file", 2);
    let (b, _) = old_template(w, "Dry file 2", "active", None);
    let answers = upgrade_all(w, json!({ "dryRun": true }));
    assert_eq!(last(&answers)["count"], 0, "{answers:?}");
    assert_eq!(tickets_taken(w), 2);
    assert_eq!(w.in_room(&w.room("tpl"), crate::UPGRADE_TICKET).len(), 2);
    assert!(w.open_txs("tpl:system").is_empty());
    upgrade_all(w, json!({}));
    assert!(marks(w).is_empty(), "{:?}", marks(w));
    assert_eq!(editions(w, &a).len(), 1);
    assert_eq!(editions(w, &b).len(), 1);
    assert_eq!(tickets_taken(w), 2, "the real run takes no new ticket");
    assert!(w.in_room(&w.room("tpl"), crate::UPGRADE_TICKET).is_empty());
}

#[test]
fn an_end_committed_whose_answer_was_lost_deletes_its_ticket() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let (t, _) = series_waiting(&s, "Lost answer", 2);
    let (u, _) = old_template(w, "Held next", "active", None);
    let first = call_until_first_request(w, json!({}));
    assert_eq!(w.in_room(&w.room("tpl"), crate::UPGRADE_TICKET).len(), 2);
    let tx = w.open_txs("tpl:system");
    w.end_runs_late("ending");
    assert!(call(w, json!({ "next": first["next"] })).is_err());
    w.settle_tx(&tx[0], true);
    // the next template waits for a lock: the step does not end in this call
    w.fail_write(&u, Some("lock.held"));
    let r = ok(call(w, json!({ "next": first["next"] })));
    assert_eq!(r["waiting"]["id"], json!(u), "{r}");
    assert_eq!(editions(w, &t).len(), 1);
    let kept = w.in_room(&w.room("tpl"), crate::UPGRADE_TICKET);
    assert_eq!(kept.len(), 1, "the committed template's record went");
    assert_eq!(
        w.obj(&kept[0]).unwrap().parts[crate::UPGRADE_TICKET]["template"],
        json!(u)
    );
}

#[test]
fn taking_tickets_ahead_stops_at_the_deadline_of_the_call() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let ts: Vec<String> = (0..3)
        .map(|i| old_template(w, &format!("Late {i}"), "active", None).0)
        .collect();
    // the first reading of the clock after the begin passes, the next one is past the deadline
    w.tick_ms(crate::upgrade::DEADLINE_MS / 2 + 1);
    let r = ok(call(
        w,
        json!({ "next": { "v": 4, "step": "templates", "after": null } }),
    ));
    w.tick_ms(0);
    assert_eq!(r["next"]["tx"]["id"], "", "{r}");
    let kept = w.in_room(&w.room("tpl"), crate::UPGRADE_TICKET);
    assert_eq!(kept.len(), 1, "only the first ticket");
    assert_eq!(
        w.obj(&kept[0]).unwrap().parts[crate::UPGRADE_TICKET]["template"],
        json!(ts[0])
    );
    upgrade_all(w, json!({}));
    for t in &ts {
        assert_eq!(editions(w, t).len(), 1);
    }
}

#[test]
fn a_held_lock_at_the_template_waits_and_the_third_call_marks_it() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let (t, _) = series_waiting(&s, "Held", 1);
    w.fail_write(&t, Some("lock.held"));
    take_tickets(w);
    let r1 = ok(call(w, json!({})));
    assert_eq!(r1["waiting"], json!({ "id": t, "errorId": "lock.held" }));
    let r2 = ok(call(w, json!({ "next": r1["next"] })));
    assert_eq!(r2["waiting"]["id"], json!(t));
    assert!(marks(w).is_empty());
    let r3 = ok(call(w, json!({ "next": r2["next"] })));
    assert!(r3.get("waiting").is_none(), "{r3}");
    assert_eq!(
        marks(w),
        vec![(t.clone(), "templates".into(), Some("lock.held".into()))]
    );
    assert!(w.open_txs("tpl:system").is_empty(), "nothing stays open");
}

#[test]
fn a_request_applied_without_its_note_is_found_by_the_count_of_objects() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let (t, docs) = series_waiting(&s, "Crash", 150);
    let first = call_until_first_request(w, json!({}));
    // the next call sends the first page of documents and fails before its answer
    w.crash_after(1);
    assert!(call(w, json!({ "next": first["next"] })).is_err());
    // the caller sends the same next again: the page is not sent twice
    let before = w.calls().len();
    upgrade_all(w, json!({ "next": first["next"] }));
    let requests = w.calls()[before..]
        .iter()
        .filter(|c| c.starts_with("tpl:system order") && c.contains("transaction"))
        .count();
    assert!(requests <= 1, "{requests} requests after the crash");
    assert!(marks(w).is_empty(), "{:?}", marks(w));
    let e = editions(w, &t);
    for d in &docs {
        assert_eq!(w.obj(d).unwrap().ends("edition"), e, "{d}");
    }
}

/// Calls `upgradeStock` from the start, following `next`, until a call fails; its error.
fn call_until_err(w: &World) -> String {
    let mut next = Value::Null;
    for _ in 0..50 {
        let p = if next.is_null() {
            json!({})
        } else {
            json!({ "next": next })
        };
        match call(w, p) {
            Ok(r) if r.get("more").is_some() => next = r["next"].clone(),
            Ok(r) => panic!("no call failed: {r}"),
            Err(e) => return e,
        }
    }
    panic!("no call failed")
}

/// The orders of the carrier in a transaction, among the calls of the world.
fn tx_requests(w: &World) -> usize {
    w.calls()
        .iter()
        .filter(|c| c.starts_with("tpl:system order") && c.contains("transaction"))
        .count()
}

#[test]
fn two_applied_pages_behind_an_old_next_are_not_sent_again() {
    // the same series without a lost answer: how many requests it takes
    let control = {
        let s = setup(&Catalog::load());
        series_waiting(&s, "Pages", 450);
        upgrade_all(&s.w, json!({}));
        tx_requests(&s.w)
    };
    let s = setup(&Catalog::load());
    let w = &s.w;
    let (t, docs) = series_waiting(&s, "Pages", 450);
    let first = call_until_first_request(w, json!({}));
    // two calls send a page each; their answers are lost
    w.tick_ms(crate::upgrade::DEADLINE_MS / 2 + 1);
    let second = ok(call(w, json!({ "next": first["next"] })));
    let third = ok(call(w, json!({ "next": second["next"] })));
    assert_eq!(third["next"]["step"], "templates", "{third}");
    assert!(
        third["next"]["tx"]["part"].as_u64() >= first["next"]["tx"]["part"].as_u64().map(|p| p + 2),
        "{first} {third}"
    );
    w.tick_ms(0);
    // the caller goes on with the first next
    upgrade_all(w, json!({ "next": first["next"] }));
    assert_eq!(tx_requests(w), control, "a page went twice");
    assert!(marks(w).is_empty(), "{:?}", marks(w));
    let e = editions(w, &t);
    assert_eq!(e.len(), 1);
    assert!(docs.iter().all(|d| w.obj(d).unwrap().ends("edition") == e));
}

#[test]
fn a_dry_run_over_more_than_a_minute_keeps_its_transaction() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    series_waiting(&s, "Slow", 300);
    take_tickets(w);
    w.tick_ms(crate::upgrade::DEADLINE_MS / 2 + 1);
    let mut r = ok(call(w, json!({ "dryRun": true })));
    let tx = w.open_txs("tpl:system");
    assert_eq!(tx.len(), 1, "{r}");
    // the dry run notes its transaction
    assert_eq!(upgrade_states(w), vec![Some(tx[0].clone())]);
    let mut calls = 1;
    while r["next"]["step"] == "templates" {
        w.advance_ms(40_000);
        ok(w.call(super::world::SYSTEM, "failRejected", json!({})));
        r = ok(call(w, json!({ "next": r["next"] })));
        calls += 1;
        assert!(calls < 40, "{r}");
    }
    w.tick_ms(0);
    assert!(calls > 3, "{calls}");
    assert_eq!(r["wouldFail"], json!([]), "{r}");
    assert_eq!(r["count"], 0, "{r}");
    assert!(
        w.calls()
            .iter()
            .any(|c| c == &format!("tpl:system end_transaction {} dry_run", tx[0])),
        "the dry run ended its own transaction"
    );
    assert!(w.open_txs("tpl:system").is_empty());
}

#[test]
fn a_call_that_fails_after_its_begin_leaves_no_transaction_open() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let (t, docs) = series_waiting(&s, "Fails", 2);
    take_tickets(w);
    // noting the state at the server fails after the transaction began
    w.fail_create(crate::UPGRADE_STATE, Some("server.busy"));
    w.tick_ms(crate::upgrade::DEADLINE_MS / 2 + 1);
    let e = call_until_err(w);
    w.tick_ms(0);
    assert!(e.contains("server.busy"), "{e}");
    assert!(
        w.open_txs("tpl:system").is_empty(),
        "{:?}",
        w.open_txs("tpl:system")
    );
    w.fail_create(crate::UPGRADE_STATE, None);
    // the next call begins the series again at once and is not held by its own orphan
    upgrade_all(w, json!({}));
    assert!(marks(w).is_empty(), "{:?}", marks(w));
    let e = editions(w, &t);
    assert_eq!(e.len(), 1);
    assert!(docs.iter().all(|d| w.obj(d).unwrap().ends("edition") == e));
}

#[test]
fn a_young_orphan_holding_the_template_makes_the_series_wait_without_a_mark() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let (t, _) = series_waiting(&s, "Orphan", 2);
    // a crash between the begin and the note of the state: a transaction nothing names writes
    // the template
    let h = w.handle(super::world::SYSTEM);
    let tx = crate::tx::begin(&h).unwrap();
    h.order(
        &json!({ "ops": [{ "op": "update", "id": t, "types": { crate::TEMPLATE: {} } }],
        "transaction": tx }),
    )
    .unwrap();
    let mut r = ok(call(w, json!({})));
    for _ in 0..crate::upgrade::TX_STALLS + 2 {
        if r.get("more").is_none() {
            break;
        }
        r = ok(call(w, json!({ "next": r["next"] })));
    }
    assert!(marks(w).is_empty(), "{:?}", marks(w));
    assert_eq!(r["waiting"]["errorId"], "lock.held", "{r}");
    // after a minute the orphan goes, and the series comes over
    w.advance_ms(61_000);
    upgrade_all(w, json!({ "next": r["next"] }));
    assert_ne!(w.tx_info(&tx).unwrap()["state"], "open");
    assert!(marks(w).is_empty(), "{:?}", marks(w));
    assert_eq!(editions(w, &t).len(), 1);
}

#[test]
fn an_end_still_running_is_waited_for_without_a_restart_or_a_mark() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let (t, docs) = series_waiting(&s, "Ending", 2);
    let first = call_until_first_request(w, json!({}));
    let tx = w.open_txs("tpl:system");
    // the end runs past the deadline of the call: its answer is lost, it goes on
    w.end_runs_late("ending");
    assert!(call(w, json!({ "next": first["next"] })).is_err());
    assert_eq!(w.tx_info(&tx[0]).unwrap()["state"], "ending");
    for _ in 0..crate::upgrade::TX_RESTARTS + 1 {
        let r = ok(call(w, json!({ "next": first["next"] })));
        assert_eq!(r["waiting"]["errorId"], "tx.ending", "{r}");
        assert_eq!(w.open_txs("tpl:system"), Vec::<String>::new());
    }
    assert!(marks(w).is_empty(), "{:?}", marks(w));
    w.settle_tx(&tx[0], true);
    upgrade_all(w, json!({ "next": first["next"] }));
    assert!(marks(w).is_empty(), "{:?}", marks(w));
    let e = editions(w, &t);
    assert_eq!(e.len(), 1);
    assert!(docs.iter().all(|d| w.obj(d).unwrap().ends("edition") == e));
    assert_eq!(upgrade_states(w), vec![None]);
}

#[test]
fn a_run_from_the_beginning_waits_for_an_end_still_running() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let (t, _) = series_waiting(&s, "Restart", 2);
    let first = call_until_first_request(w, json!({}));
    let tx = w.open_txs("tpl:system");
    w.end_runs_late("ending");
    assert!(call(w, json!({ "next": first["next"] })).is_err());
    // the caller starts again without next, three times and more
    for _ in 0..crate::upgrade::TX_STALLS + 1 {
        let r = upgrade_all_until_wait(w);
        assert_eq!(r["waiting"]["errorId"], "tx.ending", "{r}");
    }
    assert!(marks(w).is_empty(), "{:?}", marks(w));
    w.settle_tx(&tx[0], true);
    upgrade_all(w, json!({}));
    assert!(marks(w).is_empty(), "{:?}", marks(w));
    assert_eq!(editions(w, &t).len(), 1);
}

/// Calls `upgradeStock` from the start, following `next`, until an answer names `waiting`.
fn upgrade_all_until_wait(w: &World) -> Value {
    let mut r = ok(call(w, json!({})));
    for _ in 0..50 {
        if r.get("waiting").is_some() || r.get("more").is_none() {
            return r;
        }
        r = ok(call(w, json!({ "next": r["next"] })));
    }
    r
}

#[test]
fn a_lost_next_rolls_back_the_transaction_the_state_names() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let (t, _) = series_waiting(&s, "Lost", 2);
    call_until_first_request(w, json!({}));
    let old = w.open_txs("tpl:system");
    assert_eq!(old.len(), 1);
    assert_eq!(upgrade_states(w), vec![Some(old[0].clone())]);
    // the caller lost its next and starts anew
    upgrade_all(w, json!({}));
    assert_ne!(w.tx_info(&old[0]).unwrap()["state"], "open");
    assert_eq!(editions(w, &t).len(), 1);
    assert!(marks(w).is_empty());
    assert_eq!(upgrade_states(w), vec![None]);
}

#[test]
fn a_long_series_keeps_its_transaction_over_calls_and_the_schedule() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let (t, docs) = series_waiting(&s, "Long", 300);
    let mut r = call_until_first_request(w, json!({}));
    let mut calls = 1;
    // a page per call, half a minute apart, the schedule in between
    w.tick_ms(crate::upgrade::DEADLINE_MS / 2 + 1);
    while r["next"]["step"] == "templates" {
        w.advance_ms(30_000);
        ok(w.call(super::world::SYSTEM, "failRejected", json!({})));
        r = ok(call(w, json!({ "next": r["next"] })));
        calls += 1;
        assert!(calls < 40);
    }
    w.tick_ms(0);
    if r.get("more").is_some() {
        upgrade_all(w, json!({ "next": r["next"] }));
    }
    assert!(calls > 3, "{calls}");
    assert_eq!(ends_of_tx(w), 1);
    assert!(marks(w).is_empty(), "{:?}", marks(w));
    let e = editions(w, &t);
    assert!(docs.iter().all(|d| w.obj(d).unwrap().ends("edition") == e));
}

#[test]
fn a_dry_run_writes_nothing_and_names_what_would_fail() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let (bad, assets) = old_template(w, "Broken", "active", None);
    w.fail_write(&assets[1], Some("object.frozen"));
    let (good, _) = series_waiting(&s, "Good", 2);
    let before = w.snapshot_ids();
    let answers = upgrade_all(w, json!({ "dryRun": true }));
    let r = last(&answers);
    assert_eq!(r["dryRun"], true);
    assert_eq!(r["count"], 1, "{r}");
    assert_eq!(r["wouldFail"][0]["id"], json!(bad));
    assert_eq!(r["wouldFail"][0]["errorId"], "object.frozen");
    // only the state of dry runs is new, and empty again, and the tickets it keeps for the real
    // run
    let mut states = w.in_room(&w.room("tpl"), crate::UPGRADE_STATE);
    let tickets = w.in_room(&w.room("tpl"), crate::UPGRADE_TICKET);
    assert_eq!(tickets.len(), 2);
    states.extend(tickets);
    let (rooms, objects) = w.snapshot_ids();
    let objects: Vec<String> = objects
        .into_iter()
        .filter(|o| !states.contains(o))
        .collect();
    assert_eq!((rooms, objects), before);
    assert!(marks(w).is_empty());
    assert!(editions(w, &good).is_empty());
    assert!(w.open_txs("tpl:system").is_empty());
    assert!(upgrade_states(w).iter().all(Option::is_none));
    // with retryFailed: refused
    let e = err(call(w, json!({ "dryRun": true, "retryFailed": true })));
    assert_eq!(e["error_id"], "tpl.bad_params");
}

#[test]
fn a_dry_run_during_a_real_one_rolls_it_back_and_the_real_one_begins_anew() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let (t, docs) = series_waiting(&s, "Twice", 2);
    let first = call_until_first_request(w, json!({}));
    let real = w.open_txs("tpl:system");
    upgrade_all(w, json!({ "dryRun": true }));
    assert_ne!(w.tx_info(&real[0]).unwrap()["state"], "open");
    upgrade_all(w, json!({ "next": first["next"] }));
    assert!(marks(w).is_empty(), "{:?}", marks(w));
    let e = editions(w, &t);
    assert_eq!(e.len(), 1);
    assert!(docs.iter().all(|d| w.obj(d).unwrap().ends("edition") == e));
}

#[test]
fn a_large_series_brings_its_documents_over_outside_its_transaction() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let (t, docs) = series_waiting(&s, "Large", crate::upgrade::TX_DOCUMENTS + 1);
    let answers = upgrade_all(w, json!({}));
    assert!(
        answers.iter().any(|a| a["largeSeries"] == json!([t])),
        "a call names the series"
    );
    assert_eq!(total(&answers, "documents.linked") as usize, docs.len());
    let e = editions(w, &t);
    assert!(docs.iter().all(|d| w.obj(d).unwrap().ends("edition") == e));
}

#[test]
fn five_templates_with_one_finding_are_five_marks_and_the_run_goes_on() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let bad: Vec<String> = (0..5)
        .map(|i| {
            let (t, _) = old_template(w, &format!("Typst to Word {i}"), "draft", None);
            w.set_attr(&t, TEMPLATE, "output", json!("docx"));
            t
        })
        .collect();
    let answers = upgrade_through(w, json!({}));
    assert!(
        answers
            .iter()
            .all(|a| a["error_id"] != "tpl.upgrade_systemic"),
        "{answers:?}"
    );
    let marked: Vec<String> = marks(w).into_iter().map(|(id, _, _)| id).collect();
    for t in &bad {
        assert!(marked.contains(t), "{t}");
    }
    assert!(last(&answers).get("more").is_none());
}

// ----- the step `activeRoom`: the assignments of `tpl/active` -----

const ASSIGNMENT: &str = "base:Assignment";

/// The `tpl:user` assignments of `holder` lying in `room`, as (mask, origin).
fn users_at(w: &World, room: &str, holder: &str) -> Vec<(Option<String>, String)> {
    w.in_room(room, ASSIGNMENT)
        .into_iter()
        .filter_map(|id| w.obj(&id))
        .filter(|o| {
            o.refs
                .get("holder")
                .is_some_and(|h| h.iter().any(|x| x == holder))
        })
        .filter(|o| o.parts[ASSIGNMENT]["profile"] == "tpl:user")
        .map(|o| {
            let p = &o.parts[ASSIGNMENT];
            (
                p.get("mask").and_then(Value::as_str).map(String::from),
                p.get("origin")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
            )
        })
        .collect()
}

/// `upgradeStock` until the answer has no `more`, with the `limit` of `first` on every call,
/// passing over what fails (`tpl.upgrade_object_failed`) or cannot be marked
/// (`tpl.upgrade_mark_failed`) with the `next` of the error; returns answers and errors. Every
/// `next` names at most one assignment of the steps over `tpl/active` in `skip`.
fn through(w: &World, first: Value) -> Vec<Value> {
    let limit = first.get("limit").cloned();
    let mut params = first;
    let mut answers = vec![];
    loop {
        assert!(answers.len() < 80, "upgradeStock does not end: {answers:?}");
        let (out, next) = match w.call("A", "upgradeStock", params.clone()) {
            Ok(r) => {
                let n = r.get("next").cloned();
                (r, n)
            }
            Err(e) => {
                let e: Value = serde_json::from_str(&e).unwrap();
                assert!(
                    matches!(
                        e["error_id"].as_str(),
                        Some("tpl.upgrade_object_failed" | "tpl.upgrade_mark_failed")
                    ),
                    "{e}"
                );
                (e.clone(), Some(e["params"]["next"].clone()))
            }
        };
        if let Some(n) = &next {
            let skipped = n["skip"].as_array().map_or(0, |k| {
                k.iter()
                    .filter(|k| k["step"] == "activeRoom" || k["step"] == "activeAssignments")
                    .count()
            });
            assert!(skipped <= 1, "{n}");
        }
        let done = out.get("error_id").is_none() && out.get("more").is_none();
        answers.push(out);
        if done {
            return answers;
        }
        params = json!({ "next": next.expect("a next") });
        if let Some(l) = &limit {
            params["limit"] = l.clone();
        }
    }
}

fn orders(w: &World) -> Vec<String> {
    w.calls()
        .into_iter()
        .filter(|l| l.contains(" order "))
        .collect()
}

/// `tpl:user` of an account and of a group (with the mask `read`) at `tpl/active` move to `tpl`,
/// an assignment of another module's profile there ends, the room goes; a second run writes
/// nothing. Exercises the carrier's `grant` on assignments at `tpl`.
pub(super) fn active_room_case(cat: &Catalog) {
    let s = setup(cat);
    let w = &s.w;
    let active = active_room(w);
    let tpl = w.room("tpl");
    w.account("U");
    let group = w.object(&[("base:Group", json!({ "name": "G" }))], &[ROOT]);
    let u = w.assign("U", "tpl:user", Some(&active));
    let g = w.assign(&group, "tpl:user", Some(&active));
    w.set_attr(&g, ASSIGNMENT, "mask", json!("read"));
    let reader = w.assign("U", "dms:reader", Some(&active));
    let answers = through(w, json!({}));
    assert_eq!(
        users_at(w, &tpl, "U"),
        vec![(None, "module:tpl".to_string())]
    );
    assert_eq!(
        users_at(w, &tpl, &group),
        vec![(Some("read".to_string()), "module:tpl".to_string())]
    );
    for a in [&u, &g, &reader] {
        assert!(w.obj(a).is_none(), "{a}");
    }
    assert!(w.rooms_named("active").is_empty());
    assert_eq!(total(&answers, "activeRoom.moved"), 2, "{answers:?}");
    assert_eq!(total(&answers, "activeRoom.existing"), 0);
    assert_eq!(total(&answers, "activeRoom.ended"), 1);
    let done = answers
        .iter()
        .find_map(|a| a.get("activeRoom").filter(|v| v.get("removed").is_some()))
        .expect("a call names the deleted room");
    assert_eq!(done["endedProfiles"], json!({ "dms:reader": 1 }), "{done}");
    assert_eq!(done["endedIds"], json!([reader]));
    assert!(done.get("refused").is_none());
    w.clear_calls();
    through(w, json!({}));
    assert!(orders(w).is_empty(), "{:?}", orders(w));
}

#[test]
fn tpl_user_at_tpl_active_moves_to_tpl_and_others_end() {
    active_room_case(&Catalog::load());
}

#[test]
fn tpl_author_at_tpl_active_stays_and_keeps_the_room() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let active = active_room(w);
    w.account("U");
    let author = w.assign("U", "tpl:author", Some(&active));
    let user = w.assign("U", "tpl:user", Some(&active));
    let answers = through(w, json!({}));
    assert!(w.obj(&author).is_some());
    assert!(w.obj(&user).is_none());
    assert_eq!(users_at(w, &w.room("tpl"), "U").len(), 1);
    assert_eq!(w.rooms_named("active").len(), 1);
    let kept = answers
        .iter()
        .find_map(|a| a.get("activeRoom").filter(|v| v.get("kept").is_some()))
        .expect("a call names the kept room");
    assert_eq!(kept["assignments"], 1, "{kept}");
    assert_eq!(kept["left"], 1);
    assert_eq!(kept["leftProfiles"], json!({ "tpl:author": 1 }));
    assert_eq!(kept["moved"], 1);
    // a second run leaves it as it is
    w.clear_calls();
    through(w, json!({}));
    assert!(orders(w).is_empty(), "{:?}", orders(w));
    assert!(w.obj(&author).is_some());
}

#[test]
fn a_holder_gets_tpl_user_at_tpl_once() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let active = active_room(w);
    let tpl = w.room("tpl");
    for a in ["U", "V", "R"] {
        w.account(a);
    }
    // U: a masked one first (by id), then two without a mask; nothing at tpl
    let u3 = w.assign("U", "tpl:user", Some(&active));
    w.set_attr(&u3, ASSIGNMENT, "mask", json!("read"));
    let u1 = w.assign("U", "tpl:user", Some(&active));
    let u2 = w.assign("U", "tpl:user", Some(&active));
    // V: tpl:user at tpl already (assigned by hand), a masked one at tpl/active
    w.assign("V", "tpl:user", Some(&tpl));
    let v1 = w.assign("V", "tpl:user", Some(&active));
    w.set_attr(&v1, ASSIGNMENT, "mask", json!("read"));
    // R: the one at tpl a rule made does not count
    let r0 = w.assign("R", "tpl:user", Some(&tpl));
    w.set_attr(&r0, ASSIGNMENT, "origin", json!("rule:x:all"));
    let r1 = w.assign("R", "tpl:user", Some(&active));
    let answers = through(w, json!({}));
    for a in [&u1, &u2, &u3, &v1, &r1] {
        assert!(w.obj(a).is_none(), "{a}");
    }
    assert_eq!(
        users_at(w, &tpl, "U"),
        vec![(None, "module:tpl".to_string())]
    );
    assert_eq!(users_at(w, &tpl, "V"), vec![(None, String::new())]);
    assert_eq!(users_at(w, &tpl, "R").len(), 2);
    assert_eq!(total(&answers, "activeRoom.moved"), 5, "{answers:?}");
    assert_eq!(total(&answers, "activeRoom.existing"), 3);
    assert!(w.rooms_named("active").is_empty());
}

#[test]
fn assignments_the_kernel_refuses_are_marked_and_the_run_goes_on() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let active = active_room(w);
    w.account("U");
    // dms:clerk hands out place and remove: reserved to dms in rooms of dms (grant.reserved)
    let clerks: Vec<String> = (0..3)
        .map(|_| w.assign("U", "dms:clerk", Some(&active)))
        .collect();
    let user = w.assign("U", "tpl:user", Some(&active));
    let answers = through(w, json!({}));
    assert!(
        answers
            .iter()
            .all(|a| a["error_id"] != "tpl.upgrade_systemic"),
        "{answers:?}"
    );
    let failed = answers
        .iter()
        .filter(|a| a["error_id"] == "tpl.upgrade_object_failed")
        .count();
    assert_eq!(failed, 3, "{answers:?}");
    let marked = marks(w);
    for c in &clerks {
        assert!(w.obj(c).is_some());
        assert!(
            marked.contains(&(
                c.clone(),
                "activeAssignments".to_string(),
                Some("grant.reserved".to_string())
            )),
            "{marked:?}"
        );
    }
    assert!(w.obj(&user).is_none());
    assert_eq!(users_at(w, &w.room("tpl"), "U").len(), 1);
    assert_eq!(w.rooms_named("active").len(), 1);
    // refused where they failed, named again as marked by the step that deletes the room
    assert_eq!(
        total(&answers, "activeRoom.refused.count"),
        6,
        "{answers:?}"
    );
    let kept = answers
        .iter()
        .find_map(|a| a.get("activeRoom").filter(|v| v.get("kept").is_some()))
        .expect("a call names the kept room");
    let reasons: Vec<&Value> = kept["refused"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| &i["reason"])
        .collect();
    assert_eq!(reasons, vec!["marked"; 3], "{kept}");
    assert_eq!(total(&answers, "activeRoom.moved"), 1);
    // a new run passes the marked ones over without an error and writes nothing
    w.clear_calls();
    let again = through(w, json!({}));
    assert!(
        again.iter().all(|a| a.get("error_id").is_none()),
        "{again:?}"
    );
    assert!(orders(w).is_empty(), "{:?}", orders(w));
    assert_eq!(total(&again, "activeRoom.refused.count"), 3);
}

#[test]
fn with_limit_one_a_refused_assignment_first_does_not_hold_the_step() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let active = active_room(w);
    w.account("U");
    // tasks:worker writes tasks:Deadline, which the carrier does not (grant.beyond_own)
    let worker = w.assign("U", "tasks:worker", Some(&active));
    let users: Vec<String> = ["U1", "U2", "U3"]
        .iter()
        .map(|u| {
            w.account(u);
            w.assign(u, "tpl:user", Some(&active))
        })
        .collect();
    let answers = through(w, json!({ "limit": 1 }));
    for u in &users {
        assert!(w.obj(u).is_none(), "{u}");
    }
    for u in ["U1", "U2", "U3"] {
        assert_eq!(users_at(w, &w.room("tpl"), u).len(), 1, "{u}");
    }
    assert!(w.obj(&worker).is_some());
    assert!(
        marks(w)
            .iter()
            .any(|(id, _, c)| id == &worker && c.as_deref() == Some("grant.beyond_own")),
        "{:?}",
        marks(w)
    );
    // calls that stop within the step say so
    assert!(
        answers
            .iter()
            .any(|a| a["activeRoom"]["open"] == true && a["next"]["step"] == "activeAssignments"),
        "{answers:?}"
    );
    assert_eq!(w.rooms_named("active").len(), 1);
}

#[test]
fn an_assignment_whose_mark_cannot_be_written_is_passed_over_without_one() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let active = active_room(w);
    w.account("U");
    let clerk = w.assign("U", "dms:clerk", Some(&active));
    let user = w.assign("U", "tpl:user", Some(&active));
    w.fail_create(UPGRADE_FAILURE, Some("lock.held"));
    let answers = through(w, json!({}));
    assert!(
        answers
            .iter()
            .any(|a| a["error_id"] == "tpl.upgrade_mark_failed"),
        "{answers:?}"
    );
    // tried and passed over without a mark by each of the two steps over the room
    assert_eq!(total(&answers, "failures.unmarked"), 2, "{answers:?}");
    assert!(w.obj(&clerk).is_some());
    assert!(w.obj(&user).is_none());
    assert!(marks(w).is_empty());
}

#[test]
fn invited_agents_keep_their_assignments_at_tpl_active() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let active = active_room(w);
    for a in ["X", "Y", "Z"] {
        w.account(a);
        w.delegated(a);
    }
    // the copy of an invited agent: not tried
    let copy = w.assign("X", "tpl:user", Some(&active));
    w.set_attr(&copy, ASSIGNMENT, "origin", json!("agentCopy"));
    // an agent's assignments a person made: the kernel refuses the move and the end
    let made = w.assign("Y", "tpl:user", Some(&active));
    let foreign = w.assign("Z", "dms:reader", Some(&active));
    let answers = through(w, json!({}));
    for a in [&copy, &made, &foreign] {
        assert!(w.obj(a).is_some(), "{a}");
    }
    assert!(users_at(w, &w.room("tpl"), "Y").is_empty());
    let marked = marks(w);
    assert!(!marked.iter().any(|(id, _, _)| id == &copy), "{marked:?}");
    for a in [&made, &foreign] {
        assert!(
            marked.contains(&(
                a.clone(),
                "activeAssignments".to_string(),
                Some("delegated".to_string())
            )),
            "{marked:?}"
        );
    }
    let reasons: Vec<Value> = answers
        .iter()
        .filter_map(|a| a["activeRoom"]["refused"]["items"].as_array())
        .flatten()
        .map(|i| json!([i["id"], i["reason"]]))
        .collect();
    assert!(reasons.contains(&json!([copy, "delegated"])), "{reasons:?}");
    assert!(reasons.contains(&json!([made, "delegated"])), "{reasons:?}");
    assert_eq!(w.rooms_named("active").len(), 1);
}

#[test]
fn the_refusals_of_one_assignment_are_told_from_errors_of_the_call() {
    use crate::upgrade::{active_whole_call, reason_of};
    let e = |id: &str, params: Value| {
        json!({ "error_id": id, "description": "d", "params": params }).to_string()
    };
    let delegated = e(
        "rights.denied",
        json!({ "art": "grant", "type": ASSIGNMENT, "reason": "delegated" }),
    );
    assert_eq!(reason_of(&delegated).as_deref(), Some("delegated"));
    assert!(!active_whole_call(&delegated));
    assert!(!active_whole_call(&e(
        "grant.reserved",
        json!({ "reason": "delegated" })
    )));
    for id in [
        "grant.reserved",
        "grant.beyond_own",
        "grant.agent_reserved",
        "seat.holder_invalid",
        "lock.held",
        "object.not_found",
    ] {
        assert!(!active_whole_call(&e(id, json!({}))), "{id}");
    }
    for id in [
        "rights.denied",
        "order.retry",
        "module.timeout",
        "room.unknown",
    ] {
        assert!(active_whole_call(&e(id, json!({ "art": "grant" }))), "{id}");
    }
}

#[test]
fn without_the_carriers_grant_at_tpl_no_assignment_moves() {
    let cat = Catalog::load();
    let c = cat.without_row(
        super::rooms::KEEPER,
        super::rooms::keeper_row(&cat, &["grant"], ASSIGNMENT),
    );
    let s = setup(&c);
    let w = &s.w;
    let active = active_room(w);
    w.account("U");
    let a = w.assign("U", "tpl:user", Some(&active));
    let mut params = json!({});
    let e = loop {
        match call(w, params.clone()) {
            Ok(r) => {
                assert!(
                    r.get("more").is_some(),
                    "the run ends without the error: {r}"
                );
                params = json!({ "next": r["next"] });
            }
            Err(e) => break serde_json::from_str::<Value>(&e).unwrap(),
        }
    };
    assert_eq!(e["error_id"], "rights.denied", "{e}");
    assert!(w.obj(&a).is_some());
    assert!(users_at(w, &w.room("tpl"), "U").is_empty());
    assert_eq!(w.rooms_named("active").len(), 1);
}

#[test]
fn an_assignment_the_kernels_trial_holds_stays() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let active = active_room(w);
    w.account("U");
    let a = w.assign("U", "tpl:user", Some(&active));
    w.fail_blockers(&a, Some("lock.held"));
    let answers = through(w, json!({}));
    assert!(w.obj(&a).is_some());
    assert_eq!(w.rooms_named("active").len(), 1);
    // each of the two steps over the room leaves it standing
    assert_eq!(total(&answers, "held.count"), 2, "{answers:?}");
    assert_eq!(total(&answers, "activeRoom.moved"), 0);
}

#[test]
fn a_dry_run_counts_what_the_step_active_room_would_do() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let active = active_room(w);
    old_template(w, "Active", "active", Some(&active));
    w.account("U");
    let ids = [
        w.assign("U", "tpl:user", Some(&active)),
        w.assign("U", "dms:reader", Some(&active)),
        w.assign("U", "tpl:author", Some(&active)),
    ];
    let answers = upgrade_all(w, json!({ "dryRun": true }));
    let a = &last(&answers)["activeRoom"];
    assert_eq!(a["dryRun"], true, "{a}");
    assert_eq!(a["wouldMove"], 1);
    assert_eq!(a["wouldEnd"], 1);
    assert_eq!(a["wouldEndProfiles"], json!({ "dms:reader": 1 }));
    assert_eq!(a["wouldLeave"], 1);
    assert_eq!(a["wouldRefuse"], 0);
    // the series still lies in the room (the trial transactions are rolled back): not counted
    assert_eq!(a["objects"], 0);
    assert_eq!(a["wouldRemove"], false);
    for id in &ids {
        assert!(w.obj(id).is_some());
    }
    assert!(users_at(w, &w.room("tpl"), "U").is_empty());
}

/// The refusal reasons of the step answers, as `[id, reason]`.
fn refusals(answers: &[Value]) -> Vec<Value> {
    answers
        .iter()
        .filter_map(|a| a["activeRoom"]["refused"]["items"].as_array())
        .flatten()
        .map(|i| json!([i["id"], i["reason"]]))
        .collect()
}

#[test]
fn a_room_active_of_the_tenants_below_tpl_is_left_alone() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let tpl = w.room("tpl");
    // a room an administrator made: not the room of 0.4
    let own = w.add_room_by("active", &tpl, "A");
    w.account("U");
    let user = w.assign("U", "tpl:user", Some(&own));
    let reader = w.assign("U", "dms:reader", Some(&own));
    let (t, _) = old_template(w, "Own", "active", Some(&own));
    let answers = upgrade_through(w, json!({}));
    for a in [&user, &reader] {
        assert!(w.obj(a).is_some(), "{a}");
    }
    assert!(users_at(w, &tpl, "U").is_empty());
    let named: Vec<String> = w.rooms_named("active").into_iter().map(|r| r.id).collect();
    assert_eq!(named, vec![own.clone()]);
    assert_eq!(total(&answers, "activeRoom.moved"), 0);
    assert_eq!(total(&answers, "activeRoom.ended"), 0);
    let l = &last(&answers)["activeRoom"];
    assert_eq!(l["unconfirmed"], json!(own), "{l}");
    // the edition keeps the tenant's room
    let ed = editions(w, &t);
    assert!(w.obj(&ed[0]).unwrap().rooms.contains(&own));
    // a dry run says the same
    let dry = upgrade_all(w, json!({ "dryRun": true }));
    assert_eq!(last(&dry)["activeRoom"]["unconfirmed"], json!(own));
}

#[test]
fn assignments_a_rule_made_or_without_a_profile_are_refused() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let active = active_room(w);
    w.account("U");
    let ruled = w.assign("U", "tpl:user", Some(&active));
    w.set_attr(&ruled, ASSIGNMENT, "origin", json!("rule:x:all"));
    let ruled_other = w.assign("U", "dms:reader", Some(&active));
    w.set_attr(&ruled_other, ASSIGNMENT, "origin", json!("rule:x:all"));
    let blank = w.assign("U", "dms:reader", Some(&active));
    w.set_attr(&blank, ASSIGNMENT, "profile", json!(""));
    let answers = through(w, json!({}));
    for a in [&ruled, &ruled_other, &blank] {
        assert!(w.obj(a).is_some(), "{a}");
    }
    assert!(users_at(w, &w.room("tpl"), "U").is_empty());
    let reasons = refusals(&answers);
    assert!(reasons.contains(&json!([ruled, "rule"])), "{reasons:?}");
    assert!(
        reasons.contains(&json!([ruled_other, "rule"])),
        "{reasons:?}"
    );
    assert!(reasons.contains(&json!([blank, "profile"])), "{reasons:?}");
    assert!(marks(w).is_empty());
    assert_eq!(w.rooms_named("active").len(), 1);
}

#[test]
fn a_modules_agent_account_as_holder_is_refused_and_marked() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let active = active_room(w);
    w.account("D");
    w.module_agent("D", "dms");
    let agent = w.assign("D", "tpl:user", Some(&active));
    w.account("U");
    let user = w.assign("U", "tpl:user", Some(&active));
    let answers = through(w, json!({}));
    assert!(w.obj(&agent).is_some());
    assert!(users_at(w, &w.room("tpl"), "D").is_empty());
    assert!(w.obj(&user).is_none());
    assert_eq!(users_at(w, &w.room("tpl"), "U").len(), 1);
    assert!(
        marks(w).contains(&(
            agent.clone(),
            "activeAssignments".to_string(),
            Some("grant.agent_reserved".to_string())
        )),
        "{:?}",
        marks(w)
    );
    assert!(
        refusals(&answers).contains(&json!([agent, "grant.agent_reserved"])),
        "{answers:?}"
    );
    assert_eq!(w.rooms_named("active").len(), 1);
}

#[test]
fn only_a_persons_or_this_modules_tpl_user_at_tpl_covers_a_holder() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let active = active_room(w);
    let tpl = w.room("tpl");
    for a in ["HM", "HC", "HP"] {
        w.account(a);
    }
    // HM: one another module made; HC: the copy of an invited agent's; HP: one this module made
    let m0 = w.assign("HM", "tpl:user", Some(&tpl));
    w.set_attr(&m0, ASSIGNMENT, "origin", json!("module:dms"));
    let c0 = w.assign("HC", "tpl:user", Some(&tpl));
    w.set_attr(&c0, ASSIGNMENT, "origin", json!("agentCopy"));
    let p0 = w.assign("HP", "tpl:user", Some(&tpl));
    w.set_attr(&p0, ASSIGNMENT, "origin", json!("module:tpl"));
    for h in ["HM", "HC", "HP"] {
        w.assign(h, "tpl:user", Some(&active));
    }
    let answers = through(w, json!({}));
    assert_eq!(users_at(w, &tpl, "HM").len(), 2);
    assert_eq!(users_at(w, &tpl, "HC").len(), 2);
    assert_eq!(users_at(w, &tpl, "HP").len(), 1);
    assert_eq!(total(&answers, "activeRoom.moved"), 3, "{answers:?}");
    assert_eq!(
        total(&answers, "activeRoom.existing"),
        1,
        "{answers:?} {:?}",
        orders(w)
    );
    assert!(w.rooms_named("active").is_empty());
}

#[test]
fn a_covering_assignment_gone_since_it_was_read_does_not_count() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let active = active_room(w);
    let tpl = w.room("tpl");
    w.account("V");
    let cover = w.assign("V", "tpl:user", Some(&tpl));
    let old = w.assign("V", "tpl:user", Some(&active));
    // the query names it, `get` no longer finds it
    w.fail_get(&cover, Some("object.not_found"));
    let answers = through(w, json!({}));
    assert!(w.obj(&old).is_none());
    assert_eq!(total(&answers, "activeRoom.moved"), 1, "{answers:?}");
    assert_eq!(total(&answers, "activeRoom.existing"), 0);
    assert!(users_at(w, &tpl, "V").contains(&(None, "module:tpl".to_string())));
}

#[test]
fn users_at_tpl_active_move_before_the_series_leave_it() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let active = active_room(w);
    let tpl = w.room("tpl");
    let templates: Vec<String> = (0..3)
        .map(|i| old_template(w, &format!("Active {i}"), "active", Some(&active)).0)
        .collect();
    w.account("U");
    let user = w.assign("U", "tpl:user", Some(&active));
    take_tickets(w);
    // one object per call: the call that moves the user stops before the first series
    let mut params = json!({ "limit": 1 });
    let r = loop {
        let r = ok(call(w, params.clone()));
        assert!(r.get("more").is_some(), "{r}");
        if r["activeRoom"]["moved"] == 1 {
            break r;
        }
        assert!(w.obj(&user).is_some(), "{r}");
        params = json!({ "next": r["next"], "limit": 1 });
    };
    // the series are not brought over yet
    assert!(
        matches!(
            r["next"]["step"].as_str(),
            Some("activeAssignments" | "templates")
        ),
        "{r}"
    );
    assert!(w.obj(&user).is_none());
    assert_eq!(
        users_at(w, &tpl, "U"),
        vec![(None, "module:tpl".to_string())]
    );
    for t in &templates {
        assert!(editions(w, t).is_empty(), "{t}");
        assert!(w.obj(t).unwrap().rooms.contains(&active));
    }
    // the user reads the series in tpl/active from tpl in the meantime
    for t in &templates {
        assert!(w.handle("U").get(t).is_ok(), "{t}");
    }
    let answers = upgrade_through(w, json!({ "next": r["next"] }));
    assert!(w.rooms_named("active").is_empty(), "{answers:?}");
    assert_eq!(users_at(w, &tpl, "U").len(), 1);
}

#[test]
fn a_next_of_the_version_before_past_the_moves_still_moves_the_users() {
    // a run of the version before (without the step `activeAssignments`) stopped at a step after
    // it; this version goes on with its next
    for step in ["templates", "documents", "activeRoom"] {
        let s = setup(&Catalog::load());
        let w = &s.w;
        let active = active_room(w);
        old_template(w, "Half", "active", Some(&active));
        w.account("U");
        let user = w.assign("U", "tpl:user", Some(&active));
        let reader = w.assign("U", "dms:reader", Some(&active));
        take_tickets(w);
        let answers = upgrade_through(
            w,
            json!({ "next": { "v": 4, "step": step, "after": null } }),
        );
        assert!(w.obj(&user).is_none(), "{step}");
        assert!(w.obj(&reader).is_none(), "{step}");
        assert_eq!(
            users_at(w, &w.room("tpl"), "U"),
            vec![(None, "module:tpl".to_string())],
            "{step}"
        );
        assert_eq!(total(&answers, "activeRoom.moved"), 1, "{step} {answers:?}");
        assert_eq!(total(&answers, "activeRoom.ended"), 1, "{step}");
        if step == "templates" {
            // the series left the room before it was looked at
            assert!(w.rooms_named("active").is_empty(), "{answers:?}");
        }
    }
}

#[test]
fn a_lock_held_at_an_assignment_passes_it_over_without_a_mark() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let active = active_room(w);
    w.account("U");
    w.account("V");
    let locked = w.assign("U", "tpl:user", Some(&active));
    let other = w.assign("V", "tpl:user", Some(&active));
    w.fail_write(&locked, Some("lock.held"));
    let answers = through(w, json!({}));
    assert!(w.obj(&locked).is_some());
    assert!(w.obj(&other).is_none());
    assert!(marks(w).is_empty(), "{:?}", marks(w));
    // tried and passed over without a mark by each of the two steps over the room
    assert_eq!(total(&answers, "failures.unmarked"), 2, "{answers:?}");
    // the lock is gone: the next run moves it
    w.fail_write(&locked, None);
    through(w, json!({}));
    assert!(w.obj(&locked).is_none());
    assert!(w.rooms_named("active").is_empty());
}

#[test]
fn the_deadline_stops_a_call_that_only_reads_assignments_left_in_place() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let active = active_room(w);
    w.account("U");
    for _ in 0..5 {
        w.assign("U", "tpl:author", Some(&active));
    }
    // every read of the clock passes the deadline: a call reads one assignment and stops
    w.tick_ms(crate::upgrade::DEADLINE_MS);
    let mut params = json!({});
    let mut stops = 0;
    loop {
        let r = ok(call(w, params.clone()));
        let step = r["next"]["step"].as_str().unwrap_or("").to_string();
        if r["activeRoom"]["open"] == true {
            stops += 1;
        }
        params = json!({ "next": r["next"] });
        if step == "report" || r.get("more").is_none() {
            break;
        }
        assert!(stops < 40, "{r}");
    }
    assert!(stops >= 5, "{stops}");
    w.tick_ms(0);
    let answers = upgrade_through(w, params);
    let last_answer = last(&answers);
    assert_eq!(last_answer["activeRoom"]["assignments"], 5, "{last_answer}");
    assert_eq!(
        last_answer["activeRoom"]["profiles"],
        json!({ "tpl:author": 5 })
    );
}
