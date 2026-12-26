//! Copies of editions by the kernel's `clone`: drafts, proofs and copies as a new series, what a
//! clone leaves out by the module's marks, and clones made past the module's operations.

use serde_json::{Value, json};

use super::catalog::Catalog;
use super::rooms::{asset_of, err, ok};
use super::spec::{AUTHOR, GUARD, eid, world};
use super::world::{ROOT, World};
use crate::{ASSET, DOCUMENT, EDITION, GENERATED, Host, RENDERING, RUN, TASK};

fn id(r: &Value, key: &str) -> String {
    r[key]
        .as_str()
        .unwrap_or_else(|| panic!("no {key} in {r}"))
        .to_string()
}

/// The assets of an edition as the guardian reads them.
fn assets(w: &World, edition: &str) -> Vec<String> {
    crate::view::refs(&w.handle(GUARD).get(edition).unwrap(), "assets")
}

#[test]
fn a_draft_is_a_clone_of_the_edition_in_force_with_its_assets() {
    let s = world(&Catalog::load());
    let w = &s.w;
    w.set_text(&s.e, crate::TEXT_DESCRIPTION, "# Letter");
    w.clear_calls();
    let d = id(
        &ok(w.call(AUTHOR, "draft", json!({ "template": s.t }))),
        "edition",
    );
    // one order of the caller, with the kernel's clone and no content ticket
    let calls = w.calls();
    assert!(
        calls
            .iter()
            .any(|l| l.starts_with(&format!("{AUTHOR} order")) && l.contains("clone")),
        "{calls:?}"
    );
    assert!(
        !calls.iter().any(|l| l.contains("content_ticket")),
        "{calls:?}"
    );
    let o = w.obj(&d).unwrap();
    assert_eq!(o.created_by, AUTHOR);
    assert!(!o.frozen);
    assert_eq!(o.ends("template"), vec![s.t.clone()]);
    assert_eq!(o.ends("clonedFrom"), vec![s.e.clone()]);
    assert!(
        o.parts[EDITION].get("number").is_none(),
        "left out of the clone"
    );
    assert_eq!(o.parts[EDITION]["engine"], "typst");
    assert_eq!(o.texts[crate::TEXT_DESCRIPTION], "# Letter");
    assert_eq!(o.content["sha256"], w.obj(&s.e).unwrap().content["sha256"]);
    let a = assets(w, &d);
    assert_eq!(a.len(), 1);
    assert_ne!(a[0], s.asset);
    let ao = w.obj(&a[0]).unwrap();
    assert_eq!(ao.whole.as_deref(), Some(d.as_str()));
    assert!(!ao.frozen);
    assert_eq!(ao.parts[ASSET]["name"], "logo.png");
    assert!(
        ao.ends("clonedFrom").is_empty(),
        "only the clone itself links its source"
    );
    // the source stays as it was
    assert_eq!(assets(w, &s.e), vec![s.asset.clone()]);
    assert!(w.obj(&s.e).unwrap().frozen);
}

#[test]
fn a_proof_is_a_frozen_clone_of_the_draft_and_a_copy_as_a_new_series_stands_alone() {
    let s = world(&Catalog::load());
    let w = &s.w;
    let d = id(
        &ok(w.call(AUTHOR, "draft", json!({ "template": s.t }))),
        "edition",
    );
    w.assign(AUTHOR, "dms:clerk", None);
    w.assign(AUTHOR, "tpl:issuer", Some(ROOT));
    w.assign(AUTHOR, "tpl:user", Some(&w.room("tpl")));
    let r = ok(w.call(
        AUTHOR,
        "proof",
        json!({ "template": s.t, "room": s.docs, "object": s.doc }),
    ));
    let p = id(&r, "edition");
    let o = w.obj(&p).unwrap();
    assert!(o.frozen);
    assert_eq!(o.parts[EDITION]["proof"], true);
    assert_eq!(o.ends("clonedFrom"), vec![d.clone()]);
    assert_eq!(o.ends("template"), vec![s.t.clone()]);
    let a = assets(w, &p);
    assert_eq!(a.len(), 1);
    assert!(w.obj(&a[0]).unwrap().frozen, "the assets freeze along");
    // the frozen proof does not hold the draft back
    ok(w.call(AUTHOR, "discardDraft", json!({ "template": s.t })));
    assert!(w.obj(&d).is_none());
    assert!(w.obj(&p).is_some());
    // a copy as a new series: linked to the new series only, not to its source
    let r = ok(w.call(
        AUTHOR,
        "cloneAsNew",
        json!({ "edition": s.e, "name": "Letter copy" }),
    ));
    let t2 = id(&r, "template");
    let e2 = id(&r, "edition");
    let o = w.obj(&e2).unwrap();
    assert_eq!(o.ends("template"), vec![t2]);
    assert!(o.ends("clonedFrom").is_empty(), "{:?}", o.refs);
    assert!(o.parts[EDITION].get("number").is_none());
    assert_eq!(assets(w, &e2).len(), 1);
}

