//! Explicit transactions of module code and the kernel's `fail` from module code, against the
//! test host: the host's model checked against what the kernel documents (pending state, errors
//! that leave the open order alone, locks, dry runs, the count of objects, failures that stay
//! counted).

use serde_json::{Value, json};

use super::catalog::Catalog;
use super::rooms::{Setup, err, ok, setup};
use super::spec::{self, DRONE, MESSAGE};
use super::world::{SYSTEM, World};
use crate::view::attr;
use crate::{DOCUMENT, Host, LINK_CONCERNS, RENDERING};

fn eid(e: &Value) -> &str {
    e["error_id"].as_str().unwrap_or("")
}

fn title(w: &World, id: &str) -> Value {
    w.obj(id).unwrap().parts[DOCUMENT]["title"].clone()
}

fn doc(s: &Setup, title: &str) -> String {
    s.w.object(&[(DOCUMENT, json!({ "title": title }))], &[&s.docs])
}

fn retitle(id: &str, title: &str) -> Value {
    json!({ "op": "update", "id": id, "types": { DOCUMENT: { "title": title } } })
}

fn in_tx(tx: &str, ops: Value) -> Value {
    json!({ "ops": ops, "transaction": tx })
}

fn begin(h: &dyn Host) -> String {
    ok(h.begin_transaction(&json!({})))["id"]
        .as_str()
        .unwrap()
        .to_string()
}

/// The answer as `Result<Value, String>` from inside an operation.
fn op<T>(w: &World, f: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    w.operation_as(SYSTEM, f)
}

fn boom() -> String {
    json!({ "error_id": "test.boom", "description": "the operation fails", "params": {} })
        .to_string()
}

#[test]
fn what_a_transaction_writes_stays_pending_until_its_end() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let d = doc(&s, "a");
    let h = w.handle(SYSTEM);
    let tx = op(w, || {
        let tx = begin(&h);
        h.order(&in_tx(&tx, json!([retitle(&d, "b")])))?;
        // neither the open order nor a reader sees it
        let v = h.get(&d)?;
        assert_eq!(attr(&v, DOCUMENT, "title"), Some("a"), "{v}");
        let found = h.query(DOCUMENT, &json!({ "where": "title = 'b'" }))?;
        assert!(found["items"].as_array().unwrap().is_empty(), "{found}");
        Ok(tx)
    })
    .unwrap();
    assert_eq!(title(w, &d), "a");
    assert_eq!(
        w.tx_pending(&tx, &d).unwrap().unwrap().parts[DOCUMENT]["title"],
        "b"
    );
    let t = w.tx_info(&tx).unwrap();
    assert_eq!(
        (t["state"].clone(), t["objects"].clone()),
        (json!("open"), json!(1))
    );
    // another account does not reach it
    let e = err(w.handle("N").end_transaction(&tx, &json!({})));
    assert_eq!(eid(&e), "tx.not_found");
    let t = ok(op(w, || h.end_transaction(&tx, &json!({}))));
    assert_eq!(t["state"], "committed");
    assert_eq!(title(w, &d), "b");
    // ended: no further request
    let e = err(op(w, || h.order(&in_tx(&tx, json!([retitle(&d, "c")])))));
    assert_eq!(eid(&e), "tx.not_open");
}

#[test]
fn an_error_of_a_request_does_not_abort_the_open_order() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let a = doc(&s, "a");
    let h = w.handle(SYSTEM);
    let tx = op(w, || {
        h.order(&json!({ "ops": [retitle(&a, "written")] }))?;
        let tx = begin(&h);
        let e = h
            .order(&in_tx(&tx, json!([retitle("no-such-object", "x")])))
            .unwrap_err();
        assert_eq!(eid(&serde_json::from_str(&e).unwrap()), "object.not_found");
        Ok(tx)
    })
    .unwrap();
    assert_eq!(title(w, &a), "written", "the open order went on");
    let t = w.tx_info(&tx).unwrap();
    assert_eq!(t["state"], "aborted");
    assert_eq!(t["cause"], "rejected");
    assert_eq!(t["error"]["error_id"], "object.not_found");
    // the operation fails afterwards: the transaction calls stay, the open order goes
    let b = doc(&s, "b");
    let tx2 = std::cell::RefCell::new(String::new());
    let e = op(w, || {
        h.order(&json!({ "ops": [retitle(&b, "lost")] }))?;
        let t = begin(&h);
        h.order(&in_tx(&t, json!([retitle(&a, "pending")])))?;
        *tx2.borrow_mut() = t;
        Err::<(), String>(boom())
    });
    assert!(e.is_err());
    assert_eq!(title(w, &b), "b");
    let tx2 = tx2.into_inner();
    assert_eq!(w.tx_info(&tx2).unwrap()["state"], "open");
    ok(op(w, || h.end_transaction(&tx2, &json!({}))));
    assert_eq!(title(w, &a), "pending");
}

