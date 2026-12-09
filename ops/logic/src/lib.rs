//! Operations of the tpl module (document templates), written against a small `Host` trait so
//! that they can be tested without the kernel. The component (`tpl-ops`) implements `Host` on the
//! kernel's connection and hands in one host per identity: the caller and the module's carrier
//! `system`.
//!
//! A document is made in three steps. `request` (or `startRun` for many objects) reads the data
//! with the rights of the person asking and opens a job that holds them. A drone takes open jobs
//! by lock (filter `@tpl:openJobs`), asks `jobInput` for the worker's task and inputs, runs the
//! worker and hands the result to `store`, or the worker's error to `fail`.
//!
//! Rights come from rooms, without conditions: jobs and runs lie in the requester's own room
//! under `tpl/requests` (`rooms`), a hook keeps open jobs from being deleted (`hooks`), and the
//! operation `upgradeStock` moves the jobs of earlier versions there (`upgrade`).

pub mod data;
pub mod drone;
pub mod hooks;
pub mod request;
pub mod rooms;
pub mod upgrade;
pub mod view;

use serde_json::{Value, json};

pub use drone::{fail, job_input, store};
pub use hooks::guard_job_delete;
pub use request::{request, start_run};
pub use upgrade::upgrade_stock;

pub const CARRIER_SYSTEM: &str = "tpl:system";
pub const MODULE_ROOM: &str = "tpl";

pub const TEMPLATE: &str = "tpl:Template";
pub const ASSET: &str = "tpl:Asset";
pub const JOB: &str = "tpl:Job";
pub const ATTEMPT: &str = "tpl:Attempt";
pub const SETTINGS: &str = "tpl:Settings";
pub const RUN: &str = "tpl:Run";
pub const GENERATED: &str = "tpl:Generated";
pub const UPGRADE_FAILURE: &str = "tpl:UpgradeFailure";
pub const DOCUMENT: &str = "dms:Document";

pub const LINK_JOB_TEMPLATE: &str = "tpl:Job.template";
pub const LINK_JOB_SUBJECTS: &str = "tpl:Job.subjects";
pub const LINK_JOB_REQUESTER: &str = "tpl:Job.requestedBy";
pub const LINK_JOB_RESULT: &str = "tpl:Job.result";
pub const LINK_JOB_RUN: &str = "tpl:Job.run";
pub const LINK_RUN_TEMPLATE: &str = "tpl:Run.template";
pub const LINK_RUN_REQUESTER: &str = "tpl:Run.requestedBy";
pub const LINK_GENERATED_TEMPLATE: &str = "tpl:Generated.template";
pub const LINK_CONCERNS: &str = "dms:Document.concerns";

pub const TEXT_DATA: &str = "tpl:data";
pub const TEXT_ERROR: &str = "tpl:error";

/// The worker that renders, as the drone is configured for it.
pub const WORKER: &str = "templates";
/// The worker that converts DOCX to PDF with LibreOffice (a tool, so only in a drone).
pub const WORKER_OFFICE: &str = "templates-office";
/// The worker that typesets LaTeX templates with pdfLaTeX (through a runner).
pub const WORKER_LATEX: &str = "templates-latex";
/// Most objects one job concerns, and most jobs one `startRun` call opens.
pub const MAX_OBJECTS: usize = 50;
/// Largest data of one job, as JSON.
pub const MAX_DATA_BYTES: usize = 4 << 20;

/// What the operations need from the kernel, acting in one identity.
pub trait Host {
    /// The account this handle acts as.
    fn me(&self) -> String;
    /// One object as the kernel's object view; an error if it cannot be read.
    fn get(&self, id: &str) -> Result<Value, String>;
    /// Ids at a reference end of an object.
    fn ends(&self, _id: &str, _end: &str, _offset: u32, _limit: u32) -> Result<Value, String> {
        Ok(json!([]))
    }
    /// Objects of a type; `filter` as in the kernel's `query`.
    fn query(&self, _type_: &str, _filter: &Value) -> Result<Value, String> {
        Ok(json!({ "items": [], "next": null }))
    }
    /// Apply operations in the open order; returns `{local name: id}`.
    fn order(&self, ops: &Value) -> Result<Value, String>;
    /// Call an operation of a module (`ns:op`), same order, same identity.
    fn call(&self, _op: &str, _params: &Value) -> Result<Value, String> {
        Err(error(
            "tpl.no_call",
            "operations cannot be called here",
            json!({}),
        ))
    }
    /// A text of an object.
    fn text(&self, id: &str, text_type: &str) -> Result<String, String>;
    /// The rooms of this module as `{name: id}`.
    fn rooms(&self) -> Result<Value, String> {
        Ok(json!({}))
    }
    /// May this identity do `art` on the object now.
    fn may(&self, _id: &str, _art: &str) -> Result<bool, String> {
        Ok(false)
    }
    /// What lies directly in a room and this identity may read: `{"objects": [{"id", "types"}],
    /// "rooms": [{"id"}], "roomsMore", "next"}`; pass `next` as `cursor` (empty at first). The
    /// kernel's connection and the stateful test host implement it; the default exists only for
    /// test hosts that never list rooms.
    fn room_children(&self, _room: &str, _limit: u32, _cursor: &str) -> Result<Value, String> {
        unimplemented!("room_children is not offered by this test host")
    }
    /// A monotonic clock in milliseconds, for the time budget of long operations. The default
    /// never advances, so a host without a clock never stops an operation early.
    fn clock_ms(&self) -> u64 {
        0
    }
    /// The bytes of a pickup ticket (`tk_…`) the caller handed in, without using it up.
    fn upload(&self, _handle: &str) -> Result<Vec<u8>, String> {
        Err(error("tpl.no_upload", "no such upload", json!({})))
    }
    /// Store bytes and return a pickup ticket, which an order attaches with `content`.
    fn put_upload(&self, _data: &[u8]) -> Result<String, String> {
        Err(error(
            "tpl.no_upload",
            "uploads cannot be stored here",
            json!({}),
        ))
    }
}

