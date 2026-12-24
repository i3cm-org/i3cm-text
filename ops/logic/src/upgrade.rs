//! `upgradeStock {next?, limit?, retryFailed?}`: brings the stock of earlier versions over to this
//! version, one budgeted part per call, as the module's carrier `system`.
//!
//! The steps, in this order:
//!
//! 1. `clearFailures` (only in a run with `retryFailed`): deletes the failure marks; their tasks
//!    end with them.
//! 2. `config`: the `tpl:Settings` of earlier versions become the one `tpl:Config` (the union of
//!    their `dataOperations`) and are deleted.
//! 3. `runs`: runs that still lie in the room `tpl` (left from 0.1) move into the request room of
//!    their account.
//! 4. `jobs`: every `tpl:Job` of 0.2 is taken apart where it lies. An open job becomes a document
//!    waiting for its rendering, with the job's data, hashes, attempts and error; a done job links
//!    its document to its run; failed and incomplete jobs are deleted. Each job in an order of its
//!    own that also deletes it, so no job is ever converted twice.
//!    A job that cannot be deleted (frozen, locked, or protected by a link of someone else) is
//!    marked; the task of a frozen one says that it holds the type `tpl:Job`.
//! 5. `requestRooms`: a request room under `tpl/requests` that holds nothing but assignments (no
//!    run, no job, no room) is emptied and deleted in one order: first its assignments, then the
//!    room. `startRun` makes it again when its account starts a run. A room whose deletion fails
//!    for a reason of its own is passed over by the next call (`skip`) and kept, without a mark.
//! 6. `marks`: marks of 0.2 get the task of the role `tpl:admin`.
//! 7. `report`: counts the failure marks; only reads, in a call of its own. Its last call also
//!    counts the jobs left (`jobs.left`, `jobs.frozen`, `jobs.marked`, up to 1000 each, with
//!    `jobType`: `"free"` when all three are 0, else `"held"`) and names the rooms where documents
//!    wait for their rendering (`renderingRooms`), where the tenant assigns `tpl:issuer`.
//!
//! `next` carries the version of its form (`"v": 2`); a `next` of an earlier version is refused.
//!
//! A run from the beginning over a stock brought over writes nothing.
//!
//! A failing write aborts the whole order of the call (the kernel has no savepoints), so the call
//! answers `tpl.upgrade_object_failed` with a `next` that starts where the call began and names
//! the object in `skip`. The call with that `next` passes the object over and writes a mark
//! (`tpl:UpgradeFailure` with a `tasks:Task` for the role `tpl:admin`, in the room `tpl`); every
//! later call passes a marked object over, until a run with `retryFailed` deletes the marks and
//! tries again. Errors that say nothing about the one object (`order.retry`, `module.…`,
//! `rights.denied`, `placement.…`, `room.…`, `grant.…`, `config.…`) are passed on unchanged and
//! never lead to a mark; the caller repeats the call once the cause is gone. A run whose objects
//! fail [`SYSTEMIC_AFTER`] times with the same error id (other than `lock.held`, which concerns one
//! object) stops with `tpl.upgrade_systemic`.
//!
//! Each call handles at most `limit` objects (default [`DEFAULT_LIMIT`]), finds request rooms for
//! at most [`ROOMS_PER_CALL`] accounts, starts no further object after [`DEADLINE_MS`] and no
//! further open job once [`DATA_BYTES_PER_CALL`] of data were copied.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value, json};

use crate::parts::{Failure, error_text_op, failed_for_good, state_values, task_values};
use crate::request::{data_operations, fallback_title};
use crate::rooms::{ModuleRooms, module_rooms, request_room};
use crate::view::{attr, attr_i64, carries, frozen, has_text, part, refs, rooms, version};
use crate::{
    CONFIG, DOCUMENT, Host, JOB, LINK_CONCERNS, LINK_RENDERING_REQUESTER, LINK_RENDERING_TEMPLATE,
    LINK_RUN_DOCUMENTS, RENDERING, ROLE_ADMIN, RUN, SETTINGS, TASK, TEMPLATE, TEXT_DATA,
    TEXT_JOB_DATA, TEXT_JOB_ERROR, UPGRADE_FAILURE, WORKER, bad_param, error,
};

/// Jobs and runs handled in one call (moved, orphans, passed over) at most; `limit` lowers it.
pub const OBJECTS_PER_CALL: usize = 100;
/// Jobs and runs handled in one call without `limit`.
pub const DEFAULT_LIMIT: usize = 50;
/// Accounts whose request room one call finds or creates.
pub const ROOMS_PER_CALL: usize = 20;
/// After this much time in a call, no further object is started (the kernel's limit for an
/// order is 10 s).
pub const DEADLINE_MS: u64 = 5_000;
/// Object failures with the same error id after which a run stops as systemic.
pub const SYSTEMIC_AFTER: u64 = 3;
/// Pages of the room `tpl` read in one call, whatever they hold.
pub const PAGES_PER_CALL: usize = 20;
/// Failure marks read in one call of the step `report`.
pub const MARKS_PER_REPORT_CALL: usize = 1000;
/// Data of open jobs copied in one call, after which no further open job is started.
pub const DATA_BYTES_PER_CALL: usize = 8 << 20;
/// Settings objects of earlier versions read in the step `config`.
const SETTINGS_READ: usize = 10;
/// Objects listed in `failedIds`, `unmarkedIds` and `rehomedIds`.
pub const MAX_FAILED_IDS: usize = 50;
/// Failure marks per query.
const MARKS_PER_PAGE: u32 = 200;
/// Jobs, and documents waiting for their rendering, the last call of `report` reads at most.
pub const REPORT_READ: usize = 1000;
/// Rooms `renderingRooms` names at most.
pub const REPORT_ROOMS: usize = 50;
/// The form of `next`; a `next` without it, or of another form, is refused.
const CURSOR_VERSION: u64 = 2;
/// Objects of one request room read to see whether it is empty.
const ROOM_PAGE: u32 = 500;
const ASSIGNMENT: &str = "base:Assignment";

/// The steps, in the order they run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    ClearFailures,
    Config,
    Runs,
    Jobs,
    RequestRooms,
    Marks,
    Report,
}

