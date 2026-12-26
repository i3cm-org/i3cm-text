//! Runs: one document per selected object, made by the operations drone through the carrier.
//!
//! * `startRun {template, room, type, where? | filter?, objects?, documentDate?, mark?, run?,
//!   after?} -> {run, total, more, next?}` checks the caller's rights once, selects the objects in
//!   the caller's identity (by id, ascending, over several calls if the time runs out) and has the
//!   carrier write the run in the target room with `tpl:RunPending` (`phase: "check"`). A call
//!   with `run` and an `after` that is not where the selection stands writes nothing and answers
//!   where it stands; so a lost answer can be repeated.
//! * `stepRun {id, tx?, portion} -> {more, tx, progress}` (the drone, profile `tpl:producer`):
//!   from the stored state, the next portion. Phase `check` reads up to 200 objects with the
//!   drone's rights and notes what cannot be made (`tpl:RunMissing`); phase `create` makes up to
//!   50 documents and moves the counters in the same order. Every call writes its work and the
//!   state in one order, or nothing; `portion` is not read and the answer is never `repeated`.
//!   An error found by one call is reported by the next: the module reports the failed attempt
//!   to the kernel itself, final (`fail` with the drone's handle, which holds the lock; without
//!   a lock with the carrier's), and answers `{"more": false}`. Only when that report fails does
//!   the error go to the drone, with `params.final: true` and an id of [`FINAL_IDS`]; errors of
//!   the kernel pass unchanged.
//! * `failRun {id, tx?, kind, error} -> {}`: nothing to roll back.
//! * `retryRun {run}`, `cancelRun {run}`, `runState {run, after?}`.
//!
//! The kernel counts failed steps and attaches `tpl:RunPendingFailure` at the limit; it is
//! resolved in the kernel's failure list, and the hook `onResolve` lets the run go on (retry) or
//! closes it (discard).

use std::collections::BTreeSet;

use serde_json::{Map, Value, json};

use crate::data::{self, Rule};
use crate::hooks::{may_end_run, not_requester, run_missing};
use crate::legacy;
use crate::manage::kernel_resolves;
use crate::parts::{delete_ops, end_text, failure, final_report, own_task, release_task};
use crate::request::{
    LOCAL, Mark, Prepared, TemplateInfo, check_type, create_art, document_date, document_ops, mark,
    prepare_data, unreadable,
};
use crate::series::{usable, worker_of};
use crate::view::{attr, attr_i64, carries, has_text, part, refs, version};
use crate::{
    EDITION, GENERATED, Host, LINK_RENDERING_RUN, LINK_RUN_EDITION, LINK_RUN_REQUESTER,
    LINK_RUN_TEMPLATE, RENDERING, RENDERING_FAILURE, RUN, RUN_ATTEMPT, RUN_CANCEL, RUN_MISSING,
    RUN_PENDING, RUN_PENDING_FAILURE, RUN_REPORT, TEMPLATE, TEXT_MARK, TEXT_MISSING, TEXT_SELECTED,
    TEXT_SELECTION, bad_param, created, error, error_id, id_list, opt_str, required,
};

/// Most objects one run selects.
pub const MAX_RUN_OBJECTS: usize = 20_000;
/// Objects one call of `stepRun` checks in phase `check`.
pub const CHECK_PORTION: usize = 200;
/// Documents one call of `stepRun` makes in phase `create`.
pub const CREATE_PORTION: usize = 50;
/// After this much time in a call, no further object is started.
pub const DEADLINE_MS: u64 = 5_000;
/// Entries of `tpl:RunMissing` kept; the phase `check` stops at this many.
pub const MAX_MISSING: usize = 1000;
/// Ids per page of the selection query.
const SELECT_PAGE: u64 = 500;
/// Entries of `missing` that `runState` names.
const STATE_MISSING: usize = 50;
/// Documents of a run counted in one call of `runState`.
pub const RUN_STATE_PAGE: u32 = 500;

/// The error ids of `stepRun` that repeating does not mend (`params.final: true`).
pub const FINAL_IDS: [&str; 5] = [
    "tpl.missing_data",
    "tpl.not_readable",
    "tpl.mark_denied",
    "tpl.no_target_rights",
    "tpl.bad_run",
];
/// The kernel's errors the drone repeats with the same key; `stepRun` never uses them.
pub const PASSING_IDS: [&str; 6] = [
    "lock.held",
    "version.changed",
    "order.retry",
    "tenant.busy",
    "server.busy",
    "idempotency.in_progress",
];

/// What went wrong in a run, as `stepRun` answers it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepError {
    MissingData,
    NotReadable,
    MarkDenied,
    NoTargetRights,
    BadRun,
}

/// The one place that builds the errors of `stepRun`: always an id of [`FINAL_IDS`] with
/// `params.final: true`.
pub fn step_error(kind: StepError, run: &str, count: usize) -> String {
    let (id, description, hint) = match kind {
        StepError::MissingData => (
            "tpl.missing_data",
            "objects of the run lack data the template needs",
            "tpl:runState names them; fix the objects, then tpl:retryRun",
        ),
        StepError::NotReadable => (
            "tpl.not_readable",
            "the drone's account cannot read objects of the run",
            "give the drone's account read rights where the objects lie, then tpl:retryRun",
        ),
        StepError::MarkDenied => (
            "tpl.mark_denied",
            "the module's carrier may not attach the mark of the run in the target room",
            "give the carrier create on the mark's type there, then tpl:retryRun",
        ),
        StepError::NoTargetRights => (
            "tpl.no_target_rights",
            "the module's carrier may not create documents in the target room",
            "give the carrier the rights there, then tpl:retryRun",
        ),
        StepError::BadRun => (
            "tpl.bad_run",
            "this is no run the operations drone can work on",
            "runs of earlier versions have no target room or edition; start a new run",
        ),
    };
    error(
        id,
        description,
        json!({ "run": run, "count": count, "final": true, "hint": hint }),
    )
}

