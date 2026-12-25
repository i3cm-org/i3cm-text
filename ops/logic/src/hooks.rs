//! The hooks of the module.
//!
//! `before` hooks, in the identity of the order:
//!
//! * `guardMarker`, on creating or attaching `tpl:Attempt` or `tpl:Resolve`: the two types exist
//!   so that `may(id, "create@…")` can ask for a right on a document; attached, they would answer
//!   `false` for everyone.
//! * `guardRendering`, on attaching `tpl:Rendering` to an existing object: whoever attaches it
//!   must read and write the document, and the document has no content and no `tpl:Generated`.
//! * `guardRenderingWrite`, on `update`, `text` and the links of `tpl:Rendering`, and on `update`
//!   of `tpl:RunPending`: only the module's carrier changes them once written. An account that
//!   holds `write` on `tpl:Rendering` (the drones, for the kernel's failure count) is refused
//!   (`tpl.rendering_readonly`); an account without it cannot change an existing rendering anyway,
//!   so whoever creates a document writes its rendering in the same order.
//! * `guardRunDelete`, on deleting a run: only the carrier (`tpl.run_by_module_only`).
//! * `guardRunCancel`, on attaching `tpl:RunCancel`: only to a run with work left, by its
//!   requester or by whoever may create `tpl:Resolve` there (`tpl.not_requester`).
//!
//! `transaction` hooks, once per page of 100 changed objects at the end of every order, reading
//! with the carrier's handle; what was written only by the carrier is left out:
//!
//! * `checkRendering`: a rendering created or attached is checked in full (series in use, edition
//!   in force, the worker of the edition, the requester among the writers, data within the
//!   limit); any other change to a document with `edition` only on its invariants, so that a new
//!   edition or retiring a series never breaks a later, unrelated order at a waiting document.
//! * `checkEdition`: technique, asset names, only the carrier freezes, number or proof only when
//!   frozen.
//! * `checkTemplate`: `current` names a published edition of the series, at most one draft,
//!   numbers unique, `purpose` unique among the series in use in the room, `retiredBy` a writer.
//! * `checkRun`: runs are written by the carrier only, except attaching `tpl:RunCancel`, the
//!   kernel's failure type and the end of a link when a document of the run is deleted.
//!
//! `after` hooks:
//!
//! * `onFailure`, when the kernel attaches a failure type: the task for the steward (a document)
//!   or for the requester and the role (a run).
//! * `onResolve`, when a failure type or the processing type comes off: takes the module's task
//!   off; after the kernel discarded a document's rendering, leaves the empty document with a
//!   task (nothing is deleted inside the kernel's order).

use std::collections::BTreeSet;

use serde_json::{Value, json};

use crate::parts::{
    failure, failure_subject, failure_task, failure_task_for, own_task, release_task,
    rendering_ties,
};
use crate::request::content_present;
use crate::series::{self, attr_number, converted, current, is_proof, series_of, worker_of};
use crate::view::{attr, carries, frozen, has_content, has_text, part, refs, rooms, version};
use crate::{
    DOCUMENT, EDITION, GENERATED, Host, MAX_DATA_BYTES, RENDERING, RENDERING_FAILURE, RESOLVE,
    RETIRED, ROLE_ADMIN, ROLE_STEWARD, RUN, RUN_CANCEL, RUN_MISSING, RUN_PENDING,
    RUN_PENDING_FAILURE, RUN_REPORT, TASK, TEMPLATE, TEXT_DATA, TEXT_MISSING, TEXT_REJECTED, error,
    required,
};

/// The values of `rejectedWith` that `request` itself writes.
pub const REQUEST_REJECTIONS: [&str; 2] = ["tpl.data_too_large", "tpl.too_many_objects"];
/// Longest text `rejectedDetail`, in characters.
pub const MAX_REJECTED_DETAIL: usize = 1000;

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
    if caller.me() == system.me() {
        return Ok(json!({}));
    }
    if !caller.may(id, &format!("read@{DOCUMENT}")).unwrap_or(false) {
        return Err(no_document(id));
    }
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

fn run_by_module_only(id: &str) -> String {
    error(
        "tpl.run_by_module_only",
        "a run is written only by the module",
        json!({ "run": id, "hint": "start runs with tpl:startRun, cancel them with tpl:cancelRun, retry them with tpl:retryRun" }),
    )
}

