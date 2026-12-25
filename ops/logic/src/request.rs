//! `request {template, object?, objects?, data?, room?, title?, documentDate?, mark?} ->
//! {document, title, dataHash, state}`
//!
//! Reads the data with the caller's rights, as the data rule of the edition in force says (or
//! takes the caller's own `data`), and creates the document at once, without content, with the
//! part type `tpl:Rendering` that names the series and its edition in force and holds the data for
//! the drone. Checked first, in the caller's identity:
//!
//! * the series can be read, is brought over, not retired, and has an edition in force
//!   (`series::usable`);
//! * every object can be read and is of the series' type;
//! * the caller may create a document with `tpl:Rendering` where it will go (the room it names,
//!   else the room of the first object): the document holds data read with the caller's rights and
//!   becomes visible to whoever reads that room, so only someone who could file it there may ask
//!   for it.
//!
//! Limits of the processing do not refuse the request: data over 4 MiB or a followed reference
//! end with more than 100 objects give a document without data that carries the error in
//! `rejectedWith` (and a fixed text in `rejectedDetail`); the drone reports it as final to the
//! kernel, and the task follows from there. Refused are only rights, target and form.
//!
//! `request` writes in one order of the caller: the document, `tpl:Rendering`, its links and data,
//! and the mark of the module that asks (`mark`).

use serde_json::{Value, json};

use crate::data;
use crate::series::{Usable, usable};
use crate::view::{part, rooms};
use crate::{
    CONFIG, DOCUMENT, Host, LINK_CONCERNS, LINK_RENDERING_EDITION, LINK_RENDERING_REQUESTER,
    LINK_RENDERING_TEMPLATE, MAX_OBJECTS, MAX_TITLE, RENDERING, SETTINGS, TASK, TEXT_DATA,
    TEXT_REJECTED, bad_param, created, error, error_id, id_list, module_room, opt_str, required,
};

/// A series checked for use (`series::usable`).
pub(crate) type TemplateInfo = Usable;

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

