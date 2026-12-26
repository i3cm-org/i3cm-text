//! Batch runs against the stateful test host: `startRun` selects and has the carrier write the
//! run, the operations drone works it off with `stepRun` (phase `check`, then `create` in
//! portions), the kernel counts failed steps, `retryRun`, `cancelRun`, `runState` and the hooks
//! that keep runs in the module's hands.

use serde_json::{Value, json};

use super::catalog::Catalog;
use super::rooms::{Setup, document, err, ok, setup};
use super::world::{NOW, ROOT, SYSTEM, World};
use crate::run::{FINAL_IDS, PASSING_IDS, StepError, step_error};
use crate::{
    DOCUMENT, GENERATED, Host, RENDERING, RUN, RUN_ATTEMPT, RUN_CANCEL, RUN_MISSING, RUN_PENDING,
    RUN_PENDING_FAILURE, RUN_REPORT, TASK,
};

/// The operations drone of runs.
const PRODUCER: &str = "PR";
/// The drone that renders.
const RENDERER: &str = "DR";
/// The test's copy of the error ids `stepRun` answers with `params.final: true`.
const STEP_FINAL_IDS: [&str; 5] = [
    "tpl.missing_data",
    "tpl.not_readable",
    "tpl.mark_denied",
    "tpl.no_target_rights",
    "tpl.bad_run",
];
/// The test's copy of the error ids `renderInput` answers with `params.final: true`.
const RENDER_FINAL_IDS: [&str; 6] = [
    "tpl.rejected",
    "tpl.broken_rendering",
    "tpl.template_changed",
    "tpl.no_current",
    "tpl.data_too_large",
    "tpl.no_data",
];
const MARK: &str = "fibu:Unsent";

/// The setup of `rooms`, with `N` and `M` as runners in the room `docs`, the operations drone and
/// the rendering drone.
fn world() -> Setup {
    world_with(&Catalog::load())
}

fn world_with(cat: &Catalog) -> Setup {
    let s = setup(cat);
    let w = &s.w;
    for who in ["N", "M"] {
        w.assign(who, "tpl:runner", Some(&s.docs));
    }
    w.account(PRODUCER);
    w.assign(PRODUCER, "tpl:producer", None);
    w.assign(PRODUCER, "dms:reader", None);
    w.account(RENDERER);
    w.assign(RENDERER, "tpl:renderer", None);
    s
}

fn eid(v: &Value) -> &str {
    v["error_id"].as_str().unwrap_or("")
}

/// `count` objects with `batch` in the room `docs`.
fn objects(s: &Setup, batch: &str, count: usize) -> Vec<String> {
    (0..count)
        .map(|i| {
            s.w.object(
                &[(
                    DOCUMENT,
                    json!({ "title": format!("o{i}"), "number": format!("{i}"), "batch": batch }),
                )],
                &[&s.docs],
            )
        })
        .collect()
}

fn start(s: &Setup, who: &str, extra: Value) -> Result<Value, String> {
    let mut p = json!({ "template": s.t, "room": s.docs });
    for (k, v) in extra.as_object().unwrap() {
        p[k] = v.clone();
    }
    s.w.call(who, "startRun", p)
}

fn by_batch(batch: &str) -> Value {
    json!({ "type": DOCUMENT, "where": format!("batch = '{batch}'") })
}

fn step(w: &World, run: &str) -> Result<Value, String> {
    step_as(w, PRODUCER, run)
}

fn step_as(w: &World, who: &str, run: &str) -> Result<Value, String> {
    w.call(
        who,
        "stepRun",
        json!({ "id": run, "tx": null, "portion": 1 }),
    )
}

/// Calls `stepRun` until it answers `more: false` (or an error); the answers in order.
fn drive(w: &World, run: &str) -> Vec<Result<Value, String>> {
    let mut out = vec![];
    for _ in 0..100 {
        let r = step(w, run);
        let end = !matches!(&r, Ok(v) if v["more"] == true);
        out.push(r);
        if end {
            break;
        }
    }
    out
}

fn run_id(r: &Value) -> String {
    r["run"].as_str().expect("a run").to_string()
}

fn runs(w: &World) -> Vec<String> {
    w.snapshot_ids()
        .1
        .into_iter()
        .filter(|id| w.obj(id).is_some_and(|o| o.carries(RUN)))
        .collect()
}

/// The documents a run made (waiting or done).
fn run_documents(w: &World, run: &str) -> Vec<String> {
    w.snapshot_ids()
        .1
        .into_iter()
        .filter(|id| {
            w.obj(id).is_some_and(|o| {
                o.refs
                    .iter()
                    .any(|(k, v)| k.ends_with(".run") && v.iter().any(|x| x == run))
            })
        })
        .collect()
}

fn part(w: &World, id: &str, t: &str) -> Value {
    Value::Object(w.obj(id).unwrap().parts[t].clone())
}

fn orders(w: &World) -> Vec<String> {
    w.calls()
        .into_iter()
        .filter(|l| l.split(' ').nth(1) == Some("order"))
        .collect()
}

/// The step that fails the run for good: the module rolls back, reports the failed attempt to
/// the kernel itself, final, and answers `more: false`; the failure's message starts with
/// `error_id`.
fn fails_for_good(w: &World, run: &str, error_id: &str) {
    let r = ok(step(w, run));
    assert_eq!(r, json!({ "more": false, "tx": null }));
    let o = w.obj(run).unwrap();
    assert!(
        o.carries(RUN_PENDING_FAILURE),
        "the module reported the failure"
    );
    let m = o.parts[RUN_PENDING_FAILURE]["message"].as_str().unwrap();
    assert!(m.starts_with(&format!("{error_id}: ")), "{m}");
    assert_eq!(o.parts[RUN_PENDING_FAILURE]["final"], true);
}

/// A run over `count` new objects, selection complete.
fn started(s: &Setup, count: usize) -> String {
    objects(s, "r", count);
    let r = ok(start(s, "N", by_batch("r")));
    assert_eq!(r["total"], count, "{r}");
    run_id(&r)
}

// ----- startRun -----

#[test]
fn a_run_from_a_fixed_list_is_written_by_the_carrier_in_the_target_room() {
    let s = world();
    let w = &s.w;
    let docs_before = w.in_room(&s.docs, DOCUMENT).len();
    let r = ok(start(&s, "N", json!({ "objects": [s.doc, s.doc2] })));
    assert_eq!(r["total"], 2);
    assert_eq!(r["more"], false);
    let run = run_id(&r);
    let o = w.obj(&run).unwrap();
    assert_eq!(o.rooms, vec![s.docs.clone()]);
    assert_eq!(o.created_by, SYSTEM);
    assert_eq!(o.parts[RUN]["targetRoom"], json!(s.docs));
    assert_eq!(o.parts[RUN]["total"], 2);
    assert_eq!(o.parts[RUN]["created"], 0);
    assert_eq!(o.ends("edition"), vec![s.e.clone()]);
    assert_eq!(o.ends("template"), vec![s.t.clone()]);
    assert_eq!(o.ends("requestedBy"), vec!["N".to_string()]);
    assert_eq!(o.parts[RUN_PENDING]["phase"], "check");
    assert_eq!(o.parts[RUN_PENDING]["done"], 0);
    let selected: Vec<String> = serde_json::from_str(&o.texts["tpl:selected"]).unwrap();
    assert_eq!(selected, vec![s.doc.clone(), s.doc2.clone()]);
    assert_eq!(
        w.in_room(&s.docs, DOCUMENT).len(),
        docs_before,
        "no document yet"
    );
    // the drone finds it
    assert_eq!(w.lockable(PRODUCER, "tpl:runPending"), vec![run]);
}