/// The one place a run fails for good: the module reports the failed attempt to the kernel,
/// final, with the caller's handle (the drone holds the lock by filter; a report of the carrier
/// would meet that lock), and with the carrier's when the caller may not (a call by hand without
/// a lock). An open failure counts as reported. Answers `{"more": false}`; when the report fails
/// otherwise, the error itself (`params.final: true`), and the drone reports. Nothing of the run
/// is written in the same call.
fn fail_final(caller: &dyn Host, system: &dyn Host, run: &str, e: String) -> Result<Value, String> {
    let v: Value = serde_json::from_str(&e).unwrap_or(Value::Null);
    let id = v["error_id"].as_str().unwrap_or("tpl.bad_run");
    let description = v["description"].as_str().unwrap_or("");
    let message: String = format!("{id}: {description}")
        .chars()
        .take(crate::parts::MAX_MESSAGE)
        .collect();
    let report = final_report(RUN_PENDING, &message);
    let mut r = caller.fail(run, &report);
    if matches!(&r, Err(x) if error_id(x).as_deref() == Some("rights.denied")) {
        r = system.fail(run, &report);
    }
    match r {
        Ok(_) => Ok(json!({ "more": false, "tx": null })),
        Err(x) if error_id(&x).as_deref() == Some("failure.open") => {
            Ok(json!({ "more": false, "tx": null }))
        }
        Err(_) => Err(e),
    }
}

fn no_run(id: &str) -> String {
    error(
        "tpl.not_found",
        "no such run",
        json!({ "run": id, "hint": "give the id of a run you may read" }),
    )
}

fn bad_run(id: &str) -> String {
    step_error(StepError::BadRun, id, 0)
}

/// A run started by this version: it has a target room and an edition.
fn is_new(view: &Value) -> bool {
    attr(view, RUN, "targetRoom").is_some() && !refs(view, "edition").is_empty()
}

pub(crate) fn ids_of(page: &Value) -> Vec<String> {
    let items = match page {
        Value::Array(a) => a.clone(),
        other => other
            .get("items")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default(),
    };
    items
        .iter()
        .filter_map(|i| {
            i.as_str()
                .or_else(|| i.get("id").and_then(Value::as_str))
                .map(String::from)
        })
        .collect()
}

fn sha256(text: &str) -> String {
    use sha2::{Digest, Sha256};
    let hash = Sha256::digest(text.as_bytes());
    format!(
        "sha256:{}",
        hash.iter().map(|b| format!("{b:02x}")).collect::<String>()
    )
}

/// The selection of a run, as its text `selection` holds it.
enum Selection {
    Objects(Vec<String>),
    Query { type_: String, condition: String },
}

impl Selection {
    fn text(&self) -> String {
        match self {
            Selection::Objects(ids) => {
                json!({ "objects": sha256(&json!(ids).to_string()) }).to_string()
            }
            Selection::Query { type_, condition } => {
                json!({ "type": type_, "where": condition }).to_string()
            }
        }
    }
}

fn selection_of(params: &Value) -> Result<Selection, String> {
    if params.get("objects").is_some_and(|o| !o.is_null()) {
        // the raw list: `id_list` drops repeated ids, a run refuses them
        if let Some(raw) = params["objects"].as_array() {
            if raw.len() > MAX_RUN_OBJECTS {
                return Err(too_large());
            }
            let mut seen = BTreeSet::new();
            if let Some(d) = raw
                .iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .find(|i| !seen.insert(*i))
            {
                return Err(bad_param(
                    "objects",
                    &format!("the object {d} is given twice"),
                    "give every object once",
                ));
            }
        }
        let ids = id_list(
            params,
            "objects",
            MAX_RUN_OBJECTS,
            "give at most 20000 objects",
        )?;
        return Ok(Selection::Objects(ids));
    }
    let type_ = required(
        params,
        "type",
        "give the type of the objects, e.g. sales:Invoice, or a list of objects",
    )?;
    let condition = match (opt_str(params, "filter")?, opt_str(params, "where")?) {
        (Some(f), None) => format!("@{}", f.trim_start_matches('@')),
        (None, Some(w)) => w.to_string(),
        _ => {
            return Err(bad_param(
                "filter",
                "give either filter or where",
                "name a filter (ns:name) or give a where expression",
            ));
        }
    };
    Ok(Selection::Query {
        type_: type_.to_string(),
        condition,
    })
}

fn too_large() -> String {
    error(
        "tpl.run_too_large",
        "the run selects more than 20000 objects",
        json!({ "max": MAX_RUN_OBJECTS, "hint": "narrow the selection and start several runs" }),
    )
}

