//! The two operations of the drone's contract, on a document waiting for its rendering:
//!
//! * `renderInput {id} -> {worker, task, inputs}`: what the worker needs, from the edition the
//!   document names; the same answer for the same document;
//! * `store {id, status: "done", upload, mediaType, filename?, metrics?, toolVersion?} ->
//!   {document, metrics?}`: sets the worker's file as the document's content, takes
//!   `tpl:Rendering` off and attaches `tpl:Generated` (with the edition, the run and
//!   `generatedAt`), in one order; a mark of another module on the document stays as it is.
//!
//! A failed attempt goes to the kernel (`POST /v1/objects/{id}/fail`, type `tpl:Rendering`) with
//! the message `<errorId>: <description>`; every error of `renderInput` carries `params.final`
//! and keeps that message under 900 characters. The kernel counts, waits and attaches
//! `tpl:RenderingFailure` at the limit; the hook `onFailure` writes the task.
//!
//! `id` is the document. The drone reads only the part `tpl:Rendering` (profile `tpl:renderer`)
//! and proves its role by the right to create `tpl:Attempt` there; the module's carrier reads the
//! rest and writes. After `store` the drone reads nothing of the document any more, so a repeated
//! `store` without the same `Idempotency-Key` answers `tpl.not_found`: the drone drops it.

use serde_json::{Value, json};

use crate::legacy;
use crate::parts::{detach_rendering, own_task, release_task};
use crate::request::{content_present, document_frozen};
use crate::series::{converted, worker_of};
use crate::view::{attr, carries, frozen, has_content, has_text, part, refs, truncated, version};
use crate::{
    ASSET, ATTEMPT, DOCUMENT, EDITION, GENERATED, Host, LINK_GENERATED_EDITION, LINK_GENERATED_RUN,
    MAX_DATA_BYTES, RENDERING, RENDERING_FAILURE, TEXT_DATA, TEXT_REJECTED, WORKER, bad_param,
    error, opt_str, required,
};

/// The error ids of `renderInput` that repeating does not mend (`params.final: true`).
pub const FINAL_IDS: [&str; 6] = [
    "tpl.rejected",
    "tpl.broken_rendering",
    "tpl.template_changed",
    "tpl.no_current",
    "tpl.data_too_large",
    "tpl.no_data",
];
/// Longest message `<errorId>: <description>` of an error of `renderInput`, in characters.
pub const MAX_MESSAGE: usize = 900;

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

fn broken(what: &str) -> String {
    error(
        "tpl.broken_rendering",
        what,
        json!({ "hint": "report it to the kernel as final; the role tpl:steward then sees the task" }),
    )
}

/// Shortens a text to `max` characters, with `…` at the end.
fn shorten(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let mut s: String = text.chars().take(max.saturating_sub(1)).collect();
    s.push('…');
    s
}

/// Every error of `renderInput` with `params.final`, and a description that keeps the message
/// `<errorId>: <description>` within [`MAX_MESSAGE`] characters (an empty one becomes the id).
fn drone_error(e: String) -> String {
    let Ok(mut v) = serde_json::from_str::<Value>(&e) else {
        return e;
    };
    let Some(id) = v.get("error_id").and_then(Value::as_str).map(String::from) else {
        return e;
    };
    if !id.starts_with("tpl.") {
        return e;
    }
    let description = v
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let room = MAX_MESSAGE.saturating_sub(id.chars().count() + 2);
    v["description"] = json!(if description.is_empty() {
        id.clone()
    } else {
        shorten(&description, room)
    });
    if !v["params"].is_object() {
        v["params"] = json!({});
    }
    if v["params"].get("final").is_none() {
        v["params"]["final"] = json!(FINAL_IDS.contains(&id.as_str()));
    }
    v.to_string()
}