#[test]
fn an_unreadable_object_in_a_fixed_list_starts_no_run() {
    let s = world();
    let w = &s.w;
    let hidden = w.object(&[(MARK, json!({}))], &[&s.docs]);
    for list in [json!([s.doc, hidden]), json!([s.doc, "nope"])] {
        let e = err(start(&s, "N", json!({ "objects": list })));
        assert_eq!(eid(&e), "tpl.not_readable");
    }
    let e = err(start(&s, "N", json!({ "objects": [s.doc, s.doc] })));
    assert_eq!(eid(&e), "tpl.bad_params");
    assert!(runs(w).is_empty());
}

#[test]
fn a_condition_selects_only_what_the_caller_reads() {
    let s = world();
    let w = &s.w;
    // Q reads documents only in the room docs
    w.account("Q");
    w.assign("Q", "tpl:user", Some(&w.room("tpl")));
    w.assign("Q", "tpl:issuer", Some(ROOT));
    w.assign("Q", "tpl:runner", Some(&s.docs));
    w.assign("Q", "dms:clerk", Some(&s.docs));
    let other = w.add_room("other", ROOT);
    objects(&s, "c", 3);
    for i in 0..2 {
        w.object(
            &[(DOCUMENT, json!({ "title": format!("x{i}"), "batch": "c" }))],
            &[&other],
        );
    }
    let r = ok(start(&s, "Q", by_batch("c")));
    assert_eq!(r["total"], 3);
    let run = run_id(&r);
    assert_eq!(part(w, &run, RUN)["total"], 3);
    // a filter instead of a where expression
    let r = ok(start(
        &s,
        "N",
        json!({ "type": RENDERING, "filter": "tpl:toRender" }),
    ));
    assert_eq!(r["total"], 0);
    // an empty selection ends at once
    let run = run_id(&r);
    assert!(!w.obj(&run).unwrap().carries(RUN_PENDING));
    assert_eq!(part(w, &run, RUN_REPORT)["outcome"], "created");
}

#[test]
fn a_long_selection_goes_on_over_several_calls_by_its_requester_only() {
    let s = world();
    let w = &s.w;
    let list = objects(&s, "l", 12);
    // every reading of the clock takes a second: five objects per call
    w.tick_ms(1000);
    let r = ok(start(&s, "N", json!({ "objects": list })));
    assert_eq!(r["more"], true);
    let run = run_id(&r);
    let next = r["next"].as_str().unwrap().to_string();
    let total = r["total"].as_u64().unwrap();
    assert!(total < 12);
    assert!(!w.obj(&run).unwrap().carries(RUN_PENDING));
    // another runner may not go on
    let e = err(start(
        &s,
        "M",
        json!({ "objects": list, "run": run, "after": next }),
    ));
    assert_eq!(eid(&e), "tpl.not_requester");
    // a call with an old position writes nothing and answers where the selection stands
    w.clear_calls();
    let r2 = ok(start(
        &s,
        "N",
        json!({ "objects": list, "run": run, "after": "0" }),
    ));
    assert!(orders(w).is_empty());
    assert_eq!(r2["next"], json!(next));
    // another list
    let mut other = list.clone();
    other.reverse();
    let e = err(start(
        &s,
        "N",
        json!({ "objects": other, "run": run, "after": next }),
    ));
    assert_eq!(eid(&e), "tpl.bad_params");
    // the requester goes on until the selection is complete
    let mut after = next;
    for _ in 0..10 {
        let r = ok(start(
            &s,
            "N",
            json!({ "objects": list, "run": run, "after": after }),
        ));
        if r["more"] == false {
            assert_eq!(r["total"], 12);
            break;
        }
        after = r["next"].as_str().unwrap().to_string();
    }
    let selected: Vec<String> =
        serde_json::from_str(&w.obj(&run).unwrap().texts["tpl:selected"]).unwrap();
    assert_eq!(selected, list);
    assert_eq!(part(w, &run, RUN_PENDING)["phase"], "check");
    // once complete, a further call writes nothing
    w.clear_calls();
    let r = ok(start(
        &s,
        "N",
        json!({ "objects": list, "run": run, "after": after }),
    ));
    assert_eq!(r["more"], false);
    assert!(orders(w).is_empty());
}

#[test]
fn without_the_rights_in_the_target_room_no_run_starts() {
    let s = world();
    let w = &s.w;
    // without tpl:runner
    w.account("U");
    w.assign("U", "tpl:user", Some(&w.room("tpl")));
    w.assign("U", "tpl:issuer", Some(ROOT));
    w.assign("U", "dms:clerk", None);
    assert_eq!(
        eid(&err(start(&s, "U", json!({ "objects": [s.doc] })))),
        "tpl.no_target_rights"
    );
    // without tpl:issuer
    w.account("V");
    w.assign("V", "tpl:user", Some(&w.room("tpl")));
    w.assign("V", "tpl:runner", Some(&s.docs));
    w.assign("V", "dms:clerk", None);
    assert_eq!(
        eid(&err(start(&s, "V", json!({ "objects": [s.doc] })))),
        "tpl.no_target_rights"
    );
    // a mark the caller may attach, the carrier not
    w.assign("N", "test:marker", None);
    let e = err(start(
        &s,
        "N",
        json!({ "objects": [s.doc], "mark": { "type": MARK } }),
    ));
    assert_eq!(eid(&e), "tpl.mark_denied");
    assert!(runs(w).is_empty());
}

#[test]
fn a_run_of_more_than_twenty_thousand_objects_is_refused() {
    let s = world();
    let list: Vec<String> = (0..20_001).map(|i| format!("o{i}")).collect();
    let e = err(start(&s, "N", json!({ "objects": list })));
    assert_eq!(eid(&e), "tpl.run_too_large");
    assert!(runs(&s.w).is_empty());
}

#[test]
fn runs_of_the_old_form_are_refused() {
    let s = world();
    let e = err(start(&s, "N", json!({ "objects": [s.doc], "limit": 10 })));
    assert_eq!(eid(&e), "tpl.bad_run");
}

// ----- the module's hands on runs -----

