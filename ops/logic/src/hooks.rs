//! The hooks of the module.
//!
//! `before` hooks, in the identity of the order:
//!
//! * `guardMarker`, on creating or attaching `tpl:Attempt`, `tpl:RunAttempt` or `tpl:Resolve`:
//!   the types exist so that `may(id, "create@…")` can ask for a right on a document or a run
//!   (and the kernel lets whoever may create them lock by filter); attached, they would answer
//!   `false` for everyone.
//! * `guardRendering`, on attaching `tpl:Rendering` to an existing object: whoever attaches it
//!   must read and write the document, and the document has no content and no `tpl:Generated`.
//! * `guardRunWrite`, on every write at a run: only the module's carrier writes its parts
//!   (`tpl:Run`, `tpl:RunPending`, `tpl:RunMissing`, `tpl:RunReport`); a task or a mark at the run
//!   is free (`tpl.run_by_module_only`).
//! * `guardRunDelete`, on deleting a run: only the carrier (`tpl.run_by_module_only`).
//! * `guardEditionDelete`, on deleting or hiding an edition: a frozen one (published or proof)
//!   only the carrier (`tpl.edition_frozen`); an edition the carrier cannot read is refused with
//!   the kernel's error.
//! * `guardTemplateDelete`, on deleting a series: one with a frozen edition only the carrier
//!   (`tpl.series_published`).
//! * `guardRunCancel`, on attaching `tpl:RunCancel`: only to a run with work left, by its
//!   requester or by whoever may create `tpl:Resolve` there (`tpl.not_requester`).
//! * `guardAsset`, on attaching a type to an object that carries `tpl:Asset` or attaching
//!   `tpl:Asset`, and on linking the ends `edition` and `template` of `tpl:Asset`: no object is
//!   both an asset and a series, an edition, a run, a rendering, a made document (`tpl:Generated`)
//!   or the module's configuration (`tpl:Config`) (`tpl.asset_protected`). An asset is a part of
//!   its edition, and the kernel deletes parts with their whole over the module's own part
//!   references without this module's hooks: such an object would go with a draft its author
//!   deletes. `guardEditionDelete` and `guardTemplateDelete` refuse, for the carrier as well, to
//!   delete a whole with such an object among its assets.
//!
//! `transaction` hooks, once per page of 100 changed objects at the end of every order, reading
//! with the carrier's handle; what was written only by the carrier is left out:
//!
//! * `checkRendering`: a rendering created or attached is checked in full (series in use, edition
//!   in force, the worker of the edition, the requester among the writers, data within the
//!   limit); any other change to a document with `edition` only on its invariants, so that a new
//!   edition or retiring a series never breaks a later, unrelated order at a waiting document.
//! * `checkEdition`: technique, asset names, only the carrier freezes, number or proof only when
//!   frozen, never also an asset.
//! * `checkTemplate`: `current` names a published edition of the series, at most one draft,
//!   numbers unique, `purpose` unique among the series in use in the room, `retiredBy` a writer,
//!   never also an asset.
//! * `checkAsset`: an asset written past the carrier is none of the types `guardAsset` keeps
//!   (`checkEdition`, `checkTemplate` and `checkRendering` check the same on their objects).
//! * `checkRun`: a run is created by the carrier only, and `tpl:RunPending` comes off past the
//!   carrier only with the kernel's failure type (the failure list discards the run); what else
//!   only the carrier writes, `guardRunWrite` refuses before the write.
//!
//! `after` hooks:
//!
//! * `onFailure`, when the kernel attaches a failure type: the task for the steward (a document)
//!   or for the requester and the role (a run).
//! * `onResolve`, when a failure type or the processing type comes off: takes the module's task
//!   off; after the kernel discarded a document's rendering, leaves the empty document with a
//!   task (nothing is deleted inside the kernel's order); after a retry of a document the module
//!   rejected, makes it from the edition in force again where the reason can be mended. It reads
//!   nothing for an ordinary write.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use serde_json::{Value, json};

