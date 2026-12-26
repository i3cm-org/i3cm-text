//! The fixed sequences that take a part type off a document, the task of a failure, and the
//! reading of the kernel's failure types.
//!
//! The kernel counts failed attempts and attaches the failure type of a processing type
//! (`tpl:RenderingFailure`, `tpl:RunPendingFailure`); the module never writes it. [`failure`]
//! reads it, with the module's error id taken from the front of its message (`<errorId>: …`).
//!
//! The kernel checks an order on its end state: a link of a type that was taken off, or a type
//! that requires the one taken off, refuses the whole order. Texts end only while their type is
//! still attached, and ending a text that is not there is an error. So every order that takes
//! `tpl:Rendering` or `tasks:Task` off a document does it in the same steps, from the carrier's
//! view of the document read before.

use serde_json::{Value, json};

use crate::view::{attr, attr_i64, carries, frozen, has_text, part, refs};
use crate::{
    ATTEMPT, DEADLINE, Host, LINK_RENDERING_EDITION, LINK_RENDERING_REQUESTER, LINK_RENDERING_RUN,
    LINK_RENDERING_TEMPLATE, MODULE_TOOL, MODULE_VERSION, RENDERING, RENDERING_FAILURE, RESOLVE,
    ROLE_STEWARD, TASK, TEXT_DATA, TEXT_REJECTED, UPGRADE_STATE, error, error_id,
};

/// The error id of a failure whose message does not start with one.
pub const RENDER_FAILED: &str = "tpl.render_failed";
/// The error id `renderInput` gives a document with `rejectedWith`.
pub const REJECTED: &str = "tpl.rejected";

/// A failure the kernel attached, as the module reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    /// The module's error id from the front of the message.
    pub error_id: String,
    pub message: String,
    pub attempts: i64,
    pub failed_at: Option<String>,
}

/// Whether a text is an error id: `ns.name`, lower-case letters, digits, `_`, `-` and dots.
fn is_error_id(s: &str) -> bool {
    s.contains('.')
        && !s.starts_with('.')
        && s.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '_' | '-'))
}

/// The error id at the front of a message `<errorId>: <description>`; `tpl.render_failed` when the
/// message has no such front. Behind `tpl.rejected: ` stands the id the module rejected with.
pub fn error_id_of(message: &str) -> String {
    let front = |m: &str| -> Option<(String, String)> {
        let (id, rest) = m.split_once(": ")?;
        is_error_id(id).then(|| (id.to_string(), rest.to_string()))
    };
    match front(message) {
        Some((id, rest)) if id == REJECTED => front(&rest).map_or(id, |(inner, _)| inner),
        Some((id, _)) => id,
        None => RENDER_FAILED.to_string(),
    }
}

/// The failure the kernel attached (`failure_type`), if the reader sees it.
pub fn failure(view: &Value, failure_type: &str) -> Option<Failure> {
    let p = part(view, failure_type)?;
    let message = p.get("message").and_then(Value::as_str).unwrap_or("");
    Some(Failure {
        error_id: error_id_of(message),
        message: message.to_string(),
        attempts: attr_i64(view, failure_type, "attempts").unwrap_or(0),
        failed_at: attr(view, failure_type, "failedAt").map(String::from),
    })
}

/// Longest subject of a task.
pub const MAX_SUBJECT: usize = 200;

/// The ends of `tasks:Task` that hold their links at the task, all of which a person may set on a
/// task the module attached.
const TASK_ENDS: [&str; 7] = [
    "assignees",
    "editor",
    "parent",
    "series",
    "current",
    "escalateTo",
    "concerns",
];

/// The ends of `tasks:Task` held at other tasks (sub-tasks, occurrences of a series, the current
/// one of a series). Their links lie at objects the module does not touch.
const TASK_INVERSE_ENDS: [&str; 3] = ["subtasks", "occurrences", "currentOf"];