#[test]
fn runs_and_their_parts_are_written_only_by_the_module() {
    let s = world();
    let w = &s.w;
    w.account("E");
    w.assign("E", "test:everything", None);
    let e = err(w.order_as(
        "E",
        json!([{ "op": "create", "ref": "r", "room": s.docs, "types": { RUN: {
            "requestedAt": NOW, "total": 0, "targetRoom": s.docs } } }]),
    ));
    assert_eq!(eid(&e), "tpl.run_by_module_only");
    let run = started(&s, 2);
    for ops in [
        json!([{ "op": "update", "id": run, "types": { RUN: { "total": 9 } } }]),
        json!([{ "op": "update", "id": run, "types": { RUN_PENDING: { "done": 2 } } }]),
        json!([{ "op": "detach", "id": run, "type": RUN_PENDING }]),
        json!([{ "op": "attach", "id": run, "type": RUN_MISSING, "values": { "count": 1 } }]),
        json!([{ "op": "attach", "id": run, "type": RUN_REPORT, "values": {} }]),
        json!([{ "op": "attach", "id": run, "type": RUN, "values": {} }]),
        json!([{ "op": "text", "id": run, "textType": "tpl:selected", "content": "[]" }]),
        json!([{ "op": "unlink", "id": run, "end": "edition" }]),
        json!([{ "op": "link", "reference": "tpl:Run.requestedBy", "from": run, "to": "E" }]),
    ] {
        let e = err(w.order_as("E", ops.clone()));
        assert_eq!(eid(&e), "tpl.run_by_module_only", "{ops}");
    }
    // no document goes to a run past the module, and a document keeps its proof and requester
    let doc = w.object(
        &[
            (DOCUMENT, json!({ "title": "By hand" })),
            (RENDERING, json!({ "status": "pending", "proof": false })),
        ],
        &[&s.docs],
    );
    w.link(&doc, "tpl:Rendering.requestedBy", "N");
    for ops in [
        json!([{ "op": "link", "reference": crate::LINK_RENDERING_RUN, "from": doc, "to": run }]),
        json!([{ "op": "update", "id": doc, "types": { RENDERING: { "proof": true } } }]),
        json!([{ "op": "update", "id": doc, "types": { RENDERING: { "rejectedWith": "x" } } }]),
        json!([{ "op": "unlink", "id": doc, "end": "requestedBy" }]),
        json!([{ "op": "link", "reference": "tpl:Rendering.requestedBy", "from": doc, "to": "E" }]),
    ] {
        let e = err(w.order_as("E", ops.clone()));
        assert_eq!(eid(&e), "tpl.rendering_by_module_only", "{ops}");
    }
    assert!(w.obj(&doc).unwrap().ends("run").is_empty());
    // nor a made document
    let made = w.object(
        &[
            (DOCUMENT, json!({ "title": "Made by hand" })),
            (
                GENERATED,
                json!({ "templateHash": "sha256:x", "engine": "typst" }),
            ),
        ],
        &[&s.docs],
    );
    let e = err(w.order_as(
        "E",
        json!([{ "op": "link", "reference": crate::LINK_GENERATED_RUN, "from": made, "to": run }]),
    ));
    assert_eq!(eid(&e), "tpl.rendering_by_module_only");
    // the other parts of a run are free: a person works on the task the module wrote at the run
    ok(w.order_as(
        SYSTEM,
        json!([{ "op": "attach", "id": run, "type": TASK,
            "values": { "subject": "look at this run", "role": "tpl:steward" } }]),
    ));
    ok(w.order_as(
        "E",
        json!([{ "op": "update", "id": run, "types": { TASK: { "subject": "look again" } } }]),
    ));
    assert_eq!(part(w, &run, TASK)["subject"], "look again");
    // a run nobody but the module deletes
    let e = err(w.order_as("E", json!([{ "op": "delete", "id": run }])));
    assert_eq!(eid(&e), "tpl.run_by_module_only");
    assert!(w.obj(&run).is_some());
}

#[test]
fn a_run_the_caller_cannot_read_is_not_there_for_it() {
    // as the kernel since 0.13.0-alpha.2: read first, before the rights, the state errors and
    // the `before` hooks of the module (which would otherwise tell that the run exists)
    let s = world();
    let w = &s.w;
    let run = started(&s, 2);
    w.account("Z");
    for ops in [
        json!([{ "op": "update", "id": run, "types": { RUN: { "total": 9 } } }]),
        json!([{ "op": "detach", "id": run, "type": RUN_PENDING }]),
        json!([{ "op": "attach", "id": run, "type": RUN_REPORT, "values": {} }]),
        json!([{ "op": "attach", "id": run, "type": RUN, "values": {} }]),
        json!([{ "op": "text", "id": run, "textType": "tpl:selected", "content": "[]" }]),
        json!([{ "op": "unlink", "id": run, "end": "edition" }]),
        json!([{ "op": "link", "reference": "tpl:Run.requestedBy", "from": run, "to": "Z" }]),
        json!([{ "op": "freeze", "id": run }]),
        json!([{ "op": "delete", "id": run }]),
    ] {
        let e = err(w.order_as("Z", ops.clone()));
        assert_eq!(eid(&e), "object.not_found", "{ops}");
    }
    assert!(w.obj(&run).is_some());
}

#[test]
fn the_producer_writes_nothing_at_a_run() {
    let s = world();
    let w = &s.w;
    let run = started(&s, 1);
    // no write right (the hook at the run refuses it as well)
    let e = err(w.order_as(
        PRODUCER,
        json!([{ "op": "update", "id": run, "types": { RUN_PENDING: { "done": 1 } } }]),
    ));
    assert!(
        ["rights.denied", "tpl.run_by_module_only"].contains(&eid(&e)),
        "{e}"
    );
    assert_eq!(part(w, &run, RUN_PENDING)["done"], 0);
    // it locks the run by filter through tpl:RunAttempt and reports a failed step under the lock
    let (lock, taken) = w.lock(PRODUCER, "tpl:runPending");
    assert_eq!(taken, vec![run.clone()]);
    let f = ok(w.fail(PRODUCER, &run, RUN_PENDING, "tpl.not_readable: x", false));
    assert_eq!(
        (f["counted"].clone(), f["attempts"].clone()),
        (json!(true), json!(1))
    );
    // one counted attempt per lock
    let f = ok(w.fail(PRODUCER, &run, RUN_PENDING, "tpl.not_readable: x", false));
    assert_eq!(
        (f["counted"].clone(), f["attempts"].clone()),
        (json!(false), json!(1))
    );
    w.unlock(&lock);
    // without the lock it may not report
    assert_eq!(
        eid(&err(w.fail(
            PRODUCER,
            &run,
            RUN_PENDING,
            "tpl.not_readable: x",
            false
        ))),
        "rights.denied"
    );
}

#[test]
fn step_run_asks_for_the_right_to_create_the_run_marker() {
    let s = world();
    let w = &s.w;
    let run = started(&s, 1);
    // an account that reads runs but may not create tpl:RunAttempt
    w.account("R");
    w.assign("R", "tpl:steward", None);
    assert_eq!(eid(&err(step_as(w, "R", &run))), "tpl.not_found");
    assert_eq!(
        eid(&err(w.call(
            "R",
            "failRun",
            json!({ "id": run, "kind": "failed", "error": { "error_id": "tpl.not_readable" } }),
        ))),
        "tpl.not_found"
    );
    assert!(
        w.handle(PRODUCER)
            .may(&run, &format!("create@{RUN_ATTEMPT}"))
            .unwrap()
    );
    ok(step(w, &run));
}

#[test]
fn a_request_of_a_transaction_runs_the_hooks_of_every_type_of_the_object() {
    let s = world();
    let w = &s.w;
    w.guardian("G");
    let run = started(&s, 1);
    let h = w.handle("G");
    let tx = ok(h.begin_transaction(&json!({})))["id"]
        .as_str()
        .unwrap()
        .to_string();
    // the order writes tpl:RunPending; the hook of tpl:Run at the same object refuses it
    let e = err(w.operation_as("G", || {
        h.order(&json!({ "ops": [{ "op": "update", "id": run,
            "types": { RUN_PENDING: { "done": 1 } } }], "transaction": tx }))
    }));
    assert_eq!(eid(&e), "tpl.run_by_module_only");
    let t = w.tx_info(&tx).unwrap();
    assert_eq!(
        (t["state"].clone(), t["cause"].clone()),
        (json!("aborted"), json!("rejected"))
    );
    assert_eq!(part(w, &run, RUN_PENDING)["done"], 0);
}

#[test]
fn the_run_marker_is_never_attached() {
    let s = world();
    let w = &s.w;
    w.guardian("G");
    let run = started(&s, 1);
    let e = err(w.order_as(
        "G",
        json!([{ "op": "attach", "id": run, "type": RUN_ATTEMPT, "values": {} }]),
    ));
    assert_eq!(eid(&e), "tpl.marker_type");
}

// ----- stepRun -----

