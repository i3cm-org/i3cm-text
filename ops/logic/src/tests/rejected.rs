//! Documents the module rejected (`rejectedWith`): the schedule `failRejected` reports them to
//! the kernel as failed, the drones' work lists leave them out, and a retry in the kernel's
//! failure list makes them from the edition in force again where the reason can be mended.

use serde_json::{Value, json};

use super::catalog::Catalog;
use super::rooms::{Setup, err, ok, request};
use super::spec::{ADMIN, DRONE, ask, eid, input, listed, publish_next, world};
use super::world::{SYSTEM, World};
use crate::parts::{REJECTED_TEXTS, rejected_message};
use crate::{DOCUMENT, Host, RENDERING, RENDERING_FAILURE, TASK, TEXT_DATA, TEXT_REJECTED};

fn setup() -> Setup {
    let s = world(&Catalog::load());
    s.w.account(ADMIN);
    s.w.assign(ADMIN, "tpl:admin", None);
    s
}

/// A run of the schedule, as the module's carrier.
fn schedule(w: &World) -> Value {
    ok(w.call(SYSTEM, "failRejected", json!({})))
}

/// A waiting document, rejected by hand with `reason` (its data stay).
fn rejected(s: &Setup, reason: &str) -> String {
    let d = ask(s, "N", &s.doc);
    s.w.set_attr(&d, RENDERING, "rejectedWith", json!(reason));
    d
}

fn failure_message(w: &World, d: &str) -> String {
    w.obj(d).unwrap().parts[RENDERING_FAILURE]["message"]
        .as_str()
        .unwrap()
        .to_string()
}

#[test]
fn the_schedule_reports_fifty_per_run_and_the_rest_in_the_next_runs() {
    let s = setup();
    let w = &s.w;
    let docs: Vec<String> = (0..120)
        .map(|_| rejected(&s, "tpl.data_too_large"))
        .collect();
    let counts: Vec<Value> = (0..4).map(|_| schedule(w)["reported"].clone()).collect();
    assert_eq!(counts, vec![json!(50), json!(50), json!(20), json!(0)]);
    for d in &docs {
        let o = w.obj(d).unwrap();
        assert!(o.carries(RENDERING_FAILURE), "{d}");
        assert_eq!(o.parts[TASK]["role"], "tpl:steward");
    }
    // nothing is left to report
    assert!(listed(w, SYSTEM, "rejected").is_empty());
}

#[test]
fn the_schedule_passes_over_locked_documents_and_leaves_failed_ones_out() {
    let s = setup();
    let w = &s.w;
    let docs = [
        rejected(&s, "tpl.data_too_large"),
        rejected(&s, "tpl.data_too_large"),
    ];
    // a drone that locked them before the update holds them
    let (lock, taken) = w.lock(DRONE, "tpl:rejected");
    assert_eq!(taken.len(), 2);
    let r = schedule(w);
    assert_eq!(
        (r["reported"].clone(), r["skipped"].clone()),
        (json!(0), json!(2))
    );
    w.unlock(&lock);
    assert_eq!(schedule(w)["reported"], 2);
    assert!(
        docs.iter()
            .all(|d| w.obj(d).unwrap().carries(RENDERING_FAILURE))
    );
    // failed documents are in no list of the schedule
    assert!(listed(w, SYSTEM, "rejected").is_empty());
    assert_eq!(schedule(w)["reported"], 0);
}

#[test]
fn only_the_carrier_runs_the_schedule() {
    let s = setup();
    rejected(&s, "tpl.data_too_large");
    for who in ["N", ADMIN, DRONE] {
        let e = err(s.w.call(who, "failRejected", json!({})));
        assert_eq!(eid(&e), "tpl.not_found", "{who}");
    }
}

#[test]
fn rejected_documents_are_no_work_of_a_drone_yet_render_input_still_answers() {
    let s = setup();
    let w = &s.w;
    let d = rejected(&s, "tpl.data_too_large");
    for f in ["toRender", "toRenderOffice", "toRenderLatex"] {
        assert!(!listed(w, DRONE, f).contains(&d), "{f}");
    }
    assert!(listed(w, SYSTEM, "rejected").contains(&d));
    // a drone that locked it before the update still gets the final error
    let e = err(input(w, DRONE, &d));
    assert_eq!(eid(&e), "tpl.rejected");
    assert_eq!(e["params"]["final"], true);
}

