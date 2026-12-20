//! The fixed sequences that take a part type off a document, and the task of a final failure.
//!
//! The kernel checks an order on its end state: a link of a type that was taken off, or a type
//! that requires the one taken off, refuses the whole order. Texts end only while their type is
//! still attached, and ending a text that is not there is an error. So every order that takes
//! `tpl:Rendering` or `tasks:Task` off a document does it in the same steps, from the carrier's
//! view of the document read before.

use serde_json::{Value, json};

use crate::view::{attr, carries, has_text};
use crate::{
    ATTEMPT, DEADLINE, LINK_RENDERING_REQUESTER, LINK_RENDERING_TEMPLATE, RENDERING, RESOLVE,
    ROLE_STEWARD, TASK, TEXT_DATA, TEXT_ERROR,
};

/// Longest subject of a task.
pub const MAX_SUBJECT: usize = 200;

/// The ends of `tasks:Task` a person may have set on a task the module attached.
const TASK_ENDS: [&str; 4] = ["assignees", "editor", "escalateTo", "concerns"];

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
