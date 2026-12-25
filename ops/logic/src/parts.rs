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

use crate::view::{attr, attr_i64, carries, has_text, part, refs};
use crate::{
    ATTEMPT, DEADLINE, LINK_RENDERING_EDITION, LINK_RENDERING_REQUESTER, LINK_RENDERING_RUN,
    LINK_RENDERING_TEMPLATE, RENDERING, RESOLVE, ROLE_STEWARD, TASK, TEXT_DATA, TEXT_REJECTED,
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