/// A clone made past the module's operations is held to the rules of an edition by the hooks:
/// one draft per series, no number on a draft; the series and the module's own objects cannot
/// be cloned at all.
#[test]
fn a_clone_past_the_module_is_held_to_the_rules_of_an_edition() {
    let s = world(&Catalog::load());
    let w = &s.w;
    let tpl = w.room("tpl");
    let clone = |types: Value| {
        let mut op = json!({ "op": "clone", "id": s.e, "ref": "c", "room": tpl });
        if !types.is_null() {
            op["types"] = types;
        }
        w.order_as(
            AUTHOR,
            json!([op, { "op": "link", "reference": "tpl:Edition.template", "from": "c", "to": s.t }]),
        )
    };
    // a number given with the clone: a draft has none
    let e = err(clone(json!({ EDITION: { "number": 7 } })));
    assert_eq!(eid(&e), "tpl.broken_template", "{e}");
    // without the link to a series the clone has none (the module's mark leaves it out): the
    // kernel's check of the end state
    let e = err(w.order_as(
        AUTHOR,
        json!([{ "op": "clone", "id": s.e, "ref": "c", "room": tpl }]),
    ));
    assert_eq!(eid(&e), "value.required", "{e}");
    assert_eq!(e["params"]["attribute"], "template");
    // the kernel's link of a clone is made by a clone only
    let e = err(w.order_as(
        AUTHOR,
        json!([{ "op": "link", "reference": "base:clonedFrom", "from": s.e, "to": s.e }]),
    ));
    assert_eq!(eid(&e), "reference.kernel_managed");
    // a clone that is a draft as the module makes it is one
    let r = ok(clone(Value::Null));
    let c = id(&r, "c");
    assert_eq!(r["cloned"]["c"]["from"], json!(s.e));
    assert_eq!(r["cloned"]["c"]["parts"], 1);
    assert_eq!(
        ok(w.call(AUTHOR, "draft", json!({ "template": s.t })))["edition"],
        json!(c)
    );
    // a second one is a second draft
    let e = err(clone(Value::Null));
    assert_eq!(eid(&e), "tpl.draft_exists", "{e}");
    // the series and a run cannot be cloned, by nobody
    let e = err(w.order_as(
        GUARD,
        json!([{ "op": "clone", "id": s.t, "ref": "c", "room": tpl }]),
    ));
    assert_eq!(eid(&e), "object.no_clone");
    let run = w.object(&[(RUN, json!({}))], &[&s.docs]);
    let e = err(w.order_as(
        GUARD,
        json!([{ "op": "clone", "id": run, "ref": "c", "room": s.docs }]),
    ));
    assert_eq!(eid(&e), "object.no_clone");
    assert_eq!(e["params"]["type"], RUN);
}

/// A copy of a document leaves the module's facets out: the rendering still to be made and the
/// mark of a generated document belong to the original.
#[test]
fn a_clone_of_a_document_leaves_the_rendering_and_the_generated_mark_out() {
    let s = world(&Catalog::load());
    let w = &s.w;
    for facet in [RENDERING, GENERATED] {
        let d = w.object(
            &[(DOCUMENT, json!({ "title": "C" })), (facet, json!({}))],
            &[&s.docs],
        );
        let r = ok(w.order_as(
            GUARD,
            json!([{ "op": "clone", "id": d, "ref": "c", "room": s.docs }]),
        ));
        let c = w.obj(&id(&r, "c")).unwrap();
        assert!(c.carries(DOCUMENT));
        assert!(!c.carries(facet), "{facet}");
        assert_eq!(r["cloned"]["c"]["omitted"]["noClone"], json!([facet]));
    }
}