impl Step {
    pub const ALL: [Step; 7] = [
        Step::ClearFailures,
        Step::Config,
        Step::Runs,
        Step::Jobs,
        Step::RequestRooms,
        Step::Marks,
        Step::Report,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Step::ClearFailures => "clearFailures",
            Step::Config => "config",
            Step::Runs => "runs",
            Step::Jobs => "jobs",
            Step::RequestRooms => "requestRooms",
            Step::Marks => "marks",
            Step::Report => "report",
        }
    }

    pub fn from_name(name: &str) -> Option<Step> {
        Step::ALL.into_iter().find(|s| s.name() == name)
    }
}

/// An object to pass over because writing it failed in the call before, with the kernel's
/// `error_id` of that failure (empty when unknown). `unmarked`: writing its mark failed too, so it
/// is passed over without one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skip {
    pub step: Step,
    pub id: String,
    pub cause: String,
    pub unmarked: bool,
}

/// The failure marks counted so far in the step `report`.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Tally {
    pub failed: u64,
    pub ids: Vec<String>,
    /// Marks of the step `jobs`.
    pub jobs: u64,
}

/// Where a call goes on: the step, the position in it (the cursor of `room-children` in the
/// step `runs`, the last object read in the other steps), the objects to pass over and,
/// in `report`, what the calls before counted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cursor {
    pub step: Step,
    pub after: Option<String>,
    pub skip: Vec<Skip>,
    pub tally: Option<Tally>,
    /// Object failures of this run so far, by the kernel's error id.
    pub causes: BTreeMap<String, u64>,
    /// Objects of the page at `after` that a call stopped within already handled: the next call
    /// reads that page again and passes them over without counting.
    pub seen: Vec<String>,
}

impl Cursor {
    pub fn start(step: Step) -> Cursor {
        Cursor {
            step,
            after: None,
            skip: vec![],
            tally: None,
            causes: BTreeMap::new(),
            seen: vec![],
        }
    }

    /// `next` of the answer: `{"v": 2, "step", "after", "skip"?: [{"step", "id", "cause"?,
    /// "unmarked"?}], "failed"?, "failedIds"?, "jobsMarked"?, "causes"?, "seen"?}`.
    pub fn to_state(&self) -> Value {
        let mut v = json!({ "v": CURSOR_VERSION, "step": self.step.name(), "after": self.after });
        if !self.skip.is_empty() {
            v["skip"] = self
                .skip
                .iter()
                .map(|k| {
                    let mut e = json!({ "step": k.step.name(), "id": k.id });
                    if !k.cause.is_empty() {
                        e["cause"] = json!(k.cause);
                    }
                    if k.unmarked {
                        e["unmarked"] = json!(true);
                    }
                    e
                })
                .collect();
        }
        if let Some(t) = &self.tally {
            v["failed"] = json!(t.failed);
            v["failedIds"] = json!(t.ids);
            v["jobsMarked"] = json!(t.jobs);
        }
        if !self.causes.is_empty() {
            v["causes"] = json!(self.causes);
        }
        if !self.seen.is_empty() {
            v["seen"] = json!(self.seen);
        }
        v
    }

    /// From [`Cursor::to_state`]; `None` for anything else.
    pub fn from_state(state: &Value) -> Option<Cursor> {
        let obj = state.as_object()?;
        if obj.keys().any(|k| {
            !matches!(
                k.as_str(),
                "v" | "step"
                    | "after"
                    | "skip"
                    | "failed"
                    | "failedIds"
                    | "jobsMarked"
                    | "causes"
                    | "seen"
            )
        }) {
            return None;
        }
        // a `next` of an earlier version (without `v`) is not continued
        if state.get("v").and_then(Value::as_u64) != Some(CURSOR_VERSION) {
            return None;
        }
        let step = Step::from_name(state.get("step")?.as_str()?)?;
        let after = match state.get("after") {
            None | Some(Value::Null) => None,
            Some(a) => Some(a.as_str()?.to_string()),
        };
        let skip = match state.get("skip") {
            None | Some(Value::Null) => vec![],
            Some(Value::Array(list)) if list.len() <= OBJECTS_PER_CALL => list
                .iter()
                .map(|x| {
                    Some(Skip {
                        step: Step::from_name(x.get("step")?.as_str()?)?,
                        id: x.get("id")?.as_str()?.to_string(),
                        cause: match x.get("cause") {
                            None | Some(Value::Null) => String::new(),
                            Some(c) => c.as_str()?.to_string(),
                        },
                        unmarked: match x.get("unmarked") {
                            None | Some(Value::Null) => false,
                            Some(u) => u.as_bool()?,
                        },
                    })
                })
                .collect::<Option<Vec<_>>>()?,
            _ => return None,
        };
        let tally = match (
            state.get("failed"),
            state.get("failedIds"),
            state.get("jobsMarked"),
        ) {
            (None, None, None) => None,
            (Some(n), Some(Value::Array(ids)), Some(j))
                if step == Step::Report && ids.len() <= MAX_FAILED_IDS =>
            {
                Some(Tally {
                    failed: n.as_u64()?,
                    ids: ids
                        .iter()
                        .map(|i| i.as_str().map(String::from))
                        .collect::<Option<Vec<_>>>()?,
                    jobs: j.as_u64()?,
                })
            }
            _ => return None,
        };
        let causes = match state.get("causes") {
            None | Some(Value::Null) => BTreeMap::new(),
            Some(Value::Object(m)) if m.len() <= OBJECTS_PER_CALL => m
                .iter()
                .map(|(k, v)| Some((k.clone(), v.as_u64()?)))
                .collect::<Option<BTreeMap<_, _>>>()?,
            _ => return None,
        };
        let seen = match state.get("seen") {
            None | Some(Value::Null) => vec![],
            Some(Value::Array(list)) if list.len() <= OBJECTS_PER_CALL => list
                .iter()
                .map(|i| i.as_str().map(String::from))
                .collect::<Option<Vec<_>>>()?,
            _ => return None,
        };
        Some(Cursor {
            step,
            after,
            skip,
            tally,
            causes,
            seen,
        })
    }

    fn take_skip(&mut self, id: &str) -> Option<Skip> {
        let i = self
            .skip
            .iter()
            .position(|k| k.step == self.step && k.id == id)?;
        Some(self.skip.remove(i))
    }

    /// The start of step `next`; the entries of `skip` end with their step.
    fn advance(&self, next: Step) -> Cursor {
        let mut c = Cursor::start(next);
        c.causes = self.causes.clone();
        c.skip = self
            .skip
            .iter()
            .filter(|k| k.step != self.step)
            .cloned()
            .collect();
        c
    }
}