/// One call's share of the selection: the ids taken, where the next call goes on (`None`: the
/// selection is complete).
fn select(
    caller: &dyn Host,
    template: &TemplateInfo,
    selection: &Selection,
    from: &str,
    already: usize,
) -> Result<(Vec<String>, Option<String>), String> {
    let start = caller.clock_ms();
    let mut out = vec![];
    match selection {
        Selection::Objects(ids) => {
            let mut pos: usize = if from.is_empty() {
                0
            } else {
                from.parse().map_err(|_| {
                    bad_param("after", "not a position of this run", "pass next unchanged")
                })?
            };
            while pos < ids.len() {
                if caller.clock_ms().saturating_sub(start) >= DEADLINE_MS {
                    return Ok((out, Some(pos.to_string())));
                }
                let id = &ids[pos];
                let view = caller.get(id).map_err(|_| not_readable(id))?;
                check_type(template, &view, id).map_err(|_| not_readable(id))?;
                out.push(id.clone());
                pos += 1;
            }
            Ok((out, None))
        }
        Selection::Query { type_, condition } => {
            if let Some(t) = &template.for_type
                && t != type_
            {
                return Err(error(
                    "tpl.wrong_type",
                    "the template is made for another type",
                    json!({ "forType": t, "type": type_, "hint": "select objects of the template's type" }),
                ));
            }
            let mut after = from.to_string();
            loop {
                if caller.clock_ms().saturating_sub(start) >= DEADLINE_MS {
                    return Ok((out, Some(after)));
                }
                let mut q = json!({ "where": condition, "limit": SELECT_PAGE });
                if !after.is_empty() {
                    q["after"] = json!(after);
                }
                let page = caller.query(type_, &q)?;
                out.extend(ids_of(&page));
                if already + out.len() > MAX_RUN_OBJECTS {
                    return Err(too_large());
                }
                // the kernel's `next` and nothing else: a page may be short, even empty, and
                // still go on (objects the caller cannot read are left out)
                match page.get("next").and_then(Value::as_str) {
                    Some(n) if !n.is_empty() => after = n.to_string(),
                    _ => return Ok((out, None)),
                }
            }
        }
    }
}

fn not_readable(id: &str) -> String {
    let v: Value = serde_json::from_str(&unreadable(id)).unwrap_or(json!({}));
    error(
        "tpl.not_readable",
        "an object of the selection cannot be read, or is not of the template's type",
        json!({ "object": id, "hint": v["params"]["hint"].clone() }),
    )
}

/// The operations that end the selection: `selected`, `total`, `created: 0`, and the work to do
/// (`tpl:RunPending`), or the report of an empty run.
fn complete_ops(run: &str, selected: &[String], now: &str) -> Vec<Value> {
    let mut ops = vec![
        json!({ "op": "update", "id": run, "types": { RUN: {
            "total": selected.len(), "created": 0, "selectedUntil": null } } }),
        json!({ "op": "text", "id": run, "textType": TEXT_SELECTED, "content": json!(selected).to_string() }),
    ];
    if selected.is_empty() {
        ops.push(json!({ "op": "attach", "id": run, "type": RUN_REPORT,
            "values": { "created": 0, "outcome": "created", "endedAt": now } }));
    } else {
        ops.push(json!({ "op": "attach", "id": run, "type": RUN_PENDING,
            "values": { "phase": "check", "done": 0 } }));
    }
    ops
}

fn stored_selected(system: &dyn Host, view: &Value, id: &str) -> Result<Vec<String>, String> {
    if !has_text(view, TEXT_SELECTED) {
        return Ok(vec![]);
    }
    let text = system.text(id, TEXT_SELECTED)?;
    Ok(serde_json::from_str::<Vec<String>>(&text).unwrap_or_default())
}

fn state_answer(view: &Value, id: &str) -> Value {
    let total = attr_i64(view, RUN, "total").unwrap_or(0);
    match attr(view, RUN, "selectedUntil").filter(|s| !s.is_empty()) {
        Some(n) if !carries(view, RUN_PENDING) && !carries(view, RUN_REPORT) => {
            json!({ "run": id, "total": total, "more": true, "next": n })
        }
        _ => json!({ "run": id, "total": total, "more": false }),
    }
}

/// The series a run was started with, as `TemplateInfo` for its edition.
fn run_template(system: &dyn Host, view: &Value) -> Result<TemplateInfo, String> {
    let series_id = refs(view, "template")
        .into_iter()
        .next()
        .unwrap_or_default();
    let edition_id = refs(view, "edition").into_iter().next().unwrap_or_default();
    let series = system.get(&series_id)?;
    let edition = system.get(&edition_id)?;
    let name = attr(&series, TEMPLATE, "name")
        .unwrap_or("")
        .trim()
        .to_string();
    Ok(TemplateInfo {
        id: series_id,
        edition: edition_id,
        worker: worker_of(&edition),
        for_type: attr(&series, TEMPLATE, "forType")
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(String::from),
        rule: data::parse_rule(attr(&edition, EDITION, "dataRule"))?,
        title_pattern: attr(&edition, EDITION, "titlePattern")
            .unwrap_or(&name)
            .to_string(),
        name,
    })
}

/// The links of the mark of a run: the carrier sets them on every document, so each names a
/// reference the mark's type declares, and the caller reads its target.
fn mark_links_allowed(caller: &dyn Host, m: &crate::request::Mark) -> Result<(), String> {
    let declared = format!("{}.", m.type_);
    for (reference, to) in &m.links {
        if !reference.starts_with(&declared) {
            return Err(bad_param(
                "mark",
                "a link of mark names a reference its type does not declare",
                "give references of the mark's type, as <type>.<field>",
            ));
        }
        if !caller.may(to, "read").unwrap_or(false) {
            return Err(error(
                "tpl.mark_denied",
                "you may not read the target of a link of the mark",
                json!({ "reference": reference, "target": to, "hint": "link the mark only to objects you may read" }),
            ));
        }
    }
    Ok(())
}

