//! What callers ask about documents made from templates, and how a failed one ends:
//!
//! * `state {document} -> {state, edition?, number?, failure?, requestedAt?, template?, frozen}`:
//!   for whoever reads the document (the part `dms:Document`), without data;
//! * `retry {document? | documents?, edition?} -> {retried, refused}`: a document waiting with an
//!   error the module knew (`rejectedWith`), or one the kernel let go again, from the edition
//!   asked for, for the role `tpl:steward`;
//! * `discard {document? | documents?} -> {discarded, released, refused}`: deletes documents
//!   still waiting, for the role `tpl:steward` or whoever asked for them; a document someone put a
//!   file into stays, without the module's parts (`released`).
//!
//! A document with the kernel's failure type (`tpl:RenderingFailure`) is resolved in the kernel's
//! failure list (retry or discard): the kernel takes the failure off, the module's hook takes its
//! task off. Module code may not take the part type off while the failure hangs on it; `retry`
//! answers `tpl.kernel_resolves`, `discard` refuses such a document with that id.
//!
//! The carrier reads; the callers often read only one part of the document. `retry` and
//! `discard` check every document first and write after that: the kernel has no savepoints, so
//! `refused` names only what a check refused, and an error of the kernel fails the whole call.

use serde_json::{Value, json};

use crate::hooks::REQUEST_REJECTIONS;
use crate::legacy::{self, END_RUN_DOCUMENTS, END_RUN_OF_DOCUMENT, LINK_RUN_DOCUMENTS};
use crate::parts::{
    TASK_MARKS, delete_ops, detach_rendering, end_text, failure, may_delete, own_task, release_task,
};
use crate::series::{attr_number, current, is_proof, series_of, worker_of};
use crate::view::{attr, carries, frozen, has_content, has_text, part, refs, version};
use crate::{
    ATTEMPT, DEADLINE, DOCUMENT, EDITION, GENERATED, Host, LINK_RENDERING_EDITION, MAX_OBJECTS,
    RENDERING, RENDERING_FAILURE, RESOLVE, TASK, TEXT_DATA, TEXT_REJECTED, bad_param, error,
    id_list, opt_str, required,
};

/// Runs read that may hold one document (one at most, unless set by hand).
const MAX_RUN_LINKS: u32 = 10;

fn no_document(id: &str) -> String {
    error(
        "tpl.not_found",
        "no such document",
        json!({ "document": id, "hint": "give the id of a document you may read" }),
    )
}

/// The edition a document of 0.4 was made from: the published edition of its series `series`
/// whose `legacyHash` is the document's template hash.
pub(crate) fn legacy_edition(
    system: &dyn Host,
    series: &str,
    template_hash: &str,
) -> Option<String> {
    let view = system.get(series).ok()?;
    crate::series::editions(system, &view)
        .ok()?
        .into_iter()
        .find(|e| {
            system.get(e).ok().is_some_and(|v| {
                attr(&v, EDITION, "legacyHash") == Some(template_hash)
                    && frozen(&v)
                    && attr_number(&v).is_some()
            })
        })
}