/// The counters of one call.
#[derive(Debug, Default)]
pub struct Report {
    /// Settings objects merged into `tpl:Config`, and deleted.
    pub config_merged: u64,
    pub config_removed: u64,
    /// Runs moved into a request room; without a readable account, left in `tpl`.
    pub runs_moved: u64,
    pub runs_orphans: u64,
    /// Open jobs that became documents waiting for their rendering.
    pub jobs_converted: u64,
    /// Done jobs taken apart (their document stays).
    pub jobs_finished: u64,
    pub jobs_dropped_failed: u64,
    pub jobs_dropped_incomplete: u64,
    /// Converted jobs whose target room was gone: their document lies in the room `tpl`.
    pub jobs_rehomed: u64,
    pub rehomed_ids: Vec<String>,
    /// Marks of 0.2 that got their task.
    pub marks_tasked: u64,
    /// Request rooms deleted because they held nothing but assignments, and those kept.
    pub request_rooms_removed: u64,
    pub request_rooms_kept: u64,
    /// More request rooms than one listing names: a later run sees the rest.
    pub request_rooms_more: bool,
    /// Objects passed over in this call (named in `skip`, or marked by an earlier call).
    pub failed: u64,
    pub failed_ids: Vec<String>,
    pub failures_marked: u64,
    pub failures_cleared: u64,
    pub failures_unmarked: u64,
    pub unmarked_ids: Vec<String>,
}

impl Report {
    fn fail(&mut self, id: &str) {
        self.failed += 1;
        if self.failed_ids.len() < MAX_FAILED_IDS && !self.failed_ids.iter().any(|i| i == id) {
            self.failed_ids.push(id.to_string());
        }
    }

    pub fn to_json(&self) -> Value {
        let mut v = json!({
            "config": { "merged": self.config_merged, "removed": self.config_removed },
            "runs": { "moved": self.runs_moved, "orphans": self.runs_orphans },
            "jobs": { "converted": self.jobs_converted, "finished": self.jobs_finished,
                "dropped": { "failed": self.jobs_dropped_failed, "incomplete": self.jobs_dropped_incomplete },
                "rehomed": self.jobs_rehomed },
            "requestRooms": { "removed": self.request_rooms_removed, "kept": self.request_rooms_kept },
            "marks": { "tasked": self.marks_tasked },
            "failed": self.failed,
            "failures": { "marked": self.failures_marked, "cleared": self.failures_cleared, "unmarked": self.failures_unmarked },
        });
        if !self.failed_ids.is_empty() {
            v["failedIds"] = json!(self.failed_ids);
        }
        if !self.unmarked_ids.is_empty() {
            v["unmarkedIds"] = json!(self.unmarked_ids);
        }
        if !self.rehomed_ids.is_empty() {
            v["rehomedIds"] = json!(self.rehomed_ids);
        }
        if self.request_rooms_more {
            v["requestRooms"]["more"] = json!(true);
        }
        v
    }
}

/// One call: its counters, what it marked and cleared, the request rooms it found.
#[derive(Default)]
struct Run {
    report: Report,
    marked: BTreeSet<String>,
    cleared: BTreeSet<String>,
    rooms: BTreeMap<String, String>,
    tally: Option<Tally>,
    /// What the last call of `report` read besides the marks: `jobs` and `renderingRooms`.
    stock: Option<Value>,
    /// Objects this call may handle.
    limit: usize,
    /// The host's clock when the call began, in milliseconds.
    began: u64,
    /// Bytes of data texts copied in this call.
    data_bytes: usize,
}

pub fn upgrade_stock(
    caller: &dyn Host,
    system: &dyn Host,
    params: &Value,
) -> Result<Value, String> {
    let rooms = module_rooms(system)?;
    // a module administrator: whoever may keep the module's configuration in the room `tpl`
    if !caller.may(&rooms.tpl, &format!("create@{CONFIG}"))? {
        return Err(error(
            "rights.denied",
            "bringing the stock over needs the profile tpl:admin in the room tpl",
            json!({ "hint": "use an account with the profile tpl:admin at the room tpl or above, or a tenant administrator" }),
        ));
    }
    let retry_failed = match params.get("retryFailed") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(_) => {
            return Err(bad_param(
                "retryFailed",
                "not a boolean",
                "give true to delete the failure marks first and try those objects again, or leave it out",
            ));
        }
    };
    let limit = match params.get("limit") {
        None | Some(Value::Null) => DEFAULT_LIMIT,
        Some(v) => match v.as_u64() {
            Some(n) if (1..=OBJECTS_PER_CALL as u64).contains(&n) => n as usize,
            _ => {
                return Err(bad_param(
                    "limit",
                    "not a whole number from 1 to 100",
                    "give the number of objects one call may handle (default 50), or leave it out",
                ));
            }
        },
    };
    let cursor = match params.get("next") {
        None | Some(Value::Null) if retry_failed => Cursor::start(Step::ClearFailures),
        None | Some(Value::Null) => Cursor::start(Step::Config),
        Some(_) if retry_failed => {
            return Err(bad_param(
                "retryFailed",
                "retryFailed starts a run from the beginning and cannot go with next",
                "leave out next to start a run with retryFailed, or leave out retryFailed to go on with next",
            ));
        }
        Some(v) => Cursor::from_state(v).ok_or_else(|| {
            bad_param(
                "next",
                "not a position of this operation",
                "pass next of the previous answer unchanged, or leave it out to start from the beginning",
            )
        })?,
    };
    let mut run = Run {
        limit,
        began: system.clock_ms(),
        ..Run::default()
    };
    let next = section(system, &rooms, &mut run, cursor)?;
    let mut out = run.report.to_json();
    match next {
        Some(c) => {
            out["more"] = json!(true);
            out["next"] = c.to_state();
        }
        // the last answer of a run counts every mark, not only those of this call
        None => {
            let t = run.tally.take().unwrap_or_default();
            out["failed"] = json!(t.failed);
            if let Some(o) = out.as_object_mut() {
                o.remove("failedIds");
            }
            if !t.ids.is_empty() {
                out["failedIds"] = json!(t.ids);
            }
            if let Some(stock) = run.stock.take() {
                for (k, v) in stock["jobs"].as_object().into_iter().flatten() {
                    out["jobs"][k] = v.clone();
                }
                out["jobType"] = stock["jobType"].clone();
                out["renderingRooms"] = stock["renderingRooms"].clone();
            }
        }
    }
    Ok(out)
}

fn items(page: &Value) -> Vec<Value> {
    match page {
        Value::Array(a) => a.clone(),
        other => other
            .get("items")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default(),
    }
}

