//! The hooks of the module.
//!
//! Two `before` hooks refuse always:
//!
//! * `guardFreeze`, on freezing an object that carries `tpl:Rendering`. A frozen document takes no
//!   content any more, so one still waiting for its rendering, or failed, could never be finished
//!   nor ended. The hook refuses the freeze while the part type is attached; once the document is
//!   made (`tpl:Generated`) or discarded, nothing holds it.
//! * `guardMarker`, on creating or attaching `tpl:Attempt` or `tpl:Resolve`. The two types exist
//!   so that `may(id, "create@…")` can ask for a right on a document; attached, they would answer
//!   `false` for everyone. A hook does not change what `may` answers, so the checks stay as they
//!   are while no object ever carries a marker.
//!
//! Two hooks check `tpl:Rendering` wherever it is created or attached, so that a document made
//! past `tpl:request` (an order of a module of its own) is held to the same rules:
//!
//! * `guardRendering` (`before`, on attaching the part to an existing object): whoever attaches it
//!   must read and write the document (attaching itself asks only for `create` on the part), and
//!   the document has no content and no `tpl:Generated`. Creating an object with the part is not
//!   checked here: whoever creates it may write it, and it has no content.
//! * `checkRendering` (`commit`, once per object at the end of the order, on its end state): the
//!   part names one template the order's identity reads and may use, the template's state as it is
//!   now, the worker the template gives, that identity as its requester, and data within the
//!   limit (a document failed at a limit has none). Documents the module's carrier created itself
//!   (`startRun`, `upgradeStock`) were checked when they were made and are left out.
//!
//! Both read the document with the carrier's handle (the order's identity need not read
//! `tpl:Rendering`), and ask for rights with the handle of the order's identity.

use serde_json::{Value, json};

use crate::parts::failed_for_good;
use crate::request::{content_present, worker_of};
use crate::view::{attr, carries, has_content, has_text, part, refs};
use crate::{
    DOCUMENT, GENERATED, Host, MAX_DATA_BYTES, RENDERING, TEMPLATE, TEXT_DATA, error, required,
};

pub fn guard_freeze(params: &Value) -> Result<Value, String> {
    let id = required(
        params,
        "id",
        "the hook is called by the kernel with the object's id",
    )?;
    // the kernel runs the hook only for an object that carries tpl:Rendering
    Err(error(
        "tpl.rendering_pending",
        "the document is still waiting for its rendering, or failed, and cannot be frozen",
        json!({ "id": id, "hint": "freeze it once it is made; tpl:state tells how far it is; tpl:discard deletes one that is not wanted, or, for one someone put a file into, takes off the module's parts so that it can be frozen" }),
    ))
}

pub fn guard_marker(params: &Value) -> Result<Value, String> {
    let ty = params.get("type").and_then(Value::as_str).unwrap_or("");
    Err(error(
        "tpl.marker_type",
        "this type only marks a right and is never attached",
        json!({ "type": ty, "hint": "grant create on the type in a profile; do not attach it" }),
    ))
}

fn no_document(id: &str) -> String {
    error(
        "tpl.not_found",
        "no such document",
        json!({ "document": id, "hint": "attach tpl:Rendering only to a document you may read" }),
    )
}

pub fn guard_rendering(
    caller: &dyn Host,
    system: &dyn Host,
    params: &Value,
) -> Result<Value, String> {
    // a new object: whoever creates it may write it, and it has no content
    if params.pointer("/op/op").and_then(Value::as_str) != Some("attach") {
        return Ok(json!({}));
    }
    let id = required(
        params,
        "id",
        "the hook is called by the kernel with the object's id",
    )?;
    if !caller.may(id, &format!("read@{DOCUMENT}")).unwrap_or(false) {
        return Err(no_document(id));
    }
    // attaching asks only for `create` on the part; the carrier sets the content later, so whoever
    // attaches it must be able to write the document
    if !caller
        .may(id, &format!("write@{DOCUMENT}"))
        .unwrap_or(false)
    {
        return Err(error(
            "tpl.no_target_rights",
            "you may not write this document, so you may not have it made from a template",
            json!({ "document": id, "hint": "attach tpl:Rendering only to a document you may write, or ask for a new document with tpl:request" }),
        ));
    }
    let view = system.get(id).map_err(|_| no_document(id))?;
    if has_content(&view) || carries(&view, GENERATED) {
        return Err(content_present(id));
    }
    Ok(json!({}))
}