/// The ends that make a task part of a whole or of a series. The tasks module refuses them for a
/// task with a role, and refuses every change of such a task while one is linked; only links made
/// before it refused them can exist.
const TASK_FORBIDDEN_ENDS: [&str; 6] = [
    "parent",
    "subtasks",
    "series",
    "occurrences",
    "current",
    "currentOf",
];

/// Whether the task carries a link the tasks module refuses for a task with a role.
///
/// Conservative on purpose: it counts the task's own ends (`parent`, `series`, `current`) as well,
/// although an order that unlinks them along with the update would pass. A task linked so can
/// only stem from the tasks module before it refused such links, so the module leaves it as it
/// is rather than repair it in passing.
fn linked_as_forbidden(view: &Value) -> bool {
    TASK_FORBIDDEN_ENDS
        .iter()
        .any(|e| !refs(view, e).is_empty())
}

/// Ends a text if the object holds it.
pub(crate) fn end_text(view: &Value, id: &str, text_type: &str) -> Option<Value> {
    has_text(view, text_type)
        .then(|| json!({ "op": "text", "id": id, "textType": text_type, "content": null }))
}

/// Ends every link at one end of a reference, without link ids; an empty end is no error.
pub(crate) fn unlink_all(id: &str, reference: &str) -> Value {
    let end = reference.rsplit_once('.').map_or(reference, |(_, e)| e);
    json!({ "op": "unlink", "id": id, "end": end, "reference": reference })
}

/// The marker types attached by mistake (they are made to be created, never attached).
pub(crate) fn detach_markers(view: &Value, id: &str) -> Vec<Value> {
    [ATTEMPT, RESOLVE]
        .into_iter()
        .filter(|m| carries(view, m))
        .map(|m| json!({ "op": "detach", "id": id, "type": m }))
        .collect()
}

/// Takes `tpl:Rendering` off: its texts, its links, the marker types, the type.
pub(crate) fn detach_rendering(view: &Value, id: &str) -> Vec<Value> {
    let mut ops = rendering_ties(view, id);
    ops.push(json!({ "op": "detach", "id": id, "type": RENDERING }));
    ops
}

/// What hangs at `tpl:Rendering` and must go before the type: its texts, its links, the marker
/// types. The kernel's discard detaches the type alone; a link left of it fails the order.
pub(crate) fn rendering_ties(view: &Value, id: &str) -> Vec<Value> {
    let mut ops: Vec<Value> = [TEXT_DATA, TEXT_REJECTED]
        .into_iter()
        .chain(crate::legacy::rendering_texts())
        .filter_map(|t| end_text(view, id, t))
        .collect();
    for link in [
        LINK_RENDERING_TEMPLATE,
        LINK_RENDERING_EDITION,
        LINK_RENDERING_REQUESTER,
        LINK_RENDERING_RUN,
    ] {
        ops.push(unlink_all(id, link));
    }
    ops.extend(detach_markers(view, id));
    ops
}

/// Takes `tasks:Task` off: the ends a person may have set, a deadline, the type.
pub(crate) fn detach_task(view: &Value, id: &str) -> Vec<Value> {
    let mut ops: Vec<Value> = TASK_ENDS
        .iter()
        .map(|e| unlink_all(id, &format!("{TASK}.{e}")))
        .collect();
    if carries(view, DEADLINE) {
        ops.push(json!({ "op": "detach", "id": id, "type": DEADLINE }));
    }
    ops.push(json!({ "op": "detach", "id": id, "type": TASK }));
    ops
}

/// Ends the module's task: takes it off. Where other tasks link to it (`subtasks`, `occurrences`,
/// `currentOf`), taking it off would leave their links without their type, and the tasks module
/// closes no task with a role: the task is left as it is. Such links can only be left over from
/// the tasks module before it refused them for a task with a role.
pub(crate) fn release_task(view: &Value, id: &str) -> Vec<Value> {
    if TASK_INVERSE_ENDS.iter().any(|e| !refs(view, e).is_empty()) {
        return vec![];
    }
    detach_task(view, id)
}

