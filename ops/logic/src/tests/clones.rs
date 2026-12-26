//! Copies of editions by the kernel's `clone`: drafts, proofs and copies as a new series, what a
//! clone leaves out by the module's marks, and clones made past the module's operations.

use serde_json::{Value, json};

use super::catalog::Catalog;
use super::rooms::{err, ok};
use super::spec::{AUTHOR, GUARD, eid, world};
use super::world::{ROOT, World};
use crate::{ASSET, DOCUMENT, EDITION, GENERATED, Host, RENDERING, RUN};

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
    // without the link to a series the clone has none (the module's mark leaves it out)
    let e = err(w.order_as(
        AUTHOR,
        json!([{ "op": "clone", "id": s.e, "ref": "c", "room": tpl }]),
    ));
    assert_eq!(eid(&e), "tpl.broken_template", "{e}");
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
fn a_copy_that_lacks_a_part_is_refused() {
    let answer = json!({ "c": "x", "cloned": { "c": { "from": "e", "parts": 0,
        "omitted": { "unreadable": 1, "deletedLinks": [], "noClone": [] } } } });
    let e = crate::edition::check_copy(Ok(answer), "c").unwrap_err();
    assert_eq!(crate::error_id(&e).as_deref(), Some("tpl.copy_incomplete"));
    let e = crate::edition::check_copy(
        Err(json!({ "error_id": "clone.too_many_parts", "params": { "max": 10000 } }).to_string()),
        "c",
    )
    .unwrap_err();
    assert_eq!(crate::error_id(&e).as_deref(), Some("tpl.too_many_assets"));
    let ok = json!({ "c": "x", "cloned": { "c": { "omitted": { "unreadable": 0 } } } });
    assert!(crate::edition::check_copy(Ok(ok), "c").is_ok());
}
