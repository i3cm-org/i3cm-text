//! `request {template, object?, objects?, title?} -> {job, title, dataHash}`
//! `startRun {template, type, filter? | where?, after?, limit?, run?} -> {run, jobs, skipped, next}`
//!
//! Both read the data with the caller's rights, as the template's data rule says, and open jobs
//! for the drone. Checked first, in the caller's identity:
//!
//! * the template can be read and is active (a draft only for those who may write it) and has
//!   content;
//! * every object can be read;
//! * the caller may create a document where the result will go (the room of the first object):
//!   the document holds data read with the caller's rights and becomes visible to whoever reads
//!   that room, so only someone who could file it there may ask for it.
//!
//! The job is written by the module's carrier: it holds the data as text `data`, its hash, the
//! template's state (hash), the date of the document and the target room. Jobs and runs lie in
//! the caller's request room under `tpl/requests` (see `rooms`); the room work comes last,
//! after every check and every read.

use serde_json::{Value, json};

use crate::data::{self, Rule};
use crate::rooms::{in_room, prepare, reserved};
use crate::view::{attr, has_content, part, refs, rooms, version};
use crate::{
    DOCUMENT, Host, JOB, LINK_JOB_REQUESTER, LINK_JOB_RUN, LINK_JOB_SUBJECTS, LINK_JOB_TEMPLATE,
    LINK_RUN_REQUESTER, LINK_RUN_TEMPLATE, MAX_OBJECTS, RUN, TEMPLATE, TEXT_DATA, bad_param,
    created, error, id_list, module_room, opt_str, required,
};

/// The cursor of a run whose last page was taken.
const RUN_COMPLETE: &str = "!complete";

/// A template as the caller sees it, checked for use.
pub(crate) struct TemplateInfo {
    pub id: String,
    pub worker: &'static str,
    pub for_type: Option<String>,
    pub rule: Rule,
    pub hash: String,
    pub title_pattern: String,
}

/// The data operations the tenant allows in data rules (`dataOperations` of `tpl:Settings`).
fn allowed_operations(system: &dyn Host) -> Result<Vec<String>, String> {
    let page = system.query(
        crate::SETTINGS,
        // list attributes cannot be filtered on; settings objects are few, so read them all (an
        // empty condition matches every object; without `where` the kernel compares attributes)
        &json!({ "where": "", "limit": 10 }),
    )?;
    let mut out = vec![];
    for item in page
        .get("items")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(id) = item.get("id").and_then(Value::as_str) else {
            continue;
        };
        let view = system.get(id)?;
        if let Some(list) = part(&view, crate::SETTINGS)
            .and_then(|p| p.get("dataOperations"))
            .and_then(Value::as_array)
        {
            out.extend(list.iter().filter_map(Value::as_str).map(String::from));
        }
    }
    Ok(out)
}