#[test]
fn a_clone_that_lacks_something_or_does_not_say_is_refused() {
    let copy = crate::edition::EditionCopy {
        ops: vec![],
        cloned: true,
        local: "c".into(),
        parts: 1,
    };
    let answer = |parts: u64, unreadable: u64, no_clone: Value, deleted: Value| {
        json!({ "c": "x", "cloned": { "c": { "from": "e", "parts": parts,
            "omitted": { "unreadable": unreadable, "deletedLinks": deleted, "noClone": no_clone } } } })
    };
    let reason = |r: Result<Value, String>| -> String {
        let e: Value = serde_json::from_str(&r.unwrap_err()).unwrap();
        assert_eq!(e["error_id"], "tpl.copy_incomplete", "{e}");
        e["params"]["reason"].as_str().unwrap().to_string()
    };
    assert_eq!(
        reason(copy.check(Ok(answer(1, 1, json!([]), json!([]))))),
        "unreadable"
    );
    assert_eq!(
        reason(copy.check(Ok(answer(2, 0, json!([]), json!([]))))),
        "parts"
    );
    assert_eq!(
        reason(copy.check(Ok(answer(0, 0, json!([]), json!([]))))),
        "parts"
    );
    assert_eq!(
        reason(copy.check(Ok(answer(1, 0, json!(["x:Facet"]), json!([]))))),
        "leftOut"
    );
    assert_eq!(
        reason(copy.check(Ok(answer(1, 0, json!([]), json!(["topic"]))))),
        "leftOut"
    );
    assert!(copy.check(Ok(answer(1, 0, json!([]), json!([])))).is_ok());
    let e = copy
        .check(Err(
            json!({ "error_id": "clone.too_many_parts", "params": { "max": 10000 } }).to_string(),
        ))
        .unwrap_err();
    assert_eq!(crate::error_id(&e).as_deref(), Some("tpl.too_many_assets"));
    // an answer that does not say what the clone took and left out: fail closed
    for broken in [
        json!({ "c": "x" }),
        json!({ "c": "x", "cloned": { "c": { "omitted": { "unreadable": 0 } } } }),
        json!({ "c": "x", "cloned": { "c": { "parts": 1, "omitted": { "unreadable": 0, "noClone": [] } } } }),
    ] {
        let e = copy.check(Ok(broken)).unwrap_err();
        assert_eq!(crate::error_id(&e).as_deref(), Some("tpl.order_result"));
    }
    // a copy part by part has no such answer
    let parts = crate::edition::EditionCopy {
        cloned: false,
        ..copy
    };
    assert!(parts.check(Ok(json!({ "c": "x" }))).is_ok());
}

/// Puts a done task with the module's role on `id`, as the tasks module keeps it.
fn task_on(w: &World, id: &str) {
    w.attach_raw(id, TASK);
    w.set_attr(id, TASK, "subject", json!("Review"));
    w.set_attr(id, TASK, "status", json!("done"));
    w.set_attr(id, TASK, "role", json!("tpl:steward"));
}

/// A clone would take a task on the edition or an asset along (and an author who cannot read it
/// would get an incomplete copy): such an edition is copied part by part, with the module's types
/// only, for an author who reads tasks and for one who does not.
#[test]
fn an_edition_with_a_task_is_copied_without_it() {
    for reads_tasks in [false, true] {
        for on_asset in [false, true] {
            let s = world(&Catalog::load());
            let w = &s.w;
            if reads_tasks {
                w.assign(AUTHOR, "tasks:worker", None);
            }
            task_on(w, if on_asset { &s.asset } else { &s.e });
            let case = format!("reads tasks {reads_tasks}, on the asset {on_asset}");
            let d = id(
                &ok(w.call(AUTHOR, "draft", json!({ "template": s.t }))),
                "edition",
            );
            let o = w.obj(&d).unwrap();
            assert_eq!(o.types, vec![EDITION.to_string()], "{case}");
            assert_eq!(o.ends("template"), vec![s.t.clone()], "{case}");
            assert_eq!(
                o.content["sha256"],
                w.obj(&s.e).unwrap().content["sha256"],
                "{case}"
            );
            let a = assets(w, &d);
            assert_eq!(a.len(), 1, "{case}");
            assert_eq!(
                w.obj(&a[0]).unwrap().types,
                vec![ASSET.to_string()],
                "{case}"
            );
            // cloneAsNew of the same edition
            let r = ok(w.call(
                AUTHOR,
                "cloneAsNew",
                json!({ "edition": s.e, "name": format!("Copy {reads_tasks} {on_asset}") }),
            ));
            let o = w.obj(&id(&r, "edition")).unwrap();
            assert_eq!(o.types, vec![EDITION.to_string()], "{case}");
            assert_eq!(assets(w, &id(&r, "edition")).len(), 1, "{case}");
            // a proof of a draft with a task: the frozen proof carries none
            task_on(w, &d);
            w.assign(AUTHOR, "dms:clerk", None);
            w.assign(AUTHOR, "tpl:issuer", Some(ROOT));
            w.assign(AUTHOR, "tpl:user", Some(&w.room("tpl")));
            let r = ok(w.call(
                AUTHOR,
                "proof",
                json!({ "template": s.t, "room": s.docs, "object": s.doc }),
            ));
            let p = w.obj(&id(&r, "edition")).unwrap();
            assert!(p.frozen, "{case}");
            assert!(!p.carries(TASK), "{case}");
        }
    }
}