#[test]
fn a_temporary_conflict_leaves_the_transaction_open() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let x = doc(&s, "x");
    let h = w.handle(SYSTEM);
    let (t1, t2) = ok(op(w, || {
        let t1 = begin(&h);
        let t2 = begin(&h);
        h.order(&in_tx(&t1, json!([retitle(&x, "one")])))?;
        let e = h
            .order(&in_tx(&t2, json!([retitle(&x, "two")])))
            .unwrap_err();
        assert_eq!(eid(&serde_json::from_str(&e).unwrap()), "lock.held");
        Ok(json!([t1, t2]))
    }))
    .as_array()
    .map(|a| {
        (
            a[0].as_str().unwrap().to_string(),
            a[1].as_str().unwrap().to_string(),
        )
    })
    .unwrap();
    assert_eq!(w.tx_info(&t2).unwrap()["state"], "open");
    assert_eq!(w.tx_info(&t1).unwrap()["state"], "open");
    // outside, even its owner does not write the object the transaction wrote
    let e = err(w.order_as(SYSTEM, json!([retitle(&x, "outside")])));
    assert_eq!(eid(&e), "lock.held");
    ok(op(w, || h.rollback_transaction(&t1)));
    assert_eq!(w.tx_info(&t1).unwrap()["state"], "rolledBack");
    ok(op(w, || h.order(&in_tx(&t2, json!([retitle(&x, "two")])))));
    ok(op(w, || h.end_transaction(&t2, &json!({}))));
    assert_eq!(title(w, &x), "two");
    ok(w.order_as(SYSTEM, json!([retitle(&x, "outside")])));
}

#[test]
fn a_request_on_an_object_the_open_order_wrote_is_refused() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let a = doc(&s, "a");
    let h = w.handle(SYSTEM);
    let tx = ok(op(w, || {
        let tx = begin(&h);
        h.order(&json!({ "ops": [retitle(&a, "open order")] }))?;
        let e = h
            .order(&in_tx(&tx, json!([retitle(&a, "tx")])))
            .unwrap_err();
        let e: Value = serde_json::from_str(&e).unwrap();
        assert_eq!(eid(&e), "tx.written_in_order");
        assert_eq!(e["params"]["id"], json!(a));
        // fail from module code there as well
        let e = h
            .fail(
                &a,
                &json!({ "type": RENDERING, "message": "x", "final": true }),
            )
            .unwrap_err();
        assert_eq!(
            eid(&serde_json::from_str(&e).unwrap()),
            "failure.written_in_order"
        );
        Ok(json!(tx))
    }));
    let tx = tx.as_str().unwrap();
    assert_eq!(w.tx_info(tx).unwrap()["state"], "open");
    assert_eq!(title(w, &a), "open order");
}

#[test]
fn a_dry_run_of_the_end_leaves_the_transaction_open() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let a = doc(&s, "a");
    let other = doc(&s, "other");
    let h = w.handle(SYSTEM);
    let tx = op(w, || {
        let tx = begin(&h);
        h.order(&in_tx(&tx, json!([retitle(&a, "b")])))?;
        Ok(tx)
    })
    .unwrap();
    let t = ok(op(w, || {
        h.end_transaction(&tx, &json!({ "dry_run": true }))
    }));
    assert_eq!(
        (t["state"].clone(), t["objects"].clone()),
        (json!("open"), json!(1))
    );
    assert_eq!(title(w, &a), "a");
    // a failing dry run only answers
    let v = w.obj(&other).unwrap().version;
    let e = err(op(w, || {
        h.end_transaction(
            &tx,
            &json!({ "dry_run": true, "expect": { other.clone(): v + 1 } }),
        )
    }));
    assert_eq!(eid(&e), "version.changed");
    assert_eq!(w.tx_info(&tx).unwrap()["state"], "open");
    // the real end with the same expectation aborts
    let e = err(op(w, || {
        h.end_transaction(&tx, &json!({ "expect": { other.clone(): v + 1 } }))
    }));
    assert_eq!(eid(&e), "version.changed");
    let t = w.tx_info(&tx).unwrap();
    assert_eq!(
        (t["state"].clone(), t["cause"].clone()),
        (json!("aborted"), json!("rejected"))
    );
    assert_eq!(title(w, &a), "a");
}