/// The types the tasks module keeps beside `tasks:Task` and takes off with it: the marker of a
/// task that is open or has a role, and the record of an escalation. Only that module's account
/// creates them; the carrier has no right on them.
pub(crate) const TASK_MARKS: [&str; 2] = ["tasks:Open", "tasks:Escalation"];

/// What goes before deleting an object that carries `tasks:Task`, in the same order: the task is
/// taken off, and its marker with it (the kernel asks `delete` on every type of an object it
/// deletes, the marker included). Only the module's own task or one without a role: the tasks
/// module refuses taking off a task with another module's role (`tasks.part_reserved`), which
/// would fail the whole operation. Empty without such a task, where `release_task` leaves it,
/// and on a frozen object: the kernel takes nothing off a frozen object but deletes it whole, and
/// the tasks module keeps no marker on it.
pub(crate) fn task_off(view: &Value, id: &str) -> Vec<Value> {
    let role = attr(view, TASK, "role").filter(|r| !r.is_empty());
    if carries(view, TASK) && !frozen(view) && (role.is_none() || own_task(view)) {
        release_task(view, id)
    } else {
        vec![]
    }
}

/// The delete of an object, its task taken off first (`task_off`).
pub(crate) fn delete_ops(view: &Value, id: &str) -> Vec<Value> {
    let mut ops = task_off(view, id);
    ops.push(json!({ "op": "delete", "id": id }));
    ops
}

