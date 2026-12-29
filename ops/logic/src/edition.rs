//! Keeping a series and its editions.
//!
//! A draft is changed directly through the API with the rights of `tpl:author` (its file, fields
//! and assets); the hooks `checkEdition` and `checkTemplate` check every order at its end. These
//! operations bundle what takes more than one step:
//!
//! * `draft {template, engine?, output?} -> {edition, created}`: the draft of the series, made if
//!   there is none (a copy of the edition in force, or empty);
//! * `check {edition} -> {findings}`: what keeps an edition from being published, without
//!   rendering;
//! * `publish {template, draft?} -> {edition, number, already?}`: numbers and freezes the draft
//!   and makes it the edition in force, in one order of the carrier (only the carrier freezes);
//! * `discardDraft {template}`, `retire {template, reason?}`, `revive {template}`;
//! * `proof {template, room, object? | data?} -> {document, edition}`: a frozen copy of the draft
//!   marked as a proof, and a document made from it;
//! * `cloneAsNew {edition, name, purpose?, room?} -> {template, edition}`: a new series whose draft
//!   is a copy of the edition.
//!
//! Every order that changes a series starts by holding it, so that two concurrent calls never
//! leave two drafts: the second waits for the first and its hooks see the first draft.
//!
//! [`copy_ops`] is the one place that copies an edition: the kernel's `clone` of the edition with
//! its assets (parts of the edition), the fields, texts and content (by its hash, the same file
//! without a copy); part by part where the edition or an asset carries a type of another module.

use serde_json::{Map, Value, json};

use crate::data;
use crate::legacy::TECHNIQUE;
use crate::request::{
    LOCAL, Prepared, TemplateInfo, chosen_room, create_art, document_ops, no_target, prepare_data,
    unreadable,
};
use crate::series::{self, attr_number, converted, is_proof, series_of, worker_of};
use crate::view::{
    attr, carries, frozen, has_content, has_text, part, refs, rooms, truncated, version,
};
use crate::{
    ASSET, EDITION, Host, LINK_ASSET_EDITION, LINK_EDITION_TEMPLATE, LINK_RETIRED_BY,
    LINK_TEMPLATE_CURRENT, RETIRED, TEMPLATE, TEXT_DESCRIPTION, TEXT_SAMPLE, bad_param, created,
    error, error_id, opt_str, required,
};

/// Most assets an edition copied by the module may have.
pub const MAX_COPY_ASSETS: usize = 100;

fn not_found(id: &str) -> String {
    error(
        "tpl.not_found",
        "no such template",
        json!({ "template": id, "hint": "give the id of a template you may read" }),
    )
}

fn denied(id: &str) -> String {
    error(
        "rights.denied",
        "you may not change this template",
        json!({ "template": id, "hint": "an author of the template's room (tpl:author) does this" }),
    )
}

/// The series, read by the carrier, after the caller's rights are checked: `write` on the series
/// when `writing`, else `read`.
fn series_view(
    caller: &dyn Host,
    system: &dyn Host,
    id: &str,
    writing: bool,
) -> Result<Value, String> {
    if !caller.may(id, "read").unwrap_or(false) {
        return Err(not_found(id));
    }
    let view = system.get(id).map_err(|_| not_found(id))?;
    if part(&view, TEMPLATE).is_none() {
        return Err(not_found(id));
    }
    if writing
        && !caller
            .may(id, &format!("write@{TEMPLATE}"))
            .unwrap_or(false)
    {
        return Err(denied(id));
    }
    if !converted(&view) {
        return Err(series::not_converted(id));
    }
    Ok(view)
}

/// The draft of a series: its edition that is not frozen.
pub(crate) fn find_draft(system: &dyn Host, series: &Value) -> Result<Option<String>, String> {
    for e in crate::series::editions(system, series)? {
        let view = system.get(&e)?;
        if part(&view, EDITION).is_some() && !frozen(&view) {
            return Ok(Some(e));
        }
    }
    Ok(None)
}