pub fn start_run(
    caller: &dyn Host,
    system: &dyn Host,
    params: &Value,
    now: &str,
) -> Result<Value, String> {
    if params.get("limit").is_some_and(|l| !l.is_null()) {
        return Err(error(
            "tpl.bad_run",
            "runs are no longer made page by page",
            json!({ "hint": "start the run without limit; the operations drone makes its documents" }),
        ));
    }
    if let Some(run) = opt_str(params, "run")? {
        return continue_run(caller, system, params, run);
    }
    let template = usable(
        caller,
        system,
        required(params, "template", "give the id of the template")?,
    )?;
    let date = document_date(params, now)?;
    let room = required(params, "room", "give the room the documents go to")?;
    let mark = mark(params)?;
    let mut art = create_art();
    if let Some(m) = &mark {
        art = format!("{art}+{}", m.type_);
    }
    if !caller.may(room, &format!("create@{RUN}")).unwrap_or(false)
        || !caller.may(room, &art).unwrap_or(false)
    {
        return Err(error(
            "tpl.no_target_rights",
            "you may not start a run that files documents in this room",
            json!({ "room": room, "hint": "a run needs tpl:runner and the right to create documents with tpl:Rendering (tpl:issuer) there" }),
        ));
    }
    // the mark needs its host: asked alone on a room, a type with `@requires` is never
    // creatable there, so the carrier is asked for the whole document it makes
    if let Some(m) = &mark
        && system.may(room, &create_art()).unwrap_or(false)
        && !system.may(room, &art).unwrap_or(false)
    {
        return Err(error(
            "tpl.mark_denied",
            "the module's carrier may not attach this mark in the room",
            json!({ "type": m.type_, "room": room, "hint": "give the carrier tpl:system create on the mark's type there" }),
        ));
    }
    if let Some(m) = &mark {
        mark_links_allowed(caller, m)?;
    }
    let selection = selection_of(params)?;
    let (ids, next) = select(caller, &template, &selection, "", 0)?;
    let local = format!("{LOCAL}-run");
    let mut values = json!({ "requestedAt": now, "total": ids.len(), "targetRoom": room,
        "documentDate": date });
    if let Some(n) = &next {
        values["selectedUntil"] = json!(n);
    }
    let mut ops = vec![
        json!({ "op": "create", "ref": local, "room": room, "types": { RUN: values } }),
        json!({ "op": "link", "reference": LINK_RUN_TEMPLATE, "from": local, "to": template.id }),
        json!({ "op": "link", "reference": LINK_RUN_EDITION, "from": local, "to": template.edition }),
        json!({ "op": "link", "reference": LINK_RUN_REQUESTER, "from": local, "to": caller.me() }),
        json!({ "op": "text", "id": local, "textType": TEXT_SELECTION, "content": selection.text() }),
    ];
    if let Some(m) = params.get("mark").filter(|m| !m.is_null()) {
        ops.push(
            json!({ "op": "text", "id": local, "textType": TEXT_MARK, "content": m.to_string() }),
        );
    }
    match &next {
        Some(_) => ops.push(
            json!({ "op": "text", "id": local, "textType": TEXT_SELECTED, "content": json!(ids).to_string() }),
        ),
        None => ops.extend(complete_ops(&local, &ids, now)),
    }
    let r = system.order(&Value::Array(ops))?;
    let run = created(&r, &local)?;
    Ok(match next {
        Some(n) => json!({ "run": run, "total": ids.len(), "more": true, "next": n }),
        None => json!({ "run": run, "total": ids.len(), "more": false }),
    })
}

fn continue_run(
    caller: &dyn Host,
    system: &dyn Host,
    params: &Value,
    run: &str,
) -> Result<Value, String> {
    let view = system.get(run).map_err(|_| no_run(run))?;
    if part(&view, RUN).is_none() || !caller.may(run, "read").unwrap_or(false) {
        return Err(no_run(run));
    }
    if !is_new(&view) {
        return Err(bad_run(run));
    }
    if refs(&view, "requestedBy").first() != Some(&caller.me()) {
        return Err(not_requester(run));
    }
    let until = attr(&view, RUN, "selectedUntil")
        .filter(|s| !s.is_empty())
        .map(String::from);
    let Some(until) = until.filter(|_| !carries(&view, RUN_PENDING) && !carries(&view, RUN_REPORT))
    else {
        return Ok(state_answer(&view, run));
    };
    // a repeated or lost call: nothing written, the answer says where the selection stands
    if opt_str(params, "after")? != Some(until.as_str()) {
        return Ok(state_answer(&view, run));
    }
    let stored: Value = if has_text(&view, TEXT_SELECTION) {
        serde_json::from_str(&system.text(run, TEXT_SELECTION)?).unwrap_or(json!({}))
    } else {
        json!({})
    };
    let selection = if stored.get("objects").is_some() {
        let s = selection_of(params)?;
        if !matches!(s, Selection::Objects(_))
            || stored != serde_json::from_str::<Value>(&s.text()).unwrap_or_default()
        {
            return Err(bad_param(
                "objects",
                "the list is not the one the run was started with",
                "continue with the same list of objects",
            ));
        }
        s
    } else {
        Selection::Query {
            type_: stored["type"].as_str().unwrap_or("").to_string(),
            condition: stored["where"].as_str().unwrap_or("").to_string(),
        }
    };
    let template = run_template(system, &view)?;
    let mut selected = stored_selected(system, &view, run)?;
    let guard = json!({ run: version(&view) });
    let (ids, next) = match select(caller, &template, &selection, &until, selected.len()) {
        Ok(x) => x,
        // the selection cannot be completed: the run goes, and the answer says why (an
        // operation that answers with an error writes nothing, so it is a success)
        Err(e) if SELECTION_ENDS.contains(&crate::error_id(&e).as_deref().unwrap_or("")) => {
            return deleted_run(system, &view, run, &guard, &e);
        }
        // anything else (the kernel busy, a lock): the run stays, `after` holds
        Err(e) => return Err(e),
    };
    selected.extend(ids);
    let mut seen = BTreeSet::new();
    if selected.iter().any(|i| !seen.insert(i.clone())) {
        return deleted_run(system, &view, run, &guard, &bad_run(run));
    }
    let now = attr(&view, RUN, "requestedAt").unwrap_or("").to_string();
    let ops = match &next {
        Some(n) => vec![
            json!({ "op": "update", "id": run, "types": { RUN: { "total": selected.len(), "selectedUntil": n } } }),
            json!({ "op": "text", "id": run, "textType": TEXT_SELECTED, "content": json!(selected).to_string() }),
        ],
        None => complete_ops(run, &selected, &now),
    };
    system.order(&json!({ "ops": ops, "expectVersions": guard }))?;
    Ok(match next {
        Some(n) => json!({ "run": run, "total": selected.len(), "more": true, "next": n }),
        None => json!({ "run": run, "total": selected.len(), "more": false }),
    })
}

