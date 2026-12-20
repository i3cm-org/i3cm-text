//! What callers ask about documents made from templates, and how a failed one ends:
//!
//! * `state {document} -> {state, attempts?, errorId?, requestedAt?, template?, frozen}`: for
//!   whoever reads the document (the part `dms:Document`), without data or error text;
//! * `runState {run, after?} -> {total, open, failed, done, released, gone?, next}`: the progress
//!   of a run, for whoever reads the run, counted over at most 500 documents per call;
//! * `retry {document? | documents?} -> {retried, refused}`: a failed document again with its data
//!   and the template as it is now, for the role `tpl:steward`;
//! * `discard {document? | documents?} -> {discarded, released, refused}`: deletes documents
//!   still waiting or failed, for the role `tpl:steward` or whoever asked for them; a document
//!   someone put a file into stays, without the module's parts (`released`).
//!
//! The carrier reads; the callers often read only one part of the document. `retry` and
//! `discard` check every document first and write after that: the kernel has no savepoints, so
//! `refused` names only what a check refused, and an error of the kernel fails the whole call.

use serde_json::{Value, json};

use crate::parts::{detach_markers, detach_rendering, end_text, release_task, steward_task};
use crate::request::usable_template;
use crate::view::{attr, attr_i64, carries, frozen, has_content, has_text, part, refs, version};
use crate::{
    DOCUMENT, GENERATED, Host, MAX_OBJECTS, RENDERING, RESOLVE, RUN, TEXT_DATA, TEXT_ERROR, error,
    error_id, id_list, opt_str, required,
};

/// Documents of a run counted in one call of `runState`.
pub const RUN_STATE_PAGE: u32 = 500;

fn no_document(id: &str) -> String {
    error(
        "tpl.not_found",
        "no such document",
        json!({ "document": id, "hint": "give the id of a document you may read" }),
    )
}

pub fn state(caller: &dyn Host, system: &dyn Host, params: &Value) -> Result<Value, String> {
    let id = required(params, "document", "give the id of the document")?;
    // reading the object is not enough: whoever reads only a task on it learns nothing here
    if !caller.may(id, &format!("read@{DOCUMENT}")).unwrap_or(false) {
        return Err(no_document(id));
    }
    let view = system.get(id).map_err(|_| no_document(id))?;
    let mut out = if part(&view, RENDERING).is_some() {
        let mut o = json!({
            "state": attr(&view, RENDERING, "state").unwrap_or("open"),
            "attempts": attr_i64(&view, RENDERING, "attempts").unwrap_or(0),
            "requestedAt": attr(&view, RENDERING, "requestedAt"),
        });
        if let Some(e) = attr(&view, RENDERING, "errorId") {
            o["errorId"] = json!(e);
        }
        o
    } else if part(&view, GENERATED).is_some() {
        json!({ "state": "done" })
    } else {
        json!({ "state": "none" })
    };
    if let Some(t) = refs(&view, "template").into_iter().next()
        && out["state"] != "none"
    {
        out["template"] = json!(t);
    }
    out["frozen"] = json!(frozen(&view));
    Ok(out)
}

/// The documents of `retry` and `discard`: `document` and `documents`, at most 50.
fn documents(params: &Value) -> Result<Vec<String>, String> {
    let mut ids = id_list(
        params,
        "documents",
        MAX_OBJECTS,
        "give at most 50 documents per call",
    )?;
    if let Some(one) = opt_str(params, "document")?
        && !ids.iter().any(|i| i == one)
    {
        ids.insert(0, one.to_string());
    }
    if ids.len() > MAX_OBJECTS {
        return Err(error(
            "tpl.too_many_objects",
            "too many documents for one call",
            json!({ "max": MAX_OBJECTS, "hint": "give at most 50 documents per call" }),
        ));
    }
    if ids.is_empty() {
        return Err(crate::bad_param(
            "documents",
            "no document given",
            "give document or documents",
        ));
    }
    Ok(ids)
}

/// The checks `retry` and `discard` share. `Ok(view)`: the carrier's view; `Err(error id)`:
/// refused. An error of `may` (an id the kernel cannot read as one) counts as no right.
fn common(
    caller: &dyn Host,
    system: &dyn Host,
    id: &str,
    discarding: bool,
) -> Result<Result<Value, &'static str>, String> {
    // false as soon as the document carries no `tpl:Rendering`
    let steward = caller
        .may(id, &format!("create@{RESOLVE}"))
        .unwrap_or(false);
    let view = match system.get(id) {
        Ok(v) => v,
        Err(_) => return Ok(Err("tpl.not_found")),
    };
    let rendering = part(&view, RENDERING).is_some();
    let requester = discarding
        && rendering
        && refs(&view, "requestedBy").first() == Some(&caller.me())
        && caller.may(id, &format!("read@{DOCUMENT}")).unwrap_or(false);
    if !rendering || !(steward || requester) {
        return Ok(Err("tpl.not_found"));
    }
    if frozen(&view) {
        return Ok(Err("tpl.document_frozen"));
    }
    // a file someone put in ends the rendering: `discard` takes the module's parts off
    if has_content(&view) && !discarding {
        return Ok(Err("tpl.content_present"));
    }
    Ok(Ok(view))
}