fn no_draft(id: &str) -> String {
    error(
        "tpl.no_draft",
        "the template has no draft",
        json!({ "template": id, "hint": "make one with tpl:draft" }),
    )
}

fn hold(id: &str) -> Value {
    json!({ "op": "hold", "id": id })
}

/// The first room of an object.
fn room_of(view: &Value) -> Result<String, String> {
    rooms(view).into_iter().next().ok_or_else(|| {
        error(
            "tpl.not_found",
            "the template lies in no room you may read",
            json!({ "hint": "give the id of a template you may read" }),
        )
    })
}

/// A copy of an edition: the operations, and how to read the answer of their order.
pub(crate) struct EditionCopy {
    pub ops: Vec<Value>,
    /// Whether the copy is the kernel's `clone` (else made part by part).
    pub cloned: bool,
    pub local: String,
    /// The parts the clone takes along: the assets the source had when it was read.
    pub parts: u64,
}

/// Whether a view carries an explicit type other than `own`, or does not say which types it
/// carries (then it counts as one that does). It relies on the reader seeing every type of the
/// object: the module reads as its carrier, which reads every type in `root`. A type of another
/// module marked `@noClone` would be left out by the kernel and could later be cloned past; for
/// now every such type means a copy part by part.
fn foreign_types(view: &Value, own: &str) -> bool {
    let Some(types) = view.get("types").and_then(Value::as_array) else {
        return true;
    };
    types
        .iter()
        .filter(|t| t.get("implied").and_then(Value::as_bool) != Some(true))
        .any(|t| t.as_str().or_else(|| t.get("type").and_then(Value::as_str)) != Some(own))
}

/// The operations that copy edition `source` into a new edition `local` of the series `series`
/// in `room`, with `values` over the fields taken over. `system` reads the source.
///
/// The kernel's `clone` takes over the fields, the texts, the content (by its hash) and the assets
/// (parts of the edition), and leaves out what the types mark `@noClone` (`template`, `number`,
/// `proof`, `legacyHash`); the link to `series` comes in the same order. A clone takes over every
/// type of the source as well, so an edition or asset that carries a type of another module (a
/// task someone put on it) is copied part by part instead, with only the module's own types: the
/// technique, data rule, title pattern, the texts `description` and `sample`, the content by a
/// ticket of `tickets` (the identity of the order), and every asset with its name, role and
/// content. Check the answer with [`EditionCopy::check`].
pub(crate) fn copy_ops(
    tickets: &dyn Host,
    system: &dyn Host,
    source: &str,
    room: &str,
    series: &str,
    local: &str,
    values: Map<String, Value>,
) -> Result<EditionCopy, String> {
    let view = system.get(source)?;
    if truncated(&view, "assets") || refs(&view, "assets").len() > MAX_COPY_ASSETS {
        return Err(too_many_assets());
    }
    let assets: Vec<(String, Value)> = refs(&view, "assets")
        .into_iter()
        .map(|a| system.get(&a).map(|v| (a, v)))
        .collect::<Result<_, _>>()?;
    let link =
        json!({ "op": "link", "reference": LINK_EDITION_TEMPLATE, "from": local, "to": series });
    if !foreign_types(&view, EDITION) && !assets.iter().any(|(_, a)| foreign_types(a, ASSET)) {
        let mut clone = json!({ "op": "clone", "id": source, "ref": local, "room": room });
        if !values.is_empty() {
            clone["types"] = json!({ EDITION: values });
        }
        return Ok(EditionCopy {
            ops: vec![clone, link],
            cloned: true,
            local: local.into(),
            parts: assets.len() as u64,
        });
    }
    let mut fields = Map::new();
    if let Some(p) = part(&view, EDITION) {
        for k in TECHNIQUE {
            if let Some(v) = p.get(k).filter(|v| !v.is_null()) {
                fields.insert(k.into(), v.clone());
            }
        }
    }
    fields.extend(values);
    let mut ops = vec![
        json!({ "op": "create", "ref": local, "room": room, "types": { EDITION: fields } }),
        link,
    ];
    for t in [TEXT_DESCRIPTION, TEXT_SAMPLE] {
        if has_text(&view, t) {
            let text = system.text(source, t)?;
            ops.push(json!({ "op": "text", "id": local, "textType": t, "content": text }));
        }
    }
    if has_content(&view) {
        ops.push(content_op(local, &tickets.content_ticket(source)?, &view));
    }
    for (i, (aid, a)) in assets.iter().enumerate() {
        let mut v = Map::new();
        for k in ["name", "role"] {
            if let Some(x) = part(a, ASSET)
                .and_then(|p| p.get(k))
                .filter(|x| !x.is_null())
            {
                v.insert(k.into(), x.clone());
            }
        }
        let al = format!("{local}-a{i}");
        ops.push(json!({ "op": "create", "ref": al, "room": room, "types": { ASSET: v } }));
        ops.push(json!({ "op": "link", "reference": LINK_ASSET_EDITION, "from": al, "to": local }));
        if has_content(a) {
            ops.push(content_op(&al, &tickets.content_ticket(aid)?, a));
        }
    }
    Ok(EditionCopy {
        ops,
        cloned: false,
        local: local.into(),
        parts: assets.len() as u64,
    })
}

