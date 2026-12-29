//! Operations of the tpl module (document templates), written against a small `Host` trait so
//! that they can be tested without the kernel. The component (`tpl-ops`) implements `Host` on the
//! kernel's connection and hands in one host per identity: the caller and the module's carrier
//! `system`.
//!
//! A template is a series (`tpl:Template`) with editions (`tpl:Edition`): a draft is written
//! directly through the API (`draft` makes one), `publish` numbers and freezes it through the
//! carrier and makes it the series' `current` edition (`series`, `edition`).
//!
//! A document is made without a queue. `request` reads the data with the rights of the person
//! asking (or takes the caller's own data) and the caller creates the `dms:Document` at once, with
//! its own rights, without content, with the part type `tpl:Rendering` that names the edition in
//! force and holds the data (and, if a module asks, with that module's mark). `startRun` selects
//! the objects of a batch run, and the operations drone creates its documents through the module's
//! carrier (`run`). A drone finds waiting renderings by a named filter (`@tpl:toRender`), locks the
//! document, asks `renderInput` for the worker's task and inputs, runs the worker and hands the
//! result to `store` (content, `tpl:Generated`); a failed attempt goes to the kernel, which counts
//! it and attaches `tpl:RenderingFailure` at the limit. The hook `onFailure` then attaches a
//! `tasks:Task` for the role `tpl:steward`, who ends it with `retry` or `discard` (`manage`). The
//! hooks of the end of the transaction hold documents, editions, series and runs made past the
//! module to the same rules (`hooks`).
//!
//! The kernel has no savepoints: an order that fails aborts the whole operation, so every
//! operation reads and checks first and writes last.

pub mod blocked;
pub mod data;
pub mod drone;
pub mod edition;
pub mod hooks;
pub mod legacy;
pub mod manage;
pub mod parts;
pub mod request;
pub mod rooms;
pub mod run;
pub mod series;
pub mod tx;
pub mod upgrade;
pub mod view;

use serde_json::{Value, json};

pub use drone::{render_input, store};
pub use edition::{check, clone_as_new, discard_draft, draft, proof, publish, retire, revive};
pub use hooks::{
    check_asset, check_edition, check_rendering, check_run, check_template, guard_asset,
    guard_edition_delete, guard_marker, guard_rendering, guard_rendering_fields, guard_run_cancel,
    guard_run_delete, guard_run_write, guard_template_delete, on_failure, on_resolve,
};
pub use manage::{discard, retry, state};
pub use parts::fail_rejected_op as fail_rejected;
pub use request::request;
pub use run::{cancel_run, fail_run, retry_run, run_state, start_run, step_run};
pub use upgrade::upgrade_stock;

pub const CARRIER_SYSTEM: &str = "tpl:system";
pub const MODULE_ROOM: &str = "tpl";

pub const TEMPLATE: &str = "tpl:Template";
pub const EDITION: &str = "tpl:Edition";
pub const ASSET: &str = "tpl:Asset";
pub const RETIRED: &str = "tpl:Retired";
pub const RENDERING: &str = "tpl:Rendering";
/// The failure type the kernel attaches to a rendering at the limit (never written by the module).
pub const RENDERING_FAILURE: &str = "tpl:RenderingFailure";
pub const RUN_PENDING: &str = "tpl:RunPending";
/// The failure type the kernel attaches to a run's work at the limit.
pub const RUN_PENDING_FAILURE: &str = "tpl:RunPendingFailure";
pub const RUN_MISSING: &str = "tpl:RunMissing";
pub const RUN_REPORT: &str = "tpl:RunReport";
pub const RUN_CANCEL: &str = "tpl:RunCancel";
pub const ATTEMPT: &str = "tpl:Attempt";
/// Marks who may lock runs by filter and call `stepRun` and `failRun` (never attached).
pub const RUN_ATTEMPT: &str = "tpl:RunAttempt";
/// The version of the module, as it reports failures to the kernel (`toolVersion` of `fail`).
pub const MODULE_VERSION: &str = env!("CARGO_PKG_VERSION");
/// The tool the module names in its reports to the kernel (`tool` of `fail`).
pub const MODULE_TOOL: &str = "tpl";
pub const RESOLVE: &str = "tpl:Resolve";
pub const CONFIG: &str = "tpl:Config";
pub const RUN: &str = "tpl:Run";
pub const GENERATED: &str = "tpl:Generated";
pub const UPGRADE_FAILURE: &str = "tpl:UpgradeFailure";
/// The state of `upgradeStock` at the server: the open transaction of the series it brings over.
pub const UPGRADE_STATE: &str = "tpl:UpgradeState";
/// A ticket for the file of a template of 0.4 that `upgradeStock` took for a later call.
pub const UPGRADE_TICKET: &str = "tpl:UpgradeTicket";
/// Kept until 0.4 for the stock of 0.2: only read and taken apart by `upgradeStock`.
pub const JOB: &str = "tpl:Job";
/// Kept until 0.4 for the stock of 0.2: only read and taken apart by `upgradeStock`.
pub const SETTINGS: &str = "tpl:Settings";
pub const DOCUMENT: &str = "dms:Document";
pub const TASK: &str = "tasks:Task";
pub const DEADLINE: &str = "tasks:Deadline";

