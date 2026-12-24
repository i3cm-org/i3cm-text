//! The three operations of the drone's contract, on a document waiting for its rendering:
//!
//! * `renderInput {id} -> {worker, task, inputs}`: what the worker needs; the same answer for the
//!   same document;
//! * `store {id, status: "done", upload, mediaType, filename?, metrics?, toolVersion?} ->
//!   {document, metrics?}`: sets the worker's file as the document's content, takes
//!   `tpl:Rendering` off and attaches `tpl:Generated` (with `generatedAt`), in one order; a mark
//!   of another module on the document stays as it is;
//! * `fail {id, status: "failed" | "retry", errorId, description, hint?} -> {document, state,
//!   attempts}`: records an error; `retry` keeps the document open until its third attempt, a
//!   final failure attaches the task of the role `tpl:steward`.
//!
//! `id` is the document. The drone reads only the part `tpl:Rendering` (profile `tpl:renderer`)
//! and proves its role by the right to create `tpl:Attempt` there; the module's carrier reads the
//! rest and writes. After `store` the drone reads nothing of the document any more, so a repeated
//! `store` without the same `Idempotency-Key` answers `tpl.not_found`: the drone drops it.

use serde_json::{Value, json};

use crate::parts::{
    detach_rendering, failed_for_good, failure, failure_ops, failure_subject, failure_task,
    release_task, steward_task,
};
use crate::request::{content_present, document_frozen, worker_of};
use crate::view::{attr, frozen, has_content, part, refs, truncated, version};
use crate::{
    ASSET, ATTEMPT, DOCUMENT, GENERATED, Host, LINK_GENERATED_TEMPLATE, MAX_DATA_BYTES, RENDERING,
    TEMPLATE, TEXT_DATA, WORKER, bad_param, error, opt_str, required,
};

/// Attempts after which a `retry` counts as failed.
pub const MAX_ATTEMPTS: i64 = 3;

fn not_found(id: &str) -> String {
    error(
        "tpl.not_found",
        "no such document waiting for a rendering",
        json!({ "id": id, "hint": "the document was made, discarded or deleted; drop it" }),
    )
}

/// The checks every drone operation starts with: the caller reads the document (its part
/// `tpl:Rendering`), the document still carries it, and the caller may create `tpl:Attempt` on it.
/// Answers the carrier's view of the document.
fn drone_view(caller: &dyn Host, system: &dyn Host, id: &str) -> Result<Value, String> {
    caller.get(id).map_err(|_| not_found(id))?;
    let view = system.get(id).map_err(|_| not_found(id))?;
    if part(&view, RENDERING).is_none() {
        return Err(not_found(id));
    }
    if !caller.may(id, &format!("create@{ATTEMPT}"))? {
        return Err(error(
            "tpl.not_a_renderer",
            "only a rendering drone may take a document's rendering",
            json!({ "id": id, "hint": "run this as a drone with the profile tpl:renderer; a tpl:Attempt attached to the document blocks it (tpl:discard ends it)" }),
        ));
    }
    Ok(view)
}

fn closed(id: &str) -> String {
    error(
        "tpl.rendering_closed",
        "the rendering of the document has failed already",
        json!({ "id": id, "hint": "nothing to do; drop it" }),
    )
}

/// A document is made from the template as it was when it was requested. A template saved since
/// then gives `tpl.template_changed`: the drone reports it with `fail`.
fn same_template(host: &dyn Host, doc: &Value, template: &Value) -> Result<String, String> {
    let wanted = attr(doc, RENDERING, "templateHash").unwrap_or("");
    let now = crate::data::template_hash(host, template)?;
    if now == wanted {
        return Ok(now);
    }
    Err(error(
        "tpl.template_changed",
        "the template was changed after the document was requested",
        json!({ "hint": "report it with tpl:fail; the role tpl:steward retries it with the template as it is now, or discards it" }),
    ))
}

fn broken(what: &str) -> String {
    error(
        "tpl.broken_rendering",
        what,
        json!({ "hint": "report it with tpl:fail; the role tpl:steward then retries or discards the document" }),
    )
}

fn the_template(doc: &Value) -> Result<String, String> {
    refs(doc, "template")
        .into_iter()
        .next()
        .ok_or_else(|| broken("the rendering names no template"))
}

