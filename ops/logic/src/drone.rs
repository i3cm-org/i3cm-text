//! The three operations of the drone's job contract:
//!
//! * `jobInput {id} -> {worker, task, inputs}`: what the worker needs for an open job; the
//!   same answer for the same job;
//! * `store {id, status: "done", upload, mediaType, filename?, texts?, metrics?, toolVersion?}
//!   -> {job, document}`: files the worker's result as a document concerning the job's objects,
//!   in the job's target room, with `tpl:Generated`; a job already done answers the same again
//!   and writes nothing;
//! * `fail {id, status: "failed" | "retry", errorId, description, hint?} -> {job, state, attempts}`:
//!   records an error; `retry` keeps the job open until its third attempt.
//!
//! The drone reads jobs, templates and assets (profile `tpl:renderer`); everything it writes goes
//! through these operations, in the module's carrier.

use serde_json::{Value, json};

use crate::view::{attr, attr_i64, part, refs, truncated, version};
use crate::{
    ASSET, ATTEMPT, DOCUMENT, GENERATED, Host, JOB, LINK_CONCERNS, LINK_GENERATED_TEMPLATE,
    LINK_JOB_RESULT, TEMPLATE, TEXT_DATA, TEXT_ERROR, WORKER, bad_param, created, error,
    module_room, opt_str, required,
};

/// The order's operations, valid only if the job is still at the version read: a second report
/// of the same job running at the same time is aborted and repeated by the kernel, and then sees
/// the job closed.
fn guarded(ops: Vec<Value>, id: &str, job: &Value) -> Value {
    json!({ "ops": ops, "expectVersions": { id: version(job) } })
}

/// Attempts after which a `retry` counts as failed.
pub const MAX_ATTEMPTS: i64 = 3;

fn job_view(host: &dyn Host, id: &str) -> Result<Value, String> {
    let view = host.get(id).map_err(|_| {
        error(
            "tpl.not_found",
            "no such job",
            json!({ "id": id, "hint": "give the id of a job in @tpl:openJobs" }),
        )
    })?;
    if part(&view, JOB).is_none() {
        return Err(error(
            "tpl.not_found",
            "the object is not a job",
            json!({ "id": id, "hint": "give the id of a job" }),
        ));
    }
    Ok(view)
}