#[test]
fn objects_counts_distinct_objects_with_link_targets() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let target = doc(&s, "target");
    let h = w.handle(SYSTEM);
    let count = |tx: &str| w.tx_info(tx).unwrap()["objects"].as_u64().unwrap();
    let tx = op(w, || Ok(begin(&h))).unwrap();
    let new = |n: &str| {
        json!({ "op": "create", "ref": n, "room": s.docs,
            "types": { DOCUMENT: { "title": n } } })
    };
    let link = |from: &str| json!({ "op": "link", "reference": LINK_CONCERNS, "from": from, "to": target });
    // a new object and the target of its link
    ok(op(w, || {
        h.order(&in_tx(&tx, json!([new("n1"), link("n1")])))
    }));
    assert_eq!(count(&tx), 2);
    // writing the target, already counted: no more
    ok(op(w, || {
        h.order(&in_tx(&tx, json!([retitle(&target, "t2")])))
    }));
    assert_eq!(count(&tx), 2);
    // a dry run never counts
    ok(op(w, || {
        h.end_transaction(&tx, &json!({ "dry_run": true }))
    }));
    assert_eq!(count(&tx), 2);
    // one new object: one more
    let r = ok(op(w, || {
        h.order(&in_tx(&tx, json!([new("n2"), link("n2")])))
    }));
    assert_eq!(count(&tx), 3);
    let n2 = r["n2"].as_str().unwrap().to_string();
    assert!(w.obj(&n2).is_none(), "pending");
    // the target of a link holds a delete lock: nobody deletes it outside
    w.guardian("G");
    let e = err(w.order_as("G", json!([{ "op": "delete", "id": target }])));
    assert_eq!(eid(&e), "lock.held");
    ok(op(w, || h.end_transaction(&tx, &json!({}))));
    assert_eq!(w.obj(&n2).unwrap().ends("concerns"), vec![target.clone()]);
    // the listing, newest first
    let tx2 = op(w, || Ok(begin(&h))).unwrap();
    let l = ok(h.transactions(&json!({})));
    let ids: Vec<&str> = l["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, vec![tx2.as_str(), tx.as_str()]);
    let open = ok(h.transactions(&json!({ "state": "open" })));
    assert_eq!(open["items"].as_array().unwrap().len(), 1);
}

#[test]
fn begin_holds_to_its_limits_and_the_deadline_ends_it() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let a = doc(&s, "a");
    let h = w.handle(SYSTEM);
    let e = err(h.begin_transaction(&json!({ "ttl": 3601 })));
    assert_eq!(eid(&e), "tx.bad_ttl");
    assert_eq!(e["params"]["max"], 3600);
    let first = ok(h.begin_transaction(&json!({ "ttl": 60 })));
    for _ in 1..16 {
        ok(h.begin_transaction(&json!({})));
    }
    assert_eq!(eid(&err(h.begin_transaction(&json!({})))), "tx.too_many");
    // another account has its own limit
    assert!(w.handle("N").begin_transaction(&json!({})).is_ok());
    // past the deadline the next request aborts it
    let tx = first["id"].as_str().unwrap();
    w.advance_ms(61_000);
    let e = err(op(w, || h.order(&in_tx(tx, json!([retitle(&a, "late")])))));
    assert!(["tx.expired", "tx.not_open"].contains(&eid(&e)), "{e}");
    let t = w.tx_info(tx).unwrap();
    assert_eq!(
        (t["state"].clone(), t["cause"].clone()),
        (json!("aborted"), json!("expired"))
    );
    ok(h.begin_transaction(&json!({})));
}