/// The texts of `tpl:Rendering`.
const RENDERING_TEXTS: [&str; 3] = [TEXT_DATA, TEXT_REJECTED, crate::legacy::TEXT_ERROR];

/// The object id an address in an operation names, in the canonical form (lower case, with
/// hyphens), when the kernel would read it as a UUID: the forms its UUID parser takes are 32 hex
/// digits, 36 with hyphens, the latter in braces, or after `urn:uuid:` (in any case). Anything
/// else is the local name of an object the order created. The kernel looks up local names first;
/// a local name that has the form of a UUID counts as an object id here, which is the safe side.
pub(crate) fn parse_uuid(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let hyphenated = |h: &[u8]| {
        h.len() == 36
            && h.iter().enumerate().all(|(i, c)| match i {
                8 | 13 | 18 | 23 => *c == b'-',
                _ => c.is_ascii_hexdigit(),
            })
    };
    let hex: Vec<u8> = match b.len() {
        32 if b.iter().all(u8::is_ascii_hexdigit) => b.to_vec(),
        36 if hyphenated(b) => b.iter().copied().filter(|c| *c != b'-').collect(),
        38 if b[0] == b'{' && b[37] == b'}' && hyphenated(&b[1..37]) => {
            b[1..37].iter().copied().filter(|c| *c != b'-').collect()
        }
        45 if b[..9].eq_ignore_ascii_case(b"urn:uuid:") && hyphenated(&b[9..]) => {
            b[9..].iter().copied().filter(|c| *c != b'-').collect()
        }
        _ => return None,
    };
    let h = String::from_utf8(hex).ok()?.to_ascii_lowercase();
    Some(format!(
        "{}-{}-{}-{}-{}",
        &h[..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..]
    ))
}

/// Whether an address in an operation is an object id, not the local name of an object the order
/// created.
fn is_uuid(s: &str) -> bool {
    parse_uuid(s).is_some()
}

pub fn guard_rendering_write(
    caller: &dyn Host,
    system: &dyn Host,
    params: &Value,
) -> Result<Value, String> {
    let id = required(
        params,
        "id",
        "the hook is called by the kernel with the object's id",
    )?;
    if caller.me() == system.me() {
        return Ok(json!({}));
    }
    let hook_type = params
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or(RENDERING);
    let op = params.get("op").unwrap_or(&Value::Null);
    // The kernel runs the hooks on `update` and `text` for every type the object carries: only a
    // write to the guarded part itself counts (not the failure the kernel notes, not a title, a
    // mark or a task at the document).
    let touches = match params.get("on").and_then(Value::as_str) {
        Some("update") => op
            .get("types")
            .and_then(Value::as_object)
            .is_some_and(|m| m.contains_key(hook_type)),
        Some("text") => params
            .get("textType")
            .and_then(Value::as_str)
            .is_some_and(|t| hook_type == RENDERING && RENDERING_TEXTS.contains(&t)),
        _ => true,
    };
    if !touches {
        return Ok(json!({}));
    }
    // An object the order created addresses it by its local name: whoever asks for a document
    // writes its rendering in that order.
    let addressed = ["id", "from"]
        .iter()
        .filter_map(|k| op.get(*k).and_then(Value::as_str))
        .next();
    if addressed.is_some_and(|a| !is_uuid(a)) {
        return Ok(json!({}));
    }
    if hook_type == RUN_PENDING {
        return Err(run_by_module_only(id));
    }
    // Only an account that may write the part type can change a rendering written before; whoever
    // creates a document writes its rendering in that order without this right.
    if caller
        .may(id, &format!("write@{RENDERING}"))
        .unwrap_or(false)
    {
        return Err(error(
            "tpl.rendering_readonly",
            "the rendering of a document is written only by the module",
            json!({ "document": id, "hint": "retry a failed document with tpl:retry, or end it with tpl:discard" }),
        ));
    }
    Ok(json!({}))
}

pub fn guard_run_delete(
    caller: &dyn Host,
    system: &dyn Host,
    params: &Value,
) -> Result<Value, String> {
    let id = required(
        params,
        "id",
        "the hook is called by the kernel with the object's id",
    )?;
    if caller.me() == system.me() {
        return Ok(json!({}));
    }
    Err(run_by_module_only(id))
}