pub fn state(caller: &dyn Host, system: &dyn Host, params: &Value) -> Result<Value, String> {
    let id = required(params, "document", "give the id of the document")?;
    // reading the object is not enough: whoever reads only a task on it learns nothing here
    if !caller.may(id, &format!("read@{DOCUMENT}")).unwrap_or(false) {
        return Err(no_document(id));
    }
    let view = system.get(id).map_err(|_| no_document(id))?;
    let mut out;
    let mut edition = refs(&view, "edition").into_iter().next();
    if part(&view, RENDERING).is_some() {
        out = json!({ "requestedAt": attr(&view, RENDERING, "requestedAt") });
        if let Some(f) = failure(&view, RENDERING_FAILURE) {
            out["state"] = json!("failed");
            out["failure"] = json!({ "errorId": f.error_id, "message": f.message,
                "attempts": f.attempts, "failedAt": f.failed_at });
        } else if let Some(r) = attr(&view, RENDERING, "rejectedWith") {
            out["state"] = json!("rejected");
            out["failure"] = json!({ "errorId": r });
        } else if let Some(f) = legacy::failure(&view).filter(|f| f.final_) {
            // a document of 0.4 not brought over yet
            out["state"] = json!("failed");
            out["failure"] = json!({ "errorId": f.error_id, "attempts": f.attempts });
        } else {
            out["state"] = json!("open");
        }
    } else if part(&view, GENERATED).is_some() {
        out = json!({ "state": "done" });
        if edition.is_none() {
            edition = legacy::generated_hash(&view).and_then(|h| {
                legacy::generated_template(&view).and_then(|t| legacy_edition(system, &t, h))
            });
        }
    } else {
        out = json!({ "state": "none" });
    }
    if out["state"] != "none" {
        let template = refs(&view, "template")
            .into_iter()
            .next()
            .or_else(|| legacy::generated_template(&view));
        if let Some(t) = template {
            out["template"] = json!(t);
        }
        if let Some(e) = &edition {
            out["edition"] = json!(e);
            if let Some(n) = system.get(e).ok().as_ref().and_then(attr_number) {
                out["number"] = json!(n);
            }
        }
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
        return Err(bad_param(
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

pub(crate) fn kernel_resolves(id: &str) -> String {
    error(
        "tpl.kernel_resolves",
        "the failure of this object is resolved in the kernel's failure list",
        json!({ "id": id, "hint": "a module administrator retries or discards it in the failure list (context tpl:render or tpl:run); the module takes its task off then" }),
    )
}

/// The edition `retry` asks for, checked before anything is written.
fn retry_edition(
    caller: &dyn Host,
    system: &dyn Host,
    view: &Value,
    id: &str,
    wanted: &str,
) -> Result<String, String> {
    let series_id = refs(view, "template")
        .into_iter()
        .next()
        .unwrap_or_default();
    let bad = |hint: &str| {
        bad_param(
            "edition",
            "not a published edition of the document's template that you may read",
            hint,
        )
    };
    match wanted {
        "same" => refs(view, "edition")
            .into_iter()
            .next()
            .ok_or_else(|| bad("the document names no edition: give edition current")),
        "current" => {
            let series = system
                .get(&series_id)
                .map_err(|_| crate::series::no_current(&series_id))?;
            current(&series).ok_or_else(|| crate::series::no_current(&series_id))
        }
        other => {
            let ok = caller.may(other, "read").unwrap_or(false)
                && system.get(other).is_ok_and(|e| {
                    part(&e, EDITION).is_some()
                        && frozen(&e)
                        && attr_number(&e).is_some()
                        && !is_proof(&e)
                        && series_of(&e).as_deref() == Some(series_id.as_str())
                });
            if ok {
                Ok(other.to_string())
            } else {
                Err(bad(&format!(
                    "give same, current or the id of a published edition of the template of {id}"
                )))
            }
        }
    }
}

pub fn retry(caller: &dyn Host, system: &dyn Host, params: &Value) -> Result<Value, String> {
    let ids = documents(params)?;
    let wanted = opt_str(params, "edition")?.unwrap_or("same");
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
        // the kernel's failure hangs on it: only the kernel takes it off (nothing is written)
        if carries(&view, RENDERING_FAILURE) {
            return Err(kernel_resolves(id));
        }
        let rejected = attr(&view, RENDERING, "rejectedWith");
        if rejected.is_some_and(|r| REQUEST_REJECTIONS.contains(&r)) || !has_text(&view, TEXT_DATA)
        {
            return Err(error(
                "tpl.not_retryable",
                "the document has no data to make it from",
                json!({ "document": id, "hint": "discard it and ask for the document again" }),
            ));
        }
        let edition_id = retry_edition(caller, system, &view, id, wanted)?;
        let unchanged = rejected.is_none()
            && refs(&view, "edition").first() == Some(&edition_id)
            && !legacy::rendering_has_legacy(&view);
        if unchanged {
            refused.push(json!({ "document": id, "errorId": "tpl.rendering_open" }));
            continue;
        }
        let edition = system.get(&edition_id)?;
        let mut values = json!({ "worker": worker_of(&edition) });
        if rejected.is_some() {
            values["rejectedWith"] = Value::Null;
        }
        let mut ops = vec![json!({ "op": "update", "id": id, "types": { RENDERING: values } })];
        ops.extend(end_text(&view, id, TEXT_REJECTED));
        if refs(&view, "edition").first() != Some(&edition_id) {
            ops.push(crate::parts::unlink_all(id, LINK_RENDERING_EDITION));
            ops.push(json!({ "op": "link", "reference": LINK_RENDERING_EDITION, "from": id, "to": edition_id }));
        }
        ops.extend(crate::parts::detach_markers(&view, id));
        if own_task(&view) {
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

/// Ends the links of runs of 0.4 that hold the document (the end lies at the run).
pub(crate) fn legacy_run_unlinks(system: &dyn Host, _view: &Value, id: &str) -> Vec<Value> {
    system
        .ends(id, END_RUN_OF_DOCUMENT, 0, MAX_RUN_LINKS)
        .ok()
        .as_ref()
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|i| i.as_str().or_else(|| i.get("id").and_then(Value::as_str)))
        .map(|r| {
            json!({ "op": "unlink", "id": r, "end": END_RUN_DOCUMENTS,
                "reference": LINK_RUN_DOCUMENTS, "target": id })
        })
        .collect()
}

/// The types of a document that stay once the module took its own parts off.
fn remaining_types(view: &Value) -> Vec<String> {
    const MODULE_PARTS: [&str; 5] = [RENDERING, ATTEMPT, RESOLVE, TASK, DEADLINE];
    view.get("types")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|t| t.as_str().or_else(|| t.get("type").and_then(Value::as_str)))
        .filter(|t| !MODULE_PARTS.contains(t) || (*t == TASK && !own_task(view)))
        // the markers of the tasks module go with the module's own task
        .filter(|t| !(own_task(view) && TASK_MARKS.contains(t)))
        .map(String::from)
        .collect()
}

pub fn discard(caller: &dyn Host, system: &dyn Host, params: &Value) -> Result<Value, String> {
    let ids = documents(params)?;
    let mut refused = vec![];
    // (id, carrier's ops, caller deletes, version)
    let mut doomed: Vec<(String, Vec<Value>, bool, i64)> = vec![];
    let mut kept = vec![];
    for id in &ids {
        let view = match common(caller, system, id, true)? {
            Ok(v) => v,
            Err(e) => {
                refused.push(json!({ "document": id, "errorId": e }));
                continue;
            }
        };
        if carries(&view, RENDERING_FAILURE) {
            refused.push(json!({ "document": id, "errorId": "tpl.kernel_resolves",
                "hint": "a module administrator discards it in the kernel's failure list (context tpl:render)" }));
            continue;
        }
        // Someone put a file into it: the document is theirs now. The module takes off only its
        // own parts (`tpl:Rendering` with its texts, links and markers, and its own task).
        if has_content(&view) {
            let mut ops = detach_rendering(&view, id);
            if own_task(&view) {
                ops.extend(release_task(&view, id));
            }
            kept.push((id.clone(), ops, version(&view)));
            continue;
        }
        let mut ops = legacy_run_unlinks(system, &view, id);
        // the carrier deletes where it may delete every type of the document; a task goes first,
        // with the marker the tasks module keeps on it
        if may_delete(system, &view, id)? {
            ops.extend(delete_ops(&view, id));
            doomed.push((id.clone(), ops, false, version(&view)));
            continue;
        }
        // else the carrier takes the module's parts off and the caller deletes the rest
        let missing: Vec<String> = remaining_types(&view)
            .into_iter()
            .filter(|t| !caller.may(id, &format!("delete@{t}")).unwrap_or(false))
            .collect();
        if !missing.is_empty() {
            refused.push(json!({ "document": id, "errorId": "tpl.foreign_type", "types": missing,
                "hint": "the document carries a type you may not delete: ask whoever may delete it, or take the type off first" }));
            continue;
        }
        ops.extend(detach_rendering(&view, id));
        if own_task(&view) {
            ops.extend(release_task(&view, id));
        }
        doomed.push((id.clone(), ops, true, version(&view)));
    }
    // live references from outside hold a document back: the kernel would refuse the whole call
    // at its end, so the carrier asks first and leaves such a document out (refused, without
    // naming what points at it)
    let ids: Vec<String> = doomed.iter().map(|d| d.0.clone()).collect();
    let released: Vec<crate::blocked::Released> = doomed
        .iter()
        .flat_map(|d| crate::blocked::released_by(&d.1))
        .collect();
    let split = crate::blocked::split(system, &ids, &released)?;
    for h in &split.held {
        refused.push(crate::blocked::refusal("document", h));
    }
    doomed.retain(|d| split.free.contains(&d.0));
    let mut discarded = vec![];
    for (id, ops, by_caller, v) in doomed {
        system.order(&json!({ "ops": ops, "expectVersions": { id.as_str(): v } }))?;
        if by_caller {
            // two orders in one operation: either failing fails both
            let v = version(&system.get(&id)?);
            caller.order(
                &json!({ "ops": [{ "op": "delete", "id": id }], "expectVersions": { id.as_str(): v } }),
            )?;
        }
        discarded.push(id);
    }
    let mut released = vec![];
    for (id, ops, v) in kept {
        system.order(&json!({ "ops": ops, "expectVersions": { id.as_str(): v } }))?;
        released.push(id);
    }
    Ok(json!({ "discarded": discarded, "released": released, "refused": refused }))
}