/// Sets the content of `id` from a content ticket, with the media type and file name of the
/// source.
fn content_op(id: &str, ticket: &str, source: &Value) -> Value {
    let mut op = json!({ "op": "content", "id": id, "ticket": ticket });
    for k in ["mediaType", "filename"] {
        if let Some(v) = source
            .pointer(&format!("/content/{k}"))
            .filter(|v| !v.is_null())
        {
            op[k] = v.clone();
        }
    }
    op
}

fn too_many_assets() -> String {
    error(
        "tpl.too_many_assets",
        "the edition has more assets than the module copies",
        json!({ "max": MAX_COPY_ASSETS, "hint": "remove assets the template does not use" }),
    )
}

impl EditionCopy {
    /// The answer of the order with the copy. A clone that is not the whole edition as it was
    /// read is refused with `tpl.copy_incomplete`, and the operation writes nothing: it left out
    /// something the caller cannot read (a type, a part, a link target; `reason: "unreadable"`),
    /// took along another number of parts than the assets read (a part added meanwhile, a part at
    /// a deeper level; `reason: "parts"`), or left out a type or a link (`reason: "leftOut"`). An
    /// answer that does not say is `tpl.order_result`; the kernel's bound of parts answers
    /// `tpl.too_many_assets`.
    pub(crate) fn check(&self, result: Result<Value, String>) -> Result<Value, String> {
        let r = match result {
            Err(e) if error_id(&e).as_deref() == Some("clone.too_many_parts") => {
                return Err(too_many_assets());
            }
            other => other?,
        };
        if !self.cloned {
            return Ok(r);
        }
        let Some(c) = r.pointer(&format!("/cloned/{}", self.local)) else {
            return Err(self.no_report());
        };
        let unreadable = c.pointer("/omitted/unreadable").and_then(Value::as_u64);
        let parts = c.get("parts").and_then(Value::as_u64);
        let listed = |k: &str| {
            c.pointer(&format!("/omitted/{k}"))
                .and_then(Value::as_array)
        };
        let (Some(unreadable), Some(parts), Some(no_clone), Some(deleted)) =
            (unreadable, parts, listed("noClone"), listed("deletedLinks"))
        else {
            return Err(self.no_report());
        };
        let incomplete = |reason: &str, extra: Value| {
            let mut p = json!({ "reason": reason,
                "hint": "ask whoever keeps the template for read on all of the edition, or call again" });
            if let (Some(p), Some(x)) = (p.as_object_mut(), extra.as_object()) {
                p.extend(x.clone());
            }
            Err(error(
                "tpl.copy_incomplete",
                "the copy of the edition would not be the whole edition",
                p,
            ))
        };
        if unreadable > 0 {
            return incomplete("unreadable", json!({ "unreadable": unreadable }));
        }
        if parts != self.parts {
            return incomplete("parts", json!({ "parts": parts, "expected": self.parts }));
        }
        if !no_clone.is_empty() || !deleted.is_empty() {
            return incomplete("leftOut", json!({}));
        }
        Ok(r)
    }