fn object_id_of(mark: &Value, system: &dyn Host) -> Result<Option<String>, String> {
    if let Some(o) = part(mark, UPGRADE_FAILURE)
        .and_then(|p| p.get("objectId"))
        .and_then(Value::as_str)
    {
        return Ok(Some(o.to_string()));
    }
    // a query names ids only: read the mark
    let Some(id) = mark.get("id").and_then(Value::as_str) else {
        return Ok(None);
    };
    let view = system.get(id)?;
    Ok(part(&view, UPGRADE_FAILURE)
        .and_then(|p| p.get("objectId"))
        .and_then(Value::as_str)
        .map(String::from))
}

/// The ids among `ids` that a failure mark names.
fn marked_among(system: &dyn Host, ids: &[String]) -> Result<BTreeSet<String>, String> {
    // object ids are UUIDs; anything with a quote is never marked and stays out of the filter
    let quoted: Vec<String> = ids
        .iter()
        .filter(|i| !i.contains('\''))
        .map(|i| format!("'{i}'"))
        .collect();
    if quoted.is_empty() {
        return Ok(BTreeSet::new());
    }
    let page = system.query(
        UPGRADE_FAILURE,
        &json!({ "where": format!("objectId in ({})", quoted.join(", ")), "limit": MARKS_PER_PAGE }),
    )?;
    let mut out = BTreeSet::new();
    for m in items(&page) {
        if let Some(o) = object_id_of(&m, system)?
            && ids.contains(&o)
        {
            out.insert(o);
        }
    }
    Ok(out)
}

/// Errors that say nothing about the one object (a lock on the room tree, the time limit, the
/// module held, missing rights of the carrier, a missing room): passed on unchanged, to be
/// repeated with the same `next` once the cause is gone, never a reason to pass an object over.
fn systemic(e: &str) -> bool {
    let Some(id) = crate::error_id(e) else {
        return false;
    };
    id == "order.retry"
        || id == "rights.denied"
        || id == "placement.denied"
        || id == "placement.no_target"
        || id.starts_with("module.")
        || id.starts_with("room.")
        || id.starts_with("grant.")
        || id.starts_with("config.")
}

/// The kernel's error, cut down to what the caller may see: its id and the start of its
/// description, without its parameters.
fn cause_of(e: &str) -> Value {
    match serde_json::from_str::<Value>(e) {
        Ok(v) if v.get("error_id").and_then(Value::as_str).is_some() => {
            let description: String = v
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or("")
                .chars()
                .take(120)
                .collect();
            json!({ "error_id": v["error_id"], "description": description })
        }
        _ => json!({ "error_id": "", "description": e.chars().take(120).collect::<String>() }),
    }
}

/// The error of a call in which handling `id` failed: nothing of the call is written, and `next`
/// starts where the call began, with `id` in `skip`.
fn object_failed(start: &Cursor, step: Step, id: &str, e: String) -> String {
    let cause = cause_of(&e);
    let error_id = cause["error_id"].as_str().unwrap_or("").to_string();
    let mut retry = start.clone();
    // a held lock is a matter of one object (drones lock open jobs): it never stops the run
    let count = if error_id == "lock.held" {
        0
    } else {
        let c = retry.causes.entry(error_id.clone()).or_insert(0);
        *c += 1;
        *c
    };
    if count >= SYSTEMIC_AFTER {
        return error(
            "tpl.upgrade_systemic",
            "several objects failed with the same error in this run; the run stops and nothing of this call was written",
            json!({ "cause": cause, "count": count,
                "hint": "the cause is likely not one object: fix the cause, then run again without next and without retryFailed; marked objects are passed over, the rest is tried. Use retryFailed only to retry the marked objects" }),
        );
    }
    if !retry.skip.iter().any(|k| k.step == step && k.id == id) {
        retry.skip.push(Skip {
            step,
            id: id.to_string(),
            cause: error_id,
            unmarked: false,
        });
    }
    error(
        "tpl.upgrade_object_failed",
        "bringing one object over failed; nothing of this call was written",
        json!({ "id": id, "step": step.name(), "cause": cause, "next": retry.to_state(),
            "hint": "call upgradeStock again with this next: it passes the object over, marks it as failed and goes on; a run with retryFailed tries it again" }),
    )
}

/// Errors the step `requestRooms` passes on unchanged: they concern every room.
fn rights_missing(e: &str) -> bool {
    crate::error_id(e)
        .is_some_and(|id| id == "rights.denied" || id == "order.retry" || id.starts_with("module."))
}

/// The error of a call in which deleting the request room `room` failed: nothing of the call is
/// written, and `next` starts where the call began, with the room in `skip`. The room is kept
/// and gets no mark; it does not count towards a systemic stop.
fn room_failed(start: &Cursor, room: &str, e: String) -> String {
    let cause = cause_of(&e);
    let mut retry = start.clone();
    if !retry
        .skip
        .iter()
        .any(|k| k.step == Step::RequestRooms && k.id == room)
    {
        retry.skip.push(Skip {
            step: Step::RequestRooms,
            id: room.to_string(),
            cause: cause["error_id"].as_str().unwrap_or("").to_string(),
            unmarked: true,
        });
    }
    error(
        "tpl.upgrade_object_failed",
        "deleting an empty request room failed; nothing of this call was written",
        json!({ "id": room, "step": Step::RequestRooms.name(), "cause": cause, "next": retry.to_state(),
            "hint": "call upgradeStock again with this next: it keeps the room and goes on" }),
    )
}

/// The error of a call in which writing the mark of `id` failed: `next` starts where the call
/// began, with the entry of `id` marked `unmarked`.
fn mark_failed(start: &Cursor, step: Step, id: &str, cause: String) -> String {
    let mut retry = start.clone();
    for k in retry
        .skip
        .iter_mut()
        .filter(|k| k.step == step && k.id == id)
    {
        k.unmarked = true;
    }
    let cause = cause_of(&cause);
    error(
        "tpl.upgrade_mark_failed",
        "writing the failure mark of an object failed; nothing of this call was written",
        json!({ "id": id, "step": step.name(), "cause": cause, "next": retry.to_state(),
            "hint": "call upgradeStock again with this next: it passes the object over without a mark and lists it in unmarkedIds" }),
    )
}

