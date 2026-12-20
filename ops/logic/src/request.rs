//! `request {template, object?, objects?, title?, documentDate?, document?} -> {document, title,
//! dataHash, state}`
//! `startRun {template, type, filter? | where?, after?, limit?, run?, documentDate?} -> {run,
//! documents, failed, skipped, next}`
//!
//! Both read the data with the caller's rights, as the template's data rule says, and create the
//! documents at once, without content, each with the part type `tpl:Rendering` that holds the
//! data for the drone. Checked first, in the caller's identity:
//!
//! * the template can be read and is active (a draft only for those who may write it), has
//!   content and can be rendered;
//! * every object can be read and is of the template's type;
//! * the caller may create a document where it will go (the room of the first object): the
//!   document holds data read with the caller's rights and becomes visible to whoever reads that
//!   room, so only someone who could file it there may ask for it.
//!
//! Limits of the processing do not refuse the request: data over 4 MiB or a followed reference
//! end with more than 100 objects give a document in the failed state, with the error and a task
//! for the role `tpl:steward`, but without data. Refused are only rights, target and form.
//!
//! `request` with `document` asks again for a failed document: the caller must be able to create
//! documents in its room and write the document; the data are read anew.
//!
//! Every write is one order of the module's carrier, after every check and every read. A run lies
//! in the caller's request room under `tpl/requests` (see `rooms`) and holds its documents.

use serde_json::{Value, json};

use crate::data::{self, Rule};
use crate::parts::{
    detach_markers, end_text, error_text, failure_subject, failure_task, release_task,
    steward_task, task_values, unlink_all,
};
use crate::rooms::{prepare, reserved};
use crate::view::{attr, frozen, has_content, part, refs, rooms, version};
use crate::{
    CONFIG, DOCUMENT, Host, LINK_CONCERNS, LINK_RENDERING_REQUESTER, LINK_RENDERING_TEMPLATE,
    LINK_RUN_DOCUMENTS, LINK_RUN_REQUESTER, LINK_RUN_TEMPLATE, MAX_OBJECTS, MAX_TITLE, RENDERING,
    ROLE_STEWARD, RUN, SETTINGS, TASK, TEMPLATE, TEXT_DATA, TEXT_ERROR, bad_param, created, error,
    error_id, id_list, module_room, opt_str, required,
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
    pub name: String,
}

/// The data operations the tenant allows in data rules: `dataOperations` of `tpl:Config` and,
/// until `upgradeStock` has moved them there, of the `tpl:Settings` of earlier versions.
pub(crate) fn allowed_operations(system: &dyn Host) -> Result<Vec<String>, String> {
    let mut out = vec![];
    for type_ in [CONFIG, SETTINGS] {
        out.extend(data_operations(system, type_)?);
    }
    Ok(out)
}

/// `dataOperations` of every object of a type (a few at most).
pub(crate) fn data_operations(system: &dyn Host, type_: &str) -> Result<Vec<String>, String> {
    let page = system.query(
        type_,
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
        if let Some(list) = part(&view, type_)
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
    let name = attr(&view, TEMPLATE, "name").unwrap_or("").trim();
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
        name: name.to_string(),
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
        "an object of the request cannot be read",
        json!({ "object": id, "hint": "name only objects you may read" }),
    )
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

/// What the data of one document came to: data for the drone, or a failure at a limit of the
/// processing.
pub(crate) enum Prepared {
    Open {
        text: String,
        hash: String,
        title: String,
    },
    Failed {
        error_id: String,
        error: String,
        title: String,
    },
}

impl Prepared {
    pub fn title(&self) -> &str {
        match self {
            Prepared::Open { title, .. } | Prepared::Failed { title, .. } => title,
        }
    }
    pub fn state(&self) -> &'static str {
        match self {
            Prepared::Open { .. } => "open",
            Prepared::Failed { .. } => "failed",
        }
    }
    pub fn data_hash(&self) -> Value {
        match self {
            Prepared::Open { hash, .. } => json!(hash),
            Prepared::Failed { .. } => Value::Null,
        }
    }
    pub fn error_id(&self) -> Option<&str> {
        match self {
            Prepared::Failed { error_id, .. } => Some(error_id),
            Prepared::Open { .. } => None,
        }
    }
}

