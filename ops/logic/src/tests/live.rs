//! How the module reads a view of an object the running order deleted (`live`, `Live`): unit
//! tests of the view, and the module's hooks and operations against the stateful test host with
//! `get` as the kernel answers it since 0.13.0-beta.2 (`World::deleted_views`).

use serde_json::{Value, json};

use super::catalog::Catalog;
use super::rooms::ok;
use super::spec::{GUARD, STEWARD, ask, fail, world};
use super::world::{KERNEL, SYSTEM, World};
use crate::{Host, RENDERING, RENDERING_FAILURE, error_id, live};

#[test]
fn a_view_marked_deleted_reads_as_not_found() {
    let e = live(json!({ "id": "d1", "deleted": true, "types": [] })).unwrap_err();
    assert_eq!(error_id(&e).as_deref(), Some("object.not_found"));
    assert!(e.contains("d1"));
    let e: Value = serde_json::from_str(&e).unwrap();
    assert_eq!(e["status"], 404);
    assert_eq!(e["params"]["id"], "d1");
}

#[test]
fn a_view_marked_deleted_without_an_id_reads_as_not_found() {
    let e = live(json!({ "deleted": true, "types": [] })).unwrap_err();
    assert_eq!(error_id(&e).as_deref(), Some("object.not_found"));
    let e: Value = serde_json::from_str(&e).unwrap();
    assert_eq!(e["status"], 404);
    assert!(e["params"]["id"].is_null());
}

#[test]
fn other_views_pass_unchanged() {
    for v in [
        json!({ "id": "d1", "types": [] }),
        json!({ "id": "d1", "deleted": false }),
        json!({ "id": "d1", "deleted": "true" }),
    ] {
        assert_eq!(live(v.clone()).unwrap(), v);
    }
}

/// Orders in the log, as `<identity> order <kinds>[ expectVersions]`.
fn orders(w: &World) -> Vec<String> {
    w.calls()
        .into_iter()
        .filter(|l| l.split(' ').nth(1) == Some("order"))
        .collect()
}

/// A failed document: the kernel's failure and the steward's task hang on it.
fn failed(s: &super::rooms::Setup) -> String {
    let d = ask(s, "N", &s.doc);
    ok(fail(&s.w, &d, "failed"));
    assert!(s.w.obj(&d).unwrap().carries(RENDERING_FAILURE));
    d
}