/// The subject of the task of a failure mark: the step and the cause; a frozen job says what it
/// holds.
fn mark_subject(step: &str, cause: &str) -> String {
    let cause = if cause.is_empty() { "unknown" } else { cause };
    if step == Step::Jobs.name() && cause == "object.frozen" {
        return format!(
            "upgradeStock: {step} \u{2013} {cause}: a frozen job holds the type {JOB}; unfreeze it, then run with retryFailed"
        );
    }
    format!("upgradeStock: {step} \u{2013} {cause}")
}

/// Passes an object named in `skip` over: counted, and marked unless a mark names it already.
fn pass_failed(
    system: &dyn Host,
    tpl: &str,
    run: &mut Run,
    start: &Cursor,
    step: Step,
    skip: &Skip,
    marked: bool,
) -> Result<(), String> {
    let id = skip.id.as_str();
    run.report.fail(id);
    if skip.unmarked {
        run.report.failures_unmarked += 1;
        if run.report.unmarked_ids.len() < MAX_FAILED_IDS {
            run.report.unmarked_ids.push(id.to_string());
        }
        return Ok(());
    }
    if marked || run.marked.contains(id) {
        return Ok(());
    }
    let mut values = Map::new();
    values.insert("objectId".into(), json!(id));
    values.insert("step".into(), json!(step.name()));
    if !skip.cause.is_empty() {
        values.insert("cause".into(), json!(skip.cause));
    }
    let subject = mark_subject(step.name(), &skip.cause);
    system
        .order(
            &json!([{ "op": "create", "ref": format!("mark-{id}"), "room": tpl, "types": {
            UPGRADE_FAILURE: values, TASK: task_values(&subject, ROLE_ADMIN) } }]),
        )
        .map_err(|e| mark_failed(start, step, id, e))?;
    run.marked.insert(id.to_string());
    run.report.failures_marked += 1;
    Ok(())
}

fn section(
    system: &dyn Host,
    rooms: &ModuleRooms,
    run: &mut Run,
    cursor: Cursor,
) -> Result<Option<Cursor>, String> {
    let start = cursor.clone();
    let mut cursor = cursor;
    let mut used = 0usize;
    let mut pages = 0usize;
    // objects of the steps `runs` and `jobs` handled in this call
    let mut handled = 0usize;
    loop {
        match cursor.step {
            Step::Report => return report(system, run, cursor),
            Step::ClearFailures => {
                if used >= run.limit {
                    return Ok(Some(cursor));
                }
                let mut q = json!({ "limit": (run.limit - used).min(MARKS_PER_PAGE as usize) });
                if let Some(a) = &cursor.after {
                    q["after"] = json!(a);
                }
                let page = system.query(UPGRADE_FAILURE, &q)?;
                let marks = items(&page);
                let mut ops = vec![];
                for m in &marks {
                    let Some(id) = m.get("id").and_then(Value::as_str) else {
                        continue;
                    };
                    if let Some(o) = object_id_of(m, system)? {
                        run.cleared.insert(o);
                    }
                    ops.push(json!({ "op": "delete", "id": id }));
                    cursor.after = Some(id.to_string());
                }
                if !ops.is_empty() {
                    system.order(&Value::Array(ops))?;
                }
                run.report.failures_cleared += marks.len() as u64;
                used += marks.len();
                match page.get("next").and_then(Value::as_str) {
                    Some(n) if marks.is_empty() => cursor.after = Some(n.to_string()),
                    Some(_) => {}
                    None => cursor = cursor.advance(Step::Config),
                }
            }
            Step::Config => {
                config(system, rooms, run)?;
                cursor = cursor.advance(Step::Runs);
            }
            Step::Runs => {
                if used >= run.limit || pages >= PAGES_PER_CALL {
                    return Ok(Some(cursor));
                }
                // at most as many objects as the budget has left: every one of them can be handled
                let limit = (run.limit - used) as u32;
                let page = system.room_children(
                    &rooms.tpl,
                    limit,
                    cursor.after.as_deref().unwrap_or(""),
                )?;
                pages += 1;
                // keep of `seen` only what is still on this page: it never outgrows a page
                let on_page: BTreeSet<&str> = page
                    .get("objects")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|o| o.get("id").and_then(Value::as_str))
                    .collect();
                cursor.seen.retain(|id| on_page.contains(id.as_str()));
                let ids: Vec<String> = page
                    .get("objects")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter(|o| types_of(o).iter().any(|t| t == RUN))
                    .filter_map(|o| o.get("id").and_then(Value::as_str).map(String::from))
                    .filter(|id| !cursor.seen.contains(id))
                    .collect();
                let marked: BTreeSet<String> = marked_among(system, &ids)?
                    .into_iter()
                    .filter(|i| !run.cleared.contains(i))
                    .collect();
                for id in &ids {
                    // out of time: stop before the next object, this page is read again
                    if handled > 0 && system.clock_ms().saturating_sub(run.began) >= DEADLINE_MS {
                        return Ok(Some(cursor));
                    }
                    let is_marked = marked.contains(id) || run.marked.contains(id);
                    if let Some(k) = cursor.take_skip(id) {
                        pass_failed(system, &rooms.tpl, run, &start, Step::Runs, &k, is_marked)?;
                    } else if is_marked {
                        run.report.fail(id);
                    } else {
                        match handle_run(system, rooms, run, id) {
                            Ok(true) => {}
                            // the call has found as many request rooms as it may
                            Ok(false) => return Ok(Some(cursor)),
                            Err(e) if systemic(&e) => return Err(e),
                            Err(e) => return Err(object_failed(&start, Step::Runs, id, e)),
                        }
                    }
                    cursor.seen.push(id.clone());
                    used += 1;
                    handled += 1;
                }
                match page
                    .get("next")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                {
                    Some(n) => {
                        cursor.after = Some(n.to_string());
                        cursor.seen.clear();
                    }
                    None => cursor = cursor.advance(Step::Jobs),
                }
            }
            Step::Jobs => {
                if used >= run.limit || pages >= PAGES_PER_CALL {
                    return Ok(Some(cursor));
                }
                let mut q = json!({ "where": "", "limit": run.limit - used });
                if let Some(a) = &cursor.after {
                    q["after"] = json!(a);
                }
                let page = system.query(JOB, &q)?;
                pages += 1;
                let ids: Vec<String> = items(&page)
                    .iter()
                    .filter_map(|o| o.get("id").and_then(Value::as_str).map(String::from))
                    .collect();
                let marked: BTreeSet<String> = marked_among(system, &ids)?
                    .into_iter()
                    .filter(|i| !run.cleared.contains(i))
                    .collect();
                for id in &ids {
                    if handled > 0 && system.clock_ms().saturating_sub(run.began) >= DEADLINE_MS {
                        return Ok(Some(cursor));
                    }
                    let is_marked = marked.contains(id) || run.marked.contains(id);
                    if let Some(k) = cursor.take_skip(id) {
                        pass_failed(system, &rooms.tpl, run, &start, Step::Jobs, &k, is_marked)?;
                    } else if is_marked {
                        run.report.fail(id);
                    } else {
                        match handle_job(system, rooms, run, id, handled > 0) {
                            Ok(true) => {}
                            // the call has copied as much data as it may
                            Ok(false) => return Ok(Some(cursor)),
                            Err(e) if systemic(&e) => return Err(e),
                            Err(e) => return Err(object_failed(&start, Step::Jobs, id, e)),
                        }
                    }
                    cursor.after = Some(id.clone());
                    used += 1;
                    handled += 1;
                }
                match page
                    .get("next")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                {
                    Some(n) if ids.is_empty() => cursor.after = Some(n.to_string()),
                    Some(_) => {}
                    None => cursor = cursor.advance(Step::RequestRooms),
                }
            }
            Step::RequestRooms => {
                if used >= run.limit || pages >= PAGES_PER_CALL {
                    return Ok(Some(cursor));
                }
                // the rooms below `tpl/requests` come with the first page of its listing only
                let page = system.room_children(&rooms.requests, 1, "")?;
                pages += 1;
                let mut listed: Vec<String> = page
                    .get("rooms")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|r| r.get("id").and_then(Value::as_str).map(String::from))
                    .filter(|r| cursor.after.as_ref().is_none_or(|a| r > a))
                    .collect();
                listed.sort();
                for room in listed {
                    if used >= run.limit
                        || (handled > 0
                            && system.clock_ms().saturating_sub(run.began) >= DEADLINE_MS)
                    {
                        return Ok(Some(cursor));
                    }
                    // a room the call before failed to delete is kept
                    if cursor.take_skip(&room).is_some() {
                        run.report.request_rooms_kept += 1;
                    } else {
                        match empty_request_room(system, &room)? {
                            Some(assignments) => {
                                let mut ops: Vec<Value> = assignments
                                    .iter()
                                    .map(|a| json!({ "op": "delete", "id": a }))
                                    .collect();
                                ops.push(json!({ "op": "delete", "id": room }));
                                match system.order(&Value::Array(ops)) {
                                    Ok(_) => run.report.request_rooms_removed += 1,
                                    // missing rights of the carrier concern every room
                                    Err(e) if rights_missing(&e) => return Err(e),
                                    // the one room (an object the carrier does not see, an
                                    // assignment it may not end, a run started meanwhile): the
                                    // next call passes it over and keeps it
                                    Err(e) => return Err(room_failed(&start, &room, e)),
                                }
                            }
                            None => run.report.request_rooms_kept += 1,
                        }
                    }
                    cursor.after = Some(room);
                    used += 1;
                    handled += 1;
                }
                if page.get("roomsMore").and_then(Value::as_bool) == Some(true) {
                    run.report.request_rooms_more = true;
                }
                cursor = cursor.advance(Step::Marks);
            }
            Step::Marks => {
                if used >= run.limit {
                    return Ok(Some(cursor));
                }
                let mut q = json!({ "limit": (run.limit - used).min(MARKS_PER_PAGE as usize) });
                if let Some(a) = &cursor.after {
                    q["after"] = json!(a);
                }
                let page = system.query(UPGRADE_FAILURE, &q)?;
                let marks = items(&page);
                let mut ops = vec![];
                for m in &marks {
                    let Some(id) = m.get("id").and_then(Value::as_str) else {
                        continue;
                    };
                    cursor.after = Some(id.to_string());
                    let view = system.get(id)?;
                    if carries(&view, TASK) {
                        continue;
                    }
                    let subject = mark_subject(
                        attr(&view, UPGRADE_FAILURE, "step").unwrap_or(""),
                        attr(&view, UPGRADE_FAILURE, "cause").unwrap_or(""),
                    );
                    ops.push(json!({ "op": "attach", "id": id, "type": TASK,
                        "values": task_values(&subject, ROLE_ADMIN) }));
                }
                if !ops.is_empty() {
                    run.report.marks_tasked += ops.len() as u64;
                    system.order(&Value::Array(ops))?;
                }
                used += marks.len();
                match page.get("next").and_then(Value::as_str) {
                    Some(n) if marks.is_empty() => cursor.after = Some(n.to_string()),
                    Some(_) => {}
                    // the report reads in a call of its own, after a call that handled objects
                    None if used > 0 => return Ok(Some(cursor.advance(Step::Report))),
                    None => cursor = cursor.advance(Step::Report),
                }
            }
        }
    }
}