#[test]
fn step_run_checks_then_creates_in_portions_of_fifty() {
    let s = world();
    let w = &s.w;
    let run = started(&s, 120);
    let mut per_call = vec![];
    let mut answers = vec![];
    for _ in 0..10 {
        let before = run_documents(w, &run).len();
        w.clear_calls();
        let r = ok(step(w, &run));
        // one order per call, with the state of the run in it (or none)
        let o = orders(w);
        assert!(o.len() <= 1, "{o:?}");
        per_call.push(run_documents(w, &run).len() - before);
        let more = r["more"] == true;
        answers.push(r);
        if !more {
            break;
        }
    }
    assert_eq!(per_call, vec![0, 50, 50, 20]);
    assert_eq!(answers[0]["progress"]["phase"], "create");
    let o = w.obj(&run).unwrap();
    assert!(!o.carries(RUN_PENDING));
    assert_eq!(o.parts[RUN]["created"], 120);
    assert_eq!(o.parts[RUN_REPORT]["outcome"], "created");
    assert_eq!(o.parts[RUN_REPORT]["created"], 120);
    // nothing more to do
    assert_eq!(ok(step(w, &run))["more"], false);
}

#[test]
fn the_portion_the_drone_sends_is_not_read() {
    let s = world();
    let w = &s.w;
    let run = started(&s, 60);
    ok(step(w, &run));
    // the drone sends the same portion twice, then a smaller one: every call goes on from the
    // stored state
    for portion in [1, 1, 0] {
        ok(w.call(
            PRODUCER,
            "stepRun",
            json!({ "id": run, "portion": portion }),
        ));
    }
    assert_eq!(run_documents(w, &run).len(), 60);
    assert_eq!(part(w, &run, RUN)["created"], 60);
}

#[test]
fn the_documents_of_a_run_name_its_edition_requester_run_and_mark() {
    let s = world();
    let w = &s.w;
    w.assign("N", "test:marker", None);
    w.assign(SYSTEM, "test:marker", None);
    let list = objects(&s, "m", 2);
    let run = run_id(&ok(start(
        &s,
        "N",
        json!({ "objects": list, "mark": { "type": MARK, "values": { "channel": "mail" } },
            "documentDate": "2026-12-01" }),
    )));
    drive(w, &run);
    let docs = run_documents(w, &run);
    assert_eq!(docs.len(), 2);
    for d in &docs {
        let o = w.obj(d).unwrap();
        assert_eq!(o.rooms, vec![s.docs.clone()]);
        assert_eq!(o.ends("edition"), vec![s.e.clone()]);
        assert_eq!(o.ends("requestedBy"), vec!["N".to_string()]);
        assert_eq!(o.ends("run"), vec![run.clone()]);
        assert_eq!(o.parts[MARK]["channel"], "mail");
        assert_eq!(o.parts[DOCUMENT]["documentDate"], "2026-12-01");
        assert!(list.contains(&o.ends("concerns")[0]));
    }
    // the rendering drone makes it: the finished document still points to its run
    let d = &docs[0];
    w.put_upload(RENDERER, "tk", b"%PDF-1.7".to_vec());
    ok(w.call(
        RENDERER,
        "store",
        json!({ "id": d, "status": "done", "upload": "tk", "mediaType": "application/pdf" }),
    ));
    let o = w.obj(d).unwrap();
    assert!(o.carries(GENERATED));
    assert!(!o.carries(RENDERING));
    assert_eq!(o.ends("run"), vec![run.clone()]);
    let st = ok(w.call("N", "runState", json!({ "run": run })));
    assert_eq!(st["done"], 1);
    assert_eq!(st["open"], 1);
    assert_eq!(st["stage"], "created");
}

#[test]
fn an_object_the_drone_cannot_read_stops_the_run_with_a_final_error() {
    let s = world();
    let w = &s.w;
    let list = objects(&s, "u", 3);
    let run = run_id(&ok(start(&s, "N", json!({ "objects": list }))));
    // the second object goes before the drone checks it
    w.order_as(SYSTEM, json!([{ "op": "delete", "id": list[1] }]))
        .unwrap();
    let r = ok(step(w, &run));
    assert_eq!(r["more"], true);
    assert_eq!(part(w, &run, RUN_MISSING)["count"], 1);
    let missing: Value = serde_json::from_str(&w.obj(&run).unwrap().texts["tpl:missing"]).unwrap();
    assert_eq!(missing[0]["id"], json!(list[1]));
    assert_eq!(missing[0]["reason"], "not_readable");
    // the next call reports the error to the kernel, final; the drone reports nothing
    w.clear_calls();
    fails_for_good(w, &run, "tpl.not_readable");
    assert!(
        orders(w).iter().all(|o| !o.starts_with(PRODUCER)),
        "{:?}",
        orders(w)
    );
    assert!(run_documents(w, &run).is_empty());
    assert_eq!(
        part(w, &run, RUN_PENDING_FAILURE)["message"],
        "tpl.not_readable: the drone's account cannot read objects of the run"
    );
    let o = w.obj(&run).unwrap();
    assert!(o.carries(RUN_PENDING_FAILURE));
    // all entries unreadable: the task goes to the administrators
    assert_eq!(o.parts[TASK]["role"], "tpl:admin");
    assert!(w.lockable(PRODUCER, "tpl:runPending").is_empty());
    let st = ok(w.call("N", "runState", json!({ "run": run })));
    assert_eq!(st["stage"], "failed");
    assert_eq!(st["failure"]["errorId"], "tpl.not_readable");
    assert_eq!(st["missing"]["count"], 1);
    // retryRun waits for the kernel's failure list
    assert_eq!(
        eid(&err(w.call("N", "retryRun", json!({ "run": run })))),
        "tpl.kernel_resolves"
    );
    assert_eq!(
        eid(&err(w.call("N", "cancelRun", json!({ "run": run })))),
        "tpl.kernel_resolves"
    );
}

/// A run whose second object the drone cannot read, noted by the first step.
fn noted_run(s: &Setup) -> String {
    let w = &s.w;
    let list = objects(s, "n", 3);
    let run = run_id(&ok(start(s, "N", json!({ "objects": list }))));
    w.fail_get(&list[1], Some("object.not_found"));
    assert_eq!(ok(step(w, &run))["more"], true);
    run
}

#[test]
fn the_step_reports_the_failure_under_the_drones_lock() {
    let s = world();
    let w = &s.w;
    let run = noted_run(&s);
    let (lock, taken) = w.lock(PRODUCER, "tpl:runPending");
    assert_eq!(taken, vec![run.clone()]);
    fails_for_good(w, &run, "tpl.not_readable");
    // the failure hangs: a report of the drone under the same lock meets it, as at the kernel
    let f = err(w.fail(PRODUCER, &run, RUN_PENDING, "tpl.not_readable: x", true));
    assert_eq!(eid(&f), "failure.open");
    assert_eq!(part(w, &run, RUN_PENDING_FAILURE)["attempts"], 1);
    w.unlock(&lock);
    // a further step finds the failure and answers so
    assert!(w.lockable(PRODUCER, "tpl:runPending").is_empty());
}

#[test]
fn without_a_lock_the_carrier_reports() {
    let s = world();
    let w = &s.w;
    let run = noted_run(&s);
    fails_for_good(w, &run, "tpl.not_readable");
    let t = w.calls();
    assert!(
        t.iter().any(|c| c.starts_with(&format!("{SYSTEM} fail"))),
        "{t:?}"
    );
}

#[test]
fn when_the_report_fails_the_drone_gets_the_final_error() {
    let s = world();
    let w = &s.w;
    let run = noted_run(&s);
    w.refuse_messages_with("tpl.not_readable");
    let e = err(step(w, &run));
    assert_eq!(eid(&e), "tpl.not_readable");
    assert_eq!(e["params"]["final"], true);
    assert!(!w.obj(&run).unwrap().carries(RUN_PENDING_FAILURE));
}