/// The parameters of the `after` hooks of `tpl:Rendering` the kernel calls around a failure:
/// attached, taken off, and the resolution `discarded` noted.
fn hook_params(d: &str) -> [(&'static str, Value); 3] {
    [
        (
            "onFailure",
            json!({ "phase": "after", "on": "attach", "type": RENDERING, "id": d,
                "typeName": RENDERING_FAILURE }),
        ),
        (
            "onResolve",
            json!({ "phase": "after", "on": "detach", "type": RENDERING, "id": d,
                "typeName": RENDERING_FAILURE }),
        ),
        (
            "onResolve",
            json!({ "phase": "after", "on": "update", "type": RENDERING, "id": d,
                "op": { "op": "update", "id": d,
                    "types": { RENDERING_FAILURE: { "resolution": "discarded" } } } }),
        ),
    ]
}

fn run_hook(caller: &dyn Host, system: &dyn Host, op: &str, p: &Value) -> Result<Value, String> {
    match op {
        "onFailure" => crate::on_failure(system, p),
        _ => crate::on_resolve(caller, system, p, super::world::NOW),
    }
}

/// With the kernel's view of a deleted object (its state before the order, marked `deleted`),
/// the `after` hooks around a failure answer without writing once the failed document is deleted
/// in the same order: through `Live` they read it as gone.
#[test]
fn hooks_of_a_failure_on_a_document_deleted_in_the_same_order_write_nothing() {
    let s = world(&Catalog::load());
    let w = &s.w;
    w.deleted_views(true);
    for case in 0..3 {
        let d = failed(&s);
        let (op, p) = hook_params(&d)[case].clone();
        w.clear_calls();
        let r = ok(w.operation_as(GUARD, || {
            w.handle(GUARD)
                .order(&json!([{ "op": "delete", "id": d }]))?;
            // the kernel answers the state before the order, marked deleted
            let v = w.kernel_handle(SYSTEM).get(&d)?;
            assert_eq!(v["deleted"], true, "{v}");
            assert!(v["types"].to_string().contains(RENDERING_FAILURE), "{v}");
            // the module reads it as not found
            let e = w.handle(SYSTEM).get(&d).unwrap_err();
            assert_eq!(error_id(&e).as_deref(), Some("object.not_found"));
            run_hook(&w.handle(KERNEL), &w.handle(SYSTEM), op, &p)
        }));
        assert_eq!(r, json!({}), "{op} {p}");
        let written: Vec<String> = orders(w)
            .into_iter()
            .filter(|l| !l.starts_with(&format!("{GUARD} ")))
            .collect();
        assert!(written.is_empty(), "{op} {p}: {written:?}");
        assert!(w.obj(&d).is_none());
    }
}

/// Without `Live` the same hook would act on the state before the order: the noted discard
/// writes to the deleted document, and the kernel refuses that order. This is what `Live` keeps
/// the module from.
#[test]
fn without_live_the_hook_would_write_to_the_deleted_document() {
    let s = world(&Catalog::load());
    let w = &s.w;
    w.deleted_views(true);
    let d = failed(&s);
    let [_, _, (_, p)] = hook_params(&d);
    w.clear_calls();
    let r = w.operation_as(GUARD, || {
        w.handle(GUARD)
            .order(&json!([{ "op": "delete", "id": d }]))?;
        crate::on_resolve(
            &w.kernel_handle(KERNEL),
            &w.kernel_handle(SYSTEM),
            &p,
            super::world::NOW,
        )
    });
    assert!(r.is_err(), "{r:?}");
    assert!(
        orders(w)
            .iter()
            .any(|l| l.starts_with(&format!("{SYSTEM} order"))),
        "{:?}",
        orders(w)
    );
    // the operation failed as a whole: the document is there again
    assert!(w.obj(&d).is_some());
}

/// `retry` and `discard` called in an order that deleted the document before: refused as not
/// found, as on kernels before 0.13.0-beta.2, and nothing written. A behaviour test: the refusal
/// also follows from `may`, which answers no for a deleted object on every kernel, so this case
/// holds with or without `Live`.
#[test]
fn retry_and_discard_of_a_document_deleted_earlier_in_the_order_are_refused() {
    let s = world(&Catalog::load());
    let w = &s.w;
    w.deleted_views(true);
    for op in ["retry", "discard"] {
        let d = ask(&s, "N", &s.doc);
        w.clear_calls();
        let r = ok(w.operation_as(GUARD, || {
            w.handle(GUARD)
                .order(&json!([{ "op": "delete", "id": d }]))?;
            assert_eq!(w.kernel_handle(SYSTEM).get(&d)?["deleted"], true);
            w.call(STEWARD, op, json!({ "document": d }))
        }));
        assert_eq!(
            r["refused"],
            json!([{ "document": d, "errorId": "tpl.not_found" }]),
            "{op} {r}"
        );
        let written: Vec<String> = orders(w)
            .into_iter()
            .filter(|l| !l.starts_with(&format!("{GUARD} ")))
            .collect();
        assert!(written.is_empty(), "{op}: {written:?}");
        assert!(w.obj(&d).is_none());
    }
}

/// Switched off, the test host answers as kernels before 0.13.0-beta.2: not found.
#[test]
fn without_the_switch_a_deleted_object_is_not_found() {
    let s = world(&Catalog::load());
    let w = &s.w;
    let d = ask(&s, "N", &s.doc);
    ok(w.operation_as(GUARD, || {
        w.handle(GUARD)
            .order(&json!([{ "op": "delete", "id": d }]))?;
        let e = w.kernel_handle(SYSTEM).get(&d).unwrap_err();
        assert_eq!(error_id(&e).as_deref(), Some("object.not_found"));
        Ok(json!({}))
    }));
}