/// The errors of a selection after which a run cannot be completed.
const SELECTION_ENDS: [&str; 3] = ["tpl.not_readable", "tpl.wrong_type", "tpl.run_too_large"];

/// Deletes a run whose selection cannot be completed and answers with the reason:
/// `{run, deleted: true, error: {errorId, description, params}}`.
fn deleted_run(
    system: &dyn Host,
    view: &Value,
    run: &str,
    guard: &Value,
    e: &str,
) -> Result<Value, String> {
    let err: Value = serde_json::from_str(e).unwrap_or_else(|_| json!({ "description": e }));
    // live references from outside hold the run (the kernel would refuse the whole call at its
    // end): it stays, and the call fails with `tpl.referenced` or `tpl.not_deletable`, the reason
    // the selection ended as `selectionCause`; the next `startRun {run}` or `cancelRun` deletes it
    // once nothing holds it. Errors of the whole call go on unchanged.
    crate::blocked::check_one(system, "run", run, &[]).map_err(|h| {
        let Ok(mut v) = serde_json::from_str::<Value>(&h) else {
            return h;
        };
        let refusal = matches!(
            v["error_id"].as_str(),
            Some(crate::blocked::REFERENCED) | Some("tpl.not_deletable")
        );
        match v.get_mut("params").and_then(Value::as_object_mut) {
            Some(p) if refusal => {
                p.insert(
                    "selectionCause".into(),
                    err.get("error_id")
                        .or_else(|| err.get("errorId"))
                        .cloned()
                        .unwrap_or(Value::Null),
                );
                v.to_string()
            }
            _ => h,
        }
    })?;
    system.order(&json!({ "ops": delete_ops(view, run), "expectVersions": guard }))?;
    Ok(
        json!({ "run": run, "deleted": true, "more": false, "error": {
        "errorId": err.get("error_id").or_else(|| err.get("errorId")).cloned().unwrap_or(Value::Null),
        "description": err.get("description").cloned().unwrap_or(Value::Null),
        "params": err.get("params").cloned().unwrap_or(Value::Null) } }),
    )
}

/// The values of the report that ends a run.
pub(crate) fn report_op(view: &Value, id: &str, outcome: &str, now: &str) -> Value {
    json!({ "op": "attach", "id": id, "type": RUN_REPORT, "values": {
        "created": attr_i64(view, RUN, "created").unwrap_or(0), "outcome": outcome, "endedAt": now } })
}

/// The operations that let a stopped run go on from where its documents end: the notes of what
/// was missing go, the phase `check` starts again at `created`.
pub(crate) fn reset_ops(view: &Value, id: &str) -> Vec<Value> {
    let mut ops = vec![];
    if carries(view, RUN_MISSING) {
        ops.extend(end_text(view, id, TEXT_MISSING));
        ops.push(json!({ "op": "detach", "id": id, "type": RUN_MISSING }));
    }
    ops.push(json!({ "op": "update", "id": id, "types": { RUN_PENDING: {
        "phase": "check", "done": attr_i64(view, RUN, "created").unwrap_or(0) } } }));
    ops
}

/// The error a stopped run answers, from its notes.
fn missing_error(system: &dyn Host, view: &Value, id: &str) -> Option<String> {
    let count = attr_i64(view, RUN_MISSING, "count").unwrap_or(0);
    if count == 0 {
        return None;
    }
    let entries = run_missing(system, view, id);
    let reasons: Vec<&str> = entries
        .iter()
        .filter_map(|e| e.get("reason").and_then(Value::as_str))
        .collect();
    let kind = if reasons.contains(&"mark_denied") {
        StepError::MarkDenied
    } else if reasons.contains(&"no_target_rights") {
        StepError::NoTargetRights
    } else if !reasons.is_empty() && reasons.iter().all(|r| *r == "not_readable") {
        StepError::NotReadable
    } else {
        StepError::MissingData
    };
    Some(step_error(kind, id, count as usize))
}

/// The operations that note what is missing: `tpl:RunMissing` with its count and the first
/// [`MAX_MISSING`] entries.
fn missing_ops(view: &Value, id: &str, before: &[Value], new: &[Value]) -> Vec<Value> {
    let count = attr_i64(view, RUN_MISSING, "count").unwrap_or(0) + new.len() as i64;
    let mut all: Vec<Value> = before.to_vec();
    all.extend(new.iter().cloned());
    all.truncate(MAX_MISSING);
    let mut ops = vec![];
    if carries(view, RUN_MISSING) {
        ops.push(json!({ "op": "update", "id": id, "types": { RUN_MISSING: { "count": count } } }));
    } else {
        ops.push(
            json!({ "op": "attach", "id": id, "type": RUN_MISSING, "values": { "count": count } }),
        );
    }
    ops.push(json!({ "op": "text", "id": id, "textType": TEXT_MISSING, "content": json!(all).to_string() }));
    ops
}