#[test]
fn a_request_with_too_much_data_fails_by_the_schedule_with_a_fixed_text() {
    let s = setup();
    let w = &s.w;
    let big = w.object(
        &[(
            DOCUMENT,
            json!({ "title": "big", "number": "9", "blob": "x".repeat(5 << 20) }),
        )],
        &[&s.docs],
    );
    let d = super::rooms::document(&ok(request(&s, "N", &big)));
    let o = w.obj(&d).unwrap();
    assert_eq!(o.parts[RENDERING]["rejectedWith"], "tpl.data_too_large");
    assert!(o.texts[TEXT_REJECTED].contains("bytes"));
    // a detail as long as the part allows (longer than a message), naming data of the document
    let other = rejected(&s, "tpl.data_too_large");
    w.set_text(&other, TEXT_REJECTED, &"secret ".repeat(140));
    assert_eq!(schedule(w)["reported"], 2);
    let text = REJECTED_TEXTS
        .iter()
        .find(|(i, _)| *i == "tpl.data_too_large")
        .unwrap()
        .1;
    for doc in [&d, &other] {
        let m = failure_message(w, doc);
        assert_eq!(m, format!("tpl.data_too_large: {text}"));
        assert!(!m.contains("bytes") && !m.contains("secret"));
        assert!(m.chars().count() <= 900);
    }
    // the failure list reads the id at the front
    let view = w.handle(SYSTEM).get(&d).unwrap();
    let f = crate::parts::failure(&view, RENDERING_FAILURE).unwrap();
    assert_eq!(f.error_id, "tpl.data_too_large");
}

#[test]
fn a_document_whose_message_is_refused_holds_back_none_behind_it() {
    let s = setup();
    let w = &s.w;
    // its id sorts first; neither its message nor the fallback is taken
    let odd = rejected(&s, "tpl.odd");
    w.refuse_messages_with("tpl.odd");
    w.refuse_messages_with("tpl.rejected:");
    let rest: Vec<String> = (0..60)
        .map(|_| rejected(&s, "tpl.data_too_large"))
        .collect();
    let r = schedule(w);
    assert_eq!(
        (r["reported"].clone(), r["skipped"].clone()),
        (json!(50), json!(1))
    );
    let r = schedule(w);
    assert_eq!(r["reported"], 10);
    assert!(
        rest.iter()
            .all(|d| w.obj(d).unwrap().carries(RENDERING_FAILURE))
    );
    assert!(!w.obj(&odd).unwrap().carries(RENDERING_FAILURE));
}

#[test]
fn a_refused_message_is_reported_once_more_with_the_fallback() {
    let s = setup();
    let w = &s.w;
    let d = rejected(&s, "tpl.odd");
    assert_eq!(
        rejected_message("tpl.odd"),
        "tpl.odd: rejected by the module"
    );
    w.refuse_messages_with("tpl.odd");
    assert_eq!(schedule(w)["reported"], 1);
    assert_eq!(
        failure_message(w, &d),
        "tpl.rejected: rejected by the module"
    );
}

#[test]
fn messages_of_the_stock_are_read_in_both_forms() {
    use crate::parts::error_id_of;
    assert_eq!(
        error_id_of("tpl.rejected: tpl.data_too_large: the data …"),
        "tpl.data_too_large"
    );
    assert_eq!(
        error_id_of(&rejected_message("tpl.no_current")),
        "tpl.no_current"
    );
    assert_eq!(
        error_id_of("tpl.rejected: rejected by the module"),
        "tpl.rejected"
    );
}

#[test]
fn many_documents_that_cannot_be_reported_are_noted() {
    let s = setup();
    let w = &s.w;
    for _ in 0..250 {
        rejected(&s, "tpl.odd");
    }
    w.refuse_messages_with("rejected by the module");
    let r = schedule(w);
    assert_eq!(r["reported"], 0);
    assert_eq!(r["skipped"], 200);
    assert_eq!(r["stuck"]["errorId"], "tpl.fail_rejected_stuck");
    assert_eq!(r["stuck"]["count"], 200);
}

