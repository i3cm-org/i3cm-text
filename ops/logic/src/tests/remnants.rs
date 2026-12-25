//! Remnants of the stock of 0.4 at the operations of this version: the template hash of 0.4 on
//! editions, series brought over without an edition, proofs against the series' type, the
//! state of a made document, and the links of a run's mark.

use serde_json::{Value, json};

use super::catalog::Catalog;
use super::rooms::{err, ok};
use super::spec::{AUTHOR, world};
use super::world::SYSTEM;
use crate::{EDITION, GENERATED, LINK_EDITION_TEMPLATE, TEMPLATE};

fn eid(v: &Value) -> &str {
    v["error_id"].as_str().unwrap_or("")
}

/// A draft of the series made by the author, carrying a template hash of 0.4 as `upgradeStock`
/// would have left it.
fn draft_with_hash(s: &super::rooms::Setup) -> String {
    let w = &s.w;
    let r = ok(w.call(AUTHOR, "draft", json!({ "template": s.t })));
    let d = r["edition"].as_str().unwrap().to_string();
    w.set_attr(&d, EDITION, "legacyHash", json!("sha256:old"));
    d
}

#[test]
fn the_template_hash_of_0_4_goes_with_publish_and_no_author_keeps_or_sets_it() {
    let s = world(&Catalog::load());
    let w = &s.w;
    let d = draft_with_hash(&s);
    // an author's change keeps the hash only if it clears it in the same order
    let e = err(w.order_as(
        AUTHOR,
        json!([{ "op": "update", "id": d, "types": { EDITION: { "locale": "de-DE" } } }]),
    ));
    assert_eq!(eid(&e), "tpl.broken_template", "{e}");
    assert_eq!(e["params"]["reason"], "legacyHash");
    ok(w.order_as(
        AUTHOR,
        json!([{ "op": "update", "id": d,
            "types": { EDITION: { "locale": "de-DE", "legacyHash": null } } }]),
    ));
    // nor does an author set it
    let e = err(w.order_as(
        AUTHOR,
        json!([{ "op": "update", "id": d, "types": { EDITION: { "legacyHash": "sha256:x" } } }]),
    ));
    assert_eq!(e["params"]["reason"], "legacyHash");
    // publish clears it
    w.set_attr(&d, EDITION, "legacyHash", json!("sha256:old"));
    ok(w.call(AUTHOR, "publish", json!({ "template": s.t })));
    let o = w.obj(&d).unwrap();
    assert!(o.frozen);
    assert!(
        o.parts[EDITION]
            .get("legacyHash")
            .is_none_or(Value::is_null)
    );
}

#[test]
fn a_series_of_0_4_stays_brought_over_after_its_draft_is_discarded() {
    let s = world(&Catalog::load());
    let w = &s.w;
    let tpl = w.room("tpl");
    let t = w.object(
        &[(
            TEMPLATE,
            json!({ "name": "Old", "kind": "letter", "status": "draft" }),
        )],
        &[&tpl],
    );
    let e = w.object(
        &[(EDITION, json!({ "engine": "typst", "output": "pdf" }))],
        &[&tpl],
    );
    w.link(&e, LINK_EDITION_TEMPLATE, &t);
    let sys = w.handle(SYSTEM);
    assert!(crate::series::converted(
        &crate::Host::get(&sys, &t).unwrap()
    ));
    ok(w.call(AUTHOR, "discardDraft", json!({ "template": t })));
    assert!(w.obj(&e).is_none());
    let v = crate::Host::get(&sys, &t).unwrap();
    assert!(crate::series::converted(&v), "{v}");
    assert!(
        w.obj(&t).unwrap().parts[TEMPLATE]
            .get("status")
            .is_none_or(Value::is_null)
    );
}

#[test]
fn a_proof_takes_only_an_object_of_the_series_type_and_names_the_findings() {
    let s = world(&Catalog::load());
    let w = &s.w;
    ok(w.call(AUTHOR, "draft", json!({ "template": s.t })));
    w.assign(AUTHOR, "dms:clerk", None);
    w.assign(AUTHOR, "tpl:issuer", Some(super::world::ROOT));
    w.assign(AUTHOR, "tpl:user", Some(&w.room("tpl")));
    let r = ok(w.call(
        AUTHOR,
        "proof",
        json!({ "template": s.t, "room": s.docs, "object": s.doc }),
    ));
    assert!(r["findings"].is_array(), "{r}");
    w.set_attr(&s.t, TEMPLATE, "forType", json!("fibu:Invoice"));
    let before = w.snapshot_ids();
    let e = err(w.call(
        AUTHOR,
        "proof",
        json!({ "template": s.t, "room": s.docs, "object": s.doc }),
    ));
    assert_eq!(eid(&e), "tpl.wrong_type");
    assert_eq!(w.snapshot_ids(), before);
}

#[test]
fn state_finds_the_edition_of_a_made_document_only_in_its_own_series() {
    let s = world(&Catalog::load());
    let w = &s.w;
    w.set_attr(&s.e, EDITION, "legacyHash", json!("sha256:h"));
    let tpl = w.room("tpl");
    let other = w.object(
        &[(TEMPLATE, json!({ "name": "Other", "kind": "letter" }))],
        &[&tpl],
    );
    let made = |series: &str| {
        let d = w.object(
            &[
                (crate::DOCUMENT, json!({ "title": "Made" })),
                (
                    GENERATED,
                    json!({ "templateHash": "sha256:h", "engine": "typst" }),
                ),
            ],
            &[&s.docs],
        );
        w.link(&d, "tpl:Generated.template", series);
        d
    };
    let foreign = made(&other);
    let r = ok(w.call("W", "state", json!({ "document": foreign })));
    assert!(r.get("edition").is_none(), "{r}");
    let own = made(&s.t);
    let r = ok(w.call("W", "state", json!({ "document": own })));
    assert_eq!(r["edition"], json!(s.e));
}

#[test]
fn a_person_asks_for_a_document_from_an_edition_that_keeps_its_hash_of_0_4() {
    let s = world(&Catalog::load());
    let w = &s.w;
    // the published edition 1 of a series brought over keeps the hash of 0.4
    w.set_attr(&s.e, EDITION, "legacyHash", json!("sha256:h"));
    let d = super::spec::ask(&s, "N", &s.doc);
    assert_eq!(w.obj(&d).unwrap().ends("edition"), vec![s.e.clone()]);
}

#[test]
fn a_rejection_reported_to_the_kernel_names_only_an_error_id() {
    for (given, id) in [
        ("tpl.no_data", "tpl.no_data"),
        ("Customer Miller owes 1200", "tpl.rejected"),
        ("", "tpl.rejected"),
        (&"a".repeat(81), "tpl.rejected"),
    ] {
        let m = crate::parts::rejected_message(given);
        assert!(m.starts_with(&format!("{id}: ")), "{given} -> {m}");
    }
}
