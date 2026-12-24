//! The fixed sequences that take a part type off a document, the task of a final failure, and the
//! failure state of a rendering.
//!
//! The failure state (`state`, `attempts`, `errorId` of `tpl:Rendering` and its text
//! `renderingError`) is read and written only here: [`failure`] reads it, [`failure_ops`],
//! [`clear_failure_ops`] and [`state_values`] write it. The names are private to this file, so
//! no other code can reach the attributes past these functions.
//!
//! The kernel checks an order on its end state: a link of a type that was taken off, or a type
//! that requires the one taken off, refuses the whole order. Texts end only while their type is
//! still attached, and ending a text that is not there is an error. So every order that takes
//! `tpl:Rendering` or `tasks:Task` off a document does it in the same steps, from the carrier's
//! view of the document read before.

use serde_json::{Map, Value, json};

use crate::view::{attr, attr_i64, carries, has_text, part, refs};
use crate::{
    ATTEMPT, DEADLINE, LINK_RENDERING_REQUESTER, LINK_RENDERING_TEMPLATE, RENDERING, RESOLVE,
    ROLE_STEWARD, TASK, TEXT_DATA,
};

/// The attribute of `tpl:Rendering` that tells a waiting document from a failed one.
const STATE: &str = "state";
/// The attempts of the drones so far.
const ATTEMPTS: &str = "attempts";
/// The error id of the last failure.
const ERROR_ID: &str = "errorId";
/// The error of a rendering: `<errorId>: <description>`, the hint on a second line.
const TEXT_ERROR: &str = "tpl:renderingError";

/// The failure state of a document waiting for its rendering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    /// Attempts of the drones so far.
    pub attempts: i64,
    /// The error id of the last failure, if one is recorded.
    pub error_id: Option<String>,
    /// Failed for good: no drone takes it any more.
    pub final_: bool,
}

/// The failure state of the document, as far as the reader sees `tpl:Rendering`: `None` for a
/// document waiting without a failed attempt (and for one without the part).
pub fn failure(view: &Value) -> Option<Failure> {
    part(view, RENDERING)?;
    let final_ = attr(view, RENDERING, STATE) == Some("failed");
    let attempts = attr_i64(view, RENDERING, ATTEMPTS).unwrap_or(0);
    let error_id = attr(view, RENDERING, ERROR_ID).map(String::from);
    if !final_ && attempts == 0 && error_id.is_none() {
        return None;
    }
    Some(Failure {
        attempts,
        error_id,
        final_,
    })
}

/// Whether the document carries `tpl:Rendering` in the failed state.
pub(crate) fn failed_for_good(view: &Value) -> bool {
    failure(view).is_some_and(|f| f.final_)
}

/// The values of the failure state for a new `tpl:Rendering`: waiting without an attempt
/// (`None`), or the state given.
pub(crate) fn state_values(failure: Option<&Failure>) -> Map<String, Value> {
    let mut v = Map::new();
    match failure {
        None => {
            v.insert(STATE.into(), json!("open"));
            v.insert(ATTEMPTS.into(), json!(0));
        }
        Some(f) => {
            v.insert(
                STATE.into(),
                json!(if f.final_ { "failed" } else { "open" }),
            );
            v.insert(ATTEMPTS.into(), json!(f.attempts));
            if let Some(e) = &f.error_id {
                v.insert(ERROR_ID.into(), json!(e));
            }
        }
    }
    v
}

/// Writes the error text of a rendering (also on an object the order creates, by its local name).
pub(crate) fn error_text_op(id: &str, text: &str) -> Value {
    json!({ "op": "text", "id": id, "textType": TEXT_ERROR, "content": text })
}

/// Records a failure on an existing document: attempts, error id, the state, the error text.
pub(crate) fn failure_ops(
    id: &str,
    attempts: i64,
    error_id: &str,
    text: &str,
    final_: bool,
) -> Vec<Value> {
    let state = if final_ { "failed" } else { "open" };
    vec![
        json!({ "op": "update", "id": id, "types": { RENDERING: { STATE: state, ATTEMPTS: attempts, ERROR_ID: error_id } } }),
        error_text_op(id, text),
    ]
}

/// Ends the failure state of an existing document: waiting again, without attempts and error.
pub(crate) fn clear_failure_ops(view: &Value, id: &str) -> Vec<Value> {
    let mut ops = vec![
        json!({ "op": "update", "id": id, "types": { RENDERING: { STATE: "open", ATTEMPTS: 0, ERROR_ID: null } } }),
    ];
    ops.extend(end_text(view, id, TEXT_ERROR));
    ops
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
    let mut ops: Vec<Value> = [TEXT_DATA, TEXT_ERROR]
        .into_iter()
        .filter_map(|t| end_text(view, id, t))
        .collect();
    ops.push(unlink_all(id, LINK_RENDERING_TEMPLATE));
    ops.push(unlink_all(id, LINK_RENDERING_REQUESTER));
    ops.extend(detach_markers(view, id));
    ops.push(json!({ "op": "detach", "id": id, "type": RENDERING }));
    ops
}

/// Whether the object carries a task the module attached for a failed rendering.
pub(crate) fn steward_task(view: &Value) -> bool {
    carries(view, TASK) && attr(view, TASK, "role") == Some(ROLE_STEWARD)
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

/// The task of a final failure: attached, or the module's own task (left on, closed earlier, or
/// with an older error) opened again with the new subject. A task of someone else stays as it is.
/// `role` is written only when the task is attached: the tasks module lets only the carrier write
/// it, and only to change it. An attach writes every value it wants, since attaching again starts
/// the task afresh.
pub(crate) fn failure_task(view: &Value, id: &str, subject: &str) -> Vec<Value> {
    // an update of a task linked so would be refused, and with it the whole order: leave it
    if steward_task(view) && linked_as_forbidden(view) {
        return vec![];
    }
    if steward_task(view) {
        let mut v = task_values(subject, ROLE_STEWARD);
        v.as_object_mut().unwrap().remove("role");
        return vec![json!({ "op": "update", "id": id, "types": { TASK: v } })];
    }
    if carries(view, TASK) {
        return vec![];
    }
    vec![
        json!({ "op": "attach", "id": id, "type": TASK, "values": task_values(subject, ROLE_STEWARD) }),
    ]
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

/// The text `error` of a rendering.
pub(crate) fn error_text(error_id: &str, description: &str, hint: Option<&str>) -> String {
    let mut text = format!("{error_id}: {description}");
    if let Some(h) = hint.filter(|h| !h.trim().is_empty()) {
        text.push('\n');
        text.push_str(h);
    }
    text
}