/// Why an object cannot be made: `(reason, error id)`; `None` when its document can be made (a
/// limit of the processing makes a document with `rejectedWith`).
fn object_problem(
    drone: &dyn Host,
    template: &TemplateInfo,
    id: &str,
) -> Result<Option<(&'static str, String)>, String> {
    if drone.get(id).is_err() {
        return Ok(Some(("not_readable", "tpl.not_readable".into())));
    }
    match prepare_data(
        template,
        data::read(drone, &template.rule, &[id.to_string()]),
        None,
    ) {
        Ok(_) => Ok(None),
        // a failed call of a data operation aborts the whole order in the kernel: no object
        // can be passed over, the step fails and the drone tries again
        Err(e) if matches!(template.rule, Rule::Op { .. }) => Err(e),
        Err(e) => {
            let eid = error_id(&e).unwrap_or_else(|| "tpl.render_failed".into());
            let reason = if eid == "tpl.missing_data" {
                "missing_data"
            } else {
                "data_failed"
            };
            Ok(Some((reason, eid)))
        }
    }
}

pub fn step_run(
    caller: &dyn Host,
    system: &dyn Host,
    params: &Value,
    now: &str,
) -> Result<Value, String> {
    let id = required(params, "id", "give the id of the run")?;
    let view = system.get(id).map_err(|_| no_run(id))?;
    if part(&view, RUN).is_none() {
        return Err(no_run(id));
    }
    if !caller
        .may(id, &format!("create@{RUN_ATTEMPT}"))
        .unwrap_or(false)
    {
        // a run whose work is done answers so to the drone that may read it
        if !carries(&view, RUN_PENDING) && caller.may(id, "read").unwrap_or(false) {
            return Ok(json!({ "more": false, "tx": null }));
        }
        return Err(no_run(id));
    }
    if !is_new(&view) {
        return fail_final(caller, system, id, bad_run(id));
    }
    let done_answer = json!({ "more": false, "tx": null });
    if !carries(&view, RUN_PENDING) {
        return Ok(done_answer);
    }
    let guard = json!({ id: version(&view) });
    if carries(&view, RUN_CANCEL) {
        let ops = vec![
            json!({ "op": "detach", "id": id, "type": RUN_PENDING }),
            json!({ "op": "detach", "id": id, "type": RUN_CANCEL }),
            report_op(&view, id, "cancelled", now),
        ];
        system.order(&json!({ "ops": ops, "expectVersions": guard }))?;
        return Ok(done_answer);
    }
    let template = run_template(system, &view)?;
    let selected = stored_selected(system, &view, id)?;
    let room = attr(&view, RUN, "targetRoom").unwrap_or("").to_string();
    let run_created = attr_i64(&view, RUN, "created").unwrap_or(0) as usize;
    let phase = attr(&view, RUN_PENDING, "phase").unwrap_or("check");
    let done = attr_i64(&view, RUN_PENDING, "done").unwrap_or(0) as usize;
    // what is missing fails the run once every object is checked (or the list of what is missing
    // is full, or the target room is the problem), not after the first portion with a finding
    if let Some(e) = missing_error(system, &view, id) {
        let count = attr_i64(&view, RUN_MISSING, "count").unwrap_or(0) as usize;
        let room_problem = run_missing(system, &view, id).iter().any(|m| {
            matches!(
                m.get("reason").and_then(Value::as_str),
                Some("no_target_rights" | "mark_denied")
            )
        });
        if phase != "check" || done >= selected.len() || count >= MAX_MISSING || room_problem {
            return fail_final(caller, system, id, e);
        }
    }
    let mark_param: Option<Value> = if has_text(&view, TEXT_MARK) {
        serde_json::from_str(&system.text(id, TEXT_MARK)?).ok()
    } else {
        None
    };
    let mark: Option<Mark> = match &mark_param {
        Some(m) => crate::request::mark(&json!({ "mark": m }))?,
        None => None,
    };
    let start = caller.clock_ms();
    let progress = |phase: &str, done: usize, created: usize| json!({ "phase": phase, "done": done, "created": created, "total": selected.len() });
    if phase == "check" {
        // the rights in the target room, once at the start of the phase
        if done == run_created {
            let mut problems = vec![];
            if !system.may(&room, &create_art()).unwrap_or(false) {
                problems.push(json!({ "id": room, "reason": "no_target_rights" }));
            }
            // with the document it is attached to: a mark requires its host
            else if let Some(m) = &mark
                && !system
                    .may(&room, &format!("{}+{}", create_art(), m.type_))
                    .unwrap_or(false)
            {
                problems.push(json!({ "id": room, "reason": "mark_denied" }));
            }
            if !problems.is_empty() {
                let ops = missing_ops(&view, id, &[], &problems);
                system.order(&json!({ "ops": ops, "expectVersions": guard }))?;
                return Ok(
                    json!({ "more": true, "tx": null, "progress": progress("check", done, run_created) }),
                );
            }
        }
        let before = run_missing(system, &view, id);
        let mut new = vec![];
        let mut pos = done;
        while pos < selected.len() && pos < done + CHECK_PORTION {
            if pos > done && caller.clock_ms().saturating_sub(start) >= DEADLINE_MS {
                break;
            }
            if let Some((reason, eid)) = object_problem(caller, &template, &selected[pos])? {
                new.push(json!({ "id": selected[pos], "reason": reason, "errorId": eid }));
            }
            pos += 1;
            if before.len() + new.len() >= MAX_MISSING {
                break;
            }
        }
        let mut ops = vec![];
        let finished = pos >= selected.len() || before.len() + new.len() >= MAX_MISSING;
        if !new.is_empty() {
            ops.extend(missing_ops(&view, id, &before, &new));
        }
        let any_missing = !new.is_empty() || !before.is_empty();
        if finished && !any_missing {
            ops.push(json!({ "op": "update", "id": id, "types": { RUN_PENDING: { "phase": "create", "done": run_created } } }));
        } else {
            ops.push(
                json!({ "op": "update", "id": id, "types": { RUN_PENDING: { "done": pos } } }),
            );
        }
        system.order(&json!({ "ops": ops, "expectVersions": guard }))?;
        let p = if finished && !any_missing {
            progress("create", run_created, run_created)
        } else {
            progress("check", pos, run_created)
        };
        return Ok(json!({ "more": true, "tx": null, "progress": p }));
    }
    // phase create: the next documents and the counters, in one order
    let requester = refs(&view, "requestedBy")
        .into_iter()
        .next()
        .unwrap_or_default();
    let date = attr(&view, RUN, "documentDate")
        .map(String::from)
        .unwrap_or_else(|| now[..10.min(now.len())].to_string());
    let mut ops = vec![];
    let mut pos = run_created;
    while pos < selected.len() && pos < run_created + CREATE_PORTION {
        if pos > run_created && caller.clock_ms().saturating_sub(start) >= DEADLINE_MS {
            break;
        }
        let object = &selected[pos];
        let ids = vec![object.clone()];
        // an object that cannot be read is noted, whatever the data rule (an operation as data
        // rule would otherwise get the error unchanged and not final)
        let read = if caller.get(object).is_err() {
            Err(not_readable(object))
        } else {
            data::read(caller, &template.rule, &ids)
        };
        let gone = read
            .as_ref()
            .err()
            .is_some_and(|e| error_id(e).as_deref() == Some("tpl.not_readable"));
        let prepared: Prepared = match prepare_data(&template, read, None) {
            Ok(p) => p,
            Err(e) if !gone && matches!(template.rule, Rule::Op { .. }) => return Err(e),
            Err(e) => {
                // something that was there in phase check is gone: note it, write nothing else
                let eid = error_id(&e).unwrap_or_default();
                let reason = match eid.as_str() {
                    "tpl.not_readable" => "not_readable",
                    "tpl.missing_data" => "missing_data",
                    _ => "data_failed",
                };
                let entry = json!({ "id": object, "reason": reason, "errorId": eid });
                let ops = missing_ops(&view, id, &run_missing(system, &view, id), &[entry]);
                system.order(&json!({ "ops": ops, "expectVersions": guard }))?;
                return Ok(
                    json!({ "more": true, "tx": null, "progress": progress("create", run_created, run_created) }),
                );
            }
        };
        let local = format!("{LOCAL}-d{pos}");
        let mut doc = document_ops(
            &local, &room, &template, &ids, &prepared, &requester, now, &date,
        );
        doc.push(json!({ "op": "link", "reference": LINK_RENDERING_RUN, "from": local, "to": id }));
        if let Some(m) = &mark {
            doc[0]["types"][m.type_.as_str()] = m.values.clone();
            for (reference, to) in &m.links {
                doc.push(json!({ "op": "link", "reference": reference, "from": local, "to": to }));
            }
        }
        ops.extend(doc);
        pos += 1;
    }
    let last = pos >= selected.len();
    ops.push(json!({ "op": "update", "id": id, "types": { RUN: { "created": pos } } }));
    if last {
        ops.push(json!({ "op": "detach", "id": id, "type": RUN_PENDING }));
        ops.push(
            json!({ "op": "attach", "id": id, "type": RUN_REPORT, "values": {
            "created": pos, "outcome": "created", "endedAt": now } }),
        );
    } else {
        ops.push(json!({ "op": "update", "id": id, "types": { RUN_PENDING: { "done": pos } } }));
    }
    system.order(&json!({ "ops": ops, "expectVersions": guard }))?;
    Ok(json!({ "more": !last, "tx": null, "progress": progress("create", pos, pos) }))
}