/// The errors of a limit of the processing: they become the failed state, never a refusal.
fn at_limit(e: &str) -> bool {
    matches!(
        error_id(e).as_deref(),
        Some("tpl.data_too_large" | "tpl.too_many_objects")
    )
}

/// The title of a document: the parameter `title`, the template's title pattern filled from the
/// data, the template's name, `Document`; blank counts as missing. At most 200 characters.
pub(crate) fn fallback_title(candidates: &[Option<&str>]) -> String {
    let t = candidates
        .iter()
        .flatten()
        .map(|t| t.trim())
        .find(|t| !t.is_empty())
        .unwrap_or("Document");
    t.chars().take(MAX_TITLE).collect()
}

/// The data read for one document, or the failure at a limit; any other error passes.
pub(crate) fn prepare_data(
    template: &TemplateInfo,
    read: Result<Value, String>,
    title: Option<&str>,
) -> Result<Prepared, String> {
    let failed = |e: String| {
        let v: Value = serde_json::from_str(&e).unwrap_or(Value::Null);
        let id = v["error_id"].as_str().unwrap_or("tpl.data_too_large");
        let hint = v
            .get("hint")
            .or_else(|| v.pointer("/params/hint"))
            .and_then(Value::as_str);
        Prepared::Failed {
            error_id: id.to_string(),
            error: error_text(id, v["description"].as_str().unwrap_or(""), hint),
            title: fallback_title(&[title, Some(&template.name)]),
        }
    };
    let data = match read {
        Ok(d) => d,
        Err(e) if at_limit(&e) => return Ok(failed(e)),
        Err(e) => return Err(e),
    };
    match data::serialize(&data) {
        Ok((text, hash)) => {
            let pattern = data::title(&template.title_pattern, &data);
            Ok(Prepared::Open {
                text,
                hash,
                title: fallback_title(&[title, Some(&pattern), Some(&template.name)]),
            })
        }
        Err(e) if at_limit(&e) => Ok(failed(e)),
        Err(e) => Err(e),
    }
}

/// The attributes of `tpl:Rendering` for a new request.
fn rendering_values(template: &TemplateInfo, prepared: &Prepared, now: &str) -> Value {
    let mut v = json!({
        "state": prepared.state(),
        "worker": template.worker,
        "requestedAt": now,
        "templateHash": template.hash,
        "attempts": 0,
    });
    match prepared {
        Prepared::Open { hash, .. } => v["dataHash"] = json!(hash),
        Prepared::Failed { error_id, .. } => v["errorId"] = json!(error_id),
    }
    v
}

/// The operations that create one document without content, with `tpl:Rendering` (and, in the
/// failed state, the task of the role `tpl:steward`), under the local name `local`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn document_ops(
    local: &str,
    room: &str,
    template: &TemplateInfo,
    ids: &[String],
    prepared: &Prepared,
    me: &str,
    now: &str,
    date: &str,
) -> Vec<Value> {
    let mut types = json!({
        DOCUMENT: { "title": prepared.title(), "documentDate": date },
        RENDERING: rendering_values(template, prepared, now),
    });
    if let Some(id) = prepared.error_id() {
        types[TASK] = task_values(&failure_subject(&template.name, id), ROLE_STEWARD);
    }
    let mut ops = vec![
        json!({ "op": "create", "ref": local, "room": room, "types": types }),
        json!({ "op": "link", "reference": LINK_RENDERING_TEMPLATE, "from": local, "to": template.id }),
        json!({ "op": "link", "reference": LINK_RENDERING_REQUESTER, "from": local, "to": me }),
    ];
    for id in ids {
        ops.push(json!({ "op": "link", "reference": LINK_CONCERNS, "from": local, "to": id }));
    }
    ops.push(match prepared {
        Prepared::Open { text, .. } => {
            json!({ "op": "text", "id": local, "textType": TEXT_DATA, "content": text })
        }
        Prepared::Failed { error, .. } => {
            json!({ "op": "text", "id": local, "textType": TEXT_ERROR, "content": error })
        }
    });
    ops
}

/// The objects of a request: `objects` and `object` (first), at most 50, each readable and of the
/// template's type.
fn objects(
    caller: &dyn Host,
    template: &TemplateInfo,
    params: &Value,
) -> Result<Vec<String>, String> {
    let mut ids = id_list(
        params,
        "objects",
        MAX_OBJECTS,
        "use startRun for one document per object",
    )?;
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
        check_type(template, &view, id)?;
    }
    Ok(ids)
}