/// The edition a document is made from: the one it names (frozen), or for a document of 0.4 the
/// edition whose `legacyHash` is its template hash.
fn edition_of(system: &dyn Host, doc: &Value) -> Result<(String, Value), String> {
    if let Some(e) = refs(doc, "edition").into_iter().next() {
        let edition = system
            .get(&e)
            .map_err(|_| broken("the edition of the rendering cannot be read"))?;
        if part(&edition, EDITION).is_none() || !frozen(&edition) {
            let mut err: Value = serde_json::from_str(&broken(
                "the rendering names an edition that is not published",
            ))
            .unwrap();
            err["params"]["reason"] = json!("edition");
            return Err(err.to_string());
        }
        return Ok((e, edition));
    }
    // a document of 0.4: its template hash names the edition made from that state
    let Some(hash) = legacy::rendering_hash(doc) else {
        return Err(broken("the rendering names no edition"));
    };
    let series_id = refs(doc, "template")
        .into_iter()
        .next()
        .ok_or_else(|| broken("the rendering names no template"))?;
    let series = system
        .get(&series_id)
        .map_err(|_| broken("the template cannot be read"))?;
    if !converted(&series) {
        let mut err: Value =
            serde_json::from_str(&crate::series::not_converted(&series_id)).unwrap();
        err["params"]["final"] = json!(false);
        return Err(err.to_string());
    }
    for e in crate::series::editions(system, &series)? {
        let Ok(edition) = system.get(&e) else {
            continue;
        };
        if attr(&edition, EDITION, "legacyHash") == Some(hash) {
            if !frozen(&edition) {
                return Err(error(
                    "tpl.no_current",
                    "the template was a draft when it was brought over: no edition was published from it",
                    json!({ "template": series_id, "hint": "publish the draft, then retry the document with the edition in force" }),
                ));
            }
            return Ok((e, edition));
        }
    }
    Err(error(
        "tpl.template_changed",
        "the template was changed after the document was requested",
        json!({ "hint": "the role tpl:steward retries it with the edition in force, or discards it" }),
    ))
}

pub fn render_input(caller: &dyn Host, system: &dyn Host, params: &Value) -> Result<Value, String> {
    render_input_inner(caller, system, params).map_err(drone_error)
}