#[test]
fn the_check_goes_over_every_object_before_the_run_fails() {
    let s = world();
    let w = &s.w;
    let list = objects(&s, "p", 450);
    let run = run_id(&ok(start(&s, "N", json!({ "objects": list }))));
    // one object of the first portion and one of the second go before the check
    for i in [10, 300] {
        w.order_as(SYSTEM, json!([{ "op": "delete", "id": list[i] }]))
            .unwrap();
    }
    let r = ok(step(w, &run));
    assert_eq!(r["progress"]["done"], 200);
    assert_eq!(part(w, &run, RUN_MISSING)["count"], 1);
    // the second portion is checked as well, not answered with the error of the first
    let r = ok(step(w, &run));
    assert_eq!(r["progress"]["done"], 400);
    assert_eq!(part(w, &run, RUN_MISSING)["count"], 2);
    let r = ok(step(w, &run));
    assert_eq!(r["progress"]["done"], 450);
    fails_for_good(w, &run, "tpl.not_readable");
    let missing: Value = serde_json::from_str(&w.obj(&run).unwrap().texts["tpl:missing"]).unwrap();
    assert_eq!(missing.as_array().unwrap().len(), 2);
    assert!(run_documents(w, &run).is_empty());
}

#[test]
fn documents_discarded_from_a_run_are_counted_and_not_made_again() {
    let s = world();
    let w = &s.w;
    let list = objects(&s, "g", 60);
    let run = run_id(&ok(start(&s, "N", json!({ "objects": list }))));
    ok(step(w, &run));
    ok(step(w, &run));
    let made = run_documents(w, &run);
    assert_eq!(made.len(), 50);
    // the requester discards one document of the run
    let r = ok(w.call("N", "discard", json!({ "document": made[0] })));
    assert_eq!(r["discarded"], json!([made[0]]), "{r}");
    // the drone loses an object of the next portion; fixed, the requester retries
    w.fail_get(&list[55], Some("object.not_found"));
    ok(step(w, &run));
    fails_for_good(w, &run, "tpl.not_readable");
    w.fail_get(&list[55], None);
    // the kernel's failure list lets it go on from where its documents end
    w.assign("A", "tpl:admin", None);
    ok(w.resolve("A", &run, RUN_PENDING_FAILURE, "retry"));
    assert_eq!(
        part(w, &run, RUN_PENDING)["done"],
        50,
        "created survives the discarded document"
    );
    let answers = drive(w, &run);
    assert!(answers.iter().all(Result::is_ok), "{answers:?}");
    assert_eq!(
        run_documents(w, &run).len(),
        59,
        "the discarded one is not made again"
    );
    assert_eq!(part(w, &run, RUN_REPORT)["created"], 60);
    let st = ok(w.call("N", "runState", json!({ "run": run })));
    assert_eq!(st["gone"], 1, "{st}");
}

#[test]
fn the_ends_of_a_run_are_the_modules() {
    let s = world();
    let w = &s.w;
    w.guardian("G");
    let run = started(&s, 2);
    for ops in [
        json!([{ "op": "unlink", "id": run, "end": "edition" }]),
        json!([
            { "op": "unlink", "id": run, "end": "edition" },
            { "op": "update", "id": run, "types": { RUN: { "total": 7 } } }
        ]),
    ] {
        let e = err(w.order_as("G", ops.clone()));
        assert_eq!(eid(&e), "tpl.run_by_module_only", "{ops}");
    }
    assert!(!w.obj(&run).unwrap().ends("edition").is_empty());
}

#[test]
fn a_data_problem_gives_the_task_to_the_requester_and_the_steward() {
    let s = world();
    let w = &s.w;
    let run = started(&s, 2);
    // a note of a missing field, as a check would write it
    w.order_as(
        SYSTEM,
        json!([
            { "op": "attach", "id": run, "type": RUN_MISSING, "values": { "count": 1 } },
            { "op": "text", "id": run, "textType": "tpl:missing",
              "content": json!([{ "id": "o1", "reason": "missing_data", "errorId": "tpl.missing_data" }]).to_string() }
        ]),
    )
    .unwrap();
    // the check goes over the objects first; then the run fails
    assert_eq!(ok(step(w, &run))["more"], true);
    fails_for_good(w, &run, "tpl.missing_data");
    let o = w.obj(&run).unwrap();
    assert_eq!(o.parts[TASK]["role"], "tpl:steward");
    assert_eq!(o.ends("assignees"), vec!["N".to_string()]);
}

#[test]
fn the_kernels_retry_lets_the_run_go_on_where_its_documents_end() {
    let s = world();
    let w = &s.w;
    let list = objects(&s, "k", 60);
    let run = run_id(&ok(start(&s, "N", json!({ "objects": list }))));
    ok(step(w, &run)); // check
    ok(step(w, &run)); // 50 documents
    // object 55 goes between the portions
    w.order_as(SYSTEM, json!([{ "op": "delete", "id": list[55] }]))
        .unwrap();
    let r = ok(step(w, &run));
    assert_eq!(r["more"], true);
    assert_eq!(
        run_documents(w, &run).len(),
        50,
        "the portion wrote nothing"
    );
    assert_eq!(part(w, &run, RUN)["created"], 50);
    fails_for_good(w, &run, "tpl.not_readable");
    // the steward of the room may not resolve at the root; an administrator may
    w.account("ST");
    w.assign("ST", "tpl:steward", Some(&s.docs));
    assert!(w.resolve("ST", &run, RUN_PENDING_FAILURE, "retry").is_err());
    w.assign("A", "tpl:admin", None);
    ok(w.resolve("A", &run, RUN_PENDING_FAILURE, "retry"));
    let o = w.obj(&run).unwrap();
    assert!(!o.carries(RUN_PENDING_FAILURE));
    assert!(!o.carries(RUN_MISSING));
    assert!(!o.carries(TASK));
    assert_eq!(o.parts[RUN_PENDING]["phase"], "check");
    assert_eq!(o.parts[RUN_PENDING]["done"], 50);
    // the run still misses object 55: it is noted again and the run fails once more
    let answers = drive(w, &run);
    assert_eq!(
        answers.last().unwrap(),
        &Ok(json!({ "more": false, "tx": null }))
    );
    assert!(w.obj(&run).unwrap().carries(RUN_PENDING_FAILURE));
    assert_eq!(run_documents(w, &run).len(), 50);
}

#[test]
fn retry_run_goes_on_from_created_after_the_data_are_fixed() {
    let s = world();
    let w = &s.w;
    let list = objects(&s, "f", 60);
    let run = run_id(&ok(start(&s, "N", json!({ "objects": list }))));
    ok(step(w, &run));
    ok(step(w, &run));
    // the drone loses the right to read object 55, the run stops
    w.fail_get(&list[55], Some("object.not_found"));
    assert_eq!(ok(step(w, &run))["more"], true);
    assert!(w.obj(&run).unwrap().carries(RUN_MISSING));
    // fixed, and retried by the requester before the next step reports the failure
    w.fail_get(&list[55], None);
    let r = ok(w.call("N", "retryRun", json!({ "run": run })));
    assert_eq!(r["done"], 50);
    let o = w.obj(&run).unwrap();
    assert!(!o.carries(RUN_MISSING));
    assert_eq!(o.parts[RUN_PENDING]["phase"], "check");
    assert_eq!(o.parts[RUN_PENDING]["done"], 50);
    // a document of the run the requester discarded meanwhile is not made again
    let answers = drive(w, &run);
    assert!(answers.iter().all(Result::is_ok), "{answers:?}");
    assert_eq!(run_documents(w, &run).len(), 60);
    assert_eq!(part(w, &run, RUN_REPORT)["created"], 60);
}

