//! Deleting while live references protect their target: `blocked::split` against a scripted
//! `blockers`, and the batches and single deletes of the module against the stateful test host.

use std::cell::RefCell;

use serde_json::{Value, json};

use super::catalog::Catalog;
use super::rooms::{err, ok};
use super::spec::{AUTHOR, GUARD, STEWARD, ask, eid, world};
use crate::Host;
use crate::blocked::{Held, REFERENCED, split};

/// A host whose `blockers` answers by a script over the ids asked, and records them.
struct Scripted<F: Fn(&[String]) -> Result<Value, String>> {
    answer: F,
    asked: RefCell<Vec<Vec<String>>>,
}

impl<F: Fn(&[String]) -> Result<Value, String>> Host for Scripted<F> {
    fn me(&self) -> String {
        "tpl:system".into()
    }
    fn get(&self, _id: &str) -> Result<Value, String> {
        unimplemented!()
    }
    fn order(&self, _ops: &Value) -> Result<Value, String> {
        unimplemented!()
    }
    fn text(&self, _id: &str, _text_type: &str) -> Result<String, String> {
        unimplemented!()
    }
    fn blockers(&self, ids: &[String]) -> Result<Value, String> {
        self.asked.borrow_mut().push(ids.to_vec());
        (self.answer)(ids)
    }
}

fn scripted<F: Fn(&[String]) -> Result<Value, String>>(answer: F) -> Scripted<F> {
    Scripted {
        answer,
        asked: RefCell::new(vec![]),
    }
}