fn broken(id: &str, reason: &str, description: &str) -> String {
    error(
        "tpl.broken_rendering",
        description,
        json!({ "document": id, "reason": reason,
            "hint": "set tpl:Rendering as tpl:request does, or ask for the document with tpl:request" }),
    )
}

pub fn check_rendering(
    caller: &dyn Host,
    system: &dyn Host,
    params: &Value,
) -> Result<Value, String> {
    let id = required(
        params,
        "id",
        "the hook is called by the kernel with the object's id",
    )?;
    let carrier = system.me();
    let me = caller.me();
    if me == carrier {
        return Ok(json!({}));
    }
    // deleted, or the part taken off again in the same order: nothing to check
    let Ok(view) = system.get(id) else {
        return Ok(json!({}));
    };
    if part(&view, RENDERING).is_none() {
        return Ok(json!({}));
    }
    // made by the module's carrier (a run, the stock): checked when it was made
    if view.get("created_by").and_then(Value::as_str) == Some(carrier.as_str()) {
        return Ok(json!({}));
    }
    let templates = refs(&view, "template");
    let [template_id] = templates.as_slice() else {
        return Err(broken(
            id,
            "template",
            "the rendering does not name exactly one template",
        ));
    };
    let template = match system.get(template_id) {
        Ok(t) if part(&t, TEMPLATE).is_some() => t,
        _ => {
            return Err(broken(id, "template", "the rendering names no template"));
        }
    };
    let unreadable = || {
        error(
            "tpl.not_found",
            "no such template",
            json!({ "template": template_id, "hint": "give the id of a template you may read" }),
        )
    };
    if !caller.may(template_id, "read").unwrap_or(false) {
        return Err(unreadable());
    }
    let status = attr(&template, TEMPLATE, "status").unwrap_or("draft");
    if status != "active" && !caller.may(template_id, "write").unwrap_or(false) {
        return Err(error(
            "tpl.template_inactive",
            "the template is not active",
            json!({ "status": status, "hint": "ask an author to activate the template" }),
        ));
    }
    if attr(&view, RENDERING, "templateHash")
        != Some(crate::data::template_hash(system, &template)?.as_str())
    {
        return Err(error(
            "tpl.template_changed",
            "the rendering names another state of the template than the template has now",
            json!({ "document": id, "hint": "set templateHash to the template's state now, as tpl:request does" }),
        ));
    }
    if attr(&view, RENDERING, "worker") != Some(worker_of(&template)) {
        return Err(broken(
            id,
            "worker",
            "the rendering names another worker than its template",
        ));
    }
    if refs(&view, "requestedBy") != [me] {
        return Err(broken(
            id,
            "requestedBy",
            "the rendering does not name the account of the order as its requester",
        ));
    }
    // a document failed at a limit of the processing has no data
    if failed_for_good(&view) {
        return Ok(json!({}));
    }
    if !has_text(&view, TEXT_DATA) {
        return Err(error(
            "tpl.no_data",
            "the rendering has no data",
            json!({ "document": id, "hint": "write the data as the text tpl:renderingData in the same order" }),
        ));
    }
    if system.text(id, TEXT_DATA)?.len() > MAX_DATA_BYTES {
        return Err(error(
            "tpl.data_too_large",
            "the data of the rendering are larger than 4 MiB",
            json!({ "document": id, "max": MAX_DATA_BYTES, "hint": "give less data" }),
        ));
    }
    Ok(json!({}))
}