pub const LINK_RENDERING_TEMPLATE: &str = "tpl:Rendering.template";
pub const LINK_RENDERING_EDITION: &str = "tpl:Rendering.edition";
pub const LINK_RENDERING_REQUESTER: &str = "tpl:Rendering.requestedBy";
pub const LINK_RENDERING_RUN: &str = "tpl:Rendering.run";
pub const LINK_RUN_TEMPLATE: &str = "tpl:Run.template";
pub const LINK_RUN_EDITION: &str = "tpl:Run.edition";
pub const LINK_RUN_REQUESTER: &str = "tpl:Run.requestedBy";
pub const LINK_GENERATED_EDITION: &str = "tpl:Generated.edition";
pub const LINK_GENERATED_RUN: &str = "tpl:Generated.run";
pub const LINK_CONCERNS: &str = "dms:Document.concerns";
pub const LINK_EDITION_TEMPLATE: &str = "tpl:Edition.template";
pub const LINK_TEMPLATE_CURRENT: &str = "tpl:Template.current";
pub const LINK_ASSET_EDITION: &str = "tpl:Asset.edition";
pub const LINK_RETIRED_BY: &str = "tpl:Retired.retiredBy";

/// The data of a rendering, read at the request (JSON).
pub const TEXT_DATA: &str = "tpl:renderingData";
/// What the module knew was wrong when it accepted a request (`rejectedWith`), as a fixed text.
pub const TEXT_REJECTED: &str = "tpl:rejectedDetail";
pub const TEXT_DESCRIPTION: &str = "tpl:description";
pub const TEXT_SAMPLE: &str = "tpl:sample";
pub const TEXT_SELECTED: &str = "tpl:selected";
pub const TEXT_SELECTION: &str = "tpl:selection";
pub const TEXT_MARK: &str = "tpl:mark";
pub const TEXT_MISSING: &str = "tpl:missing";
/// The texts of a job of 0.2.
pub const TEXT_JOB_DATA: &str = "tpl:data";
pub const TEXT_JOB_ERROR: &str = "tpl:error";

/// The role a final failure of a rendering is assigned to.
pub const ROLE_STEWARD: &str = "tpl:steward";
/// The role the marks of `upgradeStock` are assigned to.
pub const ROLE_ADMIN: &str = "tpl:admin";

