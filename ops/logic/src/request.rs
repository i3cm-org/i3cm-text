//! `request {template, object?, objects?, data?, room?, title?, documentDate?, mark?} ->
//! {document, title, dataHash, state}`
//! `startRun {template, type, filter? | where?, after?, limit?, run?, documentDate?} -> {run,
//! documents, failed, skipped, next}`
//!
//! Both read the data with the caller's rights, as the template's data rule says (`request` takes
//! the caller's own `data` instead, if given), and create the documents at once, without content,
//! each with the part type `tpl:Rendering` that holds the data for the drone. Checked first, in the
//! caller's identity:
//!
//! * the template can be read and is active (a draft only for those who may write it), has
//!   content and can be rendered;
//! * every object can be read and is of the template's type;
//! * the caller may create a document with `tpl:Rendering` where it will go (the room it names,
//!   else the room of the first object): the document holds data read with the caller's rights and
//!   becomes visible to whoever reads that room, so only someone who could file it there may ask
//!   for it.
//!
//! Limits of the processing do not refuse the request: data over 4 MiB or a followed reference
//! end with more than 100 objects give a document in the failed state, with the error and a task
//! for the role `tpl:steward`, but without data. Refused are only rights, target and form.
//!
//! `request` writes in the caller's own order: the document, `tpl:Rendering`, its links and data,
//! and the mark of the module that asks (`mark`). Only the task of a document failed at a limit is
//! attached by the module's carrier, in a second order of the same operation. `startRun` writes in
//! one order of the carrier, after every check and every read; a run lies in the caller's request
//! room under `tpl/requests` (see `rooms`) and holds its documents.

use serde_json::{Value, json};

use crate::data::{self, Rule};
use crate::parts::{
    Failure, error_text, error_text_op, failure_subject, failure_task, state_values, task_values,
};
use crate::rooms::{prepare, reserved};
use crate::view::{attr, has_content, part, refs, rooms, version};
use crate::{
    CONFIG, DOCUMENT, Host, LINK_CONCERNS, LINK_RENDERING_REQUESTER, LINK_RENDERING_TEMPLATE,
    LINK_RUN_DOCUMENTS, LINK_RUN_REQUESTER, LINK_RUN_TEMPLATE, MAX_OBJECTS, MAX_TITLE, RENDERING,
    ROLE_STEWARD, RUN, SETTINGS, TASK, TEMPLATE, TEXT_DATA, bad_param, created, error, error_id,
    id_list, module_room, opt_str, required,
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
    let worker = worker_of(&view);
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

/// The worker that renders a template: LaTeX through its runner, DOCX and ODT to PDF through
/// LibreOffice unless the template asks for the built-in converter, everything else in `templates`.
pub(crate) fn worker_of(template: &Value) -> &'static str {
    let engine = attr(template, TEMPLATE, "engine").unwrap_or("typst");
    let output = attr(template, TEMPLATE, "output").unwrap_or("pdf");
    let route = attr(template, TEMPLATE, "pdfRoute").unwrap_or("office");
    if engine == "latex" {
        crate::WORKER_LATEX
    } else if engine != "typst" && output == "pdf" && route != "worker" {
        crate::WORKER_OFFICE
    } else {
        crate::WORKER
    }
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
    let create = create_art();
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
        "you may not create this document where it would go",
        json!({ "hint": "the document goes to the room you name, else to the room of the first object; ask for the right to create documents there and for the profile tpl:issuer there" }),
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
    let failure = prepared.error_id().map(|e| Failure {
        attempts: 0,
        error_id: Some(e.to_string()),
        final_: true,
    });
    let mut v = Value::Object(state_values(failure.as_ref()));
    v["worker"] = json!(template.worker);
    v["requestedAt"] = json!(now);
    v["templateHash"] = json!(template.hash);
    if let Prepared::Open { hash, .. } = prepared {
        v["dataHash"] = json!(hash);
    }
    v
}