/// Whether the account may end the run: its requester, or whoever may create `tpl:Resolve` there.
pub(crate) fn may_end_run(caller: &dyn Host, run: &Value, id: &str) -> bool {
    refs(run, "requestedBy").iter().any(|r| *r == caller.me())
        || caller
            .may(id, &format!("create@{RESOLVE}"))
            .unwrap_or(false)
}

pub(crate) fn not_requester(id: &str) -> String {
    error(
        "tpl.not_requester",
        "only the account that started the run, or a steward there, may do this",
        json!({ "run": id, "hint": "ask the account that started the run, or a steward of its room" }),
    )
}

pub fn guard_run_cancel(
    caller: &dyn Host,
    system: &dyn Host,
    params: &Value,
) -> Result<Value, String> {
    let Some(id) = params.get("id").and_then(Value::as_str) else {
        // a new object with the type: only the carrier creates runs (`checkRun`)
        return Ok(json!({}));
    };
    if caller.me() == system.me() {
        return Ok(json!({}));
    }
    let run = system.get(id).map_err(|_| not_requester(id))?;
    if !carries(&run, RUN_PENDING) {
        return Err(error(
            "tpl.bad_run",
            "the run has no work left to cancel",
            json!({ "run": id, "hint": "tpl:runState tells how far the run is" }),
        ));
    }
    if !may_end_run(caller, &run, id) {
        return Err(not_requester(id));
    }
    Ok(json!({}))
}

// ----- transaction hooks -----

/// One entry of `changed`.
struct Change<'a> {
    id: &'a str,
    kinds: BTreeSet<&'a str>,
    attached: Vec<&'a str>,
    detached: Vec<&'a str>,
    deleted: bool,
    by: Vec<&'a str>,
}

fn strs(v: &Value) -> Vec<&str> {
    match v {
        Value::String(s) => vec![s.as_str()],
        Value::Array(a) => a.iter().filter_map(Value::as_str).collect(),
        _ => vec![],
    }
}

fn changes(params: &Value) -> Vec<Change<'_>> {
    params
        .get("changed")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|c| {
            Some(Change {
                id: c.get("id")?.as_str()?,
                kinds: strs(&c["kinds"]).into_iter().collect(),
                attached: strs(&c["attached"]),
                detached: strs(&c["detached"]),
                deleted: c.get("deleted").and_then(Value::as_bool) == Some(true),
                by: strs(&c["by"]),
            })
        })
        .collect()
}

impl Change<'_> {
    /// Written by the carrier alone.
    fn carrier_only(&self, carrier: &str) -> bool {
        !self.by.is_empty() && self.by.iter().all(|b| *b == carrier)
    }
}

fn broken(id: &str, reason: &str, description: &str) -> String {
    error(
        "tpl.broken_rendering",
        description,
        json!({ "document": id, "reason": reason,
            "hint": "set tpl:Rendering as tpl:request does, or ask for the document with tpl:request" }),
    )
}

fn sha256(text: &str) -> String {
    use sha2::{Digest, Sha256};
    let hash = Sha256::digest(text.as_bytes());
    format!(
        "sha256:{}",
        hash.iter().map(|b| format!("{b:02x}")).collect::<String>()
    )
}

/// The one id at an end, or `None`.
fn one(view: &Value, end: &str) -> Option<String> {
    match refs(view, end).as_slice() {
        [x] => Some(x.clone()),
        _ => None,
    }
}

pub fn check_rendering(system: &dyn Host, params: &Value) -> Result<Value, String> {
    let carrier = system.me();
    for c in changes(params) {
        if c.deleted || c.carrier_only(&carrier) {
            continue;
        }
        // deleted, or the part taken off again in the same order: nothing to check
        let Ok(view) = system.get(c.id) else {
            continue;
        };
        if part(&view, RENDERING).is_none() {
            continue;
        }
        let full = c.kinds.contains("create")
            || (c.kinds.contains("attach") && c.attached.contains(&RENDERING));
        if full {
            check_new_rendering(system, &view, &c)?;
        } else {
            check_invariants(system, &view, &c)?;
        }
    }
    Ok(json!({}))
}