/// Only the drone may report: it holds the right to create `tpl:Attempt` on the job, which no
/// requester has.
fn drone_only(caller: &dyn Host, id: &str) -> Result<(), String> {
    if caller.may(id, &format!("create@{ATTEMPT}"))? {
        return Ok(());
    }
    Err(error(
        "tpl.not_a_renderer",
        "only a rendering drone may report results of a job",
        json!({ "id": id, "hint": "run this as a drone with the profile tpl:renderer" }),
    ))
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

/// A job is made from the template as it was when it was requested. A template saved since then
/// gives `tpl.template_changed`: the drone reports it with `fail`, and the job is asked for again.
fn same_template(host: &dyn Host, job: &Value, template: &Value) -> Result<String, String> {
    let wanted = attr(job, JOB, "templateHash").unwrap_or("");
    let now = crate::data::template_hash(host, template)?;
    if now == wanted {
        return Ok(now);
    }
    Err(error(
        "tpl.template_changed",
        "the template was changed after the document was requested",
        json!({ "hint": "report the job as failed; request the document again" }),
    ))
}

fn closed(id: &str, state: &str) -> String {
    error(
        "tpl.job_closed",
        "the job is no longer open",
        json!({ "id": id, "state": state, "hint": "the job was already reported; nothing to do" }),
    )
}

fn single(view: &Value, end: &str, what: &str) -> Result<String, String> {
    refs(view, end).into_iter().next().ok_or_else(|| {
        error(
            "tpl.broken_job",
            "the job lacks a reference",
            json!({ "end": what, "hint": "request the document again" }),
        )
    })
}

pub fn job_input(caller: &dyn Host, params: &Value) -> Result<Value, String> {
    let id = required(params, "id", "give the id of the job")?;
    let job = job_view(caller, id)?;
    let state = attr(&job, JOB, "state").unwrap_or("");
    if state != "open" {
        return Err(closed(id, state));
    }
    let template_id = single(&job, "template", "template")?;
    let template = caller.get(&template_id)?;
    same_template(caller, &job, &template)?;
    if truncated(&template, "assets") {
        return Err(error(
            "tpl.too_many_assets",
            "the template has more than 100 assets",
            json!({ "hint": "remove assets the template does not use" }),
        ));
    }
    let data: Value = serde_json::from_str(&caller.text(id, TEXT_DATA)?).map_err(|_| {
        error(
            "tpl.broken_job",
            "the job's data are not JSON",
            json!({ "hint": "request the document again" }),
        )
    })?;
    let mut task = json!({
        "engine": attr(&template, TEMPLATE, "engine").unwrap_or("typst"),
        "output": attr(&template, TEMPLATE, "output").unwrap_or("pdf"),
        "data": data,
        "locale": attr(&template, TEMPLATE, "locale").unwrap_or("de-DE"),
        "today": attr(&job, JOB, "documentDate").ok_or_else(|| error("tpl.broken_job", "the job has no document date", json!({ "hint": "request the document again" })))?,
        "name": attr(&job, JOB, "title").unwrap_or("document"),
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
        let a = caller.get(&aid)?;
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
    let worker = attr(&job, JOB, "worker").unwrap_or(WORKER);
    Ok(json!({ "worker": worker, "task": task, "inputs": inputs }))
}

fn extension(media_type: &str) -> &'static str {
    match media_type {
        "application/pdf" => "pdf",
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document" => "docx",
        "application/vnd.oasis.opendocument.text" => "odt",
        _ => "bin",
    }
}

pub fn store(caller: &dyn Host, system: &dyn Host, params: &Value) -> Result<Value, String> {
    let id = required(params, "id", "give the id of the job")?;
    if required(params, "status", "give status done")? != "done" {
        return Err(bad_param(
            "status",
            "store takes status done",
            "report failures with tpl:fail",
        ));
    }
    // the drone must see the job (its lock is checked by the kernel); the carrier writes
    job_view(caller, id)?;
    drone_only(caller, id)?;
    let job = job_view(system, id)?;
    let state = attr(&job, JOB, "state").unwrap_or("");
    if state == "done" {
        // reported before: the same answer, nothing written
        let document = refs(&job, "result").into_iter().next();
        return Ok(json!({ "job": id, "document": document }));
    }
    if state != "open" {
        return Err(closed(id, state));
    }
    let handle = required(
        params,
        "upload",
        "upload the worker's file first and give its handle",
    )?;
    let media_type = required(
        params,
        "mediaType",
        "give the media type, e.g. application/pdf",
    )?;
    // the file must be what the template promises, from the template as it was requested
    let template_id = single(&job, "template", "template")?;
    let template = system.get(&template_id)?;
    let template_hash = same_template(system, &job, &template)?;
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
    let title = attr(&job, JOB, "title").unwrap_or("Document").to_string();
    let filename = clean_filename(
        opt_str(params, "filename")?.unwrap_or(&title),
        extension(media_type),
    );
    let tool_version = opt_str(params, "toolVersion")?
        .unwrap_or(attr(&job, JOB, "worker").unwrap_or(WORKER))
        .to_string();
    // Module code reads at most 16 MiB; a larger result is a failure of the job, not something
    // that passes by trying again.
    let bytes = caller.upload(handle).map_err(|e| {
        if e.contains("content_too_large") {
            error(
                "tpl.result_too_large",
                "the worker's file is larger than 16 MiB",
                json!({ "hint": "make the document smaller (images)" }),
            )
        } else {
            e
        }
    })?;
    let own = system.put_upload(&bytes)?;
    // jobInput and store both hold the template to the state of the request.
    let engine = format!(
        "{} ({tool_version})",
        attr(&template, TEMPLATE, "engine").unwrap_or("typst")
    );
    let room = match attr(&job, JOB, "targetRoom") {
        Some(r) => r.to_string(),
        None => module_room(system)?,
    };
    let mut doc = json!({ "title": title });
    if let Some(d) = attr(&job, JOB, "documentDate") {
        doc["documentDate"] = json!(d);
    }
    let mut ops = vec![
        json!({ "op": "create", "ref": "doc", "room": room, "types": { DOCUMENT: doc } }),
        json!({ "op": "content", "id": "doc", "mediaType": media_type, "filename": filename, "upload": own }),
        json!({ "op": "attach", "id": "doc", "type": GENERATED, "values": {
            "templateHash": template_hash,
            "dataHash": attr(&job, JOB, "dataHash").unwrap_or(""),
            "engine": engine } }),
        json!({ "op": "link", "reference": LINK_GENERATED_TEMPLATE, "from": "doc", "to": template_id }),
        json!({ "op": "update", "id": id, "types": { JOB: { "state": "done", "toolVersion": tool_version, "errorId": null } } }),
        json!({ "op": "link", "reference": LINK_JOB_RESULT, "from": id, "to": "doc" }),
        // the data served their purpose; only their hash stays with the job and the document
        json!({ "op": "text", "id": id, "textType": TEXT_DATA, "content": null }),
    ];
    for subject in refs(&job, "subjects") {
        ops.push(json!({ "op": "link", "reference": LINK_CONCERNS, "from": "doc", "to": subject }));
    }
    let result = system.order(&guarded(ops, id, &job))?;
    let document = created(&result, "doc")?;
    let mut answer = json!({ "job": id, "document": document });
    if let Some(m) = params.get("metrics").filter(|m| m.is_object()) {
        answer["metrics"] = m.clone();
    }
    Ok(answer)
}

pub fn fail(caller: &dyn Host, system: &dyn Host, params: &Value) -> Result<Value, String> {
    let id = required(params, "id", "give the id of the job")?;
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
    job_view(caller, id)?;
    drone_only(caller, id)?;
    let job = job_view(system, id)?;
    let state = attr(&job, JOB, "state").unwrap_or("");
    if state != "open" {
        return Err(closed(id, state));
    }
    let attempts = attr_i64(&job, JOB, "attempts").unwrap_or(0) + 1;
    let final_ = status == "failed" || attempts >= MAX_ATTEMPTS;
    let new_state = if final_ { "failed" } else { "open" };
    let mut text = format!("{error_id}: {description}");
    if let Some(h) = hint {
        text.push_str(&format!("\n{h}"));
    }
    let mut ops = vec![
        json!({ "op": "update", "id": id, "types": { JOB: { "state": new_state, "attempts": attempts, "errorId": error_id } } }),
        json!({ "op": "text", "id": id, "textType": TEXT_ERROR, "content": text }),
    ];
    if final_ {
        ops.push(json!({ "op": "text", "id": id, "textType": TEXT_DATA, "content": null }));
    }
    system.order(&guarded(ops, id, &job))?;
    Ok(json!({ "job": id, "state": new_state, "attempts": attempts }))
}