/// The worker that renders, as the drone is configured for it.
pub const WORKER: &str = "templates";
/// The worker that converts DOCX to PDF with LibreOffice (a tool, so only in a drone).
pub const WORKER_OFFICE: &str = "templates-office";
/// The worker that typesets LaTeX templates with pdfLaTeX (through a runner).
pub const WORKER_LATEX: &str = "templates-latex";
/// Most objects one document concerns, most documents one `retry` or `discard` call takes.
pub const MAX_OBJECTS: usize = 50;
/// Largest data of one document, as JSON.
pub const MAX_DATA_BYTES: usize = 4 << 20;
/// Longest title of a document.
pub const MAX_TITLE: usize = 200;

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
    /// A ticket for the content of an object, to set the same file as another object's content
    /// (`{"op": "content", "id", "ticket"}`), without a copy.
    fn content_ticket(&self, _id: &str) -> Result<String, String> {
        Err(error(
            "tpl.no_call",
            "content tickets are not offered here",
            json!({}),
        ))
    }
    /// A monotonic clock in milliseconds, for the time budget of long operations. The default
    /// never advances, so a host without a clock never stops an operation early.
    fn clock_ms(&self) -> u64 {
        0
    }
    /// Open an explicit transaction for this module and the handle's account: `request` is
    /// `{"ttl", "expect"}` (both optional). Answers the transaction (`id`, `state`, `deadline`,
    /// …). It stays open when the operation fails; its requests are orders with
    /// `"transaction": "<id>"` (see `order`). Its errors come back as errors the code may catch;
    /// they do not abort the open order.
    fn begin_transaction(&self, _request: &Value) -> Result<Value, String> {
        Err(no_transactions())
    }
    /// End transaction `id`: `request` is `{"expect", "dry_run"}` (both optional). Runs at once,
    /// beside the open order, and stays committed when the open order fails later.
    fn end_transaction(&self, _id: &str, _request: &Value) -> Result<Value, String> {
        Err(no_transactions())
    }
    /// Throw transaction `id` away; answers the transaction.
    fn rollback_transaction(&self, _id: &str) -> Result<Value, String> {
        Err(no_transactions())
    }
    /// The transactions of this module and the handle's account, newest first: `request` is
    /// `{"state"}` (optional). Answers `{"items": [...]}`.
    fn transactions(&self, _request: &Value) -> Result<Value, String> {
        Err(no_transactions())
    }
    /// A failed attempt of processing work on object `id`: `request` is `{"type", "message",
    /// "final", "tool", "toolVersion", "log"}`. Counted at once, beside the open order, and stays
    /// counted when the operation fails afterwards. Answers `{"attempts", "retries", "failed",
    /// "counted", "failureType", "retryAfter"}`.
    fn fail(&self, _id: &str, _request: &Value) -> Result<Value, String> {
        Err(no_transactions())
    }
    /// What would stand in the way of deleting `ids` if this order deleted them now: the live
    /// references from outside that point into them, as the kernel's refusal `object.referenced`
    /// at the end of the order would name them. Answers `{"blockers": [{"object", "type", "field",
    /// "target", "transaction"?}], "total", "more_hidden", "total_capped"?, "hidden_settings"?}`,
    /// at most 100 entries this identity may read. Read-only: the order goes on unchanged, also
    /// when it answers an error (`object.not_found`, `blockers.unavailable`, `object.frozen`,
    /// `room.not_empty`, `lock.held`, `order.retry`, …). The default refuses (fail closed): a
    /// host that deletes implements it.
    fn blockers(&self, _ids: &[String]) -> Result<Value, String> {
        Err(error(
            "tpl.no_call",
            "blockers are not offered here",
            json!({}),
        ))
    }
}