#[test]
fn the_transaction_hooks_run_once_at_the_end() {
    let s = spec::world(&Catalog::load());
    let w = &s.w;
    let d = spec::ask(&s, "N", &s.doc);
    let h = w.handle(SYSTEM);
    let tx = op(w, || Ok(begin(&h))).unwrap();
    w.clear_calls();
    for t in ["one", "two"] {
        ok(op(w, || h.order(&in_tx(&tx, json!([retitle(&d, t)])))));
    }
    assert!(
        !w.transaction_hooks_run()
            .iter()
            .any(|x| x.starts_with("checkRendering")),
        "{:?}",
        w.transaction_hooks_run()
    );
    ok(op(w, || h.end_transaction(&tx, &json!({}))));
    let ran: Vec<String> = w
        .transaction_hooks_run()
        .into_iter()
        .filter(|x| x.starts_with("checkRendering"))
        .collect();
    assert_eq!(ran, vec!["checkRendering 1/1".to_string()]);
    assert_eq!(title(w, &d), "two");
}

#[test]
fn fail_from_module_code_stays_counted_and_one_lock_counts_once() {
    let s = spec::world(&Catalog::load());
    let w = &s.w;
    let d = spec::ask(&s, "N", &s.doc);
    let req = json!({ "type": RENDERING, "message": MESSAGE, "final": false });
    // the carrier holds write on the processing type; the operation fails afterwards
    let hs = w.handle(SYSTEM);
    let e = op(w, || {
        let r = hs.fail(&d, &req)?;
        assert_eq!(r["counted"], true);
        Err::<(), String>(boom())
    });
    assert!(e.is_err());
    assert_eq!(w.attempts(&d, RENDERING), 1, "it stays counted");
    // the drone, without write, under its own lock: one counted attempt
    w.advance_ms(3_600_000);
    let (lock, taken) = w.lock(DRONE, "tpl:toRender");
    assert!(taken.contains(&d));
    let hd = w.handle(DRONE);
    let r = ok(hd.fail(&d, &req));
    assert_eq!(
        (r["counted"].clone(), r["attempts"].clone()),
        (json!(true), json!(2))
    );
    let r = ok(hd.fail(&d, &req));
    assert_eq!(
        (r["counted"].clone(), r["attempts"].clone()),
        (json!(false), json!(2))
    );
    // the carrier meets the drone's lock
    let e = err(hs.fail(&d, &req));
    assert_eq!(eid(&e), "lock.held");
    w.unlock(&lock);
    let e = err(hd.fail(&d, &req));
    assert_eq!(eid(&e), "rights.denied");
}

#[test]
fn knobs_for_failures_of_the_calling_code() {
    let s = setup(&Catalog::load());
    let w = &s.w;
    let a = doc(&s, "a");
    let b = doc(&s, "b");
    let h = w.handle(SYSTEM);
    // the operation fails after its second call: begin and the request stay, the open order goes
    w.crash_after(2);
    let tx = std::cell::RefCell::new(String::new());
    let e = err(op(w, || {
        h.order(&json!({ "ops": [retitle(&b, "lost")] }))?;
        let t = begin(&h);
        h.order(&in_tx(&t, json!([retitle(&a, "kept")])))?;
        *tx.borrow_mut() = t;
        Ok(json!({}))
    }));
    assert_eq!(eid(&e), "module.trap");
    assert_eq!(title(w, &b), "b");
    let tx = tx.into_inner();
    assert_eq!(w.tx_info(&tx).unwrap()["objects"], 1);
    // the end runs into the deadline of the calling code
    w.end_runs_late("committed");
    let e = err(op(w, || h.end_transaction(&tx, &json!({}))));
    assert_eq!(eid(&e), "module.timeout");
    assert_eq!(w.tx_info(&tx).unwrap()["state"], "committed");
    assert_eq!(title(w, &a), "kept");
    // a broken lock aborts
    let t2 = op(w, || Ok(begin(&h))).unwrap();
    w.break_tx(&t2);
    let t = w.tx_info(&t2).unwrap();
    assert_eq!(
        (t["state"].clone(), t["cause"].clone()),
        (json!("aborted"), json!("broken"))
    );
    let t3 = op(w, || Ok(begin(&h))).unwrap();
    w.expire_tx(&t3);
    assert!(w.open_txs(SYSTEM).is_empty());
}