use crate::parts::{
    failure, failure_subject, failure_task, failure_task_for, own_task, release_task,
    rendering_ties,
};
use crate::request::content_present;
use crate::series::{self, attr_number, converted, current, is_proof, series_of, worker_of};
use crate::view::{attr, carries, frozen, has_content, has_text, part, refs, rooms, version};
use crate::{
    ASSET, CONFIG, DOCUMENT, EDITION, GENERATED, Host, MAX_DATA_BYTES, RENDERING,
    RENDERING_FAILURE, RESOLVE, RETIRED, ROLE_ADMIN, ROLE_STEWARD, RUN, RUN_CANCEL, RUN_MISSING,
    RUN_PENDING, RUN_PENDING_FAILURE, RUN_REPORT, TASK, TEMPLATE, TEXT_DATA, TEXT_MARK,
    TEXT_MISSING, TEXT_REJECTED, TEXT_SELECTED, TEXT_SELECTION, error, required,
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

/// The parts of a run that only the module's carrier writes.
const RUN_PARTS: [&str; 4] = [RUN, RUN_PENDING, RUN_MISSING, RUN_REPORT];
/// The texts of those parts.
const RUN_TEXTS: [&str; 4] = [TEXT_SELECTED, TEXT_SELECTION, TEXT_MARK, TEXT_MISSING];

/// `before` hook at `tpl:Run` on `create`, `attach`, `detach`, `update`, `text` and the links
/// `template`, `edition`, `requestedBy`: only the module's carrier writes the parts of a run. The
/// kernel calls it for every write at a run, whichever part it touches; writes to other parts (a
/// task, a mark, the failure the kernel notes, `tpl:RunCancel`, which `guardRunCancel` decides)
/// pass.
pub fn guard_run_write(
    caller: &dyn Host,
    system: &dyn Host,
    params: &Value,
) -> Result<Value, String> {
    if caller.me() == system.me() {
        return Ok(json!({}));
    }
    let id = params.get("id").and_then(Value::as_str).unwrap_or("");
    let op = params.get("op").unwrap_or(&Value::Null);
    let names_part = |t: &str| RUN_PARTS.contains(&t);
    let touches = match params.get("on").and_then(Value::as_str) {
        // a run is created only by `startRun`; attaching `tpl:Run` runs this hook as well
        Some("create") => true,
        Some("attach") => params
            .get("typeName")
            .and_then(Value::as_str)
            .is_some_and(names_part),
        // taking `tpl:RunPending` off is how the kernel's failure list discards a failed run,
        // after it took its failure type off: `checkRun` decides it at the end
        Some("detach") => params
            .get("typeName")
            .and_then(Value::as_str)
            .is_some_and(|t| names_part(t) && t != RUN_PENDING),
        Some("update") => op
            .get("types")
            .and_then(Value::as_object)
            .is_some_and(|m| m.keys().any(|t| names_part(t))),
        Some("text") => params
            .get("textType")
            .and_then(Value::as_str)
            .is_some_and(|t| RUN_TEXTS.contains(&t)),
        // the hook is declared only on the ends of the run itself
        Some("link") | Some("unlink") => true,
        _ => false,
    };
    if touches {
        return Err(run_by_module_only(id));
    }
    Ok(json!({}))
}

/// Before hook at `tpl:Rendering` (`update`, and `link`/`unlink` at the ends `run` and
/// `requestedBy`): past the carrier, a rendering keeps its `proof`, `rejectedWith` and requester
/// once written, and no document is linked to a run or taken off it. Whoever creates a document
/// writes them in that order (the object has a local name there); whoever attaches the part by
/// hand to a document that exists may name its first requester. `checkRendering` checks the rest.
pub fn guard_rendering_fields(
    caller: &dyn Host,
    system: &dyn Host,
    params: &Value,
) -> Result<Value, String> {
    if caller.me() == system.me() {
        return Ok(json!({}));
    }
    let id = params.get("id").and_then(Value::as_str).unwrap_or("");
    let op = params.get("op").unwrap_or(&Value::Null);
    let by_id = ["id", "from"]
        .iter()
        .filter_map(|k| op.get(*k).and_then(Value::as_str))
        .next()
        .is_some_and(is_uuid);
    let end = params.get("end").and_then(Value::as_str).unwrap_or("");
    let refused = match params.get("on").and_then(Value::as_str) {
        Some("update") => {
            by_id
                && op
                    .pointer(&format!("/types/{RENDERING}"))
                    .and_then(Value::as_object)
                    .is_some_and(|m| m.keys().any(|k| k == "proof" || k == "rejectedWith"))
        }
        Some("link") | Some("unlink") if end == "run" => true,
        Some("link") => {
            by_id
                && system
                    .get(id)
                    .is_ok_and(|v| !refs(&v, "requestedBy").is_empty())
        }
        Some("unlink") => by_id,
        _ => false,
    };
    if refused {
        return Err(error(
            "tpl.rendering_by_module_only",
            "proof, rejectedWith, the run and the requester of a document are set only when it is asked for",
            json!({ "document": id, "hint": "ask for a new document with tpl:request, or retry or discard this one" }),
        ));
    }
    Ok(json!({}))
}

/// Whether `s` is an object id in one of the forms the kernel reads (36 characters with hyphens,
/// 32 hex digits, in braces, after `urn:uuid:`), and not the local name of an object the order
/// creates.
fn is_uuid(s: &str) -> bool {
    let hyphenated = |h: &[u8]| {
        h.len() == 36
            && h.iter().enumerate().all(|(i, c)| match i {
                8 | 13 | 18 | 23 => *c == b'-',
                _ => c.is_ascii_hexdigit(),
            })
    };
    let b = s.as_bytes();
    match b.len() {
        32 => b.iter().all(u8::is_ascii_hexdigit),
        36 => hyphenated(b),
        38 => b[0] == b'{' && b[37] == b'}' && hyphenated(&b[1..37]),
        45 => b[..9].eq_ignore_ascii_case(b"urn:uuid:") && hyphenated(&b[9..]),
        _ => false,
    }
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

/// Before deleting or hiding an edition: a published edition or a proof (frozen) is the record of
/// the documents made from it and is deleted or hidden by nobody but the carrier
/// (`tpl.edition_frozen`). The kernel lets a frozen object be deleted as a whole since
/// 0.13.0-alpha.2; before, it refused. A hidden edition is left out of the lists the module reads
/// (the ends of its series among them), so `guardTemplateDelete` would not see it. On delete, for
/// the carrier as well: no asset of the edition is an object that is never an asset
/// ([`protected_parts`]).
pub fn guard_edition_delete(
    caller: &dyn Host,
    system: &dyn Host,
    params: &Value,
) -> Result<Value, String> {
    let id = required(
        params,
        "id",
        "the hook is called by the kernel with the object's id",
    )?;
    let carrier = caller.me() == system.me();
    let delete = params.get("on").and_then(Value::as_str) != Some("hide");
    if carrier && !delete {
        return Ok(json!({}));
    }
    // only an edition the carrier reads as a draft goes; a read that fails refuses
    let view = system.get(id)?;
    if delete {
        protected_parts(system, id, &view)?;
    }
    if carrier {
        return Ok(json!({}));
    }
    if frozen(&view) {
        return Err(error(
            "tpl.edition_frozen",
            "a published edition or a proof is neither deleted nor hidden",
            json!({ "edition": id,
                "hint": "retire the series to stop its use; a draft is deleted with discardDraft" }),
        ));
    }
    Ok(json!({}))
}

/// Before deleting a series: while it has a published edition or a proof (frozen), nobody but the
/// carrier deletes it (`tpl.series_published`). Since kernel 0.13.0-alpha.2 a frozen edition no
/// longer holds the series it needs, so the delete would leave published editions without their
/// series. For the carrier as well: no asset of the series (end `template` of 0.4) is an object
/// that is never an asset ([`protected_parts`]).
pub fn guard_template_delete(
    caller: &dyn Host,
    system: &dyn Host,
    params: &Value,
) -> Result<Value, String> {
    let id = required(
        params,
        "id",
        "the hook is called by the kernel with the object's id",
    )?;
    let view = system.get(id)?;
    protected_parts(system, id, &view)?;
    if caller.me() == system.me() {
        return Ok(json!({}));
    }
    for e in series::editions(system, &view)? {
        if frozen(&system.get(&e)?) {
            return Err(error(
                "tpl.series_published",
                "a series with a published edition or a proof is never deleted",
                json!({ "template": id, "edition": e,
                    "hint": "retire the series to stop its use" }),
            ));
        }
    }
    Ok(json!({}))
}

/// The types whose objects are never an asset (`tpl:Asset`). An asset is a part of the edition or
/// series its ends `edition` and `template` name (`@partOf`), and the kernel deletes the parts of a
/// whole along with it over these references without running this module's hooks: an object of
/// these types carrying `tpl:Asset` would go with a draft its author deletes, past
/// `guardTemplateDelete`, `guardEditionDelete` and `guardRunDelete`. `tpl:Config` is the module's
/// configuration, `tpl:Generated` the record of a made document; neither is ever a file of an
/// edition.
const NEVER_ASSET: [&str; 6] = [TEMPLATE, EDITION, RUN, RENDERING, CONFIG, GENERATED];

const NEVER_ASSET_TEXT: &str = "a template, edition, run, document waiting for or made from a template, or the module's configuration is never an asset";

fn asset_protected(id: &str, ty: &str) -> String {
    error(
        "tpl.asset_protected",
        NEVER_ASSET_TEXT,
        json!({ "object": id, "type": ty,
            "hint": "create the asset as an object of its own and link it to its edition" }),
    )
}

/// The first type of `NEVER_ASSET` the view carries (by exact name: a type derived from one of
/// them in another module is not recognised).
fn never_asset_type(view: &Value) -> Option<&'static str> {
    NEVER_ASSET.iter().copied().find(|t| carries(view, t))
}

/// Before an edition or a series is deleted, by anyone, the carrier included: the kernel deletes
/// its assets (the parts at its end `assets`) with it, over the module's own part references,
/// without this module's hooks. None of them may be an object that is never an asset (one made so
/// before `guardAsset` existed): it would go along, past its own guards (`tpl.asset_protected`,
/// with `whole`). Every part is read, also past the 100 ids the view lists; a part the carrier
/// cannot read refuses.
pub(crate) fn protected_parts(system: &dyn Host, id: &str, view: &Value) -> Result<(), String> {
    for p in series::all_refs(system, view, "assets")? {
        let pv = system.get(&p)?;
        if let Some(t) = never_asset_type(&pv) {
            return Err(error(
                "tpl.asset_protected",
                NEVER_ASSET_TEXT,
                json!({ "object": p, "type": t, "whole": id,
                    "hint": "unlink the object from the edition (its end edition or template) before the edition or series is deleted" }),
            ));
        }
    }
    Ok(())
}

/// Before hook at `tpl:Asset` on `attach` and on `link` at its ends `edition` and `template`:
/// past the carrier, no object is both an asset and one of `NEVER_ASSET` (a series, an edition, a
/// run, a rendering, a made document or the module's configuration; `tpl.asset_protected`).
///
/// * `attach`: the kernel calls it for every type attached to an object that carries
///   `tpl:Asset` (or a type derived from it), and for such a type attached to any object: the
///   object is an asset after the attach. It is judged on the types it ends up with, the type
///   attached and those it carries: one of `NEVER_ASSET` among them refuses.
/// * `link` at `edition` or `template` (the asset's side, `id`): refused while the object carries
///   one of those types (an object that carries both from before). A link the kernel makes for an
///   object that does not exist yet (`"new": "id"`) passes; the end of the order decides it.
///
/// Types are compared by exact name: a type another module derives from one of `NEVER_ASSET` is
/// not recognised. A create with both types at once runs no attach hook: `checkAsset` (and
/// `checkEdition`, `checkTemplate`, `checkRendering`) refuse it at the end of the order.
pub fn guard_asset(caller: &dyn Host, system: &dyn Host, params: &Value) -> Result<Value, String> {
    if caller.me() == system.me() {
        return Ok(json!({}));
    }
    let Some(id) = params.get("id").and_then(Value::as_str) else {
        return Ok(json!({}));
    };
    match params.get("on").and_then(Value::as_str) {
        Some("attach") => {
            // the type attached: one that is never an asset refuses without a read
            if let Some(t) = params
                .get("typeName")
                .and_then(Value::as_str)
                .and_then(|n| NEVER_ASSET.iter().copied().find(|t| *t == n))
            {
                return Err(asset_protected(id, t));
            }
        }
        Some("link") => {
            let end = params.get("end").and_then(Value::as_str).unwrap_or("");
            // a holder the kernel is still making (a clone, `sameWholeAs`) is not read; with
            // `"new": "other"` the holder exists and is checked
            if !matches!(end, "edition" | "template")
                || params.get("new").and_then(Value::as_str) == Some("id")
            {
                return Ok(json!({}));
            }
        }
        _ => return Ok(json!({})),
    }
    // a read that fails refuses: the carrier reads every object that exists
    let view = system.get(id)?;
    if let Some(t) = never_asset_type(&view) {
        return Err(asset_protected(id, t));
    }
    Ok(json!({}))
}

/// Transaction hook at `tpl:Asset`: an asset written past the carrier carries no type that is
/// never an asset (`tpl.asset_protected`); a create with both types runs no attach hook. The
/// kernel lists objects of the type and of types derived from it, so every object here is an
/// asset.
pub fn check_asset(system: &dyn Host, params: &Value) -> Result<Value, String> {
    let carrier = system.me();
    for c in changes(params) {
        if c.deleted || c.carrier_only(&carrier) {
            continue;
        }
        let Ok(view) = system.get(c.id) else {
            continue;
        };
        if let Some(t) = never_asset_type(&view) {
            return Err(asset_protected(c.id, t));
        }
    }
    Ok(json!({}))
}

/// End of the order: an object written past the carrier that carries `tpl:Asset` and one of the
/// types that are never an asset (a create with both at once runs no attach hook).
fn mixed_asset(c: &Change<'_>, carrier: &str, view: &Value) -> Result<(), String> {
    if c.carrier_only(carrier) || !carries(view, ASSET) {
        return Ok(());
    }
    match never_asset_type(view) {
        Some(t) => Err(asset_protected(c.id, t)),
        None => Ok(()),
    }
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

/// Series and editions read once per call of a hook: their views carry the end `renderings`,
/// which grows with every document of the transaction, so reading them again per document
/// would make the end of a transaction quadratic in its documents.
struct Shared<'a> {
    system: &'a dyn Host,
    views: BTreeMap<String, Result<Rc<Value>, String>>,
}

impl<'a> Shared<'a> {
    fn new(system: &'a dyn Host) -> Self {
        Shared {
            system,
            views: BTreeMap::new(),
        }
    }

    /// The view, shared: a further read of the same id hands out the same one without a copy.
    fn get(&mut self, id: &str) -> Result<Rc<Value>, String> {
        let system = self.system;
        self.views
            .entry(id.to_string())
            .or_insert_with(|| system.get(id).map(Rc::new))
            .clone()
    }
}

pub fn check_rendering(system: &dyn Host, params: &Value) -> Result<Value, String> {
    let carrier = system.me();
    let mut shared = Shared::new(system);
    for c in changes(params) {
        if c.deleted || c.carrier_only(&carrier) {
            continue;
        }
        // deleted, or the part taken off again in the same order: nothing to check
        let Ok(view) = system.get(c.id) else {
            continue;
        };
        mixed_asset(&c, &carrier, &view)?;
        if part(&view, RENDERING).is_none() {
            continue;
        }
        let full = c.kinds.contains("create")
            || (c.kinds.contains("attach") && c.attached.contains(&RENDERING));
        if full {
            check_new_rendering(system, &mut shared, &view, &c)?;
        } else {
            check_invariants(system, &mut shared, &view, &c)?;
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

fn check_new_rendering(
    system: &dyn Host,
    shared: &mut Shared<'_>,
    view: &Value,
    c: &Change<'_>,
) -> Result<(), String> {
    let id = c.id;
    let Some(series_id) = one(view, "template") else {
        return Err(broken(
            id,
            "template",
            "the rendering does not name exactly one template",
        ));
    };
    let series = match shared.get(&series_id) {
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
    let edition = shared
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

fn check_invariants(
    system: &dyn Host,
    shared: &mut Shared<'_>,
    view: &Value,
    c: &Change<'_>,
) -> Result<(), String> {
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
    let edition = shared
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
        mixed_asset(&c, &carrier, &view)?;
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
        // the template hash of 0.4 stays only on edition 1 as upgradeStock made it: whoever else
        // writes the draft clears it in the same order (a link to the edition, or a published
        // edition, which the kernel keeps frozen, are no write of it)
        let own_write = c.kinds.iter().any(|k| !matches!(*k, "link" | "unlink"));
        if !c.carrier_only(&carrier)
            && own_write
            && !frozen(&view)
            && attr(&view, EDITION, "legacyHash").is_some_and(|h| !h.is_empty())
        {
            return Err(broken_template(
                c.id,
                "legacyHash",
                "an edition keeps the template hash of 0.4 only as the upgrade made it",
                "clear legacyHash in the same order that changes the draft",
            ));
        }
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
    let carrier = system.me();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for c in changes(params) {
        if c.deleted {
            continue;
        }
        let Ok(view) = system.get(c.id) else {
            continue;
        };
        mixed_asset(&c, &carrier, &view)?;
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
    for c in changes(params) {
        if c.deleted || c.carrier_only(&carrier) {
            continue;
        }
        // a run is created only by `startRun`, as the carrier; every other write to the parts of
        // a run past the carrier `guardRunWrite` refused before it was made
        if c.kinds.contains("create") {
            return Err(run_by_module_only(c.id));
        }
        // past the carrier a run is worked on (its task, a cancel, the kernel's failure), never
        // given content or parts. Moving, placing or hiding a run is no change this hook sees:
        // the kernel's rights alone decide it
        if c.kinds.iter().any(|k| {
            !matches!(
                *k,
                "attach" | "detach" | "update" | "text" | "link" | "unlink"
            )
        }) {
            return Err(run_by_module_only(c.id));
        }
        // `tpl:RunPending` comes off past the carrier only together with the kernel's failure
        // type: the failure list discards a failed run
        if c.detached.contains(&RUN_PENDING) && !c.detached.contains(&RUN_PENDING_FAILURE) {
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
/// written when the discard began (see `on_resolve`); whoever may delete documents in its room
/// deletes it. Nothing is written for it here: without the rendering the document carries no
/// type of the module, which a task's role needs. One with a file stays as it is, without the
/// module's task.
fn end_discarded(system: &dyn Host, view: &Value, id: &str) -> Result<(), String> {
    let empty = !has_content(view) && !carries(view, GENERATED);
    if !empty && own_task(view) {
        let ops = release_task(view, id);
        system.order(&json!({ "ops": ops, "expectVersions": { id: version(view) } }))?;
    }
    Ok(())
}

/// The operations that bring a rejected document back to its drone, after the kernel's failure
/// came off: the reason can be mended (not one of [`REQUEST_REJECTIONS`], whose data are missing
/// or too large), the document holds its data, and its series is in use with an edition in
/// force. Then the rendering names that edition and its worker, and `rejectedWith` and its text
/// go. Empty when the document stays rejected.
fn rescue_ops(system: &dyn Host, view: &Value, id: &str) -> Vec<Value> {
    let Some(rejected) = attr(view, RENDERING, "rejectedWith") else {
        return vec![];
    };
    if REQUEST_REJECTIONS.contains(&rejected) || !has_text(view, TEXT_DATA) {
        return vec![];
    }
    let Some(series_id) = refs(view, "template").into_iter().next() else {
        return vec![];
    };
    let Ok(series) = system.get(&series_id) else {
        return vec![];
    };
    if part(&series, TEMPLATE).is_none() || !converted(&series) || carries(&series, RETIRED) {
        return vec![];
    }
    let Some(edition_id) = current(&series) else {
        return vec![];
    };
    let Ok(edition) = system.get(&edition_id) else {
        return vec![];
    };
    let mut ops = vec![json!({ "op": "update", "id": id, "types": { RENDERING: {
        "worker": worker_of(&edition), "rejectedWith": null } } })];
    ops.extend(crate::parts::end_text(view, id, TEXT_REJECTED));
    if refs(view, "edition").first() != Some(&edition_id) {
        ops.push(crate::parts::unlink_all(id, crate::LINK_RENDERING_EDITION));
        ops.push(
            json!({ "op": "link", "reference": crate::LINK_RENDERING_EDITION,
            "from": id, "to": edition_id }),
        );
    }
    ops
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
    // what the hook acts on is known from its parameters: an ordinary write reads nothing
    let update = params.get("on").and_then(Value::as_str) == Some("update");
    if update {
        let discarding = params
            .pointer(&format!("/op/types/{RENDERING_FAILURE}/resolution"))
            .and_then(Value::as_str)
            == Some("discarded");
        if !discarding {
            return Ok(json!({}));
        }
    } else if ![
        RENDERING_FAILURE,
        RENDERING,
        RUN_PENDING_FAILURE,
        RUN_PENDING,
    ]
    .contains(&type_name)
    {
        return Ok(json!({}));
    }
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
    if update {
        if carries(&view, RENDERING) {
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
            } else {
                // a document the module rejected is made from the edition in force again, if it
                // can be (retry in the failure list); otherwise it fails again by `failRejected`
                let mut ops = rescue_ops(system, &view, id);
                if own_task(&view) && attr(&view, TASK, "subject") != Some(EMPTY_DOCUMENT) {
                    ops.extend(release_task(&view, id));
                }
                if !ops.is_empty() {
                    system
                        .order(&json!({ "ops": ops, "expectVersions": { id: version(&view) } }))?;
                }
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