#[test]
fn cancel_run_ends_the_run_and_leaves_made_documents() {
    let s = world();
    let w = &s.w;
    // in phase check
    let run = started(&s, 3);
    ok(w.call("N", "cancelRun", json!({ "run": run })));
    assert!(w.obj(&run).unwrap().carries(RUN_CANCEL));
    assert_eq!(ok(step(w, &run))["more"], false);
    let o = w.obj(&run).unwrap();
    assert!(!o.carries(RUN_PENDING) && !o.carries(RUN_CANCEL));
    assert_eq!(o.parts[RUN_REPORT]["outcome"], "cancelled");
    assert_eq!(o.parts[RUN_REPORT]["created"], 0);
    // in phase create after a portion
    let list = objects(&s, "x", 60);
    let run = run_id(&ok(start(&s, "N", json!({ "objects": list }))));
    ok(step(w, &run));
    ok(step(w, &run));
    ok(w.call("N", "cancelRun", json!({ "run": run })));
    ok(step(w, &run));
    assert_eq!(part(w, &run, RUN_REPORT)["created"], 50);
    assert_eq!(run_documents(w, &run).len(), 50);
    // a cancelled run is not cancelled again
    let r = ok(w.call("N", "cancelRun", json!({ "run": run })));
    assert_eq!(r["cancelled"], false);
}

#[test]
fn only_the_requester_or_a_steward_cancels_a_run() {
    let s = world();
    let w = &s.w;
    let run = started(&s, 2);
    assert_eq!(
        eid(&err(w.call("M", "cancelRun", json!({ "run": run })))),
        "tpl.not_requester"
    );
    let e = err(w.order_as(
        "M",
        json!([{ "op": "attach", "id": run, "type": RUN_CANCEL, "values": {} }]),
    ));
    assert_eq!(eid(&e), "tpl.not_requester");
    w.account("ST");
    w.assign("ST", "tpl:steward", Some(&s.docs));
    ok(w.call("ST", "cancelRun", json!({ "run": run })));
}

#[test]
fn a_selection_that_never_ended_is_deleted_by_cancel_run() {
    let s = world();
    let w = &s.w;
    let list = objects(&s, "n", 12);
    w.tick_ms(1000);
    let run = run_id(&ok(start(&s, "N", json!({ "objects": list }))));
    w.tick_ms(0);
    let st = ok(w.call("N", "runState", json!({ "run": run })));
    assert_eq!(st["stage"], "selecting");
    let r = ok(w.call("N", "cancelRun", json!({ "run": run })));
    assert_eq!(r["deleted"], true);
    assert!(w.obj(&run).is_none());
}

#[test]
fn cancel_run_of_a_selection_something_holds_writes_nothing() {
    let s = world();
    let w = &s.w;
    let list = objects(&s, "n", 12);
    w.tick_ms(1000);
    let run = run_id(&ok(start(&s, "N", json!({ "objects": list }))));
    w.tick_ms(0);
    // a held lock: `tpl.not_deletable` with the cause only; order.retry passes on unchanged
    w.fail_blockers(&run, Some("lock.held"));
    let e = err(w.call("N", "cancelRun", json!({ "run": run })));
    assert_eq!(eid(&e), "tpl.not_deletable", "{e}");
    assert_eq!(e["params"]["cause"], "lock.held");
    w.fail_blockers(&run, Some("order.retry"));
    assert_eq!(
        eid(&err(w.call("N", "cancelRun", json!({ "run": run })))),
        "order.retry"
    );
    w.fail_blockers(&run, None);
    // a live reference of someone else
    w.link(&s.doc2, "dms:Document.concerns", &run);
    let e = err(w.call("N", "cancelRun", json!({ "run": run })));
    assert_eq!(eid(&e), "tpl.referenced", "{e}");
    assert!(w.obj(&run).is_some());
}

#[test]
fn a_run_with_a_task_is_deleted_with_its_task_taken_off_first() {
    // with the marker of tasks 0.8, on which the carrier holds no right, and without it (0.7)
    for marker in [true, false] {
        let s = world();
        let w = &s.w;
        w.tasks_open_marker(marker);
        w.guardian("G");
        let list = objects(&s, "n", 12);
        w.tick_ms(1000);
        let run = run_id(&ok(start(&s, "N", json!({ "objects": list }))));
        w.tick_ms(0);
        ok(w.order_as(
            "G",
            json!([{ "op": "attach", "id": run, "type": TASK,
                "values": { "subject": "Run", "status": "open", "role": "tpl:steward" } }]),
        ));
        assert_eq!(w.obj(&run).unwrap().carries("tasks:Open"), marker);
        let r = ok(w.call("N", "cancelRun", json!({ "run": run })));
        assert_eq!(r["deleted"], true, "marker {marker}");
        assert!(w.obj(&run).is_none());
    }
}

#[test]
fn fail_run_writes_nothing() {
    let s = world();
    let w = &s.w;
    let run = started(&s, 1);
    w.clear_calls();
    ok(w.call(
        PRODUCER,
        "failRun",
        json!({ "id": run, "kind": "retry", "error": {} }),
    ));
    assert!(orders(w).is_empty());
    assert_eq!(w.attempts(&run, RUN_PENDING), 0);
    assert_eq!(
        eid(&err(w.call(
            "N",
            "failRun",
            json!({ "id": run, "kind": "retry" })
        ))),
        "tpl.not_found"
    );
}

#[test]
fn a_new_edition_does_not_change_a_started_run() {
    let s = world();
    let w = &s.w;
    let run = started(&s, 2);
    // edition 2 in force
    let e2 = super::rooms::edition(
        w,
        &s.t,
        &w.room("tpl"),
        json!({ "engine": "typst", "output": "pdf" }),
        Some(2),
    );
    w.order_as(
        SYSTEM,
        json!([{ "op": "unlink", "id": s.t, "end": "current", "reference": "tpl:Template.current" },
               { "op": "link", "reference": "tpl:Template.current", "from": s.t, "to": e2 }]),
    )
    .unwrap();
    drive(w, &run);
    for d in run_documents(w, &run) {
        assert_eq!(w.obj(&d).unwrap().ends("edition"), vec![s.e.clone()]);
    }
}

#[test]
fn the_requester_locked_out_after_the_start_does_not_stop_the_run() {
    let s = world();
    let w = &s.w;
    let run = started(&s, 3);
    w.revoke("N");
    let answers = drive(w, &run);
    assert!(answers.iter().all(Result::is_ok), "{answers:?}");
    assert_eq!(run_documents(w, &run).len(), 3);
}

#[test]
fn run_state_counts_the_documents_of_a_run() {
    let s = world();
    let w = &s.w;
    let run = started(&s, 3);
    assert_eq!(
        ok(w.call("N", "runState", json!({ "run": run })))["stage"],
        "checking"
    );
    ok(step(w, &run));
    assert_eq!(
        ok(w.call("N", "runState", json!({ "run": run })))["stage"],
        "creating"
    );
    drive(w, &run);
    let st = ok(w.call("N", "runState", json!({ "run": run })));
    assert_eq!(st["stage"], "created");
    assert_eq!(st["total"], 3);
    assert_eq!(st["created"], 3);
    assert_eq!(st["open"], 3);
    assert_eq!(st["gone"], 0);
    assert!(st["next"].is_null());
    assert_eq!(
        eid(&err(w.call("M", "runState", json!({ "run": "nope" })))),
        "tpl.not_found"
    );
}

#[test]
fn step_run_refuses_runs_of_the_old_form() {
    let s = world();
    let w = &s.w;
    let old = w.object(
        &[
            (
                RUN,
                json!({ "requestedAt": NOW, "total": 1, "filter": "@x" }),
            ),
            (RUN_PENDING, json!({ "phase": "check", "done": 0 })),
        ],
        &[&s.docs],
    );
    w.link(&old, "tpl:Run.template", &s.t);
    w.link(&old, "tpl:Run.requestedBy", "N");
    // the step reports the failure itself
    fails_for_good(w, &old, "tpl.bad_run");
    for (who, op, p) in [
        ("N", "retryRun", json!({ "run": old })),
        ("N", "cancelRun", json!({ "run": old })),
    ] {
        let e = err(w.call(who, op, p));
        assert_eq!(eid(&e), "tpl.bad_run", "{op}");
    }
}