/// A rejected document that failed: the drone or the schedule reported it.
fn failed_rejected(s: &Setup, reason: &str) -> String {
    let d = rejected(s, reason);
    assert_eq!(schedule(&s.w)["reported"], 1);
    assert!(s.w.obj(&d).unwrap().carries(RENDERING_FAILURE));
    d
}

#[test]
fn a_retry_in_the_failure_list_makes_a_mendable_document_from_the_edition_in_force() {
    let s = setup();
    let w = &s.w;
    let d = failed_rejected(&s, "tpl.template_changed");
    w.set_text(&d, TEXT_REJECTED, "the template changed");
    let newer = publish_next(&s, "en");
    ok(w.resolve(ADMIN, &d, RENDERING_FAILURE, "retry"));
    let o = w.obj(&d).unwrap();
    assert!(!o.carries(RENDERING_FAILURE));
    assert!(
        o.parts[RENDERING]
            .get("rejectedWith")
            .is_none_or(Value::is_null)
    );
    assert!(!o.texts.contains_key(TEXT_REJECTED));
    assert_eq!(o.ends("edition"), vec![newer]);
    assert!(!o.carries(TASK));
    assert!(listed(w, DRONE, "toRender").contains(&d));
    assert!(!listed(w, SYSTEM, "rejected").contains(&d));
}

#[test]
fn without_an_edition_in_force_the_document_fails_again() {
    let s = setup();
    let w = &s.w;
    let d = failed_rejected(&s, "tpl.no_current");
    // the series is retired meanwhile
    w.attach_raw(&s.t, crate::RETIRED);
    ok(w.resolve(ADMIN, &d, RENDERING_FAILURE, "retry"));
    let o = w.obj(&d).unwrap();
    assert_eq!(o.parts[RENDERING]["rejectedWith"], "tpl.no_current");
    assert!(!listed(w, DRONE, "toRender").contains(&d));
    assert_eq!(schedule(w)["reported"], 1);
    assert!(failure_message(w, &d).contains("discard it and ask for it again"));
}

#[test]
fn a_document_without_data_or_too_large_is_not_mended() {
    let s = setup();
    let w = &s.w;
    // a mendable reason, but the data are gone
    let cases = [
        rejected(&s, "tpl.data_too_large"),
        rejected(&s, "tpl.too_many_objects"),
        rejected(&s, "tpl.template_changed"),
    ];
    w.remove_text(&cases[2], TEXT_DATA);
    assert_eq!(schedule(w)["reported"], 3);
    for (d, reason) in cases.iter().zip([
        "tpl.data_too_large",
        "tpl.too_many_objects",
        "tpl.template_changed",
    ]) {
        ok(w.resolve(ADMIN, d, RENDERING_FAILURE, "retry"));
        assert_eq!(w.obj(d).unwrap().parts[RENDERING]["rejectedWith"], reason);
    }
}

#[test]
fn on_resolve_reads_nothing_for_an_ordinary_write() {
    let s = setup();
    let w = &s.w;
    let d = ask(&s, "N", &s.doc);
    w.clear_calls();
    let params = json!({ "id": d, "on": "update", "typeName": RENDERING, "phase": "after",
        "op": { "types": { RENDERING: { "requestedAt": "2026-12-08T00:00:00Z" } } } });
    ok(crate::on_resolve(
        &w.handle("N"),
        &w.handle(SYSTEM),
        &params,
        super::world::NOW,
    ));
    // the same for a type the hook does not act on
    let params = json!({ "id": d, "on": "detach", "typeName": TASK, "phase": "after" });
    ok(crate::on_resolve(
        &w.handle("N"),
        &w.handle(SYSTEM),
        &params,
        super::world::NOW,
    ));
    let reads: Vec<String> = w
        .calls()
        .into_iter()
        .filter(|c| !c.contains(" me "))
        .collect();
    assert!(reads.is_empty(), "{reads:?}");
}