/// The assignments of a request room that holds nothing else (no other object, no room below
/// it, no more than one page); `None` for a room to keep.
fn empty_request_room(system: &dyn Host, room: &str) -> Result<Option<Vec<String>>, String> {
    let page = system.room_children(room, ROOM_PAGE, "")?;
    let more = page
        .get("next")
        .and_then(Value::as_str)
        .is_some_and(|n| !n.is_empty());
    let below = page
        .get("rooms")
        .and_then(Value::as_array)
        .is_some_and(|r| !r.is_empty())
        || page.get("roomsMore").and_then(Value::as_bool) == Some(true);
    if more || below {
        return Ok(None);
    }
    let mut assignments = vec![];
    for o in page
        .get("objects")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(id) = o.get("id").and_then(Value::as_str) else {
            return Ok(None);
        };
        if types_of(o) != [ASSIGNMENT] {
            return Ok(None);
        }
        assignments.push(id.to_string());
    }
    Ok(Some(assignments))
}

fn types_of(entry: &Value) -> Vec<String> {
    entry
        .get("types")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|t| t.as_str().or_else(|| t.get("type").and_then(Value::as_str)))
                .map(String::from)
                .collect()
        })
        .unwrap_or_default()
}

/// The step `config`: the settings of earlier versions into the one `tpl:Config`, in one order.
/// A configuration another call created at the same time fails the order with `config.exists`;
/// the caller repeats and the step then finds it.
fn config(system: &dyn Host, rooms: &ModuleRooms, run: &mut Run) -> Result<(), String> {
    let settings: Vec<String> =
        items(&system.query(SETTINGS, &json!({ "where": "", "limit": SETTINGS_READ }))?)
            .iter()
            .filter_map(|i| i.get("id").and_then(Value::as_str).map(String::from))
            .collect();
    if settings.is_empty() {
        return Ok(());
    }
    let existing = items(&system.query(CONFIG, &json!({ "where": "", "limit": 1 }))?)
        .first()
        .and_then(|i| i.get("id").and_then(Value::as_str).map(String::from));
    // the union in a stable order: the configuration's own first, then those of the settings
    let mut ops_list: Vec<String> = vec![];
    let mut add = |list: Vec<String>| {
        for o in list {
            if !ops_list.contains(&o) {
                ops_list.push(o);
            }
        }
    };
    if let Some(c) = &existing {
        add(part(&system.get(c)?, CONFIG)
            .and_then(|p| p.get("dataOperations"))
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(String::from)
                    .collect()
            })
            .unwrap_or_default());
    }
    add(data_operations(system, SETTINGS)?);
    let mut ops = vec![match &existing {
        Some(c) => {
            json!({ "op": "update", "id": c, "types": { CONFIG: { "dataOperations": ops_list } } })
        }
        None => {
            json!({ "op": "create", "ref": "cfg", "room": rooms.tpl, "types": { CONFIG: { "dataOperations": ops_list } } })
        }
    }];
    for s in &settings {
        ops.push(json!({ "op": "delete", "id": s }));
    }
    system.order(&Value::Array(ops))?;
    run.report.config_merged += settings.len() as u64;
    run.report.config_removed += settings.len() as u64;
    Ok(())
}