pub fn render_input(caller: &dyn Host, system: &dyn Host, params: &Value) -> Result<Value, String> {
    let id = required(params, "id", "give the id of the document")?;
    let doc = drone_view(caller, system, id)?;
    if failed_for_good(&doc) {
        return Err(closed(id));
    }
    if has_content(&doc) {
        return Err(content_present(id));
    }
    let template_id = the_template(&doc)?;
    let template = system
        .get(&template_id)
        .map_err(|_| broken("the template cannot be read"))?;
    same_template(system, &doc, &template)?;
    // second line behind the hook `checkRendering`, for what changed after the request
    if attr(&doc, RENDERING, "worker") != Some(worker_of(&template)) {
        return Err(broken(
            "the rendering names another worker than its template",
        ));
    }
    if truncated(&template, "assets") {
        return Err(error(
            "tpl.too_many_assets",
            "the template has more than 100 assets",
            json!({ "hint": "remove assets the template does not use" }),
        ));
    }
    let text = system
        .text(id, TEXT_DATA)
        .map_err(|_| broken("the rendering holds no data"))?;
    if text.len() > MAX_DATA_BYTES {
        return Err(error(
            "tpl.data_too_large",
            "the data of the rendering are larger than 4 MiB",
            json!({ "max": MAX_DATA_BYTES, "hint": "report it with tpl:fail; whoever needs the document asks for it with less data" }),
        ));
    }
    let data: Value =
        serde_json::from_str(&text).map_err(|_| broken("the rendering's data are not JSON"))?;
    let today =
        attr(&doc, DOCUMENT, "documentDate").ok_or_else(|| broken("the document has no date"))?;
    let mut task = json!({
        "engine": attr(&template, TEMPLATE, "engine").unwrap_or("typst"),
        "output": attr(&template, TEMPLATE, "output").unwrap_or("pdf"),
        "data": data,
        "locale": attr(&template, TEMPLATE, "locale").unwrap_or("de-DE"),
        "today": today,
        "name": attr(&doc, DOCUMENT, "title").unwrap_or("document"),
    });
    if let Some(s) = attr(&template, TEMPLATE, "pdfStandard").filter(|s| !s.trim().is_empty()) {
        task["pdfStandard"] = json!(s);
    }
    if let Some(e) = attr(&template, TEMPLATE, "eInvoice")
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        task["eInvoice"] = json!(e);
    }
    // each input with the sha256 of its content, so that the drone can check what it fetched
    let sha = |v: &Value| v.pointer("/content/sha256").cloned().unwrap_or(Value::Null);
    let mut inputs =
        vec![json!({ "name": "template", "object": template_id, "sha256": sha(&template) })];
    let mut assets: Vec<(String, String, Value)> = vec![];
    for aid in refs(&template, "assets") {
        let a = system.get(&aid)?;
        if let Some(name) = attr(&a, ASSET, "name") {
            assets.push((name.to_string(), aid, sha(&a)));
        }
    }
    // stable order: by name
    assets.sort_by(|a, b| (&a.0, &a.1).cmp(&(&b.0, &b.1)));
    for (name, aid, sum) in assets {
        if name == "template" {
            return Err(error(
                "tpl.bad_asset",
                "an asset may not be called template",
                json!({ "hint": "rename the asset" }),
            ));
        }
        inputs.push(json!({ "name": name, "object": aid, "sha256": sum }));
    }
    let worker = attr(&doc, RENDERING, "worker").unwrap_or(WORKER);
    Ok(json!({ "worker": worker, "task": task, "inputs": inputs }))
}