fn answer(document: &str, prepared: &Prepared) -> Value {
    json!({ "document": document, "title": prepared.title(), "dataHash": prepared.data_hash(), "state": prepared.state() })
}

pub fn request(
    caller: &dyn Host,
    system: &dyn Host,
    params: &Value,
    now: &str,
) -> Result<Value, String> {
    if let Some(document) = opt_str(params, "document")? {
        return request_again(caller, system, params, now, document);
    }
    let template = usable_template(
        caller,
        system,
        required(params, "template", "give the id of the template")?,
    )?;
    let date = document_date(params, now)?;
    let ids = objects(caller, &template, params)?;
    let target = target_room(caller, system, &ids)?;
    let prepared = prepare_data(
        &template,
        data::read(caller, &template.rule, &ids),
        opt_str(params, "title")?,
    )?;
    let ops = document_ops(
        "doc",
        &target,
        &template,
        &ids,
        &prepared,
        &caller.me(),
        now,
        &date,
    );
    let result = system.order(&Value::Array(ops))?;
    Ok(answer(&created(&result, "doc")?, &prepared))
}

fn not_a_rendering(id: &str) -> String {
    error(
        "tpl.not_found",
        "no such document waiting for a rendering",
        json!({ "document": id, "hint": "give the id of a failed document made from a template that you may read" }),
    )
}

/// `request` with `document`: the same failed document is asked for again, with data read anew.
fn request_again(
    caller: &dyn Host,
    system: &dyn Host,
    params: &Value,
    now: &str,
    id: &str,
) -> Result<Value, String> {
    caller.get(id).map_err(|_| not_a_rendering(id))?;
    let view = system.get(id).map_err(|_| not_a_rendering(id))?;
    if part(&view, RENDERING).is_none() {
        return Err(not_a_rendering(id));
    }
    // The call rewrites title, date, objects and data of an existing document: the caller must be
    // able to file documents where it lies and to write this one.
    let mut may_file = false;
    for r in rooms(&view) {
        if caller
            .may(&r, &format!("create@{DOCUMENT}"))
            .unwrap_or(false)
        {
            may_file = true;
            break;
        }
    }
    if !may_file
        || !caller
            .may(id, &format!("write@{DOCUMENT}"))
            .unwrap_or(false)
    {
        return Err(error(
            "tpl.no_target_rights",
            "you may not write this document or file documents where it lies",
            json!({ "document": id, "hint": "ask for the right to write documents in its room" }),
        ));
    }
    if attr(&view, RENDERING, "state") != Some("failed") {
        return Err(error(
            "tpl.rendering_open",
            "the document is still waiting for its rendering",
            json!({ "document": id, "hint": "wait until it is made or has failed; tpl:discard ends one that hangs" }),
        ));
    }
    if has_content(&view) {
        return Err(content_present(id));
    }
    if frozen(&view) {
        return Err(document_frozen(id));
    }
    let current = refs(&view, "template").into_iter().next();
    let template_id = match (opt_str(params, "template")?, &current) {
        (Some(t), _) => t.to_string(),
        (None, Some(t)) => t.clone(),
        (None, None) => {
            return Err(bad_param(
                "template",
                "the document names no template",
                "give the id of the template",
            ));
        }
    };
    let template = usable_template(caller, system, &template_id)?;
    let date = document_date(params, now)?;
    let ids = objects(caller, &template, params)?;
    let prepared = prepare_data(
        &template,
        data::read(caller, &template.rule, &ids),
        opt_str(params, "title")?,
    )?;
    let me = caller.me();
    let mut values = rendering_values(&template, &prepared, now);
    if values.get("dataHash").is_none() {
        values["dataHash"] = Value::Null;
    }
    if values.get("errorId").is_none() {
        values["errorId"] = Value::Null;
    }
    let mut ops = vec![
        json!({ "op": "update", "id": id, "types": {
            RENDERING: values,
            DOCUMENT: { "title": prepared.title(), "documentDate": date } } }),
        unlink_all(id, LINK_RENDERING_REQUESTER),
        json!({ "op": "link", "reference": LINK_RENDERING_REQUESTER, "from": id, "to": me }),
    ];
    if current.as_deref() != Some(template.id.as_str()) {
        ops.push(unlink_all(id, LINK_RENDERING_TEMPLATE));
        ops.push(
            json!({ "op": "link", "reference": LINK_RENDERING_TEMPLATE, "from": id, "to": template.id }),
        );
    }
    ops.push(unlink_all(id, LINK_CONCERNS));
    for o in &ids {
        ops.push(json!({ "op": "link", "reference": LINK_CONCERNS, "from": id, "to": o }));
    }
    match &prepared {
        Prepared::Open { text, .. } => {
            ops.push(json!({ "op": "text", "id": id, "textType": TEXT_DATA, "content": text }));
            ops.extend(end_text(&view, id, TEXT_ERROR));
        }
        Prepared::Failed { error, .. } => {
            ops.extend(end_text(&view, id, TEXT_DATA));
            ops.push(json!({ "op": "text", "id": id, "textType": TEXT_ERROR, "content": error }));
        }
    }
    ops.extend(detach_markers(&view, id));
    match &prepared {
        Prepared::Open { .. } if steward_task(&view) => ops.extend(release_task(&view, id)),
        Prepared::Open { .. } => {}
        // failed again at a limit: the task says the new template and error
        Prepared::Failed { error_id, .. } => ops.extend(failure_task(
            &view,
            id,
            &failure_subject(&template.name, error_id),
        )),
    }
    system.order(&json!({ "ops": ops, "expectVersions": { id: version(&view) } }))?;
    Ok(answer(id, &prepared))
}