pub(crate) fn usable_template(
    caller: &dyn Host,
    system: &dyn Host,
    id: &str,
) -> Result<TemplateInfo, String> {
    let not_found = || {
        error(
            "tpl.not_found",
            "no such template",
            json!({ "template": id, "hint": "give the id of a template you may read" }),
        )
    };
    let view = caller.get(id).map_err(|_| not_found())?;
    if part(&view, TEMPLATE).is_none() {
        return Err(not_found());
    }
    let status = attr(&view, TEMPLATE, "status").unwrap_or("draft");
    if status != "active" && !caller.may(id, "write")? {
        return Err(error(
            "tpl.template_inactive",
            "the template is not active",
            json!({ "status": status, "hint": "ask an author to activate the template" }),
        ));
    }
    if !has_content(&view) {
        return Err(error(
            "tpl.no_content",
            "the template has no file",
            json!({ "hint": "upload the template file (.typ or .docx) first" }),
        ));
    }
    let rule = data::parse_rule(attr(&view, TEMPLATE, "dataRule"))?;
    // A data operation runs with the rights of whoever asks for a document; the template's author
    // chooses it. Only operations the tenant's administrators listed are allowed.
    if let Rule::Op { op, .. } = &rule
        && !allowed_operations(system)?.iter().any(|a| a == op)
    {
        return Err(error(
            "tpl.operation_not_allowed",
            "the data operation of the template is not allowed in this tenant",
            json!({ "op": op, "hint": "an administrator adds it to dataOperations of the tpl settings" }),
        ));
    }
    let name = attr(&view, TEMPLATE, "name").unwrap_or("Document");
    // Asset names must be usable by the worker: unique and not `template`. Checked here so that
    // a drone never takes a job it cannot run.
    if crate::view::truncated(&view, "assets") {
        return Err(error(
            "tpl.too_many_assets",
            "the template has more than 100 assets",
            json!({ "hint": "remove assets the template does not use" }),
        ));
    }
    let mut names: Vec<String> = vec![];
    for aid in refs(&view, "assets") {
        let a = caller
            .get(&aid)
            .map_err(|_| bad_assets("an asset of the template cannot be read"))?;
        let n = attr(&a, crate::ASSET, "name").unwrap_or("").to_string();
        if n.is_empty() || n == "template" || names.contains(&n) {
            return Err(bad_assets(
                "asset names must be set, unique and not `template`",
            ));
        }
        names.push(n);
    }
    let engine = attr(&view, TEMPLATE, "engine").unwrap_or("typst");
    let output = attr(&view, TEMPLATE, "output").unwrap_or("pdf");
    if !matches!(
        (engine, output),
        ("typst", "pdf")
            | ("docx", "docx")
            | ("docx", "pdf")
            | ("odt", "odt")
            | ("odt", "pdf")
            | ("latex", "pdf")
    ) || (engine == "odt"
        && output == "pdf"
        && attr(&view, TEMPLATE, "pdfRoute") == Some("worker"))
    {
        return Err(error(
            "tpl.bad_template",
            "the template's engine cannot write its output",
            json!({ "engine": engine, "output": output, "hint": "typst and latex write pdf; docx and odt write themselves or pdf (odt to pdf only through office)" }),
        ));
    }
    let route = attr(&view, TEMPLATE, "pdfRoute").unwrap_or("office");
    let worker = if engine == "latex" {
        crate::WORKER_LATEX
    } else if engine != "typst" && output == "pdf" && route != "worker" {
        crate::WORKER_OFFICE
    } else {
        crate::WORKER
    };
    // a PDF standard the worker cannot write would fail every job later at the drone
    let standard = attr(&view, TEMPLATE, "pdfStandard").unwrap_or("");
    let standards: &[&str] = if worker == crate::WORKER_LATEX {
        // \DocumentMetadata in the LaTeX worker
        &["", "a-2b", "a-3b"]
    } else if worker == crate::WORKER_OFFICE {
        &["", "a-1b", "a-2b", "a-3b"]
    } else if engine == "docx" && output == "pdf" {
        // the built-in DOCX converter of the worker `templates` writes PDF/A-2b only
        &["", "a-2b"]
    } else {
        &[
            "", "a-1b", "a-2b", "a-2u", "a-2a", "a-3b", "a-3u", "a-3a", "a-4", "ua-1",
        ]
    };
    if !standards.contains(&standard) {
        return Err(error(
            "tpl.bad_template",
            "the template's PDF standard cannot be written on its route",
            json!({ "pdfStandard": standard, "hint": "LibreOffice writes a-1b, a-2b, a-3b; LaTeX a-2b, a-3b; Typst also a-1b, a-2u, a-2a, a-3u, a-3a, a-4, ua-1" }),
        ));
    }
    let e_invoice = attr(&view, TEMPLATE, "eInvoice").unwrap_or("").trim();
    if !matches!(e_invoice, "" | "factur-x-en16931" | "factur-x-basic") {
        return Err(error(
            "tpl.bad_template",
            "the template's e-invoice profile is unknown",
            json!({ "eInvoice": e_invoice, "hint": "use factur-x-en16931 or factur-x-basic" }),
        ));
    }
    if !e_invoice.is_empty()
        && (engine != "typst" || output != "pdf" || !matches!(standard, "" | "a-3b"))
    {
        return Err(error(
            "tpl.bad_template",
            "an e-invoice is embedded only by the Typst engine in PDF/A-3b",
            json!({ "eInvoice": e_invoice, "hint": "set engine typst, output pdf and leave pdfStandard empty or a-3b" }),
        ));
    }
    Ok(TemplateInfo {
        id: id.to_string(),
        worker,
        for_type: attr(&view, TEMPLATE, "forType")
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(String::from),
        rule,
        hash: data::template_hash(caller, &view)?,
        title_pattern: attr(&view, TEMPLATE, "titlePattern")
            .unwrap_or(name)
            .to_string(),
    })
}