/// A plain file name: no path separators, no control characters, no leading dots, at most 120
/// characters before the extension.
pub(crate) fn clean_filename(name: &str, ext: &str) -> String {
    let stem: String = name
        .chars()
        .map(|c| {
            if "/\\:*?\"<>|".contains(c) || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect::<String>()
        .trim()
        .trim_start_matches('.')
        .trim_end_matches(['.', ' '])
        .chars()
        .take(120)
        .collect();
    let stem = if stem.trim().is_empty() {
        "document".to_string()
    } else {
        stem
    };
    if ext.is_empty() || stem.to_ascii_lowercase().ends_with(&format!(".{ext}")) {
        stem
    } else {
        format!("{stem}.{ext}")
    }
}

fn extension(media_type: &str) -> &'static str {
    match media_type {
        "application/pdf" => "pdf",
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document" => "docx",
        "application/vnd.oasis.opendocument.text" => "odt",
        _ => "bin",
    }
}

pub fn store(
    caller: &dyn Host,
    system: &dyn Host,
    params: &Value,
    now: &str,
) -> Result<Value, String> {
    let id = required(params, "id", "give the id of the document")?;
    if required(params, "status", "give status done")? != "done" {
        return Err(bad_param(
            "status",
            "store takes status done",
            "report failures with tpl:fail",
        ));
    }
    let doc = drone_view(caller, system, id)?;
    if failed_for_good(&doc) {
        return Err(closed(id));
    }
    if has_content(&doc) {
        return Err(content_present(id));
    }
    if frozen(&doc) {
        return Err(document_frozen(id));
    }
    let ticket = required(
        params,
        "upload",
        "upload the worker's file first and give its pickup ticket",
    )?;
    let media_type = required(
        params,
        "mediaType",
        "give the media type, e.g. application/pdf",
    )?;
    // the file must be what the template promises, from the template as it was requested
    let template_id = the_template(&doc)?;
    let template = system
        .get(&template_id)
        .map_err(|_| broken("the template cannot be read"))?;
    let template_hash = same_template(system, &doc, &template)?;
    let expected = match attr(&template, TEMPLATE, "output").unwrap_or("pdf") {
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "odt" => "application/vnd.oasis.opendocument.text",
        _ => "application/pdf",
    };
    if media_type != expected {
        return Err(bad_param(
            "mediaType",
            "the file is not of the template's output type",
            "send the worker's file with its media type",
        ));
    }
    let title = attr(&doc, DOCUMENT, "title").unwrap_or("Document");
    let filename = clean_filename(
        opt_str(params, "filename")?.unwrap_or(title),
        extension(media_type),
    );
    let tool_version = opt_str(params, "toolVersion")?
        .unwrap_or(attr(&doc, RENDERING, "worker").unwrap_or(WORKER))
        .to_string();
    let engine = format!(
        "{} ({tool_version})",
        attr(&template, TEMPLATE, "engine").unwrap_or("typst")
    );
    // The drone's pickup ticket goes into the order unchanged: module code never reads the file,
    // so its size is bounded only by the kernel's upload.
    let mut ops = vec![
        json!({ "op": "content", "id": id, "mediaType": media_type, "filename": filename, "ticket": ticket }),
    ];
    ops.extend(detach_rendering(&doc, id));
    // the module's task, left on by `retry` while other tasks linked to it
    if steward_task(&doc) {
        ops.extend(release_task(&doc, id));
    }
    // only after `tpl:Rendering` is off: both types have an end `template`
    ops.push(
        json!({ "op": "attach", "id": id, "type": GENERATED, "values": {
        "templateHash": template_hash,
        "dataHash": attr(&doc, RENDERING, "dataHash").unwrap_or(""),
        "engine": engine, "generatedAt": now } }),
    );
    ops.push(
        json!({ "op": "link", "reference": LINK_GENERATED_TEMPLATE, "from": id, "to": template_id }),
    );
    system.order(&json!({ "ops": ops, "expectVersions": { id: version(&doc) } }))?;
    let mut answer = json!({ "document": id });
    if let Some(m) = params.get("metrics").filter(|m| m.is_object()) {
        answer["metrics"] = m.clone();
    }
    Ok(answer)
}

pub fn fail(caller: &dyn Host, system: &dyn Host, params: &Value) -> Result<Value, String> {
    let id = required(params, "id", "give the id of the document")?;
    let status = required(params, "status", "give failed or retry")?;
    if status != "failed" && status != "retry" {
        return Err(bad_param(
            "status",
            "status must be failed or retry",
            "report results with tpl:store",
        ));
    }
    let error_id = required(params, "errorId", "give the worker's error id")?;
    let description = required(params, "description", "give the worker's description")?;
    let hint = opt_str(params, "hint")?;
    let doc = drone_view(caller, system, id)?;
    if failed_for_good(&doc) {
        return Err(closed(id));
    }
    if frozen(&doc) {
        return Err(document_frozen(id));
    }
    let attempts = failure(&doc).map_or(0, |f| f.attempts) + 1;
    // Someone put a file into the document: that ended its rendering, the file wins. The module
    // takes off its own parts (and its task) and leaves the document; there is nothing to fix.
    if has_content(&doc) {
        let mut ops = detach_rendering(&doc, id);
        if steward_task(&doc) {
            ops.extend(release_task(&doc, id));
        }
        system.order(&json!({ "ops": ops, "expectVersions": { id: version(&doc) } }))?;
        return Ok(json!({ "document": id, "state": "released", "attempts": attempts }));
    }
    let final_ = status == "failed" || attempts >= MAX_ATTEMPTS;
    let new_state = if final_ { "failed" } else { "open" };
    let mut ops = failure_ops(
        id,
        attempts,
        error_id,
        &crate::parts::error_text(error_id, description, hint),
        final_,
    );
    // A final failure is a task for the role `tpl:steward` (a task of someone else stays as it
    // is). The data stay, so that `retry` can repeat.
    if final_ {
        let name = refs(&doc, "template")
            .into_iter()
            .next()
            .and_then(|t| system.get(&t).ok())
            .and_then(|t| attr(&t, TEMPLATE, "name").map(String::from))
            .unwrap_or_default();
        ops.extend(failure_task(&doc, id, &failure_subject(&name, error_id)));
    }
    system.order(&json!({ "ops": ops, "expectVersions": { id: version(&doc) } }))?;
    Ok(json!({ "document": id, "state": new_state, "attempts": attempts }))
}
