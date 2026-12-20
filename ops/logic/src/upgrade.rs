//! `upgradeStock {next?, limit?, retryFailed?}`: brings the stock of versions before 0.2.0 over, one
//! budgeted part per call, as the module's carrier `system`.
//!
//! Up to 0.1.9 jobs and runs lay in the room `tpl`, and conditions on the profile `tpl:user` let
//! each account read its own. From 0.2.0 on they lie in the request room of their requester under
//! `tpl/requests`. The steps, in this order:
//!
//! 1. `clearFailures` (only in a run with `retryFailed`): deletes the failure marks.
//! 2. `jobs`: every `tpl:Job` lying in the room `tpl` moves into the request room of the account in
//!    `requestedBy` (place there, remove from `tpl`); the room is found or created.
//! 3. `runs`: the same for every `tpl:Run`.
//! 4. `report`: counts the failure marks; only reads, in a call of its own.
//!
//! Steps 2 and 3 find their work by listing what still lies in the room `tpl` (`room-children`):
//! an object leaves that list when it moves, so a run from the beginning over a stock brought over
//! writes nothing. An object without a readable account stays in `tpl` and is counted as an
//! orphan. Placing and removing are free on frozen objects, so a frozen job moves like any other
//! and is counted in `frozen`. Nobody gets an assignment here: an account gets `tpl:requester` at
//! its request room with its next `request` or `startRun`.
//!
//! A failing write aborts the whole order of the call (the kernel has no savepoints), so the call
//! answers `tpl.upgrade_object_failed` with a `next` that starts where the call began and names
//! the object in `skip`. The call with that `next` passes the object over and writes a mark
//! (`tpl:UpgradeFailure` in the room `tpl`); every later call passes a marked object over, until
//! a run with `retryFailed` deletes the marks and tries again. Errors that say nothing about the
//! one object (`order.retry`, `module.…`, `rights.denied`, `placement.denied`, `room.…`,
//! `grant.…`) are passed on unchanged and never lead to a mark; the caller repeats the call once
//! the cause is gone. A run whose objects fail [`SYSTEMIC_AFTER`] times with the same error id
//! (other than `lock.held`, which concerns one object) stops with `tpl.upgrade_systemic`.
//!
//! Each call handles at most `limit` objects (default [`DEFAULT_LIMIT`]), finds request rooms for
//! at most [`ROOMS_PER_CALL`] accounts and starts no further object after [`DEADLINE_MS`].

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value, json};

use crate::rooms::{ModuleRooms, module_rooms, request_room};
use crate::view::{part, refs};
use crate::{Host, JOB, RUN, SETTINGS, UPGRADE_FAILURE, bad_param, error};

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
/// Objects listed in `failedIds` and `unmarkedIds`.
pub const MAX_FAILED_IDS: usize = 50;
/// Failure marks per query.
const MARKS_PER_PAGE: u32 = 200;

/// The steps, in the order they run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    ClearFailures,
    Jobs,
    Runs,
    Report,
}

impl Step {
    pub const ALL: [Step; 4] = [Step::ClearFailures, Step::Jobs, Step::Runs, Step::Report];

    pub fn name(self) -> &'static str {
        match self {
            Step::ClearFailures => "clearFailures",
            Step::Jobs => "jobs",
            Step::Runs => "runs",
            Step::Report => "report",
        }
    }

    pub fn from_name(name: &str) -> Option<Step> {
        Step::ALL.into_iter().find(|s| s.name() == name)
    }

    fn next(self) -> Option<Step> {
        let i = Step::ALL.iter().position(|s| *s == self)?;
        Step::ALL.get(i + 1).copied()
    }

    /// The type a moving step looks for in the room `tpl`.
    fn type_(self) -> Option<&'static str> {
        match self {
            Step::Jobs => Some(JOB),
            Step::Runs => Some(RUN),
            _ => None,
        }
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
}