/// One run of 0.1: into the request room of its requester.
/// `Ok(false)`: not handled, because the call found request rooms for as many accounts as it
/// may.
fn handle_run(
    system: &dyn Host,
    rooms: &ModuleRooms,
    run: &mut Run,
    id: &str,
) -> Result<bool, String> {
    let view = match system.get(id) {
        Ok(v) => v,
        // gone since the listing: nothing to do
        Err(e) if crate::error_id(&e).as_deref() == Some("object.not_found") => return Ok(true),
        Err(e) => return Err(e),
    };
    let Some(account) = refs(&view, "requestedBy").into_iter().next() else {
        run.report.runs_orphans += 1;
        return Ok(true);
    };
    let room = match run.rooms.get(&account) {
        Some(r) => r.clone(),
        None if run.rooms.len() >= ROOMS_PER_CALL => return Ok(false),
        None => {
            let r = request_room(system, &rooms.requests, &account)?;
            run.rooms.insert(account.clone(), r.clone());
            r
        }
    };
    let here = crate::view::rooms(&view);
    let mut ops = vec![];
    if !here.contains(&room) {
        ops.push(json!({ "op": "place", "id": id, "room": room }));
    }
    ops.push(json!({ "op": "remove", "id": id, "room": rooms.tpl }));
    system.order(&Value::Array(ops))?;
    run.report.runs_moved += 1;
    Ok(true)
}

/// One job of 0.2, taken apart where it lies; read first, then one order that also deletes it.
/// `Ok(false)`: an open job not started, because the call copied as much data as it may.
fn handle_job(
    system: &dyn Host,
    rooms: &ModuleRooms,
    run: &mut Run,
    id: &str,
    started: bool,
) -> Result<bool, String> {
    let view = match system.get(id) {
        Ok(v) => v,
        Err(e) if crate::error_id(&e).as_deref() == Some("object.not_found") => return Ok(true),
        Err(e) => return Err(e),
    };
    let readable = |id: &String| system.get(id).is_ok();
    let the_run = refs(&view, "run").into_iter().find(|r| readable(r));
    let delete = json!({ "op": "delete", "id": id });
    let guard = |ops: Vec<Value>| json!({ "ops": ops, "expectVersions": { id: version(&view) } });
    match attr(&view, JOB, "state").unwrap_or("") {
        "done" => {
            let mut ops = vec![];
            if let (Some(doc), Some(r)) = (
                refs(&view, "result").into_iter().find(|d| readable(d)),
                &the_run,
            ) {
                // the end that holds the link lies at the run: a frozen document does not stop it
                let linked = system
                    .get(r)
                    .map(|v| refs(&v, crate::END_RUN_DOCUMENTS).contains(&doc))
                    .unwrap_or(false);
                if !linked {
                    ops.push(json!({ "op": "link", "reference": LINK_RUN_DOCUMENTS, "from": r, "to": doc }));
                }
            }
            ops.push(delete);
            system.order(&guard(ops))?;
            run.report.jobs_finished += 1;
        }
        "open" => {
            let template = refs(&view, "template")
                .into_iter()
                .next()
                .and_then(|t| system.get(&t).ok());
            let data = has_text(&view, TEXT_JOB_DATA)
                .then(|| system.text(id, TEXT_JOB_DATA).ok())
                .flatten()
                .filter(|d| serde_json::from_str::<Value>(d).is_ok_and(|v| v.is_object()));
            let (Some(template), Some(data)) = (template, data) else {
                system.order(&guard(vec![delete]))?;
                run.report.jobs_dropped_incomplete += 1;
                return Ok(true);
            };
            if started && run.data_bytes >= DATA_BYTES_PER_CALL {
                return Ok(false);
            }
            let template_id = template
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            // the target room as the job named it; a room gone since then gives the room `tpl`
            let (room, rehomed) = match attr(&view, JOB, "targetRoom") {
                Some(r) if system.get(r).is_ok() => (r.to_string(), false),
                _ => (rooms.tpl.clone(), true),
            };
            let requested_at = attr(&view, JOB, "requestedAt").unwrap_or("");
            let date = attr(&view, JOB, "documentDate")
                .map(String::from)
                .unwrap_or_else(|| requested_at.get(..10).unwrap_or("").to_string());
            let title =
                fallback_title(&[attr(&view, JOB, "title"), attr(&template, TEMPLATE, "name")]);
            // an open job waits: its attempts and last error go along, never a final failure
            let mut values = Value::Object(state_values(Some(&Failure {
                attempts: attr_i64(&view, JOB, "attempts").unwrap_or(0),
                error_id: attr(&view, JOB, "errorId").map(String::from),
                final_: false,
            })));
            values["worker"] = json!(attr(&view, JOB, "worker").unwrap_or(WORKER));
            values["requestedAt"] = json!(requested_at);
            values["templateHash"] = json!(attr(&view, JOB, "templateHash").unwrap_or(""));
            if let Some(h) = attr(&view, JOB, "dataHash") {
                values["dataHash"] = json!(h);
            }
            let local = format!("doc-{id}");
            let mut ops = vec![
                json!({ "op": "create", "ref": local, "room": room, "types": {
                    DOCUMENT: { "title": title, "documentDate": date }, RENDERING: values } }),
                json!({ "op": "link", "reference": LINK_RENDERING_TEMPLATE, "from": local, "to": template_id }),
                json!({ "op": "text", "id": local, "textType": TEXT_DATA, "content": data }),
            ];
            if has_text(&view, TEXT_JOB_ERROR)
                && let Ok(e) = system.text(id, TEXT_JOB_ERROR)
            {
                ops.push(error_text_op(&local, &e));
            }
            if let Some(account) = refs(&view, "requestedBy").into_iter().find(|a| readable(a)) {
                ops.push(json!({ "op": "link", "reference": LINK_RENDERING_REQUESTER, "from": local, "to": account }));
            }
            if let Some(r) = &the_run {
                ops.push(
                    json!({ "op": "link", "reference": LINK_RUN_DOCUMENTS, "from": r, "to": local }),
                );
            }
            for s in refs(&view, "subjects").into_iter().filter(|s| readable(s)) {
                ops.push(
                    json!({ "op": "link", "reference": LINK_CONCERNS, "from": local, "to": s }),
                );
            }
            ops.push(delete);
            system.order(&guard(ops))?;
            run.data_bytes += data.len();
            run.report.jobs_converted += 1;
            if rehomed {
                run.report.jobs_rehomed += 1;
                if run.report.rehomed_ids.len() < MAX_FAILED_IDS {
                    run.report.rehomed_ids.push(id.to_string());
                }
            }
        }
        "failed" => {
            system.order(&guard(vec![delete]))?;
            run.report.jobs_dropped_failed += 1;
        }
        _ => {
            system.order(&guard(vec![delete]))?;
            run.report.jobs_dropped_incomplete += 1;
        }
    }
    Ok(true)
}