pub fn fail_run(caller: &dyn Host, _system: &dyn Host, params: &Value) -> Result<Value, String> {
    let id = required(params, "id", "give the id of the run")?;
    if !caller
        .may(id, &format!("create@{RUN_ATTEMPT}"))
        .unwrap_or(false)
    {
        return Err(no_run(id));
    }
    Ok(json!({}))
}

/// The run of `retryRun` and `cancelRun`: a run of this version that the caller may end.
fn endable(caller: &dyn Host, system: &dyn Host, run: &str) -> Result<Value, String> {
    if !caller.may(run, "read").unwrap_or(false) {
        return Err(no_run(run));
    }
    let view = system.get(run).map_err(|_| no_run(run))?;
    if part(&view, RUN).is_none() {
        return Err(no_run(run));
    }
    if !is_new(&view) {
        return Err(bad_run(run));
    }
    if !may_end_run(caller, &view, run) {
        return Err(not_requester(run));
    }
    Ok(view)
}

pub fn retry_run(caller: &dyn Host, system: &dyn Host, params: &Value) -> Result<Value, String> {
    let run = required(params, "run", "give the id of the run")?;
    let view = endable(caller, system, run)?;
    if carries(&view, RUN_PENDING_FAILURE) {
        return Err(kernel_resolves(run));
    }
    if !carries(&view, RUN_PENDING) {
        return Err(error(
            "tpl.bad_run",
            "the run has no work left to retry",
            json!({ "run": run, "hint": "tpl:runState tells how the run ended" }),
        ));
    }
    let mut ops = reset_ops(&view, run);
    if own_task(&view) {
        ops.extend(release_task(&view, run));
    }
    system.order(&json!({ "ops": ops, "expectVersions": { run: version(&view) } }))?;
    Ok(json!({ "run": run, "done": attr_i64(&view, RUN, "created").unwrap_or(0) }))
}