/// Whether `host` may delete the object in an order that first takes its task off (`task_off`):
/// `delete@<type>` on every type the view lists except `TASK_MARKS` (`tasks:Task` itself is
/// checked, since taking it off needs `delete` on it). Where `task_off` takes nothing off,
/// `may(id, "delete")` on the whole object.
pub(crate) fn may_delete(host: &dyn Host, view: &Value, id: &str) -> Result<bool, String> {
    if task_off(view, id).is_empty() {
        return host.may(id, "delete");
    }
    for t in view
        .get("types")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|t| t.as_str().or_else(|| t.get("type").and_then(Value::as_str)))
        .filter(|t| !TASK_MARKS.contains(t))
    {
        if !host.may(id, &format!("delete@{t}"))? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// The task of a failure: attached, or the module's own task (left on, closed earlier, or with an
/// older error) opened again with the new subject. A task of someone else stays as it is.
/// `role` is written only when the task is attached: the tasks module lets only the carrier write
/// it, and only to change it. An attach writes every value it wants, since attaching again starts
/// the task afresh.
pub(crate) fn failure_task(view: &Value, id: &str, subject: &str) -> Vec<Value> {
    failure_task_for(view, id, subject, ROLE_STEWARD, &[])
}

/// The task of a failure for a role, and for `assignees` besides it (written only when the task is
/// attached). The module's own task is one with a role of this module.
pub(crate) fn failure_task_for(
    view: &Value,
    id: &str,
    subject: &str,
    role: &str,
    assignees: &[String],
) -> Vec<Value> {
    let own = own_task(view);
    // an update of a task linked so would be refused, and with it the whole order: leave it
    if own && linked_as_forbidden(view) {
        return vec![];
    }
    if own {
        let mut v = task_values(subject, role);
        if attr(view, TASK, "role") == Some(role) {
            v.as_object_mut().unwrap().remove("role");
        }
        return vec![json!({ "op": "update", "id": id, "types": { TASK: v } })];
    }
    if carries(view, TASK) {
        return vec![];
    }
    let mut ops = vec![
        json!({ "op": "attach", "id": id, "type": TASK, "values": task_values(subject, role) }),
    ];
    for a in assignees {
        ops.push(
            json!({ "op": "link", "reference": format!("{TASK}.assignees"), "from": id, "to": a }),
        );
    }
    ops
}

/// Whether the object carries a task the module attached (a role of this module).
pub(crate) fn own_task(view: &Value) -> bool {
    carries(view, TASK) && attr(view, TASK, "role").is_some_and(|r| r.starts_with("tpl:"))
}

/// The values of a task for a role: open, without assignees, due date or recurrence.
pub(crate) fn task_values(subject: &str, role: &str) -> Value {
    json!({ "subject": subject.chars().take(MAX_SUBJECT).collect::<String>(), "status": "open", "role": role })
}

/// The subject of the task of a failed rendering: the template's name and the error id, never
/// the document's title or the worker's description (whoever reads tasks reads the subject).
pub(crate) fn failure_subject(template_name: &str, error_id: &str) -> String {
    format!("{template_name}: {error_id}")
}

/// The fixed texts of the ids a document is rejected with (`rejectedWith`), as the module reports
/// them to the kernel. Never anything of the document: its `rejectedDetail` stays at the document.
pub const REJECTED_TEXTS: [(&str, &str); 4] = [
    (
        "tpl.data_too_large",
        "the data of the document are larger than the module takes; discard it and ask for it again with less data",
    ),
    (
        "tpl.too_many_objects",
        "a reference end the data rule follows holds more objects than the module takes; discard it and ask for it again",
    ),
    (
        "tpl.no_current",
        "the series had no edition in force for the document; retry it in the failure list once the series has one, or discard it and ask for it again",
    ),
    (
        "tpl.template_changed",
        "the template changed after the document was asked for; retry it in the failure list to make it from the edition in force, or discard it and ask for it again",
    ),
];
/// The text of an id without a fixed text (stock of earlier versions).
pub const REJECTED_OTHER: &str = "rejected by the module";
/// Longest message the module reports, in characters.
pub const MAX_MESSAGE: usize = 900;
/// Documents of `@tpl:rejected` one pass reads.
pub const REJECTED_READ: u64 = 200;
/// Documents one pass reports.
pub const REJECTED_REPORT: usize = 50;
/// Time one pass reports for, in milliseconds.
pub const REJECTED_MS: u64 = 5_000;

/// The message for a document rejected with `id`: `<id>: <fixed text>`, at most
/// [`MAX_MESSAGE`] characters.
pub fn rejected_message(id: &str) -> String {
    // only a value in the form of an error id goes to the kernel; anything else an account with
    // write on the part may have set is reported as the module's rejection
    let id_form = !id.is_empty()
        && id.len() <= 80
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '.');
    let id = if id_form { id } else { "tpl.rejected" };
    let text = REJECTED_TEXTS
        .iter()
        .find(|(i, _)| *i == id)
        .map_or(REJECTED_OTHER, |(_, t)| t);
    format!("{id}: {text}").chars().take(MAX_MESSAGE).collect()
}

/// A failed attempt as the module reports it, final.
pub(crate) fn final_report(type_: &str, message: &str) -> Value {
    json!({ "type": type_, "message": message, "final": true, "tool": MODULE_TOOL,
        "toolVersion": MODULE_VERSION })
}

/// What one pass over rejected documents did.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct RejectedPass {
    pub reported: usize,
    pub skipped: usize,
}

/// Reports documents with `rejectedWith` to the kernel as failed for good, as the carrier: at
/// most [`REJECTED_REPORT`] and [`REJECTED_MS`]. A document the kernel refuses (locked, failed
/// already, any other error) is passed over and counted in `skipped`; when the kernel refuses
/// the message, once more with the text of [`crate::parts::REJECTED`]. Writes nothing in the
/// open order.
pub fn fail_rejected(system: &dyn Host, ids: &[String]) -> RejectedPass {
    let start = system.clock_ms();
    let mut pass = RejectedPass::default();
    for id in ids {
        if pass.reported >= REJECTED_REPORT
            || system.clock_ms().saturating_sub(start) >= REJECTED_MS
        {
            break;
        }
        let Ok(view) = system.get(id) else {
            pass.skipped += 1;
            continue;
        };
        let Some(rejected) = attr(&view, RENDERING, "rejectedWith") else {
            continue;
        };
        if carries(&view, RENDERING_FAILURE) {
            pass.skipped += 1;
            continue;
        }
        let mut r = system.fail(id, &final_report(RENDERING, &rejected_message(rejected)));
        if matches!(&r, Err(e) if error_id(e).as_deref() == Some("failure.bad_message")) {
            let fallback = format!("{REJECTED}: {REJECTED_OTHER}");
            r = system.fail(id, &final_report(RENDERING, &fallback));
        }
        match r {
            Ok(_) => pass.reported += 1,
            Err(_) => pass.skipped += 1,
        }
    }
    pass
}