/// The step `report`: reads at most [`MARKS_PER_REPORT_CALL`] marks in this call and goes on in
/// the next while there are more; the last call reads the stock besides ([`stock`]).
fn report(system: &dyn Host, run: &mut Run, mut cursor: Cursor) -> Result<Option<Cursor>, String> {
    let mut tally = cursor.tally.take().unwrap_or_default();
    let mut read = 0usize;
    loop {
        let mut q = json!({ "limit": MARKS_PER_PAGE });
        if let Some(a) = &cursor.after {
            q["after"] = json!(a);
        }
        let page = system.query(UPGRADE_FAILURE, &q)?;
        let marks = items(&page);
        for m in &marks {
            // a query names ids only: read the mark
            let view = match part(m, UPGRADE_FAILURE) {
                Some(_) => m.clone(),
                None => match m.get("id").and_then(Value::as_str) {
                    Some(id) => system.get(id)?,
                    None => continue,
                },
            };
            if let Some(o) = attr(&view, UPGRADE_FAILURE, "objectId") {
                tally.failed += 1;
                if tally.ids.len() < MAX_FAILED_IDS && !tally.ids.iter().any(|i| i == o) {
                    tally.ids.push(o.to_string());
                }
                if attr(&view, UPGRADE_FAILURE, "step") == Some(Step::Jobs.name()) {
                    tally.jobs += 1;
                }
            }
            if let Some(id) = m.get("id").and_then(Value::as_str) {
                cursor.after = Some(id.to_string());
            }
        }
        read += marks.len();
        match page.get("next").and_then(Value::as_str) {
            None => {
                run.stock = Some(stock(system, tally.jobs)?);
                run.tally = Some(tally);
                return Ok(None);
            }
            Some(n) => {
                cursor.after = Some(n.to_string());
                if read >= MARKS_PER_REPORT_CALL {
                    cursor.tally = Some(tally);
                    return Ok(Some(cursor));
                }
            }
        }
    }
}

/// Reads up to `max` objects of `type_`, page by page; the second value says whether there are
/// more.
fn read_all(system: &dyn Host, type_: &str, max: usize) -> Result<(Vec<String>, bool), String> {
    let mut out = vec![];
    let mut after: Option<String> = None;
    loop {
        let mut q = json!({ "where": "", "limit": MARKS_PER_PAGE });
        if let Some(a) = &after {
            q["after"] = json!(a);
        }
        let page = system.query(type_, &q)?;
        for o in items(&page) {
            if let Some(id) = o.get("id").and_then(Value::as_str) {
                if out.len() == max {
                    return Ok((out, true));
                }
                out.push(id.to_string());
            }
        }
        match page
            .get("next")
            .and_then(Value::as_str)
            .filter(|n| !n.is_empty())
        {
            Some(n) => after = Some(n.to_string()),
            None => return Ok((out, false)),
        }
    }
}

/// What is left of the stock, read only: the jobs (whether the type `tpl:Job` can go) and the
/// rooms where documents wait for their rendering (where the tenant assigns `tpl:issuer`).
fn stock(system: &dyn Host, jobs_marked: u64) -> Result<Value, String> {
    let (jobs, jobs_more) = read_all(system, JOB, REPORT_READ)?;
    let mut frozen_jobs = 0u64;
    for id in &jobs {
        if frozen(&system.get(id)?) {
            frozen_jobs += 1;
        }
    }
    let mut j = json!({ "left": jobs.len(), "frozen": frozen_jobs, "marked": jobs_marked });
    if jobs_more {
        j["more"] = json!(true);
    }
    let free = jobs.is_empty() && frozen_jobs == 0 && jobs_marked == 0;
    let (docs, mut more) = read_all(system, RENDERING, REPORT_READ)?;
    // room -> (open, failed), in the order the rooms are first met
    let mut counts: Vec<(String, u64, u64)> = vec![];
    for id in &docs {
        let view = system.get(id)?;
        let Some(room) = rooms(&view).into_iter().next() else {
            continue;
        };
        let failed = failed_for_good(&view);
        let full = counts.len() == REPORT_ROOMS;
        match counts.iter_mut().find(|(r, _, _)| *r == room) {
            Some(c) if failed => c.2 += 1,
            Some(c) => c.1 += 1,
            None if full => more = true,
            None => counts.push((room, u64::from(!failed), u64::from(failed))),
        }
    }
    let mut r = json!({ "rooms": counts.iter().map(|(room, open, failed)| json!({ "room": room, "open": open, "failed": failed })).collect::<Vec<_>>() });
    if more {
        r["more"] = json!(true);
    }
    Ok(json!({ "jobs": j, "jobType": if free { "free" } else { "held" }, "renderingRooms": r }))
}