fn render_input_inner(
    caller: &dyn Host,
    system: &dyn Host,
    params: &Value,
) -> Result<Value, String> {
    let id = required(params, "id", "give the id of the document")?;
    let doc = drone_view(caller, system, id)?;
    if carries(&doc, RENDERING_FAILURE) || legacy::failed_for_good(&doc) {
        return Err(closed(id));
    }
    if has_content(&doc) {
        return Err(content_present(id));
    }
    // an error the module knew when it accepted the request: final, under a fixed id
    if let Some(rejected) = attr(&doc, RENDERING, "rejectedWith") {
        let detail = if has_text(&doc, TEXT_REJECTED) {
            system.text(id, TEXT_REJECTED).unwrap_or_default()
        } else {
            String::new()
        };
        let detail = detail.trim();
        let description = if detail.is_empty() {
            rejected.to_string()
        } else {
            format!("{rejected}: {detail}")
        };
        return Err(error(
            "tpl.rejected",
            &description,
            json!({ "rejectedWith": rejected, "final": true,
                "hint": "report it to the kernel as final; the role tpl:steward then sees the task" }),
        ));
    }
    let (edition_id, edition) = edition_of(system, &doc)?;
    // second line behind the hook `checkRendering`, for what changed after the request
    if attr(&doc, RENDERING, "worker") != Some(worker_of(&edition)) {
        return Err(broken(
            "the rendering names another worker than its edition",
        ));
    }
    if truncated(&edition, "assets") {
        return Err(error(
            "tpl.too_many_assets",
            "the edition has more than 100 assets",
            json!({ "hint": "remove assets the template does not use" }),
        ));
    }
    if !has_text(&doc, TEXT_DATA) {
        return Err(error(
            "tpl.no_data",
            "the rendering holds no data",
            json!({ "hint": "report it to the kernel as final" }),
        ));
    }
    let text = system
        .text(id, TEXT_DATA)
        .map_err(|_| broken("the rendering's data cannot be read"))?;
    if text.len() > MAX_DATA_BYTES {
        return Err(error(
            "tpl.data_too_large",
            "the data of the rendering are larger than 4 MiB",
            json!({ "max": MAX_DATA_BYTES, "hint": "whoever needs the document asks for it with less data" }),
        ));
    }
    let data: Value =
        serde_json::from_str(&text).map_err(|_| broken("the rendering's data are not JSON"))?;
    let today =
        attr(&doc, DOCUMENT, "documentDate").ok_or_else(|| broken("the document has no date"))?;
    let mut task = json!({
        "engine": attr(&edition, EDITION, "engine").unwrap_or("typst"),
        "output": attr(&edition, EDITION, "output").unwrap_or("pdf"),
        "data": data,
        "locale": attr(&edition, EDITION, "locale").unwrap_or("de-DE"),
        "today": today,
        "name": attr(&doc, DOCUMENT, "title").unwrap_or("document"),
    });
    if let Some(s) = attr(&edition, EDITION, "pdfStandard").filter(|s| !s.trim().is_empty()) {
        task["pdfStandard"] = json!(s);
    }
    if let Some(e) = attr(&edition, EDITION, "eInvoice")
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        task["eInvoice"] = json!(e);
    }
    // each input with the sha256 of its content, so that the drone can check what it fetched
    let sha = |v: &Value| v.pointer("/content/sha256").cloned().unwrap_or(Value::Null);
    let mut inputs =
        vec![json!({ "name": "template", "object": edition_id, "sha256": sha(&edition) })];
    let mut assets: Vec<(String, String, Value)> = vec![];
    for aid in refs(&edition, "assets") {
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
            "report failures to the kernel (POST /v1/objects/{id}/fail)",
        ));
    }
    let doc = drone_view(caller, system, id)?;
    if carries(&doc, RENDERING_FAILURE) || legacy::failed_for_good(&doc) {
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
    if attr(&doc, RENDERING, "rejectedWith").is_some() {
        return Err(error(
            "tpl.rejected",
            "the document was rejected when it was requested",
            json!({ "id": id, "hint": "report it to the kernel as final" }),
        ));
    }
    // the file must be what the edition promises
    let (edition_id, edition) = edition_of(system, &doc).map_err(drone_error)?;
    let expected = match attr(&edition, EDITION, "output").unwrap_or("pdf") {
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "odt" => "application/vnd.oasis.opendocument.text",
        _ => "application/pdf",
    };
    if media_type != expected {
        return Err(bad_param(
            "mediaType",
            "the file is not of the edition's output type",
            "send the worker's file with its media type",
        ));
    }
    let title = attr(&doc, DOCUMENT, "title").unwrap_or("Document");
    let filename = clean_filename(
        opt_str(params, "filename")?.unwrap_or(title),
        extension(media_type),
    );
    let worker = attr(&doc, RENDERING, "worker")
        .unwrap_or(WORKER)
        .to_string();
    let tool_version = opt_str(params, "toolVersion")?.map(String::from);
    let engine = attr(&edition, EDITION, "engine").unwrap_or("typst");
    let run = refs(&doc, "run").into_iter().next();
    // The drone's pickup ticket goes into the order unchanged: module code never reads the file,
    // so its size is bounded only by the kernel's upload.
    let mut ops = vec![
        json!({ "op": "content", "id": id, "mediaType": media_type, "filename": filename, "ticket": ticket }),
    ];
    ops.extend(detach_rendering(&doc, id));
    if own_task(&doc) {
        ops.extend(release_task(&doc, id));
    }
    let mut values = json!({
        "dataHash": attr(&doc, RENDERING, "dataHash").unwrap_or(""),
        "engine": engine, "generatedAt": now });
    values["toolVersion"] = json!(tool_version.unwrap_or(worker));
    ops.push(json!({ "op": "attach", "id": id, "type": GENERATED, "values": values }));
    ops.push(
        json!({ "op": "link", "reference": LINK_GENERATED_EDITION, "from": id, "to": edition_id }),
    );
    if let Some(r) = run {
        ops.push(json!({ "op": "link", "reference": LINK_GENERATED_RUN, "from": id, "to": r }));
    }
    system.order(&json!({ "ops": ops, "expectVersions": { id: version(&doc) } }))?;
    let mut answer = json!({ "document": id });
    if let Some(m) = params.get("metrics").filter(|m| m.is_object()) {
        answer["metrics"] = m.clone();
    }
    Ok(answer)
}