fn bad_assets(detail: &str) -> String {
    error(
        "tpl.bad_asset",
        detail,
        json!({ "hint": "an author fixes the template's assets" }),
    )
}

/// Refuses objects of another type than the template is made for.
fn check_type(template: &TemplateInfo, view: &Value, id: &str) -> Result<(), String> {
    let Some(t) = &template.for_type else {
        return Ok(());
    };
    let carries = view
        .get("types")
        .and_then(Value::as_array)
        .is_some_and(|a| {
            a.iter()
                .any(|x| x.get("type").and_then(Value::as_str) == Some(t.as_str()))
        })
        || part(view, t).is_some();
    if carries {
        return Ok(());
    }
    Err(error(
        "tpl.wrong_type",
        "the template is not made for this object",
        json!({ "object": id, "forType": t, "hint": "choose a template made for this kind of object" }),
    ))
}

/// The room the document will go to, after checking that the caller could file it there.
///
/// 1. With the caller's handle: the first object can be read.
/// 2. With the carrier's handle: the rooms the object lies in (the caller may not read room
///    objects, and then sees none).
/// 3. The rooms in which the caller may create a document (`may` on a room answers without a
///    right on the room object). None: `tpl.no_target_rights`. The object lies in one room: that
///    one. Several: the one room the caller may file in and also reads; otherwise
///    `tpl.target_ambiguous`, naming only rooms the caller reads.
fn target_room(caller: &dyn Host, system: &dyn Host, ids: &[String]) -> Result<String, String> {
    let create = format!("create@{DOCUMENT}");
    let Some(first) = ids.first() else {
        let room = module_room(system)?;
        if caller.may(&room, &create)? {
            return Ok(room);
        }
        return Err(no_target());
    };
    caller.get(first).map_err(|_| unreadable(first))?;
    let all = rooms(&system.get(first).map_err(|_| unreadable(first))?);
    let mut creatable = vec![];
    for r in &all {
        if caller.may(r, &create)? {
            creatable.push(r.clone());
        }
    }
    match (all.as_slice(), creatable.as_slice()) {
        ([], _) => Err(unreadable(first)),
        (_, []) => Err(no_target()),
        ([_], [one]) => Ok(one.clone()),
        _ => {
            let mut candidates = vec![];
            for r in creatable {
                if caller.may(&r, "read")? {
                    candidates.push(r);
                }
            }
            if candidates.len() == 1 {
                return Ok(candidates.remove(0));
            }
            Err(error(
                "tpl.target_ambiguous",
                "the first object lies in several rooms, and the room for the document is not clear",
                json!({ "object": first, "rooms": candidates, "count": candidates.len(),
                    "hint": "ask for the document on an object that lies in one room, or for the right to read and file in exactly one of its rooms" }),
            ))
        }
    }
}

fn no_target() -> String {
    error(
        "tpl.no_target_rights",
        "you may not file documents where this document would go",
        json!({ "hint": "the document goes to the room of the first object; ask for the right to create documents there" }),
    )
}

fn unreadable(id: &str) -> String {
    error(
        "tpl.not_found",
        "an object of the job cannot be read",
        json!({ "object": id, "hint": "name only objects you may read" }),
    )
}

/// The operations that open one job (local name `local`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn job_ops(
    local: &str,
    template: &TemplateInfo,
    ids: &[String],
    data: &Value,
    me: &str,
    now: &str,
    date: &str,
    target: &str,
    run: Option<&str>,
) -> Result<Vec<Value>, String> {
    let (text, hash) = data::serialize(data)?;
    let title = data::title(&template.title_pattern, data);
    let mut values = json!({
        "state": "open",
        "worker": template.worker,
        "requestedAt": now,
        "documentDate": date,
        "templateHash": template.hash,
        "dataHash": hash,
        "attempts": 0,
        "targetRoom": target,
    });
    if !title.is_empty() {
        values["title"] = json!(title);
    }
    let mut ops = vec![
        // the room is set by the caller of this function: the request room
        json!({ "op": "create", "ref": local, "types": { JOB: values } }),
        json!({ "op": "link", "reference": LINK_JOB_TEMPLATE, "from": local, "to": template.id }),
        json!({ "op": "link", "reference": LINK_JOB_REQUESTER, "from": local, "to": me }),
        json!({ "op": "text", "id": local, "textType": TEXT_DATA, "content": text }),
    ];
    for id in ids {
        ops.push(json!({ "op": "link", "reference": LINK_JOB_SUBJECTS, "from": local, "to": id }));
    }
    if let Some(run) = run {
        ops.push(json!({ "op": "link", "reference": LINK_JOB_RUN, "from": local, "to": run }));
    }
    Ok(ops)
}