    fn no_report(&self) -> String {
        error(
            "tpl.order_result",
            "the kernel did not report what the copy left out",
            json!({ "ref": self.local }),
        )
    }
}

pub fn draft(caller: &dyn Host, system: &dyn Host, params: &Value) -> Result<Value, String> {
    let id = required(params, "template", "give the id of the template")?;
    let view = series_view(caller, system, id, true)?;
    if let Some(d) = find_draft(system, &view)? {
        return Ok(json!({ "edition": d, "created": false }));
    }
    let room = room_of(&view)?;
    let local = format!("{LOCAL}-e");
    let mut ops = vec![hold(id)];
    let mut copy = None;
    match series::current(&view) {
        Some(cur) => {
            let c = copy_ops(caller, system, &cur, &room, id, &local, Map::new())?;
            ops.extend(c.ops.clone());
            copy = Some(c);
        }
        None => {
            let engine = opt_str(params, "engine")?;
            let output = opt_str(params, "output")?;
            let (Some(engine), Some(output)) = (engine, output) else {
                return Err(bad_param(
                    "engine",
                    "a template without an edition in force needs engine and output for its first draft",
                    "give engine (typst, docx, odt, latex) and output (pdf, docx, odt)",
                ));
            };
            ops.push(json!({ "op": "create", "ref": local, "room": room,
                "types": { EDITION: { "engine": engine, "output": output } } }));
            ops.push(json!({ "op": "link", "reference": LINK_EDITION_TEMPLATE, "from": local, "to": id }));
        }
    }
    let answer = caller.order(&json!({ "ops": ops, "expectVersions": { id: version(&view) } }));
    let answer = match &copy {
        Some(c) => c.check(answer),
        None => answer,
    };
    match answer {
        Ok(r) => Ok(json!({ "edition": created(&r, &local)?, "created": true })),
        Err(e) if error_id(&e).as_deref() == Some("tpl.draft_exists") => {
            // a concurrent call was faster: its draft is the one
            let view = system.get(id)?;
            match find_draft(system, &view)? {
                Some(d) => Ok(json!({ "edition": d, "created": false })),
                None => Err(e),
            }
        }
        Err(e) => Err(e),
    }
}

/// What keeps an edition from being published, read with `host`'s rights.
fn findings(host: &dyn Host, view: &Value, id: &str) -> Result<Vec<Value>, String> {
    let mut out = vec![];
    if !has_content(view) {
        out.push(json!({ "level": "error", "id": "tpl.no_file",
            "params": { "edition": id, "hint": "upload the template file into the draft" } }));
    }
    for (reason, description, hint) in series::technique_findings(view) {
        out.push(json!({ "level": "error", "id": "tpl.broken_template",
            "params": { "reason": reason, "description": description, "hint": hint } }));
    }
    if let Err(e) = series::assets(host, view) {
        let v: Value = serde_json::from_str(&e).unwrap_or(json!({}));
        out.push(json!({ "level": "error", "id": v["error_id"], "params": v["params"] }));
    }
    if has_text(view, TEXT_SAMPLE) {
        let sample = host.text(id, TEXT_SAMPLE).unwrap_or_default();
        if serde_json::from_str::<Value>(&sample).map_or(true, |v| !v.is_object()) {
            out.push(json!({ "level": "warning", "id": "tpl.bad_sample",
                "params": { "hint": "the sample data are a JSON object" } }));
        }
    }
    if let Err(e) = data::parse_rule(attr(view, EDITION, "dataRule")) {
        let v: Value = serde_json::from_str(&e).unwrap_or(json!({}));
        out.push(json!({ "level": "error", "id": v["error_id"], "params": v["params"] }));
    }
    out.push(json!({ "level": "info", "id": "tpl.placeholders_unchecked",
        "params": { "hint": "the placeholders of the file are not checked against the sample yet; make a proof" } }));
    Ok(out)
}