// ----- the rule of the final errors -----

#[test]
fn every_step_error_is_final_and_never_a_passing_id() {
    assert_eq!(FINAL_IDS, STEP_FINAL_IDS);
    for kind in [
        StepError::MissingData,
        StepError::NotReadable,
        StepError::MarkDenied,
        StepError::NoTargetRights,
        StepError::BadRun,
    ] {
        let e: Value = serde_json::from_str(&step_error(kind, "R", 1)).unwrap();
        let id = eid(&e);
        assert!(STEP_FINAL_IDS.contains(&id), "{id}");
        assert!(id.starts_with("tpl."));
        assert!(!PASSING_IDS.contains(&id));
        assert_eq!(e["params"]["final"], true);
    }
}

#[test]
fn a_kernel_error_in_step_run_passes_unchanged_and_not_final() {
    let s = world();
    let w = &s.w;
    let run = started(&s, 1);
    w.fail_write(&run, Some("lock.held"));
    let e = err(step(w, &run));
    assert_eq!(eid(&e), "lock.held");
    assert!(e["params"].get("final").is_none_or(|f| f != true));
}

#[test]
fn render_input_marks_exactly_the_final_ids() {
    assert_eq!(crate::drone::FINAL_IDS, RENDER_FINAL_IDS);
}

// ----- cases as functions of the catalog (the keeper test runs them against copies) -----

/// A whole run: the carrier writes the run in the target room with its selection, the drone
/// checks and creates the documents with their rendering, edition and mark, the report ends it,
/// the rendering drone makes a document; a selection that never ended is deleted.
pub(super) fn run_lifecycle(cat: &Catalog) {
    let s = world_with(cat);
    let w = &s.w;
    w.assign("N", "test:marker", None);
    w.assign(SYSTEM, "test:marker", None);
    let list = objects(&s, "w", 55);
    let run = run_id(&ok(start(
        &s,
        "N",
        json!({ "objects": list, "mark": { "type": MARK, "values": { "channel": "mail" } } }),
    )));
    let answers = drive(w, &run);
    assert!(answers.iter().all(Result::is_ok), "{answers:?}");
    let docs = run_documents(w, &run);
    assert_eq!(docs.len(), 55);
    let o = w.obj(&docs[0]).unwrap();
    assert!(o.carries(RENDERING) && o.carries(MARK));
    assert_eq!(o.ends("edition"), vec![s.e.clone()]);
    assert_eq!(part(w, &run, RUN_REPORT)["created"], 55);
    w.put_upload(RENDERER, "tk", b"%PDF-1.7".to_vec());
    ok(w.call(
        RENDERER,
        "store",
        json!({ "id": docs[0], "status": "done", "upload": "tk", "mediaType": "application/pdf" }),
    ));
    assert_eq!(
        ok(w.call("N", "runState", json!({ "run": run })))["done"],
        1
    );
    // a selection that never ended goes with cancelRun
    w.tick_ms(1000);
    let open = run_id(&ok(start(&s, "N", json!({ "objects": list }))));
    w.tick_ms(0);
    assert_eq!(
        ok(w.call("N", "cancelRun", json!({ "run": open })))["deleted"],
        true
    );
    assert!(w.obj(&open).is_none());
}

/// A run that fails: the drone notes what it cannot read, the kernel attaches its failure and
/// the module the administrators' task; the kernel's retry takes notes and task off; the run is
/// cancelled and reported.
pub(super) fn run_failure(cat: &Catalog) {
    let s = world_with(cat);
    let w = &s.w;
    let list = objects(&s, "v", 3);
    let run = run_id(&ok(start(&s, "N", json!({ "objects": list }))));
    w.fail_get(&list[1], Some("object.not_found"));
    ok(step(w, &run));
    assert!(w.obj(&run).unwrap().carries(RUN_MISSING));
    fails_for_good(w, &run, "tpl.not_readable");
    assert_eq!(part(w, &run, TASK)["role"], "tpl:admin");
    w.assign("A", "tpl:admin", None);
    ok(w.resolve("A", &run, RUN_PENDING_FAILURE, "retry"));
    let o = w.obj(&run).unwrap();
    assert!(!o.carries(RUN_MISSING) && !o.carries(TASK) && !o.carries(RUN_PENDING_FAILURE));
    ok(w.call("N", "cancelRun", json!({ "run": run })));
    ok(step(w, &run));
    assert_eq!(part(w, &run, RUN_REPORT)["outcome"], "cancelled");
}

#[test]
fn a_whole_run_from_start_to_report() {
    run_lifecycle(&Catalog::load());
}

#[test]
fn a_failed_run_goes_through_the_kernels_failure_list() {
    run_failure(&Catalog::load());
}

#[test]
fn the_links_of_a_runs_mark_are_its_types_and_reach_only_what_the_caller_reads() {
    let s = world();
    let w = &s.w;
    w.assign("N", "test:marker", None);
    w.assign(SYSTEM, "test:marker", None);
    let list = objects(&s, "ml", 1);
    // a target the caller does not read
    let hidden = w.object(
        &[(
            crate::UPGRADE_FAILURE,
            json!({ "objectId": "x", "step": "jobs" }),
        )],
        &[&w.room("tpl")],
    );
    assert!(!crate::Host::may(&w.handle("N"), &hidden, "read").unwrap());
    let before = runs(w).len();
    let e: Value = serde_json::from_str(
        &start(
            &s,
            "N",
            json!({ "objects": list,
                "mark": { "type": MARK, "links": { "fibu:Unsent.recipient": hidden } } }),
        )
        .unwrap_err(),
    )
    .unwrap();
    assert_eq!(eid(&e), "tpl.mark_denied", "{e}");
    // a reference its type does not declare
    let e: Value = serde_json::from_str(
        &start(
            &s,
            "N",
            json!({ "objects": list,
                "mark": { "type": MARK, "links": { "dms:Document.concerns": s.doc2 } } }),
        )
        .unwrap_err(),
    )
    .unwrap();
    assert_eq!(eid(&e), "tpl.bad_params", "{e}");
    assert_eq!(runs(w).len(), before, "no run started");
    // a declared reference to a target the caller reads
    ok(start(
        &s,
        "N",
        json!({ "objects": list,
            "mark": { "type": MARK, "links": { "fibu:Unsent.recipient": s.doc2 } } }),
    ));
}

#[test]
fn a_list_with_an_id_twice_or_an_object_of_another_type_starts_or_keeps_no_run() {
    let s = world();
    let w = &s.w;
    let list = objects(&s, "d", 3);
    let twice = vec![list[0].clone(), list[1].clone(), list[0].clone()];
    let before = runs(w).len();
    let e = err(start(&s, "N", json!({ "objects": twice })));
    assert_eq!(eid(&e), "tpl.bad_params");
    assert_eq!(runs(w).len(), before);
    // the series is for another type now: a continuation meets an object that does not fit
    w.tick_ms(1000);
    let r = ok(start(&s, "N", json!({ "objects": list })));
    w.tick_ms(0);
    let run = run_id(&r);
    if r["more"] == true {
        w.set_attr(&s.t, crate::TEMPLATE, "forType", json!("fibu:Invoice"));
        let e = err(start(
            &s,
            "N",
            json!({ "objects": list, "run": run, "after": r["next"] }),
        ));
        assert!(
            ["tpl.not_readable", "tpl.wrong_type"].contains(&eid(&e)),
            "{e}"
        );
        assert!(w.obj(&run).is_none(), "the run is deleted");
    }
}