/// The date of the document: the parameter `documentDate` (YYYY-MM-DD), else the UTC day of `now`.
fn document_date(params: &Value, now: &str) -> Result<String, String> {
    match opt_str(params, "documentDate")? {
        Some(d) if data::is_date(d) => Ok(d.to_string()),
        Some(_) => Err(bad_param(
            "documentDate",
            "not a date",
            "give the date as YYYY-MM-DD",
        )),
        None => Ok(now.get(..10).unwrap_or(now).to_string()),
    }
}

pub fn request(
    caller: &dyn Host,
    system: &dyn Host,
    params: &Value,
    now: &str,
) -> Result<Value, String> {
    let template = usable_template(
        caller,
        system,
        required(params, "template", "give the id of the template")?,
    )?;
    let date = document_date(params, now)?;
    let mut ids = id_list(params, "objects", MAX_OBJECTS)?;
    if let Some(one) = opt_str(params, "object")?
        && !ids.iter().any(|i| i == one)
    {
        ids.insert(0, one.to_string());
    }
    if ids.len() > MAX_OBJECTS {
        return Err(error(
            "tpl.too_many_objects",
            "too many objects for one document",
            json!({ "max": MAX_OBJECTS, "hint": "use startRun for one document per object" }),
        ));
    }
    for id in &ids {
        let view = caller.get(id).map_err(|_| unreadable(id))?;
        check_type(&template, &view, id)?;
    }
    let target = target_room(caller, system, &ids)?;
    let data = data::read(caller, &template.rule, &ids)?;
    let mut ops = job_ops(
        "job",
        &template,
        &ids,
        &data,
        &caller.me(),
        now,
        &date,
        &target,
        None,
    )?;
    if let Some(t) = opt_str(params, "title")?
        && let Some(values) = ops[0].pointer_mut(&format!("/types/{JOB}"))
    {
        values["title"] = json!(t.chars().take(200).collect::<String>());
    }
    let values = ops[0]["types"][JOB].clone();
    // last: the request room, and `requester` there in the same order as the job
    let (room, mut all) = prepare(caller, system)?;
    in_room(&mut ops, &room);
    all.extend(ops);
    let result = system.order(&Value::Array(all)).map_err(reserved)?;
    let job = created(&result, "job")?;
    Ok(json!({ "job": job, "title": values.get("title"), "dataHash": values["dataHash"] }))
}