pub fn check(caller: &dyn Host, _system: &dyn Host, params: &Value) -> Result<Value, String> {
    let id = required(params, "edition", "give the id of the edition")?;
    let view = caller.get(id).map_err(|_| {
        error(
            "tpl.not_found",
            "no such edition",
            json!({ "edition": id, "hint": "give the id of an edition you may read" }),
        )
    })?;
    if part(&view, EDITION).is_none() {
        return Err(error(
            "tpl.not_found",
            "no such edition",
            json!({ "edition": id, "hint": "give the id of an edition you may read" }),
        ));
    }
    Ok(json!({ "findings": findings(caller, &view, id)? }))
}

pub fn publish(caller: &dyn Host, system: &dyn Host, params: &Value) -> Result<Value, String> {
    let id = required(params, "template", "give the id of the template")?;
    let view = series_view(caller, system, id, true)?;
    // a call repeated after its answer was lost: the draft it named is published already
    if let Some(d) = opt_str(params, "draft")?
        && let Ok(e) = system.get(d)
        && series_of(&e).as_deref() == Some(id)
        && frozen(&e)
        && !is_proof(&e)
        && let Some(n) = attr_number(&e)
    {
        return Ok(json!({ "edition": d, "number": n, "already": true }));
    }
    // a retired series may publish an edition: it stays retired until it is revived
    let Some(draft_id) = find_draft(system, &view)? else {
        return Err(no_draft(id));
    };
    let draft = system.get(&draft_id)?;
    let errors: Vec<Value> = findings(system, &draft, &draft_id)?
        .into_iter()
        .filter(|f| f["level"] == "error")
        .collect();
    if !errors.is_empty() {
        return Err(error(
            "tpl.check_failed",
            "the draft cannot be published as it is",
            json!({ "edition": draft_id, "findings": errors, "hint": "fix the findings, then publish again" }),
        ));
    }
    let mut number = 0;
    for e in crate::series::editions(system, &view)? {
        if let Ok(ev) = system.get(&e) {
            number = number.max(attr_number(&ev).unwrap_or(0));
        }
    }
    number += 1;
    let ops = vec![
        hold(id),
        // a draft of the upgrade changed or not: once published, it stands for no state of 0.4
        json!({ "op": "update", "id": draft_id,
            "types": { EDITION: { "number": number, "legacyHash": null } } }),
        json!({ "op": "freeze", "id": draft_id }),
        crate::parts::unlink_all(id, LINK_TEMPLATE_CURRENT),
        json!({ "op": "link", "reference": LINK_TEMPLATE_CURRENT, "from": id, "to": draft_id }),
    ];
    let mut guard = Map::new();
    guard.insert(id.to_string(), json!(version(&view)));
    guard.insert(draft_id.clone(), json!(version(&draft)));
    system.order(&json!({ "ops": ops, "expectVersions": guard }))?;
    Ok(json!({ "edition": draft_id, "number": number }))
}

pub fn discard_draft(
    caller: &dyn Host,
    system: &dyn Host,
    params: &Value,
) -> Result<Value, String> {
    let id = required(params, "template", "give the id of the template")?;
    let view = series_view(caller, system, id, true)?;
    let Some(draft_id) = find_draft(system, &view)? else {
        return Err(no_draft(id));
    };
    let draft = system.get(&draft_id)?;
    // an asset of the draft that is never an asset (made so before the guard) is not deleted along
    // with it, nor by name below
    crate::hooks::protected_parts(system, &draft_id, &draft)?;
    // live references from outside hold the draft or one of its assets (the kernel would refuse
    // the whole call at its end): `tpl.referenced`, before anything is written. The assets are
    // parts of the draft (`@partOf`) and would be asked with it; they are named all the same, as
    // the order deletes them by name.
    let doomed: Vec<String> = std::iter::once(draft_id.clone())
        .chain(refs(&draft, "assets"))
        .collect();
    crate::blocked::check_set(system, "edition", &draft_id, &doomed, &[])?;
    let mut ops = vec![hold(id)];
    for a in refs(&draft, "assets") {
        ops.push(json!({ "op": "delete", "id": a }));
    }
    ops.push(json!({ "op": "delete", "id": draft_id }));
    // a series of 0.4 stays brought over without its edition 1
    if crate::legacy::template_status(&view).is_some() {
        ops.push(json!({ "op": "update", "id": id,
            "types": { TEMPLATE: crate::legacy::clear_template_status() } }));
    }
    // a task a person put on the draft: the carrier takes it off first, with its marker (the
    // author holds no right on either); two orders in one operation, either failing fails both
    let off = crate::parts::task_off(&draft, &draft_id);
    if !off.is_empty() {
        // the series held first: a concurrent order waits instead of meeting `order.retry`
        let off: Vec<Value> = std::iter::once(hold(id)).chain(off).collect();
        system.order(
            &json!({ "ops": off, "expectVersions": { draft_id.as_str(): version(&draft) } }),
        )?;
    }
    caller.order(&json!({ "ops": ops }))?;
    Ok(json!({ "edition": draft_id, "discarded": true }))
}