/// `cloneAsNew` ends the copy's link to its source, which needs write on the copy: an account
/// that may create series and editions but not write them gets the kernel's refusal.
#[test]
fn clone_as_new_needs_write_on_the_copy() {
    let s = world(&Catalog::load());
    let w = &s.w;
    w.account("C");
    w.assign("C", "test:editionCreator", None);
    let before = w.snapshot_ids();
    let e = err(w.call("C", "cloneAsNew", json!({ "edition": s.e, "name": "Copy" })));
    assert_eq!(eid(&e), "rights.denied", "{e}");
    assert_eq!(w.snapshot_ids(), before, "nothing written");
}

/// A clone that would not be the whole edition is refused and writes nothing: a part the author
/// cannot read (a hidden asset), and a part the edition's list of assets does not name.
#[test]
fn a_copy_that_would_not_be_the_whole_edition_is_refused() {
    let s = world(&Catalog::load());
    let w = &s.w;
    let hidden = asset_of(w, &s.e, "font.otf");
    w.hide(&hidden);
    let before = w.snapshot_ids();
    let e = err(w.call(AUTHOR, "draft", json!({ "template": s.t })));
    assert_eq!(eid(&e), "tpl.copy_incomplete", "{e}");
    assert_eq!(e["params"]["reason"], "unreadable", "{e}");
    assert_eq!(e["params"]["unreadable"], 1);
    assert_eq!(w.snapshot_ids(), before);
    // a part of the edition outside its list of assets
    let s = world(&Catalog::load());
    let w = &s.w;
    let stray = w.object(&[(ASSET, json!({ "name": "stray.png" }))], &[]);
    w.set_whole(&stray, &s.e);
    let e = err(w.call(AUTHOR, "draft", json!({ "template": s.t })));
    assert_eq!(eid(&e), "tpl.copy_incomplete", "{e}");
    assert_eq!(e["params"]["reason"], "parts", "{e}");
    assert_eq!(e["params"]["expected"], 1);
}

/// Something written to the source between the module's read and its order (a type attached):
/// `proof` and `cloneAsNew` expect the source as it was read and fail with `version.changed`,
/// instead of cloning what came meanwhile onto the copy.
#[test]
fn proof_and_clone_as_new_expect_the_source_as_it_was_read() {
    let s = world(&Catalog::load());
    let w = &s.w;
    let d = id(
        &ok(w.call(AUTHOR, "draft", json!({ "template": s.t }))),
        "edition",
    );
    w.assign(AUTHOR, "dms:clerk", None);
    w.assign(AUTHOR, "tpl:issuer", Some(ROOT));
    w.assign(AUTHOR, "tpl:user", Some(&w.room("tpl")));
    w.unsettled(&d);
    let before = w.snapshot_ids();
    let e = err(w.call(
        AUTHOR,
        "proof",
        json!({ "template": s.t, "room": s.docs, "object": s.doc }),
    ));
    assert_eq!(eid(&e), "version.changed", "{e}");
    let e = err(w.call(
        AUTHOR,
        "cloneAsNew",
        json!({ "edition": d, "name": "Copy" }),
    ));
    assert_eq!(eid(&e), "version.changed", "{e}");
    assert_eq!(w.snapshot_ids(), before);
}