fn rejected_detail_fits(system: &dyn Host, view: &Value, id: &str) -> Result<(), String> {
    if has_text(view, TEXT_REJECTED)
        && system.text(id, TEXT_REJECTED)?.chars().count() > MAX_REJECTED_DETAIL
    {
        return Err(broken(
            id,
            "rejectedDetail",
            "the text rejectedDetail is longer than 1000 characters",
        ));
    }
    Ok(())
}

fn check_new_rendering(system: &dyn Host, view: &Value, c: &Change<'_>) -> Result<(), String> {
    let id = c.id;
    let Some(series_id) = one(view, "template") else {
        return Err(broken(
            id,
            "template",
            "the rendering does not name exactly one template",
        ));
    };
    let series = match system.get(&series_id) {
        Ok(t) if part(&t, TEMPLATE).is_some() => t,
        _ => return Err(broken(id, "template", "the rendering names no template")),
    };
    if !converted(&series) {
        return Err(series::not_converted(&series_id));
    }
    if carries(&series, RETIRED) {
        return Err(series::series_retired(&series_id));
    }
    let Some(in_force) = current(&series) else {
        return Err(series::no_current(&series_id));
    };
    let Some(edition_id) = one(view, "edition") else {
        return Err(broken(
            id,
            "edition",
            "the rendering does not name exactly one edition",
        ));
    };
    if edition_id != in_force {
        return Err(error(
            "tpl.edition_not_current",
            "the rendering names another edition than the one in force",
            json!({ "document": id, "edition": edition_id, "current": in_force,
                "hint": "ask for the document again: a new request takes the edition in force" }),
        ));
    }
    let edition = system
        .get(&edition_id)
        .map_err(|_| broken(id, "edition", "the edition cannot be read"))?;
    if attr(view, RENDERING, "worker") != Some(worker_of(&edition)) {
        return Err(broken(
            id,
            "worker",
            "the rendering names another worker than its edition",
        ));
    }
    match one(view, "requestedBy") {
        Some(r) if c.by.contains(&r.as_str()) => {}
        _ => {
            return Err(broken(
                id,
                "requestedBy",
                "the rendering does not name the account that asked as its requester",
            ));
        }
    }
    if part(view, RENDERING)
        .and_then(|p| p.get("proof"))
        .is_some_and(|p| !p.is_null())
    {
        return Err(broken(id, "proof", "only the module asks for a proof"));
    }
    if !refs(view, "run").is_empty() {
        return Err(broken(
            id,
            "run",
            "only the module makes documents of a run",
        ));
    }
    if crate::legacy::rendering_has_legacy(view) {
        return Err(broken(
            id,
            "legacy",
            "the rendering carries fields of an earlier version",
        ));
    }
    rejected_detail_fits(system, view, id)?;
    match attr(view, RENDERING, "rejectedWith") {
        Some(r) if !REQUEST_REJECTIONS.contains(&r) => Err(broken(
            id,
            "rejectedWith",
            "rejectedWith names an error that a request does not give",
        )),
        Some(_) if has_text(view, TEXT_DATA) => Err(broken(
            id,
            "rejectedWith",
            "a rendering rejected at a limit holds no data",
        )),
        Some(_) => Ok(()),
        None => {
            if !has_text(view, TEXT_DATA) {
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
            Ok(())
        }
    }
}

fn check_invariants(system: &dyn Host, view: &Value, c: &Change<'_>) -> Result<(), String> {
    let id = c.id;
    // documents without an edition (the stock before or after its conversion) are left out
    if refs(view, "edition").is_empty() {
        if refs(view, "requestedBy").len() > 1 {
            return Err(broken(
                id,
                "requestedBy",
                "the rendering names more than one requester",
            ));
        }
        return Ok(());
    }
    let Some(series_id) = one(view, "template") else {
        return Err(broken(
            id,
            "template",
            "the rendering does not name exactly one template",
        ));
    };
    let Some(edition_id) = one(view, "edition") else {
        return Err(broken(
            id,
            "edition",
            "the rendering does not name exactly one edition",
        ));
    };
    let edition = system
        .get(&edition_id)
        .map_err(|_| broken(id, "edition", "the edition cannot be read"))?;
    let proof_doc = part(view, RENDERING)
        .and_then(|p| p.get("proof"))
        .and_then(Value::as_bool)
        == Some(true);
    let fits = part(&edition, EDITION).is_some()
        && frozen(&edition)
        && series_of(&edition).as_deref() == Some(series_id.as_str())
        && if proof_doc {
            is_proof(&edition)
        } else {
            attr_number(&edition).is_some()
        };
    if !fits {
        return Err(broken(
            id,
            "edition",
            "the rendering names no published edition of its template",
        ));
    }
    if attr(view, RENDERING, "worker") != Some(worker_of(&edition)) {
        return Err(broken(
            id,
            "worker",
            "the rendering names another worker than its edition",
        ));
    }
    if refs(view, "requestedBy").len() > 1 {
        return Err(broken(
            id,
            "requestedBy",
            "the rendering names more than one requester",
        ));
    }
    rejected_detail_fits(system, view, id)?;
    if c.kinds.contains("text")
        && let Some(hash) = attr(view, RENDERING, "dataHash")
    {
        let text = if has_text(view, TEXT_DATA) {
            system.text(id, TEXT_DATA)?
        } else {
            String::new()
        };
        if sha256(&text) != hash {
            return Err(broken(
                id,
                "dataHash",
                "the data of the rendering do not match its dataHash",
            ));
        }
    }
    Ok(())
}

pub(crate) fn broken_template(id: &str, reason: &str, description: &str, hint: &str) -> String {
    error(
        "tpl.broken_template",
        description,
        json!({ "id": id, "reason": reason, "hint": hint }),
    )
}

pub fn check_edition(system: &dyn Host, params: &Value) -> Result<Value, String> {
    let carrier = system.me();
    for c in changes(params) {
        if c.deleted {
            continue;
        }
        let Ok(view) = system.get(c.id) else {
            continue;
        };
        if part(&view, EDITION).is_none() {
            continue;
        }
        if refs(&view, "template").len() != 1 {
            return Err(broken_template(
                c.id,
                "template",
                "an edition belongs to exactly one template",
                "link the edition to its template",
            ));
        }
        if let Some((reason, description, hint)) =
            series::technique_findings(&view).into_iter().next()
        {
            return Err(broken_template(c.id, reason, description, hint));
        }
        series::assets(system, &view)?;
        let number = attr_number(&view).is_some();
        let proof = is_proof(&view);
        if c.kinds.contains("freeze") && !c.carrier_only(&carrier) {
            return Err(error(
                "tpl.publish_only",
                "an edition is frozen only by publishing it",
                json!({ "edition": c.id, "hint": "use tpl:publish or tpl:proof" }),
            ));
        }
        if frozen(&view) {
            if number == proof {
                return Err(broken_template(
                    c.id,
                    "number",
                    "a frozen edition has either a number or is a proof",
                    "publish editions with tpl:publish",
                ));
            }
        } else if number || proof {
            return Err(broken_template(
                c.id,
                "number",
                "a draft has neither a number nor is it a proof",
                "leave number and proof to tpl:publish and tpl:proof",
            ));
        }
    }
    Ok(json!({}))
}

pub fn check_template(system: &dyn Host, params: &Value) -> Result<Value, String> {
    let hook_type = params.get("type").and_then(Value::as_str).unwrap_or("");
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for c in changes(params) {
        if c.deleted {
            continue;
        }
        let Ok(view) = system.get(c.id) else {
            continue;
        };
        let series_id = if hook_type == EDITION {
            match series_of(&view) {
                Some(s) => s,
                None => continue,
            }
        } else {
            c.id.to_string()
        };
        if hook_type != EDITION
            && c.attached.contains(&RETIRED)
            && let Some(by) = refs(&view, "retiredBy").first()
            && !c.by.contains(&by.as_str())
        {
            return Err(broken_template(
                c.id,
                "retiredBy",
                "retiredBy names another account than the one that retired the template",
                "use tpl:retire",
            ));
        }
        if !seen.insert(series_id.clone()) {
            continue;
        }
        let Ok(series) = system.get(&series_id) else {
            continue;
        };
        if part(&series, TEMPLATE).is_none() {
            continue;
        }
        check_series(system, &series_id, &series)?;
    }
    Ok(json!({}))
}

fn check_series(system: &dyn Host, id: &str, series: &Value) -> Result<(), String> {
    if let Some(cur) = refs(series, "current").first() {
        let ok = system.get(cur).is_ok_and(|e| {
            part(&e, EDITION).is_some()
                && frozen(&e)
                && attr_number(&e).is_some()
                && !is_proof(&e)
                && series_of(&e).as_deref() == Some(id)
        });
        if !ok || refs(series, "current").len() > 1 {
            return Err(broken_template(
                id,
                "current",
                "current names no published edition of this template",
                "publish an edition with tpl:publish; it becomes current",
            ));
        }
    }
    let mut drafts = 0;
    let mut numbers: BTreeSet<i64> = BTreeSet::new();
    for e in series::editions(system, series)? {
        let Ok(ev) = system.get(&e) else { continue };
        if !frozen(&ev) {
            drafts += 1;
        } else if let Some(n) = attr_number(&ev)
            && !is_proof(&ev)
            && !numbers.insert(n)
        {
            return Err(broken_template(
                id,
                "number",
                "two editions of the template have the same number",
                "publish editions with tpl:publish",
            ));
        }
    }
    if drafts > 1 {
        return Err(error(
            "tpl.draft_exists",
            "the template has a draft already",
            json!({ "template": id, "hint": "change the draft there is (tpl:draft returns it), or discard it with tpl:discardDraft" }),
        ));
    }
    let purpose = attr(series, TEMPLATE, "purpose")
        .map(str::trim)
        .filter(|p| !p.is_empty());
    if let Some(p) = purpose
        && !carries(series, RETIRED)
    {
        let mine = rooms(series);
        let found = system.query(TEMPLATE, &json!({ "equals": { "purpose": p } }))?;
        let items = match &found {
            Value::Array(a) => a.clone(),
            other => other
                .get("items")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default(),
        };
        for item in items {
            let Some(other) = item.get("id").and_then(Value::as_str) else {
                continue;
            };
            if other == id {
                continue;
            }
            let Ok(ov) = system.get(other) else { continue };
            // a template of 0.4 not brought over yet is in no use: `upgradeStock` checks it
            // when it brings it over
            if carries(&ov, RETIRED) || !crate::series::converted(&ov) {
                continue;
            }
            if rooms(&ov).iter().any(|r| mine.contains(r)) {
                return Err(error(
                    "tpl.purpose_taken",
                    "another template in use in this room has the same purpose",
                    json!({ "template": id, "other": other, "purpose": p,
                        "hint": "give another purpose, or retire the other template" }),
                ));
            }
        }
    }
    Ok(())
}

pub fn check_run(system: &dyn Host, params: &Value) -> Result<Value, String> {
    let carrier = system.me();
    const KERNEL_TYPES: [&str; 3] = [RUN_PENDING_FAILURE, TASK, crate::DEADLINE];
    for c in changes(params) {
        if c.deleted || c.carrier_only(&carrier) {
            continue;
        }
        if c.kinds.contains("create") {
            return Err(run_by_module_only(c.id));
        }
        let only = |k: &[&str]| c.kinds.iter().all(|x| k.contains(x));
        let cancel = c.kinds.len() == 1
            && c.kinds.contains("attach")
            && c.attached == [RUN_CANCEL]
            && c.detached.is_empty();
        // the kernel attaches or takes off its failure type; the module's `after` hooks write the
        // task and the state of the run in the same transaction as the carrier. Who the kernel
        // names in `by` is not relied on.
        let failure = c
            .attached
            .iter()
            .chain(c.detached.iter())
            .any(|t| *t == RUN_PENDING_FAILURE);
        let kernel = failure
            && (c.by.iter().any(|b| *b == carrier)
                || (only(&["attach", "detach"])
                    && c.attached
                        .iter()
                        .chain(c.detached.iter())
                        .all(|t| KERNEL_TYPES.contains(t))));
        let unlink = c.kinds.len() == 1 && c.kinds.contains("unlink");
        if !(cancel || kernel || unlink) {
            return Err(run_by_module_only(c.id));
        }
    }
    Ok(json!({}))
}

// ----- after hooks -----

/// The name of a series, for the subject of a task.
fn series_name(system: &dyn Host, view: &Value) -> String {
    refs(view, "template")
        .into_iter()
        .next()
        .and_then(|t| system.get(&t).ok())
        .and_then(|t| attr(&t, TEMPLATE, "name").map(String::from))
        .unwrap_or_default()
}

pub fn on_failure(system: &dyn Host, params: &Value) -> Result<Value, String> {
    let id = required(
        params,
        "id",
        "the hook is called by the kernel with the object's id",
    )?;
    let type_name = params.get("typeName").and_then(Value::as_str).unwrap_or("");
    let Ok(view) = system.get(id) else {
        return Ok(json!({}));
    };
    let ops = match type_name {
        RENDERING_FAILURE => {
            let Some(f) = failure(&view, RENDERING_FAILURE) else {
                return Ok(json!({}));
            };
            failure_task(
                &view,
                id,
                &failure_subject(&series_name(system, &view), &f.error_id),
            )
        }
        RUN_PENDING_FAILURE => {
            let Some(f) = failure(&view, RUN_PENDING_FAILURE) else {
                return Ok(json!({}));
            };
            let missing = run_missing(system, &view, id);
            let reasons: Vec<String> = missing
                .iter()
                .filter_map(|m| m.get("reason").and_then(Value::as_str).map(String::from))
                .collect();
            let for_requester = reasons
                .iter()
                .any(|r| r == "missing_data" || r == "data_failed");
            let for_admin = matches!(
                f.error_id.as_str(),
                "tpl.mark_denied" | "tpl.no_target_rights"
            ) || (!reasons.is_empty()
                && reasons.iter().all(|r| r == "not_readable"));
            let subject = failure_subject(&series_name(system, &view), &f.error_id);
            if for_requester {
                failure_task_for(
                    &view,
                    id,
                    &subject,
                    ROLE_STEWARD,
                    &refs(&view, "requestedBy"),
                )
            } else if for_admin {
                failure_task_for(&view, id, &subject, ROLE_ADMIN, &[])
            } else {
                failure_task_for(&view, id, &subject, ROLE_STEWARD, &[])
            }
        }
        _ => return Ok(json!({})),
    };
    if !ops.is_empty() {
        system.order(&json!({ "ops": ops, "expectVersions": { id: version(&view) } }))?;
    }
    Ok(json!({}))
}

/// The entries of `tpl:RunMissing` (`[{id, reason, …}]`), as far as they can be read.
pub(crate) fn run_missing(system: &dyn Host, view: &Value, id: &str) -> Vec<Value> {
    if !carries(view, RUN_MISSING) || !has_text(view, TEXT_MISSING) {
        return vec![];
    }
    system
        .text(id, TEXT_MISSING)
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
}

/// The subject of the task at an empty document the kernel discarded.
pub const EMPTY_DOCUMENT: &str =
    "empty document after a discard: whoever may delete documents in its room deletes it";

/// A document whose rendering the kernel discarded. The module deletes nothing inside the
/// kernel's order: other modules' hooks of that order still read the document (a hook that
/// deleted it failed the whole discard with `object.not_found`). An empty one keeps the task
/// written when the discard began (see `on_resolve`), written now if it is missing; whoever may
/// delete documents in its room deletes it. One with a file stays as it is, without the
/// module's task.
fn end_discarded(system: &dyn Host, view: &Value, id: &str) -> Result<(), String> {
    let empty = !has_content(view) && !carries(view, GENERATED);
    let ops = if empty {
        if own_task(view) && attr(view, TASK, "subject") == Some(EMPTY_DOCUMENT) {
            vec![]
        } else {
            failure_task(view, id, EMPTY_DOCUMENT)
        }
    } else if own_task(view) {
        release_task(view, id)
    } else {
        vec![]
    };
    if !ops.is_empty() {
        system.order(&json!({ "ops": ops, "expectVersions": { id: version(view) } }))?;
    }
    Ok(())
}

pub fn on_resolve(
    caller: &dyn Host,
    system: &dyn Host,
    params: &Value,
    now: &str,
) -> Result<Value, String> {
    let id = required(
        params,
        "id",
        "the hook is called by the kernel with the object's id",
    )?;
    let type_name = params.get("typeName").and_then(Value::as_str).unwrap_or("");
    let carrier = system.me();
    let Ok(view) = system.get(id) else {
        return Ok(json!({}));
    };
    // The kernel's discard notes its resolution in the failure first, while the rendering still
    // hangs on the document; then it takes the failure off and detaches the rendering as it is,
    // without its links. So the rendering's links, texts and marker types end now, else the
    // detach would leave links of a type the document no longer carries and the kernel refuses
    // the whole order. An empty document gets its task now as well (a task's role needs a type
    // of the module on the object); it is not deleted in this order. Only the kernel's update of
    // the failure names its resolution, so writes of this hook do not come back here.
    if params.get("on").and_then(Value::as_str) == Some("update") {
        let discarding = params
            .pointer(&format!("/op/types/{RENDERING_FAILURE}/resolution"))
            .and_then(Value::as_str)
            == Some("discarded");
        if discarding && carries(&view, RENDERING) {
            let mut ops = rendering_ties(&view, id);
            if !has_content(&view) && !carries(&view, GENERATED) {
                ops.extend(failure_task(&view, id, EMPTY_DOCUMENT));
            }
            if !ops.is_empty() {
                system.order(&json!({ "ops": ops, "expectVersions": { id: version(&view) } }))?;
            }
        }
        return Ok(json!({}));
    }
    match type_name {
        // The kernel took the failure off: on "retry" and, as its first step, on "discard". The
        // module's task ends; a discard goes on with taking the rendering off (below).
        RENDERING_FAILURE if !carries(&view, RENDERING_FAILURE) => {
            if !carries(&view, RENDERING) {
                end_discarded(system, &view, id)?;
            } else if own_task(&view) && attr(&view, TASK, "subject") != Some(EMPTY_DOCUMENT) {
                let ops = release_task(&view, id);
                system.order(&json!({ "ops": ops, "expectVersions": { id: version(&view) } }))?;
            }
        }
        // The rendering was taken off by someone else than the module: the kernel's "discard"
        // (no profile may detach it). Whose identity `by` names is not relied on.
        RENDERING if caller.me() != carrier && !carries(&view, RENDERING) => {
            end_discarded(system, &view, id)?;
        }
        // the kernel's retry of a run: it goes on from where it stopped
        RUN_PENDING_FAILURE if !carries(&view, RUN_PENDING_FAILURE) => {
            let mut ops = vec![];
            if carries(&view, RUN_PENDING) {
                ops.extend(crate::run::reset_ops(&view, id));
            }
            if own_task(&view) {
                ops.extend(release_task(&view, id));
            }
            if !ops.is_empty() {
                system.order(&json!({ "ops": ops, "expectVersions": { id: version(&view) } }))?;
            }
        }
        // the kernel's discard of a run's work: the run is closed
        RUN_PENDING if caller.me() != carrier && part(&view, RUN).is_some() => {
            let mut ops = vec![];
            if !carries(&view, RUN_REPORT) {
                ops.push(crate::run::report_op(&view, id, "closed", now));
            }
            if carries(&view, RUN_CANCEL) {
                ops.push(json!({ "op": "detach", "id": id, "type": RUN_CANCEL }));
            }
            if own_task(&view) {
                ops.extend(release_task(&view, id));
            }
            if !ops.is_empty() {
                system.order(&json!({ "ops": ops, "expectVersions": { id: version(&view) } }))?;
            }
        }
        _ => {}
    }
    Ok(json!({}))
}

#[cfg(test)]
mod uuid_forms {
    use super::parse_uuid;

    #[test]
    fn every_form_the_kernel_reads() {
        let c = "0b6e4f1a-2c3d-4e5f-8a9b-0c1d2e3f4a5b";
        for s in [
            c.to_string(),
            c.to_uppercase(),
            c.replace('-', ""),
            c.replace('-', "").to_uppercase(),
            format!("{{{c}}}"),
            format!("urn:uuid:{c}"),
            format!("URN:UUID:{}", c.to_uppercase()),
        ] {
            assert_eq!(parse_uuid(&s).as_deref(), Some(c), "{s}");
        }
        for s in [
            "d",
            "doc1",
            "0b6e4f1a2c3d4e5f8a9b0c1d2e3f4a5",
            "0b6e4f1a-2c3d-4e5f-8a9b-0c1d2e3f4a5g",
            "{0b6e4f1a2c3d4e5f8a9b0c1d2e3f4a5b}",
            "urn:uuid:0b6e4f1a2c3d4e5f8a9b0c1d2e3f4a5b",
            "urn:uid:0b6e4f1a-2c3d-4e5f-8a9b-0c1d2e3f4a5b",
            "0b6e4f1a-2c3d4e5f-8a9b-0c1d-2e3f4a5b",
        ] {
            assert_eq!(parse_uuid(s), None, "{s}");
        }
    }
}