pub fn retire(
    caller: &dyn Host,
    system: &dyn Host,
    params: &Value,
    now: &str,
) -> Result<Value, String> {
    let id = required(params, "template", "give the id of the template")?;
    let view = series_view(caller, system, id, true)?;
    if carries(&view, RETIRED) {
        return Ok(json!({ "template": id, "retired": true }));
    }
    let mut values = json!({ "retiredSince": now });
    if let Some(r) = opt_str(params, "reason")? {
        values["reason"] = json!(r);
    }
    let ops = vec![
        hold(id),
        json!({ "op": "attach", "id": id, "type": RETIRED, "values": values }),
        json!({ "op": "link", "reference": LINK_RETIRED_BY, "from": id, "to": caller.me() }),
    ];
    caller.order(&json!({ "ops": ops, "expectVersions": { id: version(&view) } }))?;
    Ok(json!({ "template": id, "retired": true }))
}

pub fn revive(caller: &dyn Host, system: &dyn Host, params: &Value) -> Result<Value, String> {
    let id = required(params, "template", "give the id of the template")?;
    let view = series_view(caller, system, id, true)?;
    if !carries(&view, RETIRED) {
        return Ok(json!({ "template": id, "retired": false }));
    }
    let ops = vec![
        hold(id),
        crate::parts::unlink_all(id, LINK_RETIRED_BY),
        json!({ "op": "detach", "id": id, "type": RETIRED }),
    ];
    caller.order(&json!({ "ops": ops, "expectVersions": { id: version(&view) } }))?;
    Ok(json!({ "template": id, "retired": false }))
}