#[test]
fn a_selection_that_cannot_complete_deletes_the_run_with_its_task_taken_off_first() {
    let s = world();
    let w = &s.w;
    w.guardian("G");
    let list = objects(&s, "d", 12);
    w.tick_ms(1000);
    let r = ok(start(&s, "N", json!({ "objects": list })));
    w.tick_ms(0);
    let run = run_id(&r);
    assert_eq!(r["more"], true);
    ok(w.order_as(
        "G",
        json!([{ "op": "attach", "id": run, "type": TASK,
            "values": { "subject": "Run", "status": "open", "role": "tpl:steward" } }]),
    ));
    assert!(w.obj(&run).unwrap().carries("tasks:Open"));
    w.set_attr(&s.t, crate::TEMPLATE, "forType", json!("fibu:Invoice"));
    let r = ok(start(
        &s,
        "N",
        json!({ "objects": list, "run": run, "after": r["next"] }),
    ));
    assert_eq!(r["deleted"], true, "{r}");
    assert!(
        ["tpl.not_readable", "tpl.wrong_type"].contains(&r["error"]["errorId"].as_str().unwrap()),
        "{r}"
    );
    assert!(w.obj(&run).is_none(), "the run is deleted");
}

#[test]
fn a_selection_that_cannot_complete_keeps_a_run_something_holds() {
    let s = world();
    let w = &s.w;
    let list = objects(&s, "h", 12);
    w.tick_ms(1000);
    let r = ok(start(&s, "N", json!({ "objects": list })));
    w.tick_ms(0);
    let run = run_id(&r);
    assert_eq!(r["more"], true);
    w.set_attr(&s.t, crate::TEMPLATE, "forType", json!("fibu:Invoice"));
    let go_on = json!({ "objects": list, "run": run, "after": r["next"] });
    // a live reference of someone else: `tpl.referenced`, why the selection ended as
    // `selectionCause`, the run stays
    w.link(&s.doc2, "dms:Document.concerns", &run);
    let e = err(start(&s, "N", go_on.clone()));
    assert_eq!(eid(&e), "tpl.referenced", "{e}");
    assert!(
        ["tpl.not_readable", "tpl.wrong_type"]
            .contains(&e["params"]["selectionCause"].as_str().unwrap()),
        "{e}"
    );
    assert!(e["params"].get("cause").is_none(), "{e}");
    assert!(w.obj(&run).is_some());
    w.unlink(&s.doc2, "dms:Document.concerns", &run);
    // the trial refuses: `cause` the trial's id, `selectionCause` the selection's
    w.fail_blockers(&run, Some("lock.held"));
    let e = err(start(&s, "N", go_on.clone()));
    assert_eq!(eid(&e), "tpl.not_deletable", "{e}");
    assert_eq!(e["params"]["cause"], "lock.held");
    assert!(e["params"]["selectionCause"].is_string(), "{e}");
    // an error of the whole call: unchanged, nothing added
    w.fail_blockers(&run, Some("order.retry"));
    let e = err(start(&s, "N", go_on.clone()));
    assert_eq!(eid(&e), "order.retry");
    assert!(e["params"].get("selectionCause").is_none(), "{e}");
    // nothing holds it any more: the next call deletes it
    w.fail_blockers(&run, None);
    let r = ok(start(&s, "N", go_on));
    assert_eq!(r["deleted"], true, "{r}");
    assert!(w.obj(&run).is_none());
}

#[test]
fn a_thousand_unreadable_objects_end_the_check_of_five_thousand() {
    let s = world();
    let w = &s.w;
    let list = objects(&s, "x", 5000);
    let run = run_id(&ok(start(&s, "N", json!({ "objects": list }))));
    for id in &list {
        w.fail_get(id, Some("object.not_found"));
    }
    let mut steps = 0;
    while !w.obj(&run).unwrap().carries(RUN_PENDING_FAILURE) {
        let r = ok(step(w, &run));
        steps += 1;
        assert!(steps < 40, "{r}");
        if r["more"] == false {
            break;
        }
    }
    let o = w.obj(&run).unwrap();
    assert_eq!(o.parts[RUN_MISSING]["count"], 1000);
    let missing: Value = serde_json::from_str(&o.texts["tpl:missing"]).unwrap();
    assert_eq!(missing.as_array().unwrap().len(), 1000);
    assert!(o.parts[RUN_PENDING]["done"].as_u64().unwrap() <= 1000);
    assert_eq!(o.parts[RUN_PENDING_FAILURE]["final"], true);
    assert!(
        o.parts[RUN_PENDING_FAILURE]["message"]
            .as_str()
            .unwrap()
            .starts_with("tpl.not_readable: ")
    );
    assert_eq!(o.parts[TASK]["role"], "tpl:admin");
}

#[test]
fn the_create_phase_starts_at_created_and_a_retry_checks_again_from_there() {
    let s = world();
    let w = &s.w;
    let list = objects(&s, "c", 120);
    let run = run_id(&ok(start(&s, "N", json!({ "objects": list }))));
    // the check of all 120 objects, then the change to the phase create
    loop {
        let r = ok(step(w, &run));
        if part(w, &run, RUN_PENDING)["phase"] == "create" {
            break;
        }
        assert_eq!(r["more"], true);
    }
    // the create phase begins at the start of the list: portions until documents are made
    assert_eq!(part(w, &run, RUN_PENDING)["done"], 0);
    let mut n = 0;
    while run_documents(w, &run).is_empty() {
        assert_eq!(ok(step(w, &run))["more"], true);
        n += 1;
        assert!(n < 10);
    }
    let made = run_documents(w, &run).len() as u64;
    assert!(made < 120);
    // a retry in the middle of create checks again from what was created
    let r = ok(w.call("N", "retryRun", json!({ "run": run })));
    assert_eq!(part(w, &run, RUN_PENDING)["phase"], "check", "{r}");
    assert_eq!(part(w, &run, RUN_PENDING)["done"], made);
    let answers = drive(w, &run);
    assert!(answers.iter().all(Result::is_ok), "{answers:?}");
    assert_eq!(run_documents(w, &run).len(), 120);
}

#[test]
fn a_run_and_a_document_asked_for_by_another_modules_carrier_go_to_the_steward() {
    let s = world();
    let w = &s.w;
    // the carrier of a domain module, an account without a person
    super::rooms::user(w, "FC");
    w.assign("FC", "tpl:runner", Some(&s.docs));
    objects(&s, "fc", 2);
    let run = run_id(&ok(start(&s, "FC", by_batch("fc"))));
    w.order_as(
        SYSTEM,
        json!([
            { "op": "attach", "id": run, "type": RUN_MISSING, "values": { "count": 1 } },
            { "op": "text", "id": run, "textType": "tpl:missing",
              "content": json!([{ "id": "o1", "reason": "missing_data", "errorId": "tpl.missing_data" }]).to_string() }
        ]),
    )
    .unwrap();
    assert_eq!(ok(step(w, &run))["more"], true);
    fails_for_good(w, &run, "tpl.missing_data");
    // the task always names the role, so a person sees it
    assert_eq!(part(w, &run, TASK)["role"], "tpl:steward");
    // a person who is not the requester and no steward ends neither the run nor the document
    assert_eq!(
        eid(&err(w.call("M", "cancelRun", json!({ "run": run })))),
        "tpl.not_requester"
    );
    let d = document(&ok(w.call(
        "FC",
        "request",
        json!({ "template": s.t, "object": s.doc, "room": s.docs }),
    )));
    // discard says no more than that there is no such document for the caller
    let r = ok(w.call("M", "discard", json!({ "document": d })));
    assert_eq!(r["refused"][0]["errorId"], "tpl.not_found", "{r}");
    assert!(w.obj(&d).is_some());
    // the carrier that asked for it discards it
    let r = ok(w.call("FC", "discard", json!({ "document": d })));
    assert_eq!(r["discarded"], json!([d]), "{r}");
}