/// Where a call goes on: the step, the position in it (the cursor of `room-children` in the
/// moving steps, the last mark read in `clearFailures` and `report`), the objects to pass over and,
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

    /// `next` of the answer: `{"step", "after", "skip"?: [{"step", "id", "cause"?, "unmarked"?}],
    /// "failed"?, "failedIds"?}`.
    pub fn to_state(&self) -> Value {
        let mut v = json!({ "step": self.step.name(), "after": self.after });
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
                "step" | "after" | "skip" | "failed" | "failedIds" | "causes" | "seen"
            )
        }) {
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
        let tally = match (state.get("failed"), state.get("failedIds")) {
            (None, None) => None,
            (Some(n), Some(Value::Array(ids)))
                if step == Step::Report && ids.len() <= MAX_FAILED_IDS =>
            {
                Some(Tally {
                    failed: n.as_u64()?,
                    ids: ids
                        .iter()
                        .map(|i| i.as_str().map(String::from))
                        .collect::<Option<Vec<_>>>()?,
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

/// What one moving step did in a call.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Moved {
    /// Moved into a request room.
    pub moved: u64,
    /// Without a readable account: left in `tpl`.
    pub orphans: u64,
    /// Of those moved, the frozen ones.
    pub frozen: u64,
}

impl Moved {
    fn to_json(&self) -> Value {
        json!({ "moved": self.moved, "orphans": self.orphans, "frozen": self.frozen })
    }
}

/// The counters of one call.
#[derive(Debug, Default)]
pub struct Report {
    pub jobs: Moved,
    pub runs: Moved,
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

    fn step(&mut self, step: Step) -> &mut Moved {
        match step {
            Step::Runs => &mut self.runs,
            _ => &mut self.jobs,
        }
    }

    pub fn to_json(&self) -> Value {
        let mut v = json!({
            "jobs": self.jobs.to_json(),
            "runs": self.runs.to_json(),
            "failed": self.failed,
            "failures": { "marked": self.failures_marked, "cleared": self.failures_cleared, "unmarked": self.failures_unmarked },
        });
        if !self.failed_ids.is_empty() {
            v["failedIds"] = json!(self.failed_ids);
        }
        if !self.unmarked_ids.is_empty() {
            v["unmarkedIds"] = json!(self.unmarked_ids);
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
    /// Objects this call may handle.
    limit: usize,
    /// The host's clock when the call began, in milliseconds.
    began: u64,
}

pub fn upgrade_stock(
    caller: &dyn Host,
    system: &dyn Host,
    params: &Value,
) -> Result<Value, String> {
    let rooms = module_rooms(system)?;
    // a module administrator: whoever may keep the module's settings in the room `tpl`
    if !caller.may(&rooms.tpl, &format!("create@{SETTINGS}"))? {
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
                    "give the number of jobs and runs one call may handle (default 50), or leave it out",
                ));
            }
        },
    };
    let cursor = match params.get("next") {
        None | Some(Value::Null) if retry_failed => Cursor::start(Step::ClearFailures),
        None | Some(Value::Null) => Cursor::start(Step::Jobs),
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
        "moving one object failed; nothing of this call was written",
        json!({ "id": id, "step": step.name(), "cause": cause, "next": retry.to_state(),
            "hint": "call upgradeStock again with this next: it passes the object over, marks it as failed and goes on; a run with retryFailed tries it again" }),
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
    system
        .order(&json!([{ "op": "create", "room": tpl, "types": { UPGRADE_FAILURE: values } }]))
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
    // objects of the moving steps handled in this call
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
                    None => cursor = cursor.advance(Step::Jobs),
                }
            }
            Step::Jobs | Step::Runs => {
                if used >= run.limit || pages >= PAGES_PER_CALL {
                    return Ok(Some(cursor));
                }
                let type_ = cursor.step.type_().unwrap_or(JOB);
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
                    .filter(|o| types_of(o).iter().any(|t| t == type_))
                    .filter_map(|o| o.get("id").and_then(Value::as_str).map(String::from))
                    .filter(|id| !cursor.seen.contains(id))
                    .collect();
                let marked: BTreeSet<String> = marked_among(system, &ids)?
                    .into_iter()
                    .filter(|i| !run.cleared.contains(i))
                    .collect();
                for id in &ids {
                    let step = cursor.step;
                    // out of time: stop before the next object, this page is read again
                    if handled > 0 && system.clock_ms().saturating_sub(run.began) >= DEADLINE_MS {
                        return Ok(Some(cursor));
                    }
                    let is_marked = marked.contains(id) || run.marked.contains(id);
                    if let Some(k) = cursor.take_skip(id) {
                        pass_failed(system, &rooms.tpl, run, &start, step, &k, is_marked)?;
                    } else if is_marked {
                        run.report.fail(id);
                    } else {
                        match handle(system, rooms, run, step, id) {
                            Ok(true) => {}
                            // the call has found as many request rooms as it may
                            Ok(false) => return Ok(Some(cursor)),
                            Err(e) if systemic(&e) => return Err(e),
                            Err(e) => return Err(object_failed(&start, step, id, e)),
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
                    None => match cursor.step.next() {
                        // the report reads in a call of its own, after a call that handled objects
                        Some(Step::Report) if used > 0 => {
                            return Ok(Some(cursor.advance(Step::Report)));
                        }
                        Some(s) => {
                            cursor = cursor.advance(s);
                        }
                        None => return Ok(None),
                    },
                }
            }
        }
    }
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

/// One job or run: into the request room of its requester.
/// `Ok(false)`: not handled, because the call found request rooms for as many accounts as it
/// may.
fn handle(
    system: &dyn Host,
    rooms: &ModuleRooms,
    run: &mut Run,
    step: Step,
    id: &str,
) -> Result<bool, String> {
    let view = match system.get(id) {
        Ok(v) => v,
        // gone since the listing: nothing to do
        Err(e) if crate::error_id(&e).as_deref() == Some("object.not_found") => return Ok(true),
        Err(e) => return Err(e),
    };
    let Some(account) = refs(&view, "requestedBy").into_iter().next() else {
        run.report.step(step).orphans += 1;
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
    let counts = run.report.step(step);
    counts.moved += 1;
    if view.get("frozen").and_then(Value::as_bool) == Some(true) {
        counts.frozen += 1;
    }
    Ok(true)
}

/// The step `report`: reads at most [`MARKS_PER_REPORT_CALL`] marks in this call and goes on in
/// the next while there are more.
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
            if let Some(o) = object_id_of(m, system)? {
                tally.failed += 1;
                if tally.ids.len() < MAX_FAILED_IDS && !tally.ids.contains(&o) {
                    tally.ids.push(o);
                }
            }
            if let Some(id) = m.get("id").and_then(Value::as_str) {
                cursor.after = Some(id.to_string());
            }
        }
        read += marks.len();
        match page.get("next").and_then(Value::as_str) {
            None => {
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