pub fn proof(
    caller: &dyn Host,
    system: &dyn Host,
    params: &Value,
    now: &str,
) -> Result<Value, String> {
    let id = required(params, "template", "give the id of the template")?;
    required(params, "room", "give the room the proof document goes to")?;
    let view = series_view(caller, system, id, true)?;
    let Some(draft_id) = find_draft(system, &view)? else {
        return Err(no_draft(id));
    };
    let draft = system.get(&draft_id)?;
    let target = chosen_room(caller, system, params, &[])?;
    if !caller.may(&target, &create_art()).unwrap_or(false) {
        return Err(no_target());
    }
    let name = attr(&view, TEMPLATE, "name")
        .unwrap_or("")
        .trim()
        .to_string();
    let info = TemplateInfo {
        id: id.to_string(),
        edition: String::new(),
        worker: worker_of(&draft),
        for_type: attr(&view, TEMPLATE, "forType")
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(String::from),
        rule: data::parse_rule(attr(&draft, EDITION, "dataRule"))?,
        title_pattern: attr(&draft, EDITION, "titlePattern")
            .unwrap_or(&name)
            .to_string(),
        name,
    };
    let read = if let Some(d) = crate::request::given_data(params)? {
        Ok(d)
    } else if let Some(o) = opt_str(params, "object")? {
        let object = caller.get(o).map_err(|_| unreadable(o))?;
        // the object must be of the type the series is for, as for a request
        crate::request::check_type(&info, &object, o)?;
        data::read(caller, &info.rule, &[o.to_string()])
    } else if has_text(&draft, TEXT_SAMPLE) {
        serde_json::from_str::<Value>(&system.text(&draft_id, TEXT_SAMPLE)?)
            .ok()
            .filter(Value::is_object)
            .ok_or_else(|| {
                bad_param(
                    "data",
                    "the sample data of the draft are not a JSON object",
                    "give data, or an object, or fix the draft's sample",
                )
            })
    } else {
        Ok(json!({}))
    };
    let prepared: Prepared = prepare_data(&info, read, opt_str(params, "title")?)?;
    let local_e = format!("{LOCAL}-e");
    let local_d = format!("{LOCAL}-doc");
    let room = room_of(&view)?;
    let mut extra = Map::new();
    extra.insert("proof".into(), json!(true));
    let mut ops = vec![hold(id)];
    let copy = copy_ops(system, system, &draft_id, &room, id, &local_e, extra)?;
    ops.extend(copy.ops.clone());
    ops.push(json!({ "op": "freeze", "id": local_e }));
    let info = TemplateInfo {
        edition: local_e.clone(),
        ..info
    };
    let date = &now[..10.min(now.len())];
    let mut doc = document_ops(
        &local_d,
        &target,
        &info,
        &[],
        &prepared,
        &caller.me(),
        now,
        date,
    );
    doc[0]["types"][crate::RENDERING]["proof"] = json!(true);
    ops.extend(doc);
    let checked = findings(system, &draft, &draft_id)?;
    let r =
        // the draft as it was read: a type attached meanwhile is not cloned onto the proof
        copy.check(system.order(&json!({ "ops": ops,
            "expectVersions": { id: version(&view), draft_id.as_str(): version(&draft) } })))?;
    Ok(
        json!({ "document": created(&r, &local_d)?, "edition": created(&r, &local_e)?,
        "state": prepared.state(), "findings": checked }),
    )
}

pub fn clone_as_new(caller: &dyn Host, system: &dyn Host, params: &Value) -> Result<Value, String> {
    let source = required(params, "edition", "give the id of the edition to copy")?;
    let name = required(params, "name", "give the name of the new template")?;
    let unknown = || {
        error(
            "tpl.not_found",
            "no such edition",
            json!({ "edition": source, "hint": "give the id of an edition you may read" }),
        )
    };
    caller.get(source).map_err(|_| unknown())?;
    let edition = system.get(source).map_err(|_| unknown())?;
    let series_id = series_of(&edition).ok_or_else(unknown)?;
    let series = system.get(&series_id).map_err(|_| unknown())?;
    let room = match opt_str(params, "room")? {
        Some(r) => r.to_string(),
        None => room_of(&series)?,
    };
    let mut values = json!({ "name": name,
        "kind": attr(&series, TEMPLATE, "kind").unwrap_or("other") });
    if let Some(t) = attr(&series, TEMPLATE, "forType") {
        values["forType"] = json!(t);
    }
    if let Some(p) = opt_str(params, "purpose")? {
        values["purpose"] = json!(p);
    }
    let local_t = format!("{LOCAL}-t");
    let local_e = format!("{LOCAL}-e");
    let mut ops = vec![
        json!({ "op": "create", "ref": local_t, "room": room, "types": { TEMPLATE: values } }),
    ];
    let copy = copy_ops(
        caller,
        system,
        source,
        &room,
        &local_t,
        &local_e,
        Map::new(),
    )?;
    ops.extend(copy.ops.clone());
    if copy.cloned {
        // the new series stands on its own: the link of the copy to its source would keep the
        // source from being deleted (ending it needs write on the copy)
        ops.push(json!({ "op": "unlink", "id": local_e, "end": "clonedFrom" }));
    }
    // the edition as it was read: a type attached meanwhile is not cloned along
    let r = copy.check(
        caller.order(&json!({ "ops": ops, "expectVersions": { source: version(&edition) } })),
    )?;
    Ok(json!({ "template": created(&r, &local_t)?, "edition": created(&r, &local_e)? }))
}