fn no_transactions() -> String {
    error(
        "tpl.no_call",
        "transactions and failures are not offered here",
        json!({}),
    )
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
        "tpl.rendering_closed"
        | "tpl.rendering_open"
        | "tpl.marker_type"
        | "tpl.content_present"
        | "tpl.document_frozen"
        | "tpl.foreign_type"
        | "tpl.template_changed"
        | "tpl.upgrade_object_failed"
        | "tpl.upgrade_mark_failed"
        | "tpl.upgrade_systemic"
        | "tpl.requester_reserved"
        | "tpl.not_converted"
        | "tpl.series_retired"
        | "tpl.no_current"
        | "tpl.edition_not_current"
        | "tpl.publish_only"
        | "tpl.draft_exists"
        | "tpl.no_draft"
        | "tpl.purpose_taken"
        | "tpl.not_retryable"
        | "tpl.kernel_resolves"
        | "tpl.run_by_module_only"
        | "tpl.rendering_by_module_only"
        | "tpl.not_readable"
        | "tpl.copy_incomplete"
        | "tpl.mark_denied"
        | "tpl.bad_run"
        | "tpl.run_unavailable"
        | "tpl.rejected"
        | "tpl.edition_frozen"
        | "tpl.series_published"
        | "tpl.asset_protected"
        | "tpl.referenced"
        | "tpl.not_deletable" => 409,
        "tpl.not_found" | "tpl.no_module_room" | "tpl.not_requester" | "rights.denied"
        | "object.not_found" => 404,
        "tpl.no_target_rights"
        | "tpl.wrong_type"
        | "tpl.bad_asset"
        | "tpl.too_many_assets"
        | "tpl.operation_not_allowed"
        | "tpl.bad_template"
        | "tpl.no_data"
        | "tpl.bad_data_rule"
        | "tpl.data_too_large"
        | "tpl.no_content"
        | "tpl.too_many_objects"
        | "tpl.target_ambiguous"
        | "tpl.check_failed"
        | "tpl.broken_template"
        | "tpl.asset_name"
        | "tpl.run_too_large"
        | "tpl.missing_data" => 422,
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
pub(crate) fn id_list(
    params: &Value,
    name: &str,
    max: usize,
    hint: &str,
) -> Result<Vec<String>, String> {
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
            "too many ids for one call",
            json!({ "param": name, "max": max, "hint": hint }),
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

/// A view the kernel's `get` returned, as the module reads it: kernel 0.13.0-beta.2 (later kernels
/// only for a `minKernel` of at least that version) answers `get` for an object the running order deleted with its state before the order and
/// `"deleted": true`. The module never needs that state, so such a view counts as
/// `object.not_found`, as before; every other view passes unchanged.
pub fn live(view: Value) -> Result<Value, String> {
    if view.get("deleted").and_then(Value::as_bool) == Some(true) {
        let id = view.get("id").cloned().unwrap_or(Value::Null);
        return Err(error(
            "object.not_found",
            "the object was deleted in this order",
            json!({ "id": id }),
        ));
    }
    Ok(view)
}

/// A host as the module reads it: every call goes to the inner host unchanged, except that `get`
/// passes its view through [`live`], so an object the running order deleted reads as not found.
/// The component wraps the kernel's connections in it; the test host's handles go through it the
/// same way. Only `get` is mapped: `ends` on an id the order deleted lists its links as they are now,
/// so the module calls `ends` only on an object it has just read with `get`. A method added to
/// `Host` with a default body must be delegated here too, or `Live` silently uses the default.
pub struct Live<H>(pub H);

impl<H: Host> Host for Live<H> {
    fn me(&self) -> String {
        self.0.me()
    }
    fn get(&self, id: &str) -> Result<Value, String> {
        live(self.0.get(id)?)
    }
    fn ends(&self, id: &str, end: &str, offset: u32, limit: u32) -> Result<Value, String> {
        self.0.ends(id, end, offset, limit)
    }
    fn query(&self, type_: &str, filter: &Value) -> Result<Value, String> {
        self.0.query(type_, filter)
    }
    fn order(&self, ops: &Value) -> Result<Value, String> {
        self.0.order(ops)
    }
    fn call(&self, op: &str, params: &Value) -> Result<Value, String> {
        self.0.call(op, params)
    }
    fn text(&self, id: &str, text_type: &str) -> Result<String, String> {
        self.0.text(id, text_type)
    }
    fn rooms(&self) -> Result<Value, String> {
        self.0.rooms()
    }
    fn may(&self, id: &str, art: &str) -> Result<bool, String> {
        self.0.may(id, art)
    }
    fn room_children(&self, room: &str, limit: u32, cursor: &str) -> Result<Value, String> {
        self.0.room_children(room, limit, cursor)
    }
    fn content_ticket(&self, id: &str) -> Result<String, String> {
        self.0.content_ticket(id)
    }
    fn clock_ms(&self) -> u64 {
        self.0.clock_ms()
    }
    fn begin_transaction(&self, request: &Value) -> Result<Value, String> {
        self.0.begin_transaction(request)
    }
    fn end_transaction(&self, id: &str, request: &Value) -> Result<Value, String> {
        self.0.end_transaction(id, request)
    }
    fn rollback_transaction(&self, id: &str) -> Result<Value, String> {
        self.0.rollback_transaction(id)
    }
    fn transactions(&self, request: &Value) -> Result<Value, String> {
        self.0.transactions(request)
    }
    fn fail(&self, id: &str, request: &Value) -> Result<Value, String> {
        self.0.fail(id, request)
    }
    fn blockers(&self, ids: &[String]) -> Result<Value, String> {
        self.0.blockers(ids)
    }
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