/// Refuses objects of another type than the template is made for.
pub(crate) fn check_type(template: &TemplateInfo, view: &Value, id: &str) -> Result<(), String> {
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
pub(crate) fn target_room(
    caller: &dyn Host,
    system: &dyn Host,
    ids: &[String],
) -> Result<String, String> {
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

pub(crate) fn no_target() -> String {
    error(
        "tpl.no_target_rights",
        "you may not create this document where it would go",
        json!({ "hint": "the document goes to the room you name, else to the room of the first object; ask for the right to create documents there and for the profile tpl:issuer there" }),
    )
}

pub(crate) fn unreadable(id: &str) -> String {
    error(
        "tpl.not_found",
        "an object of the request cannot be read",
        json!({ "object": id, "hint": "name only objects you may read" }),
    )
}

/// The date of the document: the parameter `documentDate` (YYYY-MM-DD), else the UTC day of `now`.
pub(crate) fn document_date(params: &Value, now: &str) -> Result<String, String> {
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

/// What the data of one document came to: data for the drone, or an error at a limit of the
/// processing that the drone reports (`rejectedWith`).
pub(crate) enum Prepared {
    Open {
        text: String,
        hash: String,
        title: String,
    },
    Rejected {
        error_id: String,
        detail: String,
        title: String,
    },
}

impl Prepared {
    pub fn title(&self) -> &str {
        match self {
            Prepared::Open { title, .. } | Prepared::Rejected { title, .. } => title,
        }
    }
    pub fn state(&self) -> &'static str {
        match self {
            Prepared::Open { .. } => "open",
            Prepared::Rejected { .. } => "rejected",
        }
    }
    pub fn data_hash(&self) -> Value {
        match self {
            Prepared::Open { hash, .. } => json!(hash),
            Prepared::Rejected { .. } => Value::Null,
        }
    }
}

/// The fixed text of a limit of the processing, with its numbers only: never anything of the data.
pub(crate) fn limit_detail(error_id: &str, params: &Value) -> String {
    let n = |k: &str| params.get(k).and_then(Value::as_u64).unwrap_or(0);
    match error_id {
        "tpl.data_too_large" => format!(
            "the data of the document have {} bytes, more than the limit of {} bytes; ask for the document with less data",
            n("bytes"),
            n("max")
        ),
        "tpl.too_many_objects" => format!(
            "a reference end the data rule follows holds more than {} objects; use an operation as data rule for long lists",
            n("max")
        ),
        other => format!("{other}: a limit of the processing"),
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

/// The data read for one document, or the error at a limit; any other error passes.
pub(crate) fn prepare_data(
    template: &TemplateInfo,
    read: Result<Value, String>,
    title: Option<&str>,
) -> Result<Prepared, String> {
    let rejected = |e: String| {
        let v: Value = serde_json::from_str(&e).unwrap_or(Value::Null);
        let id = v["error_id"].as_str().unwrap_or("tpl.data_too_large");
        Prepared::Rejected {
            error_id: id.to_string(),
            detail: limit_detail(id, &v["params"]),
            title: fallback_title(&[title, Some(&template.name)]),
        }
    };
    let data = match read {
        Ok(d) => d,
        Err(e) if at_limit(&e) => return Ok(rejected(e)),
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
        Err(e) if at_limit(&e) => Ok(rejected(e)),
        Err(e) => Err(e),
    }
}

/// The attributes of `tpl:Rendering` for a new request.
fn rendering_values(template: &TemplateInfo, prepared: &Prepared, now: &str) -> Value {
    let mut v = json!({ "worker": template.worker, "requestedAt": now });
    match prepared {
        Prepared::Open { hash, .. } => v["dataHash"] = json!(hash),
        Prepared::Rejected { error_id, .. } => v["rejectedWith"] = json!(error_id),
    }
    v
}

/// The operations that create one document without content, with `tpl:Rendering` naming the
/// series and its edition in force, under the local name `local`; `requester` is who asked.
#[allow(clippy::too_many_arguments)]
pub(crate) fn document_ops(
    local: &str,
    room: &str,
    template: &TemplateInfo,
    ids: &[String],
    prepared: &Prepared,
    requester: &str,
    now: &str,
    date: &str,
) -> Vec<Value> {
    let types = json!({
        DOCUMENT: { "title": prepared.title(), "documentDate": date },
        RENDERING: rendering_values(template, prepared, now),
    });
    let mut ops = vec![
        json!({ "op": "create", "ref": local, "room": room, "types": types }),
        json!({ "op": "link", "reference": LINK_RENDERING_TEMPLATE, "from": local, "to": template.id }),
        json!({ "op": "link", "reference": LINK_RENDERING_EDITION, "from": local, "to": template.edition }),
        json!({ "op": "link", "reference": LINK_RENDERING_REQUESTER, "from": local, "to": requester }),
    ];
    for id in ids {
        ops.push(json!({ "op": "link", "reference": LINK_CONCERNS, "from": local, "to": id }));
    }
    ops.push(match prepared {
        Prepared::Open { text, .. } => {
            json!({ "op": "text", "id": local, "textType": TEXT_DATA, "content": text })
        }
        Prepared::Rejected { detail, .. } => {
            json!({ "op": "text", "id": local, "textType": TEXT_REJECTED, "content": detail })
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
pub(crate) fn given_data(params: &Value) -> Result<Option<Value>, String> {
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
pub(crate) fn chosen_room(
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
    let template = usable(
        caller,
        system,
        required(params, "template", "give the id of the template")?,
    )?;
    let date = document_date(params, now)?;
    let ids = objects(caller, &template, params)?;
    let target = chosen_room(caller, system, params, &ids)?;
    let read = match given {
        // the caller's data: the data rule is not used, no data operation runs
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
    );
    if let Some(m) = &mark {
        ops[0]["types"][m.type_.as_str()] = m.values.clone();
        for (reference, to) in &m.links {
            ops.push(json!({ "op": "link", "reference": reference, "from": local, "to": to }));
        }
    }
    // the caller creates the document with its own rights, in one order
    let result = caller.order(&Value::Array(ops)).map_err(edition_moved)?;
    let document = created(&result, &local)?;
    Ok(answer(&document, &prepared))
}

/// An edition published between reading and writing: the hook refuses the order; asking again
/// takes the new one.
fn edition_moved(e: String) -> String {
    if error_id(&e).as_deref() != Some("tpl.edition_not_current") {
        return e;
    }
    let mut v: Value = serde_json::from_str(&e).unwrap_or(json!({}));
    v["params"]["hint"] =
        json!("a new edition was published meanwhile: ask for the document again");
    v["hint"] = v["params"]["hint"].clone();
    v.to_string()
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