/// A module error as the kernel expects it: JSON with `error_id`, `description`, `params`, `hint`
/// and `status`.
pub fn error(id: &str, description: &str, params: Value) -> String {
    let hint = params.get("hint").cloned().unwrap_or(Value::Null);
    let mut e = json!({ "error_id": id, "description": description, "params": params, "status": status_of(id) });
    if !hint.is_null() {
        e["hint"] = hint;
    }
    e.to_string()
}

/// HTTP status of a module error.
pub fn status_of(error_id: &str) -> u16 {
    match error_id {
        "tpl.job_closed"
        | "tpl.template_changed"
        | "tpl.run_cursor"
        | "tpl.job_open"
        | "tpl.upgrade_object_failed"
        | "tpl.upgrade_mark_failed"
        | "tpl.upgrade_systemic"
        | "tpl.requester_reserved" => 409,
        "tpl.not_found" | "tpl.no_module_room" | "rights.denied" => 404,
        "tpl.no_target_rights"
        | "tpl.wrong_type"
        | "tpl.bad_asset"
        | "tpl.too_many_assets"
        | "tpl.operation_not_allowed"
        | "tpl.bad_template"
        | "tpl.result_too_large"
        | "tpl.template_inactive"
        | "tpl.bad_data_rule"
        | "tpl.data_too_large"
        | "tpl.no_content"
        | "tpl.too_many_objects"
        | "tpl.target_ambiguous" => 422,
        _ => 400,
    }
}

pub(crate) fn bad_param(param: &str, description: &str, hint: &str) -> String {
    error(
        "tpl.bad_params",
        description,
        json!({ "param": param, "hint": hint }),
    )
}

/// An optional string parameter: absent, null or blank is `None`; any other JSON type is an error.
pub(crate) fn opt_str<'a>(params: &'a Value, name: &str) -> Result<Option<&'a str>, String> {
    match params.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.trim()).filter(|s| !s.is_empty())),
        Some(_) => Err(bad_param(
            name,
            "expected a string",
            "give the value as a JSON string or leave it out",
        )),
    }
}

pub(crate) fn required<'a>(params: &'a Value, name: &str, hint: &str) -> Result<&'a str, String> {
    opt_str(params, name)?.ok_or_else(|| bad_param(name, "a required parameter is missing", hint))
}

/// An optional list of ids: strings, trimmed, without duplicates, at most `max`.
pub(crate) fn id_list(params: &Value, name: &str, max: usize) -> Result<Vec<String>, String> {
    let Some(v) = params.get(name).filter(|v| !v.is_null()) else {
        return Ok(vec![]);
    };
    let a = v.as_array().ok_or_else(|| {
        bad_param(
            name,
            "expected a list of ids",
            "give a JSON array of object ids",
        )
    })?;
    let mut out: Vec<String> = vec![];
    for x in a {
        let id = x
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                bad_param(
                    name,
                    "every entry must be an object id",
                    "give the ids as JSON strings",
                )
            })?;
        if !out.iter().any(|o| o == id) {
            out.push(id.to_string());
        }
    }
    if out.len() > max {
        return Err(error(
            "tpl.too_many_objects",
            "too many objects for one document",
            json!({ "max": max, "hint": "use startRun for one document per object" }),
        ));
    }
    Ok(out)
}

/// The id of the module room `tpl`.
pub(crate) fn module_room(host: &dyn Host) -> Result<String, String> {
    host.rooms()?
        .get(MODULE_ROOM)
        .and_then(Value::as_str)
        .map(String::from)
        .ok_or_else(|| {
            error(
                "tpl.no_module_room",
                "a room of the module is missing in this tenant",
                json!({ "room": MODULE_ROOM, "hint": "activate the module again" }),
            )
        })
}

/// The `error_id` of an error string, if it is a JSON error object.
pub(crate) fn error_id(e: &str) -> Option<String> {
    serde_json::from_str::<Value>(e)
        .ok()?
        .get("error_id")?
        .as_str()
        .map(String::from)
}

/// The id the kernel reported for a local name of an order.
pub(crate) fn created(result: &Value, local: &str) -> Result<String, String> {
    result
        .get(local)
        .and_then(Value::as_str)
        .map(String::from)
        .ok_or_else(|| {
            error(
                "tpl.order_result",
                "the kernel did not report a created object",
                json!({ "ref": local }),
            )
        })
}

#[cfg(test)]
mod tests;