/// The operations that create one document without content, with `tpl:Rendering` (and, in the
/// failed state and with `task`, the task of the role `tpl:steward`), under the local name `local`.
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
    task: bool,
) -> Vec<Value> {
    let mut types = json!({
        DOCUMENT: { "title": prepared.title(), "documentDate": date },
        RENDERING: rendering_values(template, prepared, now),
    });
    if let Some(id) = prepared.error_id().filter(|_| task) {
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
        Prepared::Failed { error, .. } => error_text_op(local, error),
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

/// The art a caller needs where a document goes: create it with the part type that waits for the
/// rendering (`dms:Document` from dms, `tpl:Rendering` from `tpl:issuer`).
pub(crate) fn create_art() -> String {
    format!("create@{DOCUMENT}+{RENDERING}")
}

/// Most links of a mark.
pub const MAX_MARK_LINKS: usize = 20;

/// The mark of a module that asks for a document: a part type of its own, with values and links,
/// created with the document in the caller's order.
pub(crate) struct Mark {
    pub type_: String,
    pub values: Value,
    /// (reference, target)
    pub links: Vec<(String, String)>,
}

fn bad_mark(description: &str) -> String {
    bad_param(
        "mark",
        description,
        "give mark as {\"type\": \"ns:Type\", \"values\"?: {…}, \"links\"?: {\"ns:Type.end\": \"<id>\" | [\"<id>\", …]}} with a part type of the module that asks",
    )
}

/// A type name `ns:Type`: one colon, both sides set, letters, digits, `_` and `-` only.
fn type_name(t: &str) -> bool {
    let ok = |p: &str| {
        !p.is_empty()
            && p.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    };
    matches!(t.split_once(':'), Some((ns, name)) if ok(ns) && ok(name))
}

/// The parameter `mark`, checked for its form and the four things it may not be; everything else
/// (the right to attach it, required values, the hooks of its module) the kernel checks in the
/// caller's order.
pub(crate) fn mark(params: &Value) -> Result<Option<Mark>, String> {
    let m = match params.get("mark") {
        None | Some(Value::Null) => return Ok(None),
        Some(Value::Object(m)) => m,
        Some(_) => return Err(bad_mark("mark is not an object")),
    };
    if m.keys()
        .any(|k| !matches!(k.as_str(), "type" | "values" | "links"))
    {
        return Err(bad_mark("mark takes only type, values and links"));
    }
    let type_ = match m.get("type") {
        Some(Value::String(t)) if type_name(t) => t.clone(),
        _ => return Err(bad_mark("mark.type is not a type name ns:Type")),
    };
    if type_.starts_with("tpl:") || type_ == DOCUMENT || type_ == TASK {
        return Err(bad_mark(
            "mark.type may not be a type of this module, dms:Document or tasks:Task",
        ));
    }
    let values = match m.get("values") {
        None | Some(Value::Null) => json!({}),
        Some(v @ Value::Object(_)) => v.clone(),
        Some(_) => return Err(bad_mark("mark.values is not an object")),
    };
    let mut links = vec![];
    match m.get("links") {
        None | Some(Value::Null) => {}
        Some(Value::Object(l)) => {
            for (reference, to) in l {
                match to {
                    Value::String(id) => links.push((reference.clone(), id.clone())),
                    Value::Array(ids) if !ids.is_empty() => {
                        for id in ids {
                            let id = id.as_str().ok_or_else(|| {
                                bad_mark("a link of mark names an id as a string")
                            })?;
                            links.push((reference.clone(), id.to_string()));
                        }
                    }
                    _ => {
                        return Err(bad_mark(
                            "a link of mark is an id or a list of ids, not empty",
                        ));
                    }
                }
            }
        }
        Some(_) => return Err(bad_mark("mark.links is not an object")),
    }
    // the module's own links (template, requester) are set by the module only
    if links.iter().any(|(r, _)| r.starts_with("tpl:")) {
        return Err(bad_mark(
            "a link of mark may not hold a reference of this module",
        ));
    }
    if links.len() > MAX_MARK_LINKS {
        return Err(bad_mark("mark has more than 20 links"));
    }
    Ok(Some(Mark {
        type_,
        values,
        links,
    }))
}

/// The parameter `data`: data the caller gives instead of the template's data rule.
fn given_data(params: &Value) -> Result<Option<Value>, String> {
    match params.get("data") {
        None | Some(Value::Null) => Ok(None),
        Some(d @ Value::Object(_)) => Ok(Some(d.clone())),
        Some(_) => Err(bad_param(
            "data",
            "data is not a JSON object",
            "give the data of the document as a JSON object, or leave data out to read them by the template's data rule",
        )),
    }
}

/// The room the document goes to: the room the caller names, if it may create the document
/// there; else as `target_room` finds it.
fn chosen_room(
    caller: &dyn Host,
    system: &dyn Host,
    params: &Value,
    ids: &[String],
) -> Result<String, String> {
    match opt_str(params, "room")? {
        // an id the kernel cannot read as one counts as no right
        Some(room) if caller.may(room, &create_art()).unwrap_or(false) => Ok(room.to_string()),
        Some(_) => Err(no_target()),
        None => target_room(caller, system, ids),
    }
}

/// The start of the local names of one call: `tpl-` and 16 hex digits of a hash over the
/// operation, the caller and the parameters. The kernel keeps local names for every order of an
/// operation and starts every call of a module afresh, so a counter would always begin at 0: a
/// module that calls `tpl:request` or `startRun` twice in one operation of its own needs the two
/// calls to differ in their parameters (two equal calls fail with `order.duplicate_ref`).
pub(crate) fn local_prefix(op: &str, me: &str, params: &Value) -> String {
    use sha2::{Digest, Sha256};
    let hash = Sha256::digest(format!("{op}\n{me}\n{params}").as_bytes());
    let hex: String = hash.iter().take(8).map(|b| format!("{b:02x}")).collect();
    format!("tpl-{hex}")
}

pub fn request(
    caller: &dyn Host,
    system: &dyn Host,
    params: &Value,
    now: &str,
) -> Result<Value, String> {
    if params.get("document").is_some_and(|d| !d.is_null()) {
        return Err(bad_param(
            "document",
            "request does not ask for an existing document again",
            "use tpl:retry for a failed document, or end it with tpl:discard and ask for a new one",
        ));
    }
    let mark = mark(params)?;
    let given = given_data(params)?;
    let template = usable_template(
        caller,
        system,
        required(params, "template", "give the id of the template")?,
    )?;
    let date = document_date(params, now)?;
    let ids = objects(caller, &template, params)?;
    let target = chosen_room(caller, system, params, &ids)?;
    let read = match given {
        // the caller's data: the template's data rule is not used, no data operation runs
        Some(d) => Ok(d),
        None => data::read(caller, &template.rule, &ids),
    };
    let prepared = prepare_data(&template, read, opt_str(params, "title")?)?;
    let local = format!("{}-doc", local_prefix("request", &caller.me(), params));
    let mut ops = document_ops(
        &local,
        &target,
        &template,
        &ids,
        &prepared,
        &caller.me(),
        now,
        &date,
        false,
    );
    if let Some(m) = &mark {
        ops[0]["types"][m.type_.as_str()] = m.values.clone();
        for (reference, to) in &m.links {
            ops.push(json!({ "op": "link", "reference": reference, "from": local, "to": to }));
        }
    }
    // the caller creates the document with its own rights
    let result = caller.order(&Value::Array(ops))?;
    let document = created(&result, &local)?;
    // a limit of the processing: the task of the role `tpl:steward`, which only the carrier may
    // attach, in the same operation (both orders hold together or not at all)
    if let Some(e) = prepared.error_id() {
        let view = system.get(&document)?;
        let task = failure_task(&view, &document, &failure_subject(&template.name, e));
        if !task.is_empty() {
            system.order(
                &json!({ "ops": task, "expectVersions": { document.as_str(): version(&view) } }),
            )?;
        }
    }
    Ok(answer(&document, &prepared))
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
    let prefix = local_prefix("startRun", &me, params);
    let run_local = format!("{prefix}-run");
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
                json!({ "op": "create", "ref": run_local, "types": { RUN: {
                    "filter": condition, "requestedAt": now, "total": 0, "cursor": null } } }),
                json!({ "op": "link", "reference": LINK_RUN_TEMPLATE, "from": run_local, "to": template.id }),
                json!({ "op": "link", "reference": LINK_RUN_REQUESTER, "from": run_local, "to": me }),
            ];
            (run_local.clone(), ops, 0)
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
        let local = format!("{prefix}-doc{i}");
        ops.extend(document_ops(
            &local, &target, &template, &ids, &prepared, &me, now, &date, true,
        ));
        ops.push(
            json!({ "op": "link", "reference": LINK_RUN_DOCUMENTS, "from": run_id, "to": local }),
        );
        locals.push((id.clone(), local, prepared.error_id().map(String::from)));
    }
    let new_run = guard.is_none();
    if locals.is_empty() && new_run {
        // nothing to do on this page: no empty run is left behind
        return Ok(
            json!({ "run": null, "documents": [], "failed": [], "skipped": skipped, "next": next }),
        );
    }
    // a new run goes to the caller's request room; the room work comes last, after every read
    if new_run {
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
    let run = if new_run {
        created(&result, &run_local)?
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