pub fn start_run(
    caller: &dyn Host,
    system: &dyn Host,
    params: &Value,
    now: &str,
) -> Result<Value, String> {
    let template = usable_template(
        caller,
        system,
        required(params, "template", "give the id of the template")?,
    )?;
    let date = document_date(params, now)?;
    let type_ = required(
        params,
        "type",
        "give the type of the objects, e.g. sales:Invoice",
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
    let limit = match params.get("limit") {
        None | Some(Value::Null) => MAX_OBJECTS,
        Some(v) => v
            .as_u64()
            .filter(|n| (1..=MAX_OBJECTS as u64).contains(n))
            .map(|n| n as usize)
            .ok_or_else(|| bad_param("limit", "limit must be 1 to 50", "give a smaller limit"))?,
    };
    let after = opt_str(params, "after")?;
    let mut query = json!({ "where": condition, "limit": limit });
    if let Some(after) = after {
        query["after"] = json!(after);
    }
    let page = caller.query(type_, &query)?;
    let items: Vec<String> = page
        .get("items")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|i| i.get("id").and_then(Value::as_str).map(String::from))
                .collect()
        })
        .unwrap_or_default();
    let next = page.get("next").cloned().unwrap_or(Value::Null);

    let me = caller.me();
    // The run: a new one, or one this caller started earlier.
    // a continued run is updated only at the version read, so two continuations never lose a total
    let mut guard: Option<(String, i64)> = None;
    let (run_id, mut ops, done_before) = match opt_str(params, "run")? {
        Some(run) => {
            let not_yours = || {
                error(
                    "tpl.not_found",
                    "no such run of yours",
                    json!({ "run": run, "hint": "continue a run you started, with its template and filter" }),
                )
            };
            let view = caller.get(run).map_err(|_| not_yours())?;
            let same = refs(&view, "requestedBy").first().is_some_and(|r| *r == me)
                && refs(&view, "template")
                    .first()
                    .is_some_and(|t| *t == template.id)
                && attr(&view, RUN, "filter") == Some(condition.as_str());
            if !same {
                return Err(not_yours());
            }
            // Each page is taken once: the call must continue where the last one ended, and a
            // run whose last page was taken is complete.
            if attr(&view, RUN, "cursor") == Some(RUN_COMPLETE) {
                return Err(error(
                    "tpl.run_cursor",
                    "the run is complete: its last page was taken",
                    json!({ "hint": "start a new run for new objects" }),
                ));
            }
            if attr(&view, RUN, "cursor") != after {
                return Err(error(
                    "tpl.run_cursor",
                    "this page of the run was taken already, or is not the next one",
                    json!({ "cursor": attr(&view, RUN, "cursor"), "hint": "continue with after = the run's cursor (the next of the last call)" }),
                ));
            }
            guard = Some((run.to_string(), version(&view)));
            (
                run.to_string(),
                vec![],
                crate::view::attr_i64(&view, RUN, "total").unwrap_or(0),
            )
        }
        None => {
            let ops = vec![
                json!({ "op": "create", "ref": "run", "types": { RUN: {
                    "filter": condition, "requestedAt": now, "total": 0, "cursor": null } } }),
                json!({ "op": "link", "reference": LINK_RUN_TEMPLATE, "from": "run", "to": template.id }),
                json!({ "op": "link", "reference": LINK_RUN_REQUESTER, "from": "run", "to": me }),
            ];
            ("run".to_string(), ops, 0)
        }
    };
    let mut skipped = vec![];
    let mut locals = vec![];
    for (i, id) in items.iter().enumerate() {
        let ids = vec![id.clone()];
        let prepared = caller
            .get(id)
            .map_err(|_| unreadable(id))
            .and_then(|v| check_type(&template, &v, id))
            .and_then(|_| target_room(caller, system, &ids))
            .and_then(|target| {
                let data = match data::read(caller, &template.rule, &ids) {
                    // A failed call of a data operation aborts the whole order in the kernel,
                    // even if caught here: no object can be skipped, the call fails.
                    Err(e) if matches!(template.rule, Rule::Op { .. }) => return Ok(Err(e)),
                    other => other?,
                };
                job_ops(
                    &format!("job{i}"),
                    &template,
                    &ids,
                    &data,
                    &me,
                    now,
                    &date,
                    &target,
                    Some(&run_id),
                )
                .map(Ok)
            });
        let prepared = match prepared {
            Ok(Err(fatal)) => return Err(fatal),
            Ok(Ok(job)) => Ok(job),
            Err(e) => Err(e),
        };
        match prepared {
            Ok(job) => {
                ops.extend(job);
                locals.push(format!("job{i}"));
            }
            Err(e) => {
                let id_ = serde_json::from_str::<Value>(&e)
                    .ok()
                    .and_then(|v| v["error_id"].as_str().map(String::from));
                skipped.push(json!({ "object": id, "errorId": id_ }));
            }
        }
    }
    if locals.is_empty() && run_id == "run" {
        // nothing to do on this page: no empty run is left behind
        return Ok(json!({ "run": null, "jobs": [], "skipped": skipped, "next": next }));
    }
    // last: the request room, only when this call creates a run or a job
    if !ops.is_empty() {
        let (room, mut all) = prepare(caller, system)?;
        in_room(&mut ops, &room);
        all.extend(ops);
        ops = all;
    }
    let total = done_before + locals.len() as i64;
    // the cursor moves on even for a page without jobs, so that it is not taken again
    ops.push(json!({ "op": "update", "id": run_id, "types": { RUN: { "total": total, "cursor": if next.is_null() { json!(RUN_COMPLETE) } else { next.clone() } } } }));
    let order = match &guard {
        Some((id, v)) => json!({ "ops": ops, "expectVersions": { id.as_str(): v } }),
        None => Value::Array(ops),
    };
    let result = system.order(&order).map_err(reserved)?;
    let run = if run_id == "run" {
        created(&result, "run")?
    } else {
        run_id
    };
    let jobs = locals
        .iter()
        .map(|l| created(&result, l))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(json!({ "run": run, "jobs": jobs, "skipped": skipped, "next": next }))
}