/// The schedule `failRejected` (every minute, as the carrier): reports up to
/// [`REJECTED_REPORT`] of the first [`REJECTED_READ`] documents of `@tpl:rejected`. Answers
/// `{reported, skipped, stuck?}`; `stuck` names how many could not be reported when a whole read
/// could not (`tpl.fail_rejected_stuck`). Another account gets `tpl.not_found`.
pub fn fail_rejected_op(
    caller: &dyn Host,
    system: &dyn Host,
    _params: &Value,
    now: &str,
) -> Result<Value, String> {
    if caller.me() != system.me() {
        return Err(error(
            "tpl.not_found",
            "no such operation",
            json!({ "op": "failRejected", "hint": "the module runs it on its own every minute" }),
        ));
    }
    // transactions of the carrier that no state names and that are older than a minute
    let orphans =
        crate::tx::roll_back_orphans(system, &crate::upgrade::kept_transactions(system)?, now)?;
    let page = system.query(
        RENDERING,
        &json!({ "where": "@tpl:rejected", "limit": REJECTED_READ }),
    )?;
    let ids: Vec<String> = page
        .get("items")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|i| i.get("id").and_then(Value::as_str).map(String::from))
        .collect();
    let pass = fail_rejected(system, &ids);
    let mut out = json!({ "reported": pass.reported, "skipped": pass.skipped });
    if orphans > 0 {
        out["rolledBack"] = json!(orphans);
    }
    // a second state of upgradeStock (two first calls at once): the oldest of each kind (the state
    // of runs that write, the one of dry runs) counts, the others go once they are empty
    let mut states: Vec<String> = system
        .query(UPGRADE_STATE, &json!({ "where": "", "limit": 10 }))?
        .get("items")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|i| i.get("id").and_then(Value::as_str).map(String::from))
        .collect();
    states.sort();
    let mut ops = vec![];
    let mut seen = [false, false];
    for id in &states {
        let Ok(v) = system.get(id) else { continue };
        let kind = usize::from(crate::upgrade::state_is_dry(&v));
        if !seen[kind] {
            seen[kind] = true;
            continue;
        }
        if attr(&v, UPGRADE_STATE, "tx").is_none_or(str::is_empty) {
            ops.push(id.clone());
        }
    }
    // a state live references point at stays (the kernel would refuse the whole run of the
    // schedule at its end); the next minute asks again. The reporting above stays whatever the
    // question meets: an error of the whole question leaves every state, counted as held
    let (free, held) = match crate::blocked::split(system, &ops, &[]) {
        Ok(s) => (s.free, s.held.len()),
        Err(_) => (vec![], ops.len()),
    };
    if held > 0 {
        out["held"] = json!(held);
    }
    if !free.is_empty() {
        let ops: Vec<Value> = free
            .iter()
            .map(|id| json!({ "op": "delete", "id": id }))
            .collect();
        system.order(&Value::Array(ops))?;
    }
    if pass.skipped as u64 >= REJECTED_READ {
        // the module's log: the result of the schedule's run, and the error output
        eprintln!(
            "tpl.fail_rejected_stuck: {} rejected documents could not be reported",
            pass.skipped
        );
        out["stuck"] = json!({ "errorId": "tpl.fail_rejected_stuck", "count": pass.skipped });
    }
    Ok(out)
}