fn ids(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

fn blocker(object: &str, field: &str, target: &str) -> Value {
    json!({ "object": object, "type": "x:Holder", "field": field, "target": target })
}

fn answer(list: Vec<Value>, total: usize, hidden: bool) -> Value {
    json!({ "blockers": list, "total": total, "more_hidden": hidden })
}

fn kerr(id: &str) -> String {
    json!({ "error_id": id, "description": "", "params": {} }).to_string()
}

#[test]
fn a_batch_nothing_holds_is_asked_once() {
    let h = scripted(|_| Ok(answer(vec![], 0, false)));
    let s = split(&h, &ids(&["a", "b", "b", "c"]), &[]).unwrap();
    assert_eq!(s.free, ids(&["a", "b", "c"]));
    assert!(s.held.is_empty());
    assert_eq!(h.asked.borrow().len(), 1);
}

#[test]
fn a_blocker_named_leaves_its_target_out_and_the_rest_is_asked_again() {
    let h = scripted(|asked| {
        Ok(if asked.contains(&"b".to_string()) {
            answer(vec![blocker("x", "concerns", "b")], 1, false)
        } else {
            answer(vec![], 0, false)
        })
    });
    let s = split(&h, &ids(&["a", "b", "c"]), &[]).unwrap();
    assert_eq!(s.free, ids(&["a", "c"]));
    assert_eq!(
        s.held,
        vec![Held {
            id: "b".into(),
            reason: REFERENCED.into(),
            total: 1,
            hidden: false
        }]
    );
    assert_eq!(
        *h.asked.borrow(),
        vec![ids(&["a", "b", "c"]), ids(&["a", "c"])]
    );
}

#[test]
fn hidden_or_capped_blockers_are_asked_object_by_object() {
    for extra in [
        json!({ "more_hidden": true }),
        json!({ "total_capped": true }),
    ] {
        let h = scripted(|asked| {
            let mut a = answer(vec![], 0, false);
            if asked.contains(&"b".to_string()) {
                for (k, v) in extra.as_object().unwrap() {
                    a[k] = v.clone();
                }
                a["total"] = json!(0);
            }
            Ok(a)
        });
        let s = split(&h, &ids(&["a", "b", "c"]), &[]).unwrap();
        assert_eq!(s.free, ids(&["a", "c"]), "{extra}");
        assert_eq!(s.held.len(), 1);
        assert_eq!(s.held[0].id, "b");
        assert_eq!(s.held[0].reason, REFERENCED);
        assert!(s.held[0].hidden, "{extra}");
        assert_eq!(h.asked.borrow().len(), 4);
    }
}

#[test]
fn an_error_of_the_trial_leaves_only_its_object_out() {
    let h = scripted(|asked| {
        if asked.contains(&"c".to_string()) {
            Err(kerr("blockers.unavailable"))
        } else {
            Ok(answer(vec![], 0, false))
        }
    });
    let s = split(&h, &ids(&["a", "b", "c"]), &[]).unwrap();
    assert_eq!(s.free, ids(&["a", "b"]));
    assert_eq!(s.held.len(), 1);
    assert_eq!(s.held[0].reason, "blockers.unavailable");
    assert_eq!(s.held[0].report()["errorId"], "blockers.unavailable");
    // an answer that is no kernel error at all
    let h = scripted(|_| Err("broken".to_string()));
    let s = split(&h, &ids(&["a"]), &[]).unwrap();
    assert!(s.free.is_empty());
    assert_eq!(s.held[0].reason, crate::blocked::BLOCKERS_FAILED);
}

#[test]
fn an_answer_without_its_list_total_or_flag_clears_nothing() {
    for broken in [
        json!({ "total": 0, "more_hidden": false }),
        json!({ "blockers": [], "more_hidden": false }),
        json!({ "blockers": [], "total": 0 }),
        json!({ "blockers": {}, "total": 0, "more_hidden": false }),
        json!({ "blockers": [], "total": "0", "more_hidden": false }),
        json!(null),
    ] {
        let h = scripted(|_| Ok(broken.clone()));
        let s = split(&h, &ids(&["a", "b"]), &[]).unwrap();
        assert!(s.free.is_empty(), "{broken}");
        assert_eq!(s.held.len(), 2, "{broken}");
        assert!(
            s.held
                .iter()
                .all(|x| x.reason == crate::blocked::BLOCKERS_FAILED)
        );
    }
}

#[test]
fn an_error_of_the_whole_call_is_passed_on() {
    for id in [
        "order.retry",
        "rights.denied",
        "module.read_only",
        "tpl.no_call",
    ] {
        let h = scripted(|_| Err(kerr(id)));
        let e = split(&h, &ids(&["a"]), &[]).unwrap_err();
        assert_eq!(crate::error_id(&e).as_deref(), Some(id));
        let e = crate::blocked::together(&h, "a", &ids(&["a"]), &[]).unwrap_err();
        assert_eq!(crate::error_id(&e).as_deref(), Some(id));
    }
    // an error id the module does not know holds only the object (fail closed)
    for id in ["object.office_session", "host.active", "room.root_fixed"] {
        let h = scripted(|_| Err(kerr(id)));
        let s = split(&h, &ids(&["a", "b"]), &[]).unwrap();
        assert!(s.free.is_empty(), "{s:?}");
        assert!(s.held.iter().all(|x| x.reason == id), "{s:?}");
        let held = crate::blocked::together(&h, "a", &ids(&["a"]), &[]).unwrap();
        assert_eq!(held.map(|x| x.reason).as_deref(), Some(id));
    }
    // a single delete: an error of the object (here `lock.held`) without the kernel's parameters
    let h = scripted(|_| {
        Err(json!({ "error_id": "lock.held", "description": "", "params": { "holders": ["secret"] } })
            .to_string())
    });
    let e: Value =
        serde_json::from_str(&crate::blocked::check_one(&h, "run", "a", &[]).unwrap_err()).unwrap();
    assert_eq!(e["error_id"], "tpl.not_deletable");
    assert_eq!(e["status"], 409);
    assert_eq!(e["params"]["cause"], "lock.held");
    assert!(!e.to_string().contains("secret"), "{e}");
}

#[test]
fn a_reference_the_order_releases_holds_nothing_back_one_at_a_part_does() {
    let h = scripted(|asked| {
        let mut list = vec![blocker("run", "renderedDocuments", "a")];
        if asked.contains(&"b".to_string()) {
            // the target is a part deleted with `b`, not `b` itself
            list.push(blocker("y", "concerns", "part-of-b"));
        }
        let n = list.len();
        Ok(answer(list, n, false))
    });
    let released = vec![(
        "run".to_string(),
        "renderedDocuments".to_string(),
        "a".to_string(),
    )];
    let s = split(&h, &ids(&["a", "b"]), &released).unwrap();
    assert_eq!(s.free, ids(&["a"]));
    assert_eq!(s.held.len(), 1);
    assert_eq!(s.held[0].id, "b");
    assert_eq!(s.held[0].reason, REFERENCED);
}

/// `discard` over three waiting documents: a link of someone else holds one, the trial of the
/// kernel refuses another; the third goes, and the answer names neither the referencing object
/// nor anything of it.
#[test]
fn discard_leaves_out_what_live_references_hold() {
    let s = world(&Catalog::load());
    let w = &s.w;
    let a = ask(&s, "N", &s.doc);
    let b = ask(&s, "N", &s.doc);
    let c = ask(&s, "N", &s.doc);
    w.link(&s.doc2, "dms:Document.concerns", &b);
    w.fail_blockers(&c, Some("blockers.unavailable"));
    let r = ok(w.call(STEWARD, "discard", json!({ "documents": [a, b, c] })));
    assert_eq!(r["discarded"], json!([a]), "{r}");
    let refused = r["refused"].as_array().unwrap();
    assert_eq!(refused.len(), 2, "{r}");
    let of = |d: &str| refused.iter().find(|x| x["document"] == d).unwrap().clone();
    assert_eq!(of(&b)["errorId"], "tpl.referenced");
    assert_eq!(of(&b)["references"], 1);
    assert_eq!(of(&c)["errorId"], "blockers.unavailable");
    assert!(!r.to_string().contains(&s.doc2), "{r}");
    assert!(w.obj(&a).is_none());
    assert!(w.obj(&b).is_some() && w.obj(&c).is_some());
    // once the link is gone (and the kernel answers), both go
    ok(w.order_as(
        GUARD,
        json!([{ "op": "unlink", "id": s.doc2, "end": "concerns",
            "reference": "dms:Document.concerns", "target": b }]),
    ));
    w.fail_blockers(&c, None);
    let r = ok(w.call(STEWARD, "discard", json!({ "documents": [b, c] })));
    assert_eq!(r["discarded"], json!([b, c]), "{r}");
}

/// `discard`: a held lock leaves only its document out (without the lock's holders), order.retry
/// fails the whole call.
#[test]
fn discard_leaves_out_a_locked_document_and_passes_order_retry_on() {
    let s = world(&Catalog::load());
    let w = &s.w;
    let a = ask(&s, "N", &s.doc);
    let b = ask(&s, "N", &s.doc);
    w.fail_blockers(&b, Some("lock.held"));
    let r = ok(w.call(STEWARD, "discard", json!({ "documents": [a, b] })));
    assert_eq!(r["discarded"], json!([a]), "{r}");
    assert_eq!(r["refused"][0]["errorId"], "lock.held", "{r}");
    w.fail_blockers(&b, Some("order.retry"));
    let e = err(w.call(STEWARD, "discard", json!({ "document": b })));
    assert_eq!(eid(&e), "order.retry", "{e}");
    assert!(w.obj(&b).is_some());
}

/// The module's own link of a run of 0.4 to a waiting document ends in the order that deletes
/// it: it does not hold the document back, and the delete is not refused at the end.
#[test]
fn discard_releases_the_links_of_the_module_to_the_document() {
    let s = world(&Catalog::load());
    let w = &s.w;
    let d = ask(&s, "N", &s.doc);
    let run = w.object(
        &[(crate::RUN, json!({ "filter": "@x:all", "total": 1 }))],
        &[&w.room("tpl")],
    );
    w.link(&run, "tpl:Run.renderedDocuments", &d);
    let r = ok(w.call(STEWARD, "discard", json!({ "document": d })));
    assert_eq!(r["discarded"], json!([d]), "{r}");
    assert!(w.obj(&d).is_none());
    assert!(!w.obj(&run).unwrap().ends("renderedDocuments").contains(&d));
}

/// Without `blockers` the kernel refuses the whole operation at its end: what the module would
/// meet if it did not ask.
#[test]
fn a_delete_a_live_reference_holds_fails_the_whole_order_at_its_end() {
    let s = world(&Catalog::load());
    let w = &s.w;
    let d = ask(&s, "N", &s.doc);
    w.link(&s.doc2, "dms:Document.concerns", &d);
    let e = err(w.order_as(GUARD, json!([{ "op": "delete", "id": d }])));
    assert_eq!(eid(&e), "object.referenced", "{e}");
    assert_eq!(e["params"]["blockers"][0]["object"], json!(s.doc2));
    assert_eq!(e["params"]["blockers"][0]["target"], json!(d));
    assert!(w.obj(&d).is_some());
    // the referencing object deleted in the same order: nothing stands in the way
    ok(w.order_as(
        GUARD,
        json!([{ "op": "delete", "id": d }, { "op": "delete", "id": s.doc2 }]),
    ));
    assert!(w.obj(&d).is_none());
}

/// `discardDraft` of a draft someone else's link points at: `tpl.referenced`, nothing written.
#[test]
fn discard_draft_refuses_while_a_live_reference_holds_the_draft() {
    let s = world(&Catalog::load());
    let w = &s.w;
    let t = ok(w.call(
        AUTHOR,
        "draft",
        json!({ "template": s.t, "engine": "typst", "output": "pdf" }),
    ));
    let d = t["edition"].as_str().unwrap().to_string();
    w.link(&s.doc2, "dms:Document.concerns", &d);
    let before = w.obj(&d).unwrap().version;
    let e = err(w.call(AUTHOR, "discardDraft", json!({ "template": s.t })));
    assert_eq!(eid(&e), "tpl.referenced", "{e}");
    assert_eq!(e["status"], 409);
    assert_eq!(e["params"]["references"], 1);
    assert!(!e.to_string().contains(&s.doc2), "{e}");
    assert_eq!(w.obj(&d).unwrap().version, before);
    ok(w.order_as(
        GUARD,
        json!([{ "op": "unlink", "id": s.doc2, "end": "concerns",
            "reference": "dms:Document.concerns", "target": d }]),
    ));
    ok(w.call(AUTHOR, "discardDraft", json!({ "template": s.t })));
    assert!(w.obj(&d).is_none());
}

/// `discardDraft` asks for the draft and its assets together: a live reference of someone else to
/// an asset refuses the call before anything is written, not the kernel at its end.
#[test]
fn discard_draft_refuses_while_a_live_reference_holds_an_asset() {
    let s = world(&Catalog::load());
    let w = &s.w;
    let t = ok(w.call(
        AUTHOR,
        "draft",
        json!({ "template": s.t, "engine": "typst", "output": "pdf" }),
    ));
    let d = t["edition"].as_str().unwrap().to_string();
    let view = w.handle(GUARD).get(&d).unwrap();
    let assets = crate::view::refs(&view, "assets");
    assert!(!assets.is_empty(), "the draft has its copied assets");
    w.link(&s.doc2, "dms:Document.concerns", &assets[0]);
    let asked_before = w.blockers_asked().len();
    let e = err(w.call(AUTHOR, "discardDraft", json!({ "template": s.t })));
    assert_eq!(eid(&e), "tpl.referenced", "{e}");
    assert_eq!(e["params"]["edition"], json!(d));
    assert_eq!(e["params"]["references"], 1, "{e}");
    // one question, naming the draft and every asset
    let asked = w.blockers_asked();
    assert_eq!(asked.len(), asked_before + 1, "{asked:?}");
    let q = asked.last().unwrap();
    assert_eq!(q[0], d);
    assert!(assets.iter().all(|a| q.contains(a)), "{q:?}");
    assert!(!e.to_string().contains(&s.doc2), "{e}");
    assert!(w.obj(&d).is_some() && w.obj(&assets[0]).is_some());
}

#[test]
fn check_one_passes_errors_of_the_whole_call_on_unchanged() {
    for id in ["rights.denied", "module.read_only", "order.retry"] {
        let h = scripted(|_| {
            Err(json!({ "error_id": id, "description": "d", "params": { "x": 1 } }).to_string())
        });
        let e = crate::blocked::check_one(&h, "run", "a", &[]).unwrap_err();
        let v: Value = serde_json::from_str(&e).unwrap();
        assert_eq!(v["error_id"], id);
        assert_eq!(v["params"]["x"], 1, "{v}");
    }
    // an unknown error id of the trial: `tpl.not_deletable` with the id alone as its cause
    let h = scripted(|_| {
        Err(
            json!({ "error_id": "object.office_session", "description": "d",
            "params": { "session": "secret" } })
            .to_string(),
        )
    });
    let e = crate::blocked::check_one(&h, "run", "a", &[]).unwrap_err();
    let v: Value = serde_json::from_str(&e).unwrap();
    assert_eq!(v["error_id"], "tpl.not_deletable");
    assert_eq!(v["params"]["cause"], "object.office_session");
    assert!(!e.contains("secret"), "{e}");
}