pub fn retry(caller: &dyn Host, system: &dyn Host, params: &Value) -> Result<Value, String> {
    let ids = documents(params)?;
    let mut refused = vec![];
    let mut orders = vec![];
    for id in &ids {
        let view = match common(caller, system, id, false)? {
            Ok(v) => v,
            Err(e) => {
                refused.push(json!({ "document": id, "errorId": e }));
                continue;
            }
        };
        if attr(&view, RENDERING, "state") != Some("failed") {
            refused.push(json!({ "document": id, "errorId": "tpl.rendering_open" }));
            continue;
        }
        if !has_text(&view, TEXT_DATA) {
            refused.push(json!({ "document": id, "errorId": "tpl.no_data" }));
            continue;
        }
        // the template as it is now, checked as the carrier (a draft does not pass)
        let template = match refs(&view, "template").into_iter().next() {
            Some(t) => usable_template(system, system, &t),
            None => Err(error("tpl.not_found", "no template", json!({}))),
        };
        let template = match template {
            Ok(t) => t,
            Err(e) => {
                refused.push(json!({ "document": id, "errorId": error_id(&e) }));
                continue;
            }
        };
        let mut ops = vec![json!({ "op": "update", "id": id, "types": { RENDERING: {
            "state": "open", "attempts": 0, "errorId": null,
            "templateHash": template.hash, "worker": template.worker } } })];
        ops.extend(end_text(&view, id, TEXT_ERROR));
        ops.extend(detach_markers(&view, id));
        if steward_task(&view) {
            ops.extend(release_task(&view, id));
        }
        orders.push((id.clone(), ops, version(&view)));
    }
    let mut retried = vec![];
    for (id, ops, v) in orders {
        system.order(&json!({ "ops": ops, "expectVersions": { id.as_str(): v } }))?;
        retried.push(id);
    }
    Ok(json!({ "retried": retried, "refused": refused }))
}

pub fn discard(caller: &dyn Host, system: &dyn Host, params: &Value) -> Result<Value, String> {
    let ids = documents(params)?;
    let mut refused = vec![];
    let mut doomed = vec![];
    let mut kept = vec![];
    for id in &ids {
        let view = match common(caller, system, id, true)? {
            Ok(v) => v,
            Err(e) => {
                refused.push(json!({ "document": id, "errorId": e }));
                continue;
            }
        };
        // Someone put a file into it: the document is theirs now. The module takes off only its
        // own parts (`tpl:Rendering` with its texts, links and markers, and its own task).
        if has_content(&view) {
            let mut ops = detach_rendering(&view, id);
            if steward_task(&view) {
                ops.extend(release_task(&view, id));
            }
            kept.push((id.clone(), ops, version(&view)));
            continue;
        }
        // the carrier deletes only what it may delete with all its types
        // an error of the kernel here is no refusal: it fails the call
        if !system.may(id, "delete")? {
            refused.push(json!({ "document": id, "errorId": "tpl.foreign_type" }));
            continue;
        }
        doomed.push((id.clone(), version(&view)));
    }
    let mut discarded = vec![];
    for (id, v) in doomed {
        system.order(
            &json!({ "ops": [{ "op": "delete", "id": id }], "expectVersions": { id.as_str(): v } }),
        )?;
        discarded.push(id);
    }
    let mut released = vec![];
    for (id, ops, v) in kept {
        system.order(&json!({ "ops": ops, "expectVersions": { id.as_str(): v } }))?;
        released.push(id);
    }
    Ok(json!({ "discarded": discarded, "released": released, "refused": refused }))
}

pub fn run_state(caller: &dyn Host, system: &dyn Host, params: &Value) -> Result<Value, String> {
    let run = required(params, "run", "give the id of the run")?;
    let not_found = || {
        error(
            "tpl.not_found",
            "no such run",
            json!({ "run": run, "hint": "give the id of a run you may read" }),
        )
    };
    let view = caller.get(run).map_err(|_| not_found())?;
    if part(&view, RUN).is_none() {
        return Err(not_found());
    }
    let offset: u32 = match opt_str(params, "after")? {
        None => 0,
        Some(a) => a.parse().map_err(|_| {
            crate::bad_param(
                "after",
                "not a position of this operation",
                "pass next of the previous answer unchanged",
            )
        })?,
    };
    let page = system.ends(run, crate::END_RUN_DOCUMENTS, offset, RUN_STATE_PAGE)?;
    let ids: Vec<String> = page
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|i| i.as_str().or_else(|| i.get("id").and_then(Value::as_str)))
        .map(String::from)
        .collect();
    let (mut open, mut failed, mut done, mut released) = (0u64, 0u64, 0u64, 0u64);
    for id in &ids {
        let Ok(doc) = system.get(id) else { continue };
        match attr(&doc, RENDERING, "state") {
            Some("open") => open += 1,
            Some("failed") => failed += 1,
            _ if carries(&doc, GENERATED) => done += 1,
            // someone put a file into it: the module took its parts off
            _ => released += 1,
        }
    }
    let total = attr_i64(&view, RUN, "total").unwrap_or(0);
    let mut out = json!({ "total": total, "open": open, "failed": failed, "done": done,
        "released": released });
    if ids.len() as u32 >= RUN_STATE_PAGE {
        out["next"] = json!((offset + RUN_STATE_PAGE).to_string());
    } else {
        // only the last answer: documents the run counted that are linked no more
        let linked = i64::from(offset) + ids.len() as i64;
        out["gone"] = json!((total - linked).max(0));
        out["next"] = Value::Null;
    }
    Ok(out)
}