pub(crate) fn content_present(id: &str) -> String {
    error(
        "tpl.content_present",
        "the document has a content already",
        json!({ "document": id, "hint": "the module never overwrites a content; discard the document or keep the file it holds" }),
    )
}

pub(crate) fn document_frozen(id: &str) -> String {
    error(
        "tpl.document_frozen",
        "the document is frozen",
        json!({ "document": id, "hint": "a frozen document cannot be changed any more" }),
    )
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
    let mut failed = vec![];
    // (object, local name of its document, error id of a failed one)
    let mut locals: Vec<(String, String, Option<String>)> = vec![];
    for (i, id) in items.iter().enumerate() {
        let ids = vec![id.clone()];
        let checked = caller
            .get(id)
            .map_err(|_| unreadable(id))
            .and_then(|v| check_type(&template, &v, id))
            .and_then(|_| target_room(caller, system, &ids));
        let target = match checked {
            Ok(t) => t,
            Err(e) => {
                skipped.push(json!({ "object": id, "errorId": error_id(&e) }));
                continue;
            }
        };
        let prepared = match prepare_data(&template, data::read(caller, &template.rule, &ids), None)
        {
            Ok(p) => p,
            // A failed call of a data operation aborts the whole order in the kernel, even if
            // caught here: no object can be skipped, the call fails.
            Err(e) if matches!(template.rule, Rule::Op { .. }) => return Err(e),
            Err(e) => {
                skipped.push(json!({ "object": id, "errorId": error_id(&e) }));
                continue;
            }
        };
        let local = format!("doc{i}");
        ops.extend(document_ops(
            &local, &target, &template, &ids, &prepared, &me, now, &date,
        ));
        ops.push(
            json!({ "op": "link", "reference": LINK_RUN_DOCUMENTS, "from": run_id, "to": local }),
        );
        locals.push((id.clone(), local, prepared.error_id().map(String::from)));
    }
    if locals.is_empty() && run_id == "run" {
        // nothing to do on this page: no empty run is left behind
        return Ok(
            json!({ "run": null, "documents": [], "failed": [], "skipped": skipped, "next": next }),
        );
    }
    // a new run goes to the caller's request room; the room work comes last, after every read
    if run_id == "run" {
        let (room, mut all) = prepare(caller, system)?;
        ops[0]["room"] = json!(room);
        all.extend(ops);
        ops = all;
    }
    let total = done_before + locals.len() as i64;
    // the cursor moves on even for a page without documents, so that it is not taken again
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
    let mut documents = vec![];
    for (object, local, failure) in &locals {
        let doc = created(&result, local)?;
        if let Some(e) = failure {
            failed.push(json!({ "object": object, "document": doc, "errorId": e }));
        }
        documents.push(doc);
    }
    Ok(
        json!({ "run": run, "documents": documents, "failed": failed, "skipped": skipped, "next": next }),
    )
}