pub fn cancel_run(caller: &dyn Host, system: &dyn Host, params: &Value) -> Result<Value, String> {
    let run = required(params, "run", "give the id of the run")?;
    let view = endable(caller, system, run)?;
    if carries(&view, RUN_PENDING_FAILURE) {
        return Err(kernel_resolves(run));
    }
    let guard = json!({ run: version(&view) });
    if carries(&view, RUN_REPORT) {
        return Ok(json!({ "run": run, "cancelled": false }));
    }
    if !carries(&view, RUN_PENDING) {
        // the selection never ended: the run goes (a task first, with its marker), unless live
        // references from outside hold it (`tpl.referenced`)
        crate::blocked::check_one(system, "run", run, &[])?;
        system.order(&json!({ "ops": delete_ops(&view, run), "expectVersions": guard }))?;
        return Ok(json!({ "run": run, "cancelled": true, "deleted": true }));
    }
    // whoever cancels attaches the mark in its own order (`guardRunCancel` checks it)
    if !carries(&view, RUN_CANCEL) {
        caller.order(
            &json!({ "ops": [{ "op": "attach", "id": run, "type": RUN_CANCEL, "values": {} }],
            "expectVersions": guard }),
        )?;
    }
    Ok(json!({ "run": run, "cancelled": true }))
}

/// The stage of a run.
fn stage(view: &Value) -> &'static str {
    if let Some(o) = attr(view, RUN_REPORT, "outcome") {
        return match o {
            "cancelled" => "cancelled",
            "closed" => "closed",
            _ => "created",
        };
    }
    if carries(view, RUN_PENDING_FAILURE) {
        return "failed";
    }
    match attr(view, RUN_PENDING, "phase") {
        Some("create") => "creating",
        Some(_) => "checking",
        None if legacy::run_cursor(view).is_none() && !is_new(view) => "created",
        None => "selecting",
    }
}

pub fn run_state(caller: &dyn Host, system: &dyn Host, params: &Value) -> Result<Value, String> {
    let run = required(params, "run", "give the id of the run")?;
    let view = caller.get(run).map_err(|_| no_run(run))?;
    if part(&view, RUN).is_none() {
        return Err(no_run(run));
    }
    let full = system.get(run).map_err(|_| no_run(run))?;
    let offset: u32 = match opt_str(params, "after")? {
        None => 0,
        Some(a) => a.parse().map_err(|_| {
            bad_param(
                "after",
                "not a position of this operation",
                "pass next of the previous answer unchanged",
            )
        })?,
    };
    // the documents of the run: still waiting (`runRenderings`), made (`runDocuments`), and those
    // of a run of 0.4 (`renderedDocuments`), one list after the other
    let mut ids: Vec<String> = vec![];
    let mut position = 0u32;
    let mut more = false;
    for end in ["runRenderings", "runDocuments", legacy::END_RUN_DOCUMENTS] {
        let mut at = 0u32;
        loop {
            let page = system.ends(run, end, at, RUN_STATE_PAGE)?;
            let got = ids_of(&page);
            let n = got.len() as u32;
            for g in got {
                if position >= offset && (ids.len() as u32) < RUN_STATE_PAGE {
                    ids.push(g);
                } else if position >= offset {
                    more = true;
                }
                position += 1;
            }
            if n < RUN_STATE_PAGE {
                break;
            }
            at += n;
        }
    }
    let (mut open, mut failed, mut done, mut released) = (0u64, 0u64, 0u64, 0u64);
    for id in &ids {
        let Ok(doc) = system.get(id) else { continue };
        if part(&doc, RENDERING).is_some() {
            if carries(&doc, RENDERING_FAILURE) || legacy::failed_for_good(&doc) {
                failed += 1;
            } else {
                open += 1;
            }
        } else if carries(&doc, GENERATED) {
            done += 1;
        } else {
            released += 1;
        }
    }
    let total = attr_i64(&full, RUN, "total").unwrap_or(0);
    let created_n = attr_i64(&full, RUN, "created")
        .or_else(|| attr_i64(&full, RUN_REPORT, "created"))
        .unwrap_or(total);
    let st = stage(&full);
    let mut out = json!({ "stage": st, "total": total, "created": created_n, "open": open,
        "failed": failed, "done": done, "released": released });
    if more {
        out["next"] = json!((offset + RUN_STATE_PAGE).to_string());
    } else {
        out["next"] = Value::Null;
        if is_new(&full) {
            out["gone"] = json!((created_n - i64::from(position)).max(0));
        } else {
            out["gone"] = json!((total - i64::from(position)).max(0));
        }
    }
    if st == "failed"
        && let Some(f) = failure(&full, RUN_PENDING_FAILURE)
    {
        out["failure"] = json!({ "errorId": f.error_id, "message": f.message,
            "attempts": f.attempts, "failedAt": f.failed_at });
    }
    if carries(&full, RUN_MISSING) {
        let entries = run_missing(system, &full, run);
        let named: Vec<Value> = entries
            .into_iter()
            .take(STATE_MISSING)
            .map(|mut e| {
                // names only where the caller reads the object
                let readable = e
                    .get("id")
                    .and_then(Value::as_str)
                    .is_some_and(|i| caller.may(i, "read").unwrap_or(false));
                if !readable && let Some(m) = e.as_object_mut() {
                    m.remove("name");
                }
                e
            })
            .collect();
        out["missing"] = json!({ "count": attr_i64(&full, RUN_MISSING, "count").unwrap_or(0),
            "entries": named });
    }
    let _ = Map::<String, Value>::new();
    Ok(out)
}
