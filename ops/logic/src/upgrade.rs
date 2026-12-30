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
//!    Before a job is taken apart, `blockers` is asked: a job a live reference of someone else
//!    holds, or one the kernel's trial refuses for a reason of its own (`lock.held`,
//!    `blockers.unavailable`, …), is passed over and marked in the same call. A job whose order
//!    fails all the same is marked by the next call.
//!    Wherever a step deletes, it asks `blockers` first and leaves what is held standing, named in
//!    `held` of the answer (see `crate::blocked`). A
//!    frozen job goes like any other: the kernel deletes a frozen object as a whole since
//!    0.13.0-alpha.2.
//! 5. `requestRooms`: a request room under `tpl/requests` that holds nothing but assignments (no
//!    run, no job, no room) is emptied and deleted in one order: first its assignments, then the
//!    room. `startRun` makes it again when its account starts a run. A room whose deletion fails
//!    for a reason of its own is passed over by the next call (`skip`) and kept, without a mark.
//! 6. `marks`: marks of 0.2 get the task of the role `tpl:admin`.
//! 7. `activeAssignments`: the assignments of the room `tpl/active`, before the series leave it
//!    (a holder of `tpl:user` there reads the series at `tpl/active` from `tpl` as well, so
//!    nobody is without them in between), in the order of their ids (those of `tpl:user` with
//!    the mask `read` last): a `tpl:user` gets the same assignment at `tpl` (same holder, same
//!    mask; created and linked in the order that ends the old one, nothing created when the
//!    holder has one there already that a person, an administrator or this module made), an
//!    assignment of another module's profile ends where the kernel lets the carrier end it (it
//!    holds every right of the profile there), one of another profile of this module
//!    (`tpl:author`, …) stays where it is. Not tried, and reported under `refused`: the copy of
//!    an invited agent (`delegated`), one without a profile (`profile`), one a rule made
//!    (`rule`), one with the profile's rooms (`profileRooms`), a `tpl:user` without a single
//!    readable holder (`holder`). Only moves and ends count against `limit`; `after` keeps the
//!    last assignment read. A room below `tpl` named `active` that the kernel did not make is
//!    the tenant's: never touched, named in `unconfirmed`.
//! 8. `templates`: every template of 0.4 becomes a series with edition 1, together with the
//!    documents waiting for it, in one transaction of its own (begun, its requests over one or
//!    more calls, ended; see `tpl:UpgradeState`): the edition with the template's technique, texts
//!    and file (by a content ticket), `legacyHash` (the template hash of 0.4), the assets moved
//!    over to it; an active template's edition is numbered, frozen and in force, a retired one is
//!    retired as well, a draft stays a draft; edition 1 lies in every room of its template but
//!    `tpl/active`. A refused end marks the series in the same call. A series with more waiting
//!    documents than [`TX_DOCUMENTS`] takes only the template into its transaction; its
//!    documents follow in the step `documents`. With `dryRun` every end is a dry run.
//! 9. `documents`: documents left waiting for their rendering with fields of 0.4 (those of a
//!    large series) name their edition
//!    (template hash equal to `legacyHash` of a published edition) or get `rejectedWith`
//!    (`tpl.template_changed`, `tpl.no_current` for a template that was a draft, the error of a
//!    rendering failed in 0.4); made documents that are not frozen name their edition.
//! 10. `openRuns`: every run of 0.4 without a report gets `tpl:RunReport` (`created`, or
//!     `closed` for a run that was not through) and names edition 1 of its series.
//! 11. `activeRoom`: the same as `activeAssignments` over what is left in `tpl/active` (after
//!     a run that went through `activeAssignments`, only what stays; all of it for a run that
//!     goes on with a `next` of a version without that step), then the room is deleted when it
//!     holds nothing; else it stays and is reported. With `dryRun` the last call counts what
//!     would happen (`wouldMove`, `wouldEnd`, …; upper bounds).
//! 12. `report`: only reads, in sections over as many calls as it needs (failure marks, jobs,
//!     waiting documents, series, made documents, runs), without an upper limit. Its last call
//!     tells the jobs left (`jobType`: `"free"` or `"held"`), the rooms where documents wait for
//!     their rendering (`renderingRooms`), and how far the stock is brought over (`templates`,
//!     `documents`, `runs`, `activeRoom` with the assignments left there, `stock`).
//!
//! `next` carries the version of its form (`"v": 4`); a `next` of an earlier version is refused.
//!
//! A run from the beginning over a stock brought over writes nothing.
//!
//! A failing write aborts the whole order of the call (the kernel has no savepoints), so the call
//! answers `tpl.upgrade_object_failed` with a `next` that starts where the call began and names
//! the object in `skip`. The call with that `next` passes the object over and writes a mark
//! (`tpl:UpgradeFailure` with a `tasks:Task` for the role `tpl:admin`, in the room `tpl`); every
//! later call passes a marked object over, until a run with `retryFailed` deletes the marks and
//! tries again. Errors that say nothing about the one object (`order.retry`, `tenant.busy`,
//! `module.…`, `rights.denied`, `placement.…`, `room.…`, `grant.…`, `config.…`) are passed on
//! unchanged and never lead to a mark; the caller repeats the call once the cause is gone. In
//! the steps over `tpl/active` the kernel's refusals of one assignment (`grant.…`, `seat.…`, and
//! `rights.denied` with the reason `delegated`) concern that assignment: it is passed over and
//! marked, the call with that `next` stops after it, and the room stays. A lock held for the
//! moment there (`lock.held`, `value.reserved`) passes the assignment over without a mark; the
//! next run tries it again. A run whose objects
//! fail [`SYSTEMIC_AFTER`] times with the same error id (other than `lock.held`, which concerns one
//! object, and the refusals of assignments) stops with `tpl.upgrade_systemic`.
//!
//! Each call handles at most `limit` objects (default [`DEFAULT_LIMIT`]), finds request rooms for
//! at most [`ROOMS_PER_CALL`] accounts, starts no further object after [`DEADLINE_MS`] and no
//! further open job once [`DATA_BYTES_PER_CALL`] of data were copied.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value, json};

use crate::legacy::{
    self, END_RUN_DOCUMENTS, Failure, LINK_ASSET_TEMPLATE, LINK_RUN_DOCUMENTS, error_text_op,
    failed_for_good, job_rendering_values,
};
use crate::parts::{delete_ops, task_values};
use crate::request::{data_operations, fallback_title};
use crate::rooms::{ModuleRooms, module_rooms, request_room};
use crate::series::converted;
use crate::view::{
    attr, attr_i64, carries, frozen, has_content, has_text, part, refs, rooms, version,
};
use crate::{
    ASSET, CONFIG, DOCUMENT, EDITION, GENERATED, Host, JOB, LINK_ASSET_EDITION, LINK_CONCERNS,
    LINK_EDITION_TEMPLATE, LINK_GENERATED_EDITION, LINK_RENDERING_EDITION,
    LINK_RENDERING_REQUESTER, LINK_RENDERING_TEMPLATE, LINK_RUN_EDITION, LINK_TEMPLATE_CURRENT,
    RENDERING, RENDERING_FAILURE, RETIRED, ROLE_ADMIN, RUN, RUN_PENDING, RUN_REPORT, SETTINGS,
    TASK, TEMPLATE, TEXT_DATA, TEXT_DESCRIPTION, TEXT_JOB_DATA, TEXT_JOB_ERROR, TEXT_REJECTED,
    TEXT_SAMPLE, UPGRADE_FAILURE, UPGRADE_STATE, UPGRADE_TICKET, WORKER, bad_param, error,
};

/// The path of the room for active templates of 0.4.
pub const ACTIVE_ROOM: &str = "tpl/active";
/// The text of a waiting document whose template changed after it was requested.
pub const TEXT_CHANGED: &str = "the template was changed after the document was requested; retry it with the edition in force, or discard it";
/// The text of a waiting document whose template was a draft when the stock was brought over.
pub const TEXT_WAS_DRAFT: &str = "the template was a draft when the module was updated: publish it, then retry the document with the edition in force, or ask for it again";
/// Characters of an error text of 0.4 kept in `rejectedDetail`.
pub const OLD_ERROR_CHARS: usize = 800;
/// Runs named in `runs.ids`, templates in `templates.duplicatePurpose`.
pub const REPORT_IDS: usize = 50;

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
/// Data of open jobs copied in one call, after which no further open job is started.
pub const DATA_BYTES_PER_CALL: usize = 8 << 20;
/// Settings objects of earlier versions read in the step `config`.
const SETTINGS_READ: usize = 10;
/// Objects listed in `failedIds`, `unmarkedIds` and `rehomedIds`.
pub const MAX_FAILED_IDS: usize = 50;
/// Failure marks per query.
const MARKS_PER_PAGE: u32 = 200;
/// Failure marks `retryFailed` deletes in one call: each is read and goes with its task (some ten
/// operations each), in one order; the rest follows in the next call.
const MARKS_CLEARED_PER_CALL: usize = 25;
/// Rooms `renderingRooms` names at most.
pub const REPORT_ROOMS: usize = 50;
/// The form of `next`; a `next` without it, or of another form, is refused.
const CURSOR_VERSION: u64 = 4;
/// Waiting documents of a series that go into its transaction; with more, they go over in the
/// step `documents`, outside it.
pub const TX_DOCUMENTS: usize = 2000;
/// Waiting documents per request of the transaction of a series.
pub const TX_PAGE: u32 = 100;
/// Calls in a row without progress at a held lock, after which the series is marked.
pub const TX_STALLS: u64 = 3;
/// Transactions of a series lost (expired, broken), after which it is marked.
pub const TX_RESTARTS: u64 = 3;
/// Entries of `wouldFail` a dry run names.
pub const WOULD_FAIL_IDS: usize = 50;
/// Objects of one request room read to see whether it is empty.
const ROOM_PAGE: u32 = 500;
const ASSIGNMENT: &str = "base:Assignment";
const ROOM: &str = "base:Room";

/// The steps, in the order they run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    ClearFailures,
    Config,
    Runs,
    Jobs,
    RequestRooms,
    Marks,
    ActiveAssignments,
    Templates,
    Documents,
    OpenRuns,
    ActiveRoom,
    Report,
}

impl Step {
    pub const ALL: [Step; 12] = [
        Step::ClearFailures,
        Step::Config,
        Step::Runs,
        Step::Jobs,
        Step::RequestRooms,
        Step::Marks,
        Step::ActiveAssignments,
        Step::Templates,
        Step::Documents,
        Step::OpenRuns,
        Step::ActiveRoom,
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
            Step::ActiveAssignments => "activeAssignments",
            Step::Templates => "templates",
            Step::Documents => "documents",
            Step::OpenRuns => "openRuns",
            Step::ActiveRoom => "activeRoom",
            Step::Report => "report",
        }
    }

    /// The steps over the assignments of `tpl/active`.
    fn active(self) -> bool {
        matches!(self, Step::ActiveAssignments | Step::ActiveRoom)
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
    /// Marks of the steps `templates` and `documents`.
    pub series: u64,
}

/// The transaction of the series the step `templates` brings over: its id, the edition made in
/// its first request, the hash and form of that edition, the count of objects noted after the
/// last request, the requests applied (`part`), the position in the series' waiting documents,
/// calls without progress, transactions lost, whether its documents stay outside (`large`), and
/// the documents it rejected (to report once it ended).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TxState {
    pub id: String,
    pub template: String,
    pub edition: String,
    pub hash: String,
    pub published: bool,
    pub objects: u64,
    pub part: u64,
    pub offset: u64,
    pub stalls: u64,
    pub restarts: u64,
    pub large: bool,
    pub rejected: Vec<String>,
}

impl TxState {
    fn to_json(&self) -> Value {
        json!({ "id": self.id, "template": self.template, "edition": self.edition,
            "hash": self.hash, "published": self.published, "txObjects": self.objects,
            "part": self.part, "offset": self.offset, "stalls": self.stalls,
            "restarts": self.restarts, "large": self.large, "rejected": self.rejected })
    }

    fn from_json(v: &Value) -> Option<TxState> {
        let s = |k: &str| v.get(k)?.as_str().map(String::from);
        let n = |k: &str| v.get(k)?.as_u64();
        let rejected = v
            .get("rejected")?
            .as_array()
            .filter(|a| a.len() <= MAX_FAILED_IDS)?
            .iter()
            .map(|i| i.as_str().map(String::from))
            .collect::<Option<Vec<_>>>()?;
        Some(TxState {
            id: s("id")?,
            template: s("template")?,
            edition: s("edition")?,
            hash: s("hash")?,
            published: v.get("published")?.as_bool()?,
            objects: n("txObjects")?,
            part: n("part")?,
            offset: n("offset")?,
            stalls: n("stalls")?,
            restarts: n("restarts")?,
            large: v.get("large")?.as_bool()?,
            rejected,
        })
    }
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
    /// The open transaction of the series being brought over, in the step `templates`.
    pub tx: Option<TxState>,
    /// A dry run: only the step `templates`, every transaction ended with `dry_run` and rolled
    /// back; nothing written.
    pub dry: bool,
    /// What a dry run found so far: the first [`WOULD_FAIL_IDS`] series that would fail, and
    /// their count.
    pub would_fail: Vec<Value>,
    pub would_count: u64,
    /// What the step `report` counted so far, and its section ([`new_count`]).
    pub count: Option<Value>,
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
            tx: None,
            dry: false,
            would_fail: vec![],
            would_count: 0,
            count: None,
        }
    }

    /// `next` of the answer: `{"v": 4, "step", "after", "skip"?: [{"step", "id", "cause"?,
    /// "unmarked"?}], "failed"?, "failedIds"?, "jobsMarked"?, "causes"?, "seen"?, "tx"?,
    /// "dryRun"?, "wouldFail"?, "wouldCount"?}`.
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
            v["seriesMarked"] = json!(t.series);
        }
        if !self.causes.is_empty() {
            v["causes"] = json!(self.causes);
        }
        if !self.seen.is_empty() {
            v["seen"] = json!(self.seen);
        }
        if let Some(t) = &self.tx {
            v["tx"] = t.to_json();
        }
        if let Some(c) = &self.count {
            v["count"] = c.clone();
        }
        if self.dry {
            v["dryRun"] = json!(true);
            v["wouldFail"] = json!(self.would_fail);
            v["wouldCount"] = json!(self.would_count);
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
                    | "seriesMarked"
                    | "causes"
                    | "seen"
                    | "tx"
                    | "dryRun"
                    | "wouldFail"
                    | "wouldCount"
                    | "count"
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
            state.get("seriesMarked"),
        ) {
            (None, None, None, None) => None,
            (Some(n), Some(Value::Array(ids)), Some(j), Some(sm))
                if step == Step::Report && ids.len() <= MAX_FAILED_IDS =>
            {
                Some(Tally {
                    failed: n.as_u64()?,
                    ids: ids
                        .iter()
                        .map(|i| i.as_str().map(String::from))
                        .collect::<Option<Vec<_>>>()?,
                    jobs: j.as_u64()?,
                    series: sm.as_u64()?,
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
        let tx = match state.get("tx") {
            None | Some(Value::Null) => None,
            Some(t) if step == Step::Templates => Some(TxState::from_json(t)?),
            Some(_) => return None,
        };
        let dry = match state.get("dryRun") {
            None | Some(Value::Null) => false,
            Some(d) => d.as_bool()?,
        };
        let would_fail = match state.get("wouldFail") {
            None | Some(Value::Null) => vec![],
            Some(Value::Array(a)) if a.len() <= WOULD_FAIL_IDS => a.clone(),
            _ => return None,
        };
        let would_count = match state.get("wouldCount") {
            None | Some(Value::Null) => 0,
            Some(n) => n.as_u64()?,
        };
        let count = match state.get("count") {
            None | Some(Value::Null) => None,
            Some(c @ Value::Object(o))
                if step == Step::Report
                    && o.get("section").and_then(Value::as_str).is_some_and(|s| {
                        s == "done" || REPORT_SECTIONS.iter().any(|(n, _)| *n == s)
                    })
                    && new_count().as_object().is_some_and(|n| {
                        n.iter().all(|(k, v)| {
                            o.get(k).is_some_and(|x| {
                                std::mem::discriminant(x) == std::mem::discriminant(v)
                            })
                        })
                    }) =>
            {
                Some(c.clone())
            }
            Some(_) => return None,
        };
        Some(Cursor {
            step,
            after,
            skip,
            tally,
            causes,
            seen,
            count,
            tx,
            dry,
            would_fail,
            would_count,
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
        c.dry = self.dry;
        c.would_fail = self.would_fail.clone();
        c.would_count = self.would_count;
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
    /// Templates of 0.4 that became series with edition 1.
    pub templates_converted: u64,
    /// Documents brought over by the step `documents`.
    pub documents_linked: u64,
    pub documents_rejected: u64,
    pub documents_kept: u64,
    pub documents_frozen: u64,
    /// Runs of 0.4 that got their report; those that were not through.
    pub runs_reported: u64,
    pub runs_closed: u64,
    pub runs_closed_ids: Vec<String>,
    /// The room `tpl/active`: deleted, kept with what holds it, or `open` in a call that stops
    /// within the step; with the counters of the assignments (`ActiveTally`).
    pub active_room: Option<Value>,
    /// Objects of the module a step would have deleted but left standing, because live
    /// references point at them or the kernel's trial refused (`blockers`): how many, and the
    /// first [`MAX_FAILED_IDS`] as `{step, id, errorId, references?, hidden?}`.
    pub held: u64,
    pub held_items: Vec<Value>,
    /// The `(step, id)` already counted in `held`: an object is counted once per call.
    pub held_seen: BTreeSet<(String, String)>,
}

impl Report {
    /// Notes the objects a step left standing (`blockers`).
    fn hold(&mut self, step: Step, held: &[crate::blocked::Held]) {
        for h in held {
            if !self
                .held_seen
                .insert((step.name().to_string(), h.id.clone()))
            {
                continue;
            }
            self.held += 1;
            if self.held_items.len() < MAX_FAILED_IDS {
                let mut v = h.report();
                v["step"] = json!(step.name());
                self.held_items.push(v);
            }
        }
    }

    fn fail(&mut self, id: &str) {
        self.failed += 1;
        if self.failed_ids.len() < MAX_FAILED_IDS && !self.failed_ids.iter().any(|i| i == id) {
            self.failed_ids.push(id.to_string());
        }
    }

    pub fn to_json(&self) -> Value {
        let mut v = json!({
            "config": { "merged": self.config_merged, "removed": self.config_removed },
            "runs": { "moved": self.runs_moved, "orphans": self.runs_orphans,
                "reported": self.runs_reported, "closed": self.runs_closed,
                "ids": self.runs_closed_ids },
            "jobs": { "converted": self.jobs_converted, "finished": self.jobs_finished,
                "dropped": { "failed": self.jobs_dropped_failed, "incomplete": self.jobs_dropped_incomplete },
                "rehomed": self.jobs_rehomed },
            "requestRooms": { "removed": self.request_rooms_removed, "kept": self.request_rooms_kept },
            "marks": { "tasked": self.marks_tasked },
            "templates": { "converted": self.templates_converted },
            "documents": { "linked": self.documents_linked, "rejected": self.documents_rejected,
                "kept": self.documents_kept, "frozen": self.documents_frozen },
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
        if let Some(a) = &self.active_room {
            v["activeRoom"] = a.clone();
        }
        if self.held > 0 {
            v["held"] = json!({ "count": self.held, "items": self.held_items });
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
    /// The time of the call, for the values written.
    now: String,
    /// What `tpl:UpgradeState` should hold at the end of the call (`tx`, `template`; empty
    /// strings clear it); `None` leaves it as it is.
    state_write: Option<(String, String)>,
    /// The transaction `tpl:UpgradeState` named when the call read it, and the object's id.
    state: Option<(String, Option<String>)>,
    /// Whether the call rolled back the orphans already.
    orphans_done: bool,
    /// Series whose waiting documents stay outside their transaction (too many).
    large_series: Vec<String>,
    /// A held lock the step `templates` waits for: `{id, errorId}`.
    waiting: Option<Value>,
    /// The call is a dry run: its state is the second `tpl:UpgradeState`.
    dry: bool,
    /// The transaction the state of the other kind names (of a dry run, or of one that writes).
    rival: Option<String>,
    /// The transaction the step `templates` opened last in this call: rolled back when the call
    /// fails after it.
    open_tx: Option<String>,
    /// What a dry run found, when it ended in this call.
    would_fail: Vec<Value>,
    would_count: u64,
    /// What the step `activeRoom` did in this call.
    active: ActiveTally,
    /// The `tpl:user` assignments at `tpl` that cover a holder, by (holder, mask), with their id
    /// (`None` for one created in this call), once a step over `tpl/active` read them.
    tpl_users: Option<Covering>,
}

pub fn upgrade_stock(
    caller: &dyn Host,
    system: &dyn Host,
    params: &Value,
    now: &str,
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
    let dry_run = match params.get("dryRun") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(_) => {
            return Err(bad_param(
                "dryRun",
                "not a boolean",
                "give true to try the series in transactions that are rolled back, or leave it out",
            ));
        }
    };
    if dry_run && retry_failed {
        return Err(bad_param(
            "dryRun",
            "dryRun writes nothing and cannot go with retryFailed",
            "leave out one of them",
        ));
    }
    let cursor = match params.get("next") {
        None | Some(Value::Null) if dry_run => {
            let mut c = Cursor::start(Step::Templates);
            c.dry = true;
            c
        }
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
        dry: cursor.dry,
        began: system.clock_ms(),
        now: now.to_string(),
        ..Run::default()
    };
    if cursor.dry && cursor.step != Step::Templates {
        return Err(bad_param(
            "next",
            "not a position of this operation",
            "pass next of the previous answer unchanged, or leave it out to start from the beginning",
        ));
    }
    if dry_run && !cursor.dry {
        return Err(bad_param(
            "dryRun",
            "next is the position of a run that writes",
            "leave out dryRun to go on with this next, or leave out next to start a dry run",
        ));
    }
    let dry = cursor.dry;
    let next = section(system, &rooms, &mut run, cursor)?;
    // the state at the server, as the last step of the call
    // a dry run notes its transaction as well, so that nothing takes it for an orphan
    if let Some((tx, template)) = run.state_write.take()
        && let Err(e) = write_state(system, &rooms, &run, &tx, &template)
    {
        // a transaction nothing names would hold its template for a minute: it goes now, and
        // the next call begins the series again
        if !tx.is_empty() {
            let _ = crate::tx::roll_back(system, &tx);
        }
        return Err(e);
    }
    let mut out = run.report.to_json();
    if !run.large_series.is_empty() {
        out["largeSeries"] = json!(run.large_series);
    }
    if let Some(w) = run.waiting.take() {
        out["waiting"] = w;
    }
    if dry {
        let c = next.as_ref();
        out["dryRun"] = json!(true);
        out["wouldFail"] =
            json!(c.map_or_else(|| run.would_fail.clone(), |c| c.would_fail.clone()));
        out["count"] = json!(c.map_or(run.would_count, |c| c.would_count));
    }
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
                out["stock"] = stock["stock"].clone();
                for (k, v) in stock["templates"].as_object().into_iter().flatten() {
                    out["templates"][k] = v.clone();
                }
                for (k, v) in stock["documentsLeft"].as_object().into_iter().flatten() {
                    out["documents"][k] = v.clone();
                }
                // the totals of the tenant, in place of those of this call
                out["runs"]["closed"] = stock["runsClosed"]["closed"].clone();
                out["runs"]["ids"] = stock["runsClosed"]["ids"].clone();
                // what is left in `tpl/active` at the end of the run, besides the counters of
                // this call
                match out.get_mut("activeRoom").and_then(Value::as_object_mut) {
                    None => out["activeRoom"] = stock["activeRoom"].clone(),
                    Some(a) => {
                        for (k, v) in stock["activeRoom"].as_object().into_iter().flatten() {
                            a.entry(k.clone()).or_insert_with(|| v.clone());
                        }
                    }
                }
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
/// An object the carrier cannot read answers `object.not_found` (the kernel reads first), as one
/// that is gone: a matter of that object.
fn systemic(e: &str) -> bool {
    let Some(id) = crate::error_id(e) else {
        return false;
    };
    id == "order.retry"
        || id == "tenant.busy"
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
    let mut error_id = cause["error_id"].as_str().unwrap_or("").to_string();
    // an assignment whose holder is an agent a person invited: only that person or a tenant
    // administrator ends or moves it (the reason is a parameter, which `cause` leaves out)
    if step.active() && reason_of(&e).as_deref() == Some("delegated") {
        error_id = "delegated".into();
    }
    let mut retry = start.clone();
    // a held lock is a matter of one object (drones lock open jobs), an error of the module a
    // finding at that object, and a refusal of one assignment in the steps over `tpl/active`
    // (its profile, its holder) a matter of that assignment: none of them stops the run
    let count = if error_id == "lock.held" || error_id.starts_with("tpl.") || step.active() {
        0
    } else {
        let c = retry.causes.entry(error_id.clone()).or_insert(0);
        *c += 1;
        *c
    };
    if count >= SYSTEMIC_AFTER {
        return error(
            "tpl.upgrade_systemic",
            "several objects failed with the same error in this run; the run stops, and nothing this call wrote outside a transaction stays (series whose transaction ended in it stay brought over)",
            json!({ "cause": cause, "count": count,
                "hint": "the cause is likely not one object: fix the cause, then run again without next and without retryFailed; marked objects are passed over, the rest is tried. Use retryFailed only to retry the marked objects" }),
        );
    }
    // an assignment a lock holds for the moment, or whose values are reserved for the moment, is
    // passed over without a mark: the next run tries it again
    let unmarked = step.active() && matches!(error_id.as_str(), "lock.held" | "value.reserved");
    if !retry.skip.iter().any(|k| k.step == step && k.id == id) {
        retry.skip.push(Skip {
            step,
            id: id.to_string(),
            cause: error_id,
            unmarked,
        });
    }
    error(
        "tpl.upgrade_object_failed",
        "bringing one object over failed; nothing this call wrote outside a transaction stays (series whose transaction ended in it stay brought over, uncounted)",
        json!({ "id": id, "step": step.name(), "cause": cause, "next": retry.to_state(),
            "hint": "call upgradeStock again with this next: it passes the object over, marks it as failed and goes on; a run with retryFailed tries it again" }),
    )
}

/// Errors the step `requestRooms` passes on unchanged: they concern every room. `room.unknown`
/// is the kernel's refusal at a room the carrier cannot read, here the parent of every request
/// room.
fn rights_missing(e: &str) -> bool {
    crate::error_id(e).is_some_and(|id| {
        id == "rights.denied"
            || id == "room.unknown"
            || id == "order.retry"
            || id.starts_with("module.")
    })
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
    // an object passed over in the same call it was found held in (`blockers`) has no entry yet
    if !retry.skip.iter().any(|k| k.step == step && k.id == id) {
        retry.skip.push(Skip {
            step,
            id: id.to_string(),
            cause: cause["error_id"].as_str().unwrap_or("").to_string(),
            unmarked: true,
        });
    }
    error(
        "tpl.upgrade_mark_failed",
        "writing the failure mark of an object failed; nothing of this call was written",
        json!({ "id": id, "step": step.name(), "cause": cause, "next": retry.to_state(),
            "hint": "call upgradeStock again with this next: it passes the object over without a mark and lists it in unmarkedIds" }),
    )
}

/// The subject of the task of a failure mark: the step and the cause.
fn mark_subject(step: &str, cause: &str) -> String {
    let cause = if cause.is_empty() { "unknown" } else { cause };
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
            &json!([{ "op": "create", "ref": format!("tpl-mark-{id}"), "room": tpl, "types": {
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
    let mut cleared = 0usize;
    loop {
        match cursor.step {
            Step::Report => return report(system, run, cursor),
            Step::ClearFailures => {
                if used >= run.limit || cleared >= MARKS_CLEARED_PER_CALL {
                    return Ok(Some(cursor));
                }
                let mut q = json!({ "limit": (run.limit - used)
                    .min(MARKS_CLEARED_PER_CALL - cleared)
                    .min(MARKS_PER_PAGE as usize) });
                if let Some(a) = &cursor.after {
                    q["after"] = json!(a);
                }
                let page = system.query(UPGRADE_FAILURE, &q)?;
                let marks = items(&page);
                let ids: Vec<String> = marks
                    .iter()
                    .filter_map(|m| m.get("id").and_then(Value::as_str).map(String::from))
                    .collect();
                if let Some(last) = ids.last() {
                    cursor.after = Some(last.clone());
                }
                // a mark live references point at stays (the kernel would refuse the whole
                // call): its object stays passed over, the next run with retryFailed tries again
                let split = crate::blocked::split(system, &ids, &[])?;
                run.report.hold(Step::ClearFailures, &split.held);
                let mut ops = vec![];
                for id in &split.free {
                    // the mark carries a task with a role: it goes first, with its marker
                    let view = system.get(id)?;
                    if let Some(o) = object_id_of(&view, system)? {
                        run.cleared.insert(o);
                    }
                    ops.extend(delete_ops(&view, id));
                }
                if !ops.is_empty() {
                    system.order(&Value::Array(ops))?;
                }
                run.report.failures_cleared += split.free.len() as u64;
                used += marks.len();
                cleared += marks.len();
                match page
                    .get("next")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                {
                    Some(n) => cursor.after = Some(n.to_string()),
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
                    } else if let Some(cause) = job_held(system, id)? {
                        // live references hold the job (the kernel would refuse the whole call
                        // at its end): passed over and marked in this call, as a job whose
                        // delete failed
                        let k = Skip {
                            step: Step::Jobs,
                            id: id.clone(),
                            cause,
                            unmarked: false,
                        };
                        pass_failed(system, &rooms.tpl, run, &start, Step::Jobs, &k, false)?;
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
                // the whole page is handled: go on at the kernel's `next` (a page may be short or
                // empty and still go on); within a page the call stops after an id, the key the
                // query pages by
                match page
                    .get("next")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                {
                    Some(n) => cursor.after = Some(n.to_string()),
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
                            // live references or another refusal of the kernel's trial: kept,
                            // without failing the call
                            Some(assignments)
                                if !held_room(
                                    system,
                                    run,
                                    Step::RequestRooms,
                                    &room,
                                    &assignments,
                                )? =>
                            {
                                run.report.request_rooms_kept += 1;
                            }
                            Some(assignments) => {
                                let mut ops: Vec<Value> = assignments
                                    .iter()
                                    .map(|a| json!({ "op": "delete", "id": a }))
                                    .collect();
                                ops.push(json!({ "op": "delete", "id": room }));
                                match system.order(&Value::Array(ops)) {
                                    Ok(_) => run.report.request_rooms_removed += 1,
                                    // a missing right of the carrier stops the step
                                    Err(e) if rights_missing(&e) => return Err(e),
                                    // the room's own error (`room.not_empty`, `object.frozen`):
                                    // the next call passes it over and keeps it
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
                match page
                    .get("next")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                {
                    Some(n) => cursor.after = Some(n.to_string()),
                    None => cursor = cursor.advance(Step::ActiveAssignments),
                }
            }
            Step::ActiveAssignments => {
                let stop = active_room_step(
                    system,
                    rooms,
                    run,
                    &mut cursor,
                    &start,
                    &mut used,
                    &mut pages,
                    &mut handled,
                )?;
                if stop {
                    return Ok(Some(cursor));
                }
                cursor = cursor.advance(Step::Templates);
            }
            Step::Templates => {
                let stop = templates_step(
                    system,
                    rooms,
                    run,
                    &mut cursor,
                    &start,
                    &mut used,
                    &mut pages,
                    &mut handled,
                )?;
                if stop {
                    return Ok(Some(cursor));
                }
                if cursor.dry {
                    run.would_fail = cursor.would_fail.clone();
                    run.would_count = cursor.would_count;
                    active_room_dry(system, run)?;
                    return Ok(None);
                }
                cursor = cursor.advance(Step::Documents);
            }
            Step::Documents | Step::OpenRuns => {
                if used >= run.limit || pages >= PAGES_PER_CALL {
                    return Ok(Some(cursor));
                }
                let step = cursor.step;
                // `documents` reads the waiting documents (`r:`), then the made ones (`g:`)
                let (type_, prefix, after) = match step {
                    Step::OpenRuns => (RUN, "", cursor.after.clone()),
                    _ => match cursor.after.as_deref() {
                        Some(a) if a.starts_with("g:") => {
                            (GENERATED, "g:", Some(a[2..].to_string()))
                        }
                        Some(a) => (
                            RENDERING,
                            "r:",
                            Some(a.trim_start_matches("r:").to_string()),
                        ),
                        None => (RENDERING, "r:", None),
                    },
                };
                let mut q = json!({ "where": "", "limit": run.limit - used });
                if let Some(a) = after.as_ref().filter(|a| !a.is_empty()) {
                    q["after"] = json!(a);
                }
                let page = system.query(type_, &q)?;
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
                        pass_failed(system, &rooms.tpl, run, &start, step, &k, is_marked)?;
                    } else if is_marked {
                        run.report.fail(id);
                    } else {
                        let r = match (step, type_) {
                            (Step::OpenRuns, _) => handle_open_run(system, run, id),
                            (_, GENERATED) => handle_generated(system, run, id),
                            _ => handle_rendering(system, run, id),
                        };
                        match r {
                            Ok(()) => {}
                            Err(e) if systemic(&e) => return Err(e),
                            Err(e) => return Err(object_failed(&start, step, id, e)),
                        }
                    }
                    cursor.after = Some(format!("{prefix}{id}"));
                    used += 1;
                    handled += 1;
                }
                match page
                    .get("next")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                {
                    Some(n) if ids.is_empty() => cursor.after = Some(format!("{prefix}{n}")),
                    Some(_) => {}
                    None if step == Step::Documents && type_ == RENDERING => {
                        cursor.after = Some("g:".into());
                    }
                    None => {
                        let next = match step {
                            Step::Documents => Step::OpenRuns,
                            _ => Step::ActiveRoom,
                        };
                        cursor = cursor.advance(next);
                    }
                }
            }
            Step::ActiveRoom => {
                let stop = active_room_step(
                    system,
                    rooms,
                    run,
                    &mut cursor,
                    &start,
                    &mut used,
                    &mut pages,
                    &mut handled,
                )?;
                if stop {
                    return Ok(Some(cursor));
                }
                // the report reads in a call of its own, after a call that handled objects
                if used > 0 || handled > 0 {
                    return Ok(Some(cursor.advance(Step::Report)));
                }
                cursor = cursor.advance(Step::Report);
            }
        }
    }
}

/// What a call did with the transaction of one series.
enum Progress {
    /// The series is through (brought over, marked, or found in a dry run): go on.
    Done,
    /// The call stops here; the cursor holds the open transaction.
    Stop,
}

/// The state of `upgradeStock` at the server: the oldest `tpl:UpgradeState` and the transaction
/// it names.
fn read_state(system: &dyn Host, dry: bool) -> Result<Option<(String, Option<String>)>, String> {
    let mut ids: Vec<String> =
        items(&system.query(UPGRADE_STATE, &json!({ "where": "", "limit": 10 }))?)
            .iter()
            .filter_map(|o| o.get("id").and_then(Value::as_str).map(String::from))
            .collect();
    ids.sort();
    let mut found = None;
    for id in ids {
        let view = system.get(&id)?;
        if state_is_dry(&view) == dry {
            found = Some((id, view));
            break;
        }
    }
    let Some((id, view)) = found else {
        return Ok(None);
    };
    let tx = attr(&view, UPGRADE_STATE, "tx")
        .filter(|t| !t.is_empty())
        .map(String::from);
    Ok(Some((id, tx)))
}

/// Whether a `tpl:UpgradeState` is the one of dry runs.
pub(crate) fn state_is_dry(view: &Value) -> bool {
    part(view, UPGRADE_STATE)
        .and_then(|p| p.get("dry"))
        .and_then(Value::as_bool)
        == Some(true)
}

/// Writes the state at the server: `tx` and `template` (empty clears them), unless it holds that
/// already.
fn write_state(
    system: &dyn Host,
    rooms_: &ModuleRooms,
    run: &Run,
    tx: &str,
    template: &str,
) -> Result<(), String> {
    let values = if tx.is_empty() {
        json!({ "tx": null, "template": null, "startedAt": null })
    } else {
        json!({ "tx": tx, "template": template, "startedAt": run.now })
    };
    match &run.state {
        Some((_, current)) if current.as_deref().unwrap_or("") == tx => Ok(()),
        Some((id, _)) => system
            .order(&json!([{ "op": "update", "id": id, "types": { UPGRADE_STATE: values } }]))
            .map(|_| ()),
        None if tx.is_empty() => Ok(()),
        None => {
            let mut values = values;
            if run.dry {
                values["dry"] = json!(true);
            }
            system.order(
                &json!([{ "op": "create", "ref": "tpl-upgrade-state", "room": rooms_.tpl,
                "types": { UPGRADE_STATE: values } }]),
            )
        }
        .map(|_| ()),
    }
}

/// The transactions the module keeps open on purpose: the one `tpl:UpgradeState` names and those
/// of runs (`tpl:RunPending.tx`).
pub(crate) fn kept_transactions(system: &dyn Host) -> Result<Vec<String>, String> {
    let mut keep = vec![];
    for type_ in [UPGRADE_STATE, RUN_PENDING] {
        let page = system.query(type_, &json!({ "where": "tx.exists()", "limit": 100 }))?;
        for o in items(&page) {
            let Some(id) = o.get("id").and_then(Value::as_str) else {
                continue;
            };
            if let Ok(v) = system.get(id)
                && let Some(t) = attr(&v, type_, "tx").filter(|t| !t.is_empty())
            {
                keep.push(t.to_string());
            }
        }
    }
    Ok(keep)
}

/// Marks series `id` in the step `templates` in this call, with the error of the kernel or the
/// module; a dry run notes it in `wouldFail` instead.
fn mark_series(
    system: &dyn Host,
    rooms_: &ModuleRooms,
    run: &mut Run,
    cursor: &mut Cursor,
    start: &Cursor,
    id: &str,
    e: &str,
) -> Result<(), String> {
    let cause = cause_of(e);
    let error_id = cause["error_id"].as_str().unwrap_or("").to_string();
    if cursor.dry {
        cursor.would_count += 1;
        if cursor.would_fail.len() < WOULD_FAIL_IDS {
            cursor
                .would_fail
                .push(json!({ "id": id, "errorId": error_id,
                "description": cause["description"] }));
        }
        return Ok(());
    }
    let skip = Skip {
        step: Step::Templates,
        id: id.to_string(),
        cause: error_id,
        unmarked: false,
    };
    pass_failed(
        system,
        &rooms_.tpl,
        run,
        start,
        Step::Templates,
        &skip,
        false,
    )
}

/// The waiting documents of series `id` at `offset`, at most `limit` ids.
fn waiting_page(
    system: &dyn Host,
    id: &str,
    offset: u64,
    limit: u32,
) -> Result<Vec<String>, String> {
    let page = system.ends(id, "renderings", offset as u32, limit)?;
    Ok(page
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|i| i.as_str().or_else(|| i.get("id").and_then(Value::as_str)))
        .map(String::from)
        .collect())
}

/// Whether series `id` has more waiting documents than go into its transaction.
fn large(system: &dyn Host, id: &str) -> Result<bool, String> {
    let mut n = 0u64;
    loop {
        let page = waiting_page(system, id, n, 500)?;
        n += page.len() as u64;
        if n > TX_DOCUMENTS as u64 {
            return Ok(true);
        }
        if page.len() < 500 {
            return Ok(false);
        }
    }
}

/// The step `templates`: each template of 0.4 in a transaction of its own with its waiting
/// documents, ended once all of them are in it. Answers whether the call stops here.
#[allow(clippy::too_many_arguments)]
fn templates_step(
    system: &dyn Host,
    rooms_: &ModuleRooms,
    run: &mut Run,
    cursor: &mut Cursor,
    start: &Cursor,
    used: &mut usize,
    pages: &mut usize,
    handled: &mut usize,
) -> Result<bool, String> {
    if !run.orphans_done {
        run.orphans_done = true;
        run.state = read_state(system, cursor.dry)?;
        run.rival = read_state(system, !cursor.dry)?.and_then(|(_, t)| t);
        let mut keep = kept_transactions(system)?;
        keep.extend(cursor.tx.iter().map(|t| t.id.clone()));
        crate::tx::roll_back_orphans(system, &keep, &run.now)?;
    }
    if let Some(t) = cursor.tx.clone() {
        let template = t.template.clone();
        let r = go_on(system, rooms_, run, cursor, start, t);
        match abandon_on_error(system, run, cursor, r)? {
            Progress::Stop => return Ok(true),
            Progress::Done => {
                // past it: a dry run leaves it as it was, and would find it again
                cursor.after = Some(template);
                *used += 1;
                *handled += 1;
            }
        }
    }
    loop {
        if *used >= run.limit || *pages >= PAGES_PER_CALL {
            return Ok(true);
        }
        let mut q = json!({ "where": "", "limit": run.limit - *used });
        if let Some(a) = cursor.after.as_ref().filter(|a| !a.is_empty()) {
            q["after"] = json!(a);
        }
        let page = system.query(TEMPLATE, &q)?;
        *pages += 1;
        let ids: Vec<String> = items(&page)
            .iter()
            .filter_map(|o| o.get("id").and_then(Value::as_str).map(String::from))
            .collect();
        let marked: BTreeSet<String> = marked_among(system, &ids)?
            .into_iter()
            .filter(|i| !run.cleared.contains(i))
            .collect();
        for id in &ids {
            if *handled > 0 && system.clock_ms().saturating_sub(run.began) >= DEADLINE_MS {
                return Ok(true);
            }
            let is_marked = marked.contains(id) || run.marked.contains(id);
            if let Some(k) = cursor.take_skip(id) {
                pass_failed(
                    system,
                    &rooms_.tpl,
                    run,
                    start,
                    Step::Templates,
                    &k,
                    is_marked,
                )?;
            } else if is_marked {
                run.report.fail(id);
            } else {
                let r = begin_series(system, rooms_, run, cursor, start, id, 0, 0);
                match abandon_on_error(system, run, cursor, r) {
                    Ok(Progress::Done) => {}
                    Ok(Progress::Stop) => return Ok(true),
                    Err(e) if systemic(&e) => return Err(e),
                    Err(e) if cursor.dry => {
                        mark_series(system, rooms_, run, cursor, start, id, &e)?
                    }
                    Err(e) => return Err(object_failed(start, Step::Templates, id, e)),
                }
            }
            cursor.after = Some(id.clone());
            *used += 1;
            *handled += 1;
        }
        match page
            .get("next")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        {
            Some(n) if ids.is_empty() => cursor.after = Some(n.to_string()),
            Some(_) => {}
            None => {
                // the tickets of templates that were not brought over (marked, passed over) go;
                // a dry run keeps them for the real run (or the next dry run), which sends them
                if !cursor.dry {
                    drop_tickets(system, run, None)?;
                }
                return Ok(false);
            }
        }
    }
}

/// Opens the transaction of template `id` and sends its first request. A finding before the
/// transaction is an error of the call (the template is marked by the next one); `restarts`
/// counts the transactions of this template lost before, `stalls` the calls before whose first
/// request met a held lock.
#[allow(clippy::too_many_arguments)]
fn begin_series(
    system: &dyn Host,
    rooms_: &ModuleRooms,
    run: &mut Run,
    cursor: &mut Cursor,
    start: &Cursor,
    id: &str,
    restarts: u64,
    stalls: u64,
) -> Result<Progress, String> {
    let view = match system.get(id) {
        Ok(v) => v,
        Err(e) if crate::error_id(&e).as_deref() == Some("object.not_found") => {
            return Ok(Progress::Done);
        }
        Err(e) => return Err(e),
    };
    if converted(&view) {
        return Ok(Progress::Done);
    }
    // the file goes over by a ticket taken in an earlier call: one taken now is a row of the open
    // order, which a request of the transaction does not find before this call is committed
    let stored = if has_content(&view) {
        stored_ticket(system, id)?.filter(|t| t.version == version(&view))
    } else {
        None
    };
    let (ops, local, hash, published) = template_ops(
        system,
        rooms_,
        run,
        id,
        &view,
        stored.as_ref().map(|t| t.ticket.as_str()),
    )?;
    if has_content(&view) && stored.is_none() {
        match take_tickets(system, rooms_, run, id, &view) {
            // the carrier holds as many tickets as the kernel allows: wait for some to be used
            // up or to lapse, as for a held lock
            Err(e) if crate::error_id(&e).as_deref() == Some("ticket.too_many") => {
                run.waiting = Some(json!({ "id": id, "errorId": "ticket.too_many" }));
            }
            r => r?,
        }
        cursor.tx = Some(TxState {
            template: id.to_string(),
            restarts,
            stalls,
            ..TxState::default()
        });
        return Ok(Progress::Stop);
    }
    let is_large = large(system, id)?;
    // one transaction of upgradeStock per tenant: one the state names (a lost next, a second
    // caller) goes first
    // (a dry run and one that writes count alike); one whose end still runs is waited for
    let named = run
        .state
        .as_ref()
        .and_then(|(_, t)| t.clone())
        .into_iter()
        .chain(run.rival.clone());
    for other in named {
        let ending = crate::tx::state(system, &other)?
            .is_some_and(|s| s.get("state").and_then(Value::as_str) == Some("ending"));
        if ending {
            run.waiting = Some(json!({ "id": id, "errorId": "tx.ending" }));
            return Ok(Progress::Stop);
        }
    }
    if let Some((_, Some(other))) = &run.state {
        crate::tx::roll_back(system, other)?;
    }
    if let Some(other) = run.rival.take() {
        crate::tx::roll_back(system, &other)?;
    }
    let tx = match crate::tx::begin(system) {
        Ok(t) => t,
        Err(e) if crate::error_id(&e).as_deref() == Some("tx.too_many") => {
            run.waiting = Some(json!({ "id": id, "errorId": "tx.too_many" }));
            return Ok(Progress::Stop);
        }
        Err(e) => return Err(e),
    };
    run.state_write = Some((tx.clone(), id.to_string()));
    run.open_tx = Some(tx.clone());
    let answer = system.order(
        &json!({ "ops": ops, "expectVersions": { id: version(&view) },
        "transaction": tx }),
    );
    let edition = match answer {
        // the transaction holds the ticket now; its record stays until the end commits, as a
        // rollback or an abort gives the ticket back
        Ok(a) => crate::created(&a, &local)?,
        // the ticket is not (any more) valid: the kernel aborted the transaction; a fresh one
        // in this call, used by the next, at most TICKET_TRIES times
        Err(e) if crate::error_id(&e).as_deref() == Some("ticket.invalid") && stored.is_some() => {
            let tries = stored.as_ref().map_or(0, |t| t.tries);
            crate::tx::roll_back(system, &tx)?;
            run.state_write = Some((String::new(), String::new()));
            if tries + 1 >= TICKET_TRIES {
                drop_tickets(system, run, Some(id))?;
                mark_series(system, rooms_, run, cursor, start, id, &e)?;
                return Ok(Progress::Done);
            }
            keep_ticket(system, rooms_, id, &view, tries + 1)?;
            cursor.tx = Some(TxState {
                template: id.to_string(),
                restarts,
                stalls,
                ..TxState::default()
            });
            return Ok(Progress::Stop);
        }
        Err(e) => {
            return match crate::tx::classify(&e) {
                // the transaction stays open, but the next call starts the template again
                crate::tx::Class::Temporary => {
                    crate::tx::roll_back(system, &tx)?;
                    run.state_write = Some((String::new(), String::new()));
                    cursor.tx = Some(TxState {
                        template: id.to_string(),
                        restarts,
                        ..TxState::default()
                    });
                    stall(system, rooms_, run, cursor, start, id, &e, stalls)
                }
                _ => {
                    run.state_write = Some((String::new(), String::new()));
                    if systemic(&e) {
                        return Err(e);
                    }
                    mark_series(system, rooms_, run, cursor, start, id, &e)?;
                    Ok(Progress::Done)
                }
            };
        }
    };
    let objects = crate::tx::objects(system, &tx)?.unwrap_or(0);
    if is_large && run.large_series.len() < MAX_FAILED_IDS {
        run.large_series.push(id.to_string());
    }
    let t = TxState {
        id: tx,
        template: id.to_string(),
        edition,
        hash,
        published,
        objects,
        part: 1,
        offset: 0,
        stalls: 0,
        restarts,
        large: is_large,
        rejected: vec![],
    };
    cursor.tx = Some(t.clone());
    go_on(system, rooms_, run, cursor, start, t)
}

/// How often a ticket for the file of a template may be refused (`ticket.invalid`) before the
/// template is marked.
pub const TICKET_TRIES: u64 = 3;

/// A ticket for the file of a template, taken in an earlier call (`tpl:UpgradeTicket`).
struct StoredTicket {
    ticket: String,
    version: i64,
    tries: u64,
}

/// Templates whose tickets one call takes ahead.
pub const TICKETS_AHEAD: u32 = 50;

/// The object `tpl:UpgradeTicket` of template `template` and the ticket it keeps.
fn ticket_object(
    system: &dyn Host,
    template: &str,
) -> Result<Option<(String, StoredTicket)>, String> {
    let q = json!({ "equals": { "template": template } });
    for item in items(&system.query(UPGRADE_TICKET, &q)?) {
        let Some(id) = item.get("id").and_then(Value::as_str) else {
            continue;
        };
        let view = system.get(id)?;
        let Some(p) = part(&view, UPGRADE_TICKET) else {
            continue;
        };
        if p.get("template").and_then(Value::as_str) != Some(template) {
            continue;
        }
        // a ticket emptied because it could not be deleted (`drop_tickets`) is used up
        if let Some(ticket) = p
            .get("ticket")
            .and_then(Value::as_str)
            .filter(|t| !t.is_empty())
        {
            return Ok(Some((
                id.to_string(),
                StoredTicket {
                    ticket: ticket.to_string(),
                    version: p.get("version").and_then(Value::as_i64).unwrap_or(-1),
                    tries: p.get("tries").and_then(Value::as_u64).unwrap_or(0),
                },
            )));
        }
    }
    Ok(None)
}

/// The ticket taken for template `template` in an earlier call, if any.
fn stored_ticket(system: &dyn Host, template: &str) -> Result<Option<StoredTicket>, String> {
    Ok(ticket_object(system, template)?.map(|(_, t)| t))
}

/// The operation that keeps a new ticket for the file of template `template` (with `tries`
/// refused before) for a later call.
fn ticket_op(
    system: &dyn Host,
    rooms_: &ModuleRooms,
    template: &str,
    view: &Value,
    tries: u64,
) -> Result<Value, String> {
    let ticket = system.content_ticket(template)?;
    let values = json!({ "template": template, "ticket": ticket, "version": version(view),
        "tries": tries });
    Ok(match ticket_object(system, template)? {
        Some((id, _)) => json!({ "op": "update", "id": id, "types": { UPGRADE_TICKET: values } }),
        // one local name per template: a call takes several
        None => {
            json!({ "op": "create", "ref": format!("tpl-ticket-{template}"), "room": rooms_.tpl,
            "types": { UPGRADE_TICKET: values } })
        }
    })
}

/// Takes a ticket for the file of template `template` and keeps it in the open order for a later
/// call.
fn keep_ticket(
    system: &dyn Host,
    rooms_: &ModuleRooms,
    template: &str,
    view: &Value,
    tries: u64,
) -> Result<(), String> {
    let op = ticket_op(system, rooms_, template, view, tries)?;
    system.order(&json!([op])).map(|_| ())
}

/// Takes the tickets of template `first` and of the templates of 0.4 with a file after it, up to
/// [`TICKETS_AHEAD`], that have none for their version yet, and keeps them in one order: one
/// call takes them, the following ones use them. Only the ticket of `first` may fail the call;
/// ahead, a template that is marked is passed over, and a failed read or ticket or the call's
/// deadline ends the search with what was taken.
fn take_tickets(
    system: &dyn Host,
    rooms_: &ModuleRooms,
    run: &Run,
    first: &str,
    view: &Value,
) -> Result<(), String> {
    let mut ops = vec![ticket_op(system, rooms_, first, view, 0)?];
    let ahead = || -> Result<Vec<String>, String> {
        let page = system.query(
            TEMPLATE,
            &json!({ "where": "", "limit": TICKETS_AHEAD, "after": first }),
        )?;
        let ids: Vec<String> = items(&page)
            .iter()
            .filter_map(|o| o.get("id").and_then(Value::as_str).map(String::from))
            .collect();
        let marked = marked_among(system, &ids)?;
        Ok(ids
            .into_iter()
            .filter(|i| {
                !(marked.contains(i) && !run.cleared.contains(i)) && !run.marked.contains(i)
            })
            .collect())
    };
    for id in ahead().unwrap_or_default() {
        if system.clock_ms().saturating_sub(run.began) >= DEADLINE_MS {
            break;
        }
        let Ok(v) = system.get(&id) else { break };
        if converted(&v) || !has_content(&v) {
            continue;
        }
        match stored_ticket(system, &id) {
            Ok(Some(t)) if t.version == version(&v) => continue,
            Ok(_) => {}
            Err(_) => break,
        }
        match ticket_op(system, rooms_, &id, &v, 0) {
            Ok(op) => ops.push(op),
            Err(_) => break,
        }
    }
    system.order(&json!(ops)).map(|_| ())
}

/// Deletes the kept ticket of template `template` (all of them without one): once the end of its
/// transaction committed (the commit used the ticket up), and when the step of a real run ends.
/// Until then the module uses the kept ticket again after a rollback, an abort or a dry run (the kernel gives a
/// held ticket back then); one refused after all is taken anew (`tries`).
///
/// A ticket live references point at stays (the kernel would refuse the whole call): it is
/// emptied, so that it is never used again (`ticket_object` passes an empty ticket over), and
/// named in `held`. One the kernel's trial refuses for another reason (`lock.held`, …) stays as
/// it is, named in `held` too: emptying it could fail for the same reason. If it is used again,
/// the kernel refuses the used-up ticket and the module takes a new one (`tries`).
fn drop_tickets(system: &dyn Host, run: &mut Run, template: Option<&str>) -> Result<(), String> {
    let mut q = match template {
        // one answer (`equals` pages not): the tickets of one template
        Some(t) => json!({ "equals": { "template": t } }),
        None => json!({ "where": "", "limit": 100 }),
    };
    // page by page: a page of tickets that stay does not stop the pages after it
    for _ in 0..20 {
        let page = system.query(UPGRADE_TICKET, &q)?;
        let ids: Vec<String> = items(&page)
            .iter()
            .filter_map(|o| o.get("id").and_then(Value::as_str).map(String::from))
            .collect();
        let split = crate::blocked::split(system, &ids, &[])?;
        run.report.hold(Step::Templates, &split.held);
        let mut ops: Vec<Value> = split
            .free
            .iter()
            .map(|id| json!({ "op": "delete", "id": id }))
            .collect();
        for h in &split.held {
            // an emptied ticket is asked again (it goes once nothing holds it), not written again
            let emptied = || {
                system
                    .get(&h.id)
                    .ok()
                    .and_then(|v| attr(&v, UPGRADE_TICKET, "ticket").map(str::is_empty))
                    .unwrap_or(true)
            };
            if h.reason == crate::blocked::REFERENCED && !emptied() {
                ops.push(json!({ "op": "update", "id": h.id, "types": { UPGRADE_TICKET: { "ticket": "" } } }));
            }
        }
        if !ops.is_empty() {
            system.order(&json!(ops))?;
        }
        match page
            .get("next")
            .and_then(Value::as_str)
            .filter(|n| !n.is_empty())
        {
            Some(n) => q["after"] = json!(n),
            None => break,
        }
    }
    Ok(())
}

/// The finding of a series whose transaction did not come to its end [`TX_RESTARTS`] times.
fn tx_lost(id: &str) -> String {
    error(
        "tpl.upgrade_tx_lost",
        "the transaction of the template did not come to its end three times",
        json!({ "template": id, "hint": "call upgradeStock again without long pauses; nothing of the template was written" }),
    )
}

/// A call of the step `templates` that fails after it opened a transaction leaves nothing open:
/// the transaction is rolled back before the error goes on (the next call begins the series
/// again).
fn abandon_on_error(
    system: &dyn Host,
    run: &mut Run,
    cursor: &mut Cursor,
    r: Result<Progress, String>,
) -> Result<Progress, String> {
    // only a transaction this call began: one an earlier call named goes on with the same next
    if r.is_err()
        && let Some(id) = run.open_tx.take().filter(|i| !i.is_empty())
    {
        let _ = crate::tx::roll_back(system, &id);
        if cursor.tx.as_ref().is_some_and(|t| t.id == id) {
            cursor.tx = None;
        }
    }
    r
}

/// A held lock at a request of the transaction of template `id`: the call stops and the next
/// one tries again; after [`TX_STALLS`] calls in a row the template is marked and the step goes
/// on.
#[allow(clippy::too_many_arguments)]
fn stall(
    system: &dyn Host,
    rooms_: &ModuleRooms,
    run: &mut Run,
    cursor: &mut Cursor,
    start: &Cursor,
    id: &str,
    e: &str,
    stalls: u64,
) -> Result<Progress, String> {
    // a transaction of the carrier younger than the orphan rule that nothing names (a call that
    // failed before it noted it) holds the template until it is rolled back: wait without counting
    let mut keep = kept_transactions(system)?;
    keep.extend(cursor.tx.iter().map(|t| t.id.clone()));
    keep.extend(run.open_tx.iter().cloned());
    let held_by_orphan = crate::error_id(e).as_deref() == Some("lock.held")
        && crate::tx::young_unnamed(system, &keep, &run.now)?;
    let stalls = if held_by_orphan { stalls } else { stalls + 1 };
    if stalls >= TX_STALLS {
        if let Some(t) = cursor.tx.take().filter(|t| !t.id.is_empty()) {
            crate::tx::roll_back(system, &t.id)?;
        }
        run.state_write = Some((String::new(), String::new()));
        mark_series(system, rooms_, run, cursor, start, id, e)?;
        return Ok(Progress::Done);
    }
    let error_id = crate::error_id(e).unwrap_or_default();
    run.waiting = Some(json!({ "id": id, "errorId": error_id }));
    if let Some(t) = cursor.tx.as_mut() {
        t.stalls = stalls;
    }
    Ok(Progress::Stop)
}

/// Goes on with the open transaction `t`: notes a request that was applied without its note,
/// sends the waiting documents page by page while the time lasts, then ends the transaction.
fn go_on(
    system: &dyn Host,
    rooms_: &ModuleRooms,
    run: &mut Run,
    cursor: &mut Cursor,
    start: &Cursor,
    mut t: TxState,
) -> Result<Progress, String> {
    let id = t.template.clone();
    // the first request never went in (a held lock): begin again
    if t.id.is_empty() {
        cursor.tx = None;
        return match begin_series(
            system, rooms_, run, cursor, start, &id, t.restarts, t.stalls,
        ) {
            Err(e) if systemic(&e) => Err(e),
            Err(e) => {
                cursor.tx = None;
                mark_series(system, rooms_, run, cursor, start, &id, &e)?;
                Ok(Progress::Done)
            }
            r => r,
        };
    }
    let state = crate::tx::state(system, &t.id)?;
    let open = state
        .as_ref()
        .is_some_and(|s| s.get("state").and_then(Value::as_str) == Some("open"));
    if !open {
        let tx_id = t.id.clone();
        cursor.tx = None;
        let st = state
            .as_ref()
            .and_then(|s| s.get("state").and_then(Value::as_str))
            .unwrap_or("");
        let rejected = state
            .as_ref()
            .is_some_and(|s| s.get("cause").and_then(Value::as_str) == Some("rejected"));
        if st == "ending" {
            // the end runs still, its answer was lost: wait for its outcome, counting nothing
            cursor.tx = Some(t);
            run.state_write = Some((tx_id, id.clone()));
            run.waiting = Some(json!({ "id": id, "errorId": "tx.ending" }));
            return Ok(Progress::Stop);
        }
        if st == "committed" {
            // the end went through, only its answer was lost
            run.state_write = Some((String::new(), String::new()));
            run.report.templates_converted += 1;
            drop_tickets(system, run, Some(&id))?;
            return Ok(Progress::Done);
        }
        if st == "aborted" && rejected {
            run.state_write = Some((String::new(), String::new()));
            let e = state
                .as_ref()
                .and_then(|s| s.get("error").cloned())
                .unwrap_or(Value::Null)
                .to_string();
            mark_series(system, rooms_, run, cursor, start, &id, &e)?;
            return Ok(Progress::Done);
        }
        // expired, broken or gone: begin again, at most TX_RESTARTS times
        let restarts = t.restarts + 1;
        if restarts >= TX_RESTARTS {
            run.state_write = Some((String::new(), String::new()));
            let e = tx_lost(&id);
            mark_series(system, rooms_, run, cursor, start, &id, &e)?;
            return Ok(Progress::Done);
        }
        return begin_series(system, rooms_, run, cursor, start, &id, restarts, 0);
    }
    run.state_write = Some((t.id.clone(), id.clone()));
    // a request applied whose note was lost: the count of objects grew
    let objects = state
        .as_ref()
        .and_then(|s| s.get("objects").and_then(Value::as_u64))
        .unwrap_or(0);
    if objects > t.objects {
        // every applied request wrote one object per document it brought over (edition 1 is
        // counted since the first request): walk the pages from the noted position until the
        // growth is used up, and go on behind them
        let mut grown = objects - t.objects;
        t.objects = objects;
        t.stalls = 0;
        while grown > 0 {
            let page = waiting_page(system, &id, t.offset, TX_PAGE)?;
            if page.is_empty() {
                break;
            }
            let work = page
                .iter()
                .filter(|d| {
                    system
                        .get(d)
                        .ok()
                        .is_some_and(|v| crate::legacy::rendering_has_legacy(&v))
                })
                .count() as u64;
            if work > grown {
                break;
            }
            grown -= work;
            t.offset += page.len() as u64;
            if work > 0 {
                t.part += 1;
            }
            if page.len() < TX_PAGE as usize {
                break;
            }
        }
        if grown > 0 {
            // the count does not fit whole pages: what went in is unknown, so the series begins
            // again rather than pass a page over
            crate::tx::roll_back(system, &t.id)?;
            cursor.tx = None;
            let restarts = t.restarts + 1;
            if restarts >= TX_RESTARTS {
                run.state_write = Some((String::new(), String::new()));
                let e = tx_lost(&id);
                mark_series(system, rooms_, run, cursor, start, &id, &e)?;
                return Ok(Progress::Done);
            }
            return begin_series(system, rooms_, run, cursor, start, &id, restarts, 0);
        }
    }
    // the waiting documents, page by page
    while !t.large {
        if system.clock_ms().saturating_sub(run.began) >= DEADLINE_MS {
            cursor.tx = Some(t);
            return Ok(Progress::Stop);
        }
        let page = waiting_page(system, &id, t.offset, TX_PAGE)?;
        if page.is_empty() {
            break;
        }
        let mut ops = vec![];
        let mut expect = Map::new();
        let mut rejected = vec![];
        let mut counts = vec![];
        for d in &page {
            let Ok(view) = system.get(d) else { continue };
            if !legacy::rendering_has_legacy(&view) {
                continue;
            }
            let edition = (legacy::rendering_hash(&view) == Some(t.hash.as_str()))
                .then(|| (t.edition.clone(), t.published));
            let (o, linked) = rendering_ops(system, &view, d, edition)?;
            if o.first()
                .and_then(|u| u.pointer(&format!("/types/{RENDERING}/rejectedWith")))
                .is_some_and(|r| !r.is_null())
            {
                rejected.push(d.clone());
            }
            counts.push(linked);
            expect.insert(d.clone(), json!(version(&view)));
            ops.extend(o);
        }
        let read = page.len() as u64;
        if ops.is_empty() {
            t.offset += read;
            if read < TX_PAGE as u64 {
                break;
            }
            continue;
        }
        match system.order(&json!({ "ops": ops, "expectVersions": expect, "transaction": t.id })) {
            Ok(_) => {
                t.objects = crate::tx::objects(system, &t.id)?.unwrap_or(t.objects);
                t.part += 1;
                t.offset += read;
                t.stalls = 0;
                for linked in counts {
                    if linked {
                        run.report.documents_linked += 1;
                    } else {
                        run.report.documents_rejected += 1;
                    }
                }
                for r in rejected {
                    if t.rejected.len() < MAX_FAILED_IDS {
                        t.rejected.push(r);
                    }
                }
            }
            Err(e) => {
                cursor.tx = Some(t.clone());
                return match crate::tx::classify(&e) {
                    crate::tx::Class::Temporary => {
                        stall(system, rooms_, run, cursor, start, &id, &e, t.stalls)
                    }
                    // gone meanwhile: the next call sees it and begins again
                    crate::tx::Class::NotOpen => Ok(Progress::Stop),
                    _ => {
                        cursor.tx = None;
                        run.state_write = Some((String::new(), String::new()));
                        if systemic(&e) {
                            return Err(e);
                        }
                        mark_series(system, rooms_, run, cursor, start, &id, &e)?;
                        Ok(Progress::Done)
                    }
                };
            }
        }
        if read < TX_PAGE as u64 {
            break;
        }
    }
    // an end that meets a conflict of the moment leaves the transaction open (kernel
    // 0.13.0-alpha.2): the next call ends it again, as a request that met a lock is sent again;
    // a dry run the same way, so that it reports what the real run would meet
    if cursor.dry {
        match system.end_transaction(&t.id, &json!({ "dry_run": true })) {
            Err(e) if crate::tx::classify_end(&e) == crate::tx::Class::Temporary => {
                cursor.tx = Some(t.clone());
                return stall(system, rooms_, run, cursor, start, &id, &e, t.stalls);
            }
            r => {
                cursor.tx = None;
                run.state_write = Some((String::new(), String::new()));
                if let Err(e) = r {
                    mark_series(system, rooms_, run, cursor, start, &id, &e)?;
                }
            }
        }
        crate::tx::roll_back(system, &t.id)?;
        return Ok(Progress::Done);
    }
    match system.end_transaction(&t.id, &json!({})) {
        Ok(_) => {
            cursor.tx = None;
            run.state_write = Some((String::new(), String::new()));
            run.report.templates_converted += 1;
            // the commit used the ticket up: its record goes
            drop_tickets(system, run, Some(&id))?;
            // the documents it rejected fail now; what does not fit in the time, the schedule
            // reports
            crate::parts::fail_rejected(system, &t.rejected);
        }
        Err(e) if crate::tx::classify_end(&e) == crate::tx::Class::Temporary => {
            cursor.tx = Some(t.clone());
            return stall(system, rooms_, run, cursor, start, &id, &e, t.stalls);
        }
        // gone meanwhile (expired): the next call reads its state and begins again
        Err(e) if crate::tx::classify_end(&e) == crate::tx::Class::NotOpen => {
            cursor.tx = Some(t.clone());
            run.waiting =
                Some(json!({ "id": id, "errorId": crate::error_id(&e).unwrap_or_default() }));
            return Ok(Progress::Stop);
        }
        Err(e) => {
            // the kernel aborts on a lock or a reserved value at the end; whatever is left open
            // goes now, so that no transaction waits for the orphan rule
            crate::tx::roll_back(system, &t.id)?;
            cursor.tx = None;
            run.state_write = Some((String::new(), String::new()));
            mark_series(system, rooms_, run, cursor, start, &id, &e)?;
        }
    }
    Ok(Progress::Done)
}

/// The account the kernel acts as when it makes the rooms a module declares (`created_by` of
/// such a room).
const KERNEL_ACCOUNT: &str = "00000000-0000-0000-0000-000000000000";

/// The room `tpl/active` of 0.4, if it is still there: `Ok(Some((id, true)))`. The module no
/// longer declares it, so the kernel's `rooms()` need not name it any more: then it is the room
/// directly below `tpl` named `active` that the kernel made (`created_by` is the kernel, as for
/// every room a module declares). A room of that name below `tpl` that an account made is the
/// tenant's own: `Ok(Some((id, false)))`, never touched, only reported.
fn find_active_room(system: &dyn Host) -> Result<Option<(String, bool)>, String> {
    let rooms_ = system.rooms()?;
    if let Some(id) = rooms_.get(ACTIVE_ROOM).and_then(Value::as_str) {
        return Ok(Some((id.to_string(), true)));
    }
    let Some(tpl) = rooms_.get("tpl").and_then(Value::as_str) else {
        return Ok(None);
    };
    let mut found = vec![];
    for name in ["active", ACTIVE_ROOM] {
        for item in items(&system.query(ROOM, &json!({ "equals": { "name": name } }))?) {
            let Some(id) = item.get("id").and_then(Value::as_str) else {
                continue;
            };
            match system.get(id) {
                Ok(v) if rooms(&v).iter().any(|r| r == tpl) => {
                    let kernel =
                        v.get("created_by").and_then(Value::as_str) == Some(KERNEL_ACCOUNT);
                    // the kernel's room first, then by id
                    found.push((!kernel, id.to_string()));
                }
                Ok(_) => {}
                Err(e) if crate::error_id(&e).as_deref() == Some("object.not_found") => {}
                Err(e) => return Err(e),
            }
        }
    }
    found.sort();
    Ok(found.into_iter().next().map(|(other, id)| (id, !other)))
}

/// The room `tpl/active` of 0.4 (see [`find_active_room`]); a room of the tenant's of that name
/// is not it.
fn active_room_id(system: &dyn Host) -> Result<Option<String>, String> {
    Ok(find_active_room(system)?.and_then(|(id, ours)| ours.then_some(id)))
}

/// The first request of the transaction of a template of 0.4: edition 1 with the template's
/// technique, texts and file (by a content ticket), `legacyHash` (the template hash of 0.4, from
/// the state read), the assets moved over to it, placed in every room of the template but
/// `tpl/active`; an active template's edition numbered, frozen and in force, a retired one
/// retired as well, a draft left a draft; the template out of `tpl/active` and without its field
/// `status`. Checked first what the hooks at the end would refuse. Answers the operations, the
/// local name of the edition, its hash and whether it is published.
fn template_ops(
    system: &dyn Host,
    rooms_: &ModuleRooms,
    run: &Run,
    id: &str,
    view: &Value,
    ticket: Option<&str>,
) -> Result<(Vec<Value>, String, String, bool), String> {
    crate::series::assets(system, view)?;
    purpose_free(system, id, view)?;
    // 0.4 checked the technique only when a document was asked for: an edition that could not
    // be made with it is marked here, as checkEdition would refuse it
    let probe =
        json!({ "parts": [{ "type": EDITION, "attributes": legacy::template_technique(view) }] });
    if let Some((reason, description, hint)) =
        crate::series::technique_findings(&probe).into_iter().next()
    {
        return Err(crate::hooks::broken_template(id, reason, description, hint));
    }
    // the hash of exactly the state read; the request is guarded by its version
    let hash = legacy::template_hash(system, view)?;
    let status = legacy::template_status(view).unwrap_or("draft");
    let active = active_room_id(system)?;
    let here = rooms(view);
    let mut places: Vec<String> = here
        .iter()
        .filter(|r| Some(*r) != active.as_ref())
        .cloned()
        .collect();
    if places.is_empty() {
        places.push(rooms_.tpl.clone());
    }
    let local = format!("tpl-ed-{id}");
    let mut values = legacy::template_technique(view);
    values.insert("legacyHash".into(), json!(hash));
    let published = status == "active" || status == "retired";
    if published {
        values.insert("number".into(), json!(1));
    }
    let mut ops = vec![
        json!({ "op": "create", "ref": local, "room": places[0], "types": { EDITION: values } }),
        json!({ "op": "link", "reference": LINK_EDITION_TEMPLATE, "from": local, "to": id }),
    ];
    for r in &places[1..] {
        ops.push(json!({ "op": "place", "id": local, "room": r }));
    }
    for t in [TEXT_DESCRIPTION, TEXT_SAMPLE] {
        if has_text(view, t) {
            ops.push(
                json!({ "op": "text", "id": local, "textType": t, "content": system.text(id, t)? }),
            );
        }
    }
    if let Some(ticket) = ticket.filter(|_| has_content(view)) {
        let mut op = json!({ "op": "content", "id": local, "ticket": ticket });
        for k in ["mediaType", "filename"] {
            if let Some(v) = view
                .pointer(&format!("/content/{k}"))
                .filter(|v| !v.is_null())
            {
                op[k] = v.clone();
            }
        }
        ops.push(op);
    }
    // the assets move over to the edition
    for aid in refs(view, "assets") {
        // unlinked from the template first, then linked to the edition, in the same order: the
        // asset never has two wholes. Unlinking the optional whole neither deletes nor refuses
        // the part as long as the asset has a placement of its own, which every create gives it
        // (0.4 made assets in a room); one whose own placement was taken away by hand would lie
        // in no room in between (`object.last_room`): the order fails and the series is marked
        ops.push(json!({ "op": "unlink", "id": aid, "end": "template", "reference": LINK_ASSET_TEMPLATE }));
        ops.push(
            json!({ "op": "link", "reference": LINK_ASSET_EDITION, "from": aid, "to": local }),
        );
    }
    if published {
        ops.push(json!({ "op": "freeze", "id": local }));
        ops.push(
            json!({ "op": "link", "reference": LINK_TEMPLATE_CURRENT, "from": id, "to": local }),
        );
    }
    if status == "retired" {
        ops.push(json!({ "op": "attach", "id": id, "type": RETIRED,
            "values": { "retiredSince": run.now, "reason": "retired before 0.5" } }));
    }
    // the field of 0.4 goes: the series counts as brought over by its edition alone
    ops.push(json!({ "op": "update", "id": id, "types": { TEMPLATE: { "status": null } } }));
    if let Some(a) = &active
        && here.contains(a)
    {
        ops.push(json!({ "op": "remove", "id": id, "room": a }));
    }
    Ok((ops, local, hash, published))
}

/// `tpl.purpose_taken` when a series in use (brought over, not retired) shares a room and the
/// purpose with the template of 0.4 `id`; a retired template takes no purpose.
fn purpose_free(system: &dyn Host, id: &str, view: &Value) -> Result<(), String> {
    let Some(p) = attr(view, TEMPLATE, "purpose")
        .map(str::trim)
        .filter(|p| !p.is_empty())
    else {
        return Ok(());
    };
    if legacy::template_status(view) == Some("retired") {
        return Ok(());
    }
    let mine = rooms(view);
    for item in items(&system.query(TEMPLATE, &json!({ "equals": { "purpose": p } }))?) {
        let Some(other) = item.get("id").and_then(Value::as_str) else {
            continue;
        };
        if other == id {
            continue;
        }
        let Ok(ov) = system.get(other) else { continue };
        if !converted(&ov) || carries(&ov, RETIRED) {
            continue;
        }
        if rooms(&ov).iter().any(|r| mine.contains(r)) {
            return Err(error(
                "tpl.purpose_taken",
                "another template in use in this room has the same purpose",
                json!({ "template": id, "other": other, "purpose": p,
                    "hint": "give the template another purpose, then run upgradeStock with retryFailed" }),
            ));
        }
    }
    Ok(())
}

/// The edition of a series whose `legacyHash` is `hash`, with its view.
/// The published edition of `series` whose `legacyHash` is `hash`: frozen and numbered.
fn published_by_hash(system: &dyn Host, series: &Value, hash: &str) -> Option<(String, Value)> {
    edition_by_hash(system, series, hash).filter(|(_, v)| published(v))
}

/// Whether an edition is published: numbered (a draft never carries a number). Not read from
/// `frozen`: the kernel freezes at the end of the operation, so edition 1 made earlier in the
/// same call reads unfrozen.
fn published(edition: &Value) -> bool {
    crate::series::attr_number(edition).is_some()
}

fn edition_by_hash(system: &dyn Host, series: &Value, hash: &str) -> Option<(String, Value)> {
    crate::series::editions(system, series)
        .ok()?
        .into_iter()
        .find_map(|e| {
            let v = system.get(&e).ok()?;
            (attr(&v, EDITION, "legacyHash") == Some(hash)).then_some((e, v))
        })
}

/// The step `documents` for one document waiting for its rendering.
fn handle_rendering(system: &dyn Host, run: &mut Run, id: &str) -> Result<(), String> {
    let view = match system.get(id) {
        Ok(v) => v,
        Err(e) if crate::error_id(&e).as_deref() == Some("object.not_found") => return Ok(()),
        Err(e) => return Err(e),
    };
    // made in this version, or brought over already
    if !legacy::rendering_has_legacy(&view) {
        return Ok(());
    }
    let Some(series_id) = refs(&view, "template").into_iter().next() else {
        return Ok(());
    };
    let Ok(series) = system.get(&series_id) else {
        return Ok(());
    };
    // the template is not brought over (marked): the document waits for it
    if !converted(&series) {
        return Ok(());
    }
    let hash = legacy::rendering_hash(&view).unwrap_or("");
    let edition = edition_by_hash(system, &series, hash).map(|(e, v)| (e, published(&v)));
    let (ops, linked) = rendering_ops(system, &view, id, edition)?;
    system.order(&json!({ "ops": ops, "expectVersions": { id: version(&view) } }))?;
    if linked {
        run.report.documents_linked += 1;
    } else {
        run.report.documents_rejected += 1;
    }
    Ok(())
}

/// The operations that bring a waiting document of 0.4 over: it names `edition` (the edition
/// whose `legacyHash` is its template hash, and whether it is published), or gets `rejectedWith`
/// (`tpl.template_changed`, `tpl.no_current` for a template that was a draft, the error of a
/// rendering failed in 0.4). The second value: whether it names its edition.
fn rendering_ops(
    system: &dyn Host,
    view: &Value,
    id: &str,
    edition: Option<(String, bool)>,
) -> Result<(Vec<Value>, bool), String> {
    let view = view.clone();
    let published = edition.as_ref().filter(|(_, p)| *p).map(|(e, _)| e.clone());
    let mut values = legacy::clear_rendering_values();
    let mut ops = vec![];
    let mut detail: Option<String> = None;
    if let Some(f) = legacy::failure(&view).filter(|f| f.final_) {
        let old_id = f
            .error_id
            .clone()
            .unwrap_or_else(|| crate::parts::RENDER_FAILED.into());
        let text = legacy::error_text(system, &view, id).unwrap_or_default();
        let mut d: String = text.chars().take(OLD_ERROR_CHARS).collect();
        if text.chars().count() > OLD_ERROR_CHARS {
            d.push('…');
        }
        if d.trim().is_empty() {
            d = old_id.clone();
        }
        detail = Some(format!("{d} (attempts before the update: {})", f.attempts));
        values["rejectedWith"] = json!(old_id);
    } else if published.is_none() {
        if edition.is_some() {
            values["rejectedWith"] = json!("tpl.no_current");
            detail = Some(TEXT_WAS_DRAFT.into());
        } else {
            values["rejectedWith"] = json!("tpl.template_changed");
            detail = Some(TEXT_CHANGED.into());
        }
    }
    ops.push(json!({ "op": "update", "id": id, "types": { RENDERING: values } }));
    ops.extend(legacy::end_error_text(&view, id));
    if let Some(d) = &detail {
        ops.push(json!({ "op": "text", "id": id, "textType": TEXT_REJECTED, "content": d }));
    }
    let rejected = detail.is_some();
    if let (Some(e), false) = (
        &published,
        rejected && values["rejectedWith"] == json!("tpl.no_current"),
    ) {
        ops.push(json!({ "op": "link", "reference": LINK_RENDERING_EDITION, "from": id, "to": e }));
    }
    Ok((ops, published.is_some()))
}

/// The step `documents` for one document made in 0.4.
fn handle_generated(system: &dyn Host, run: &mut Run, id: &str) -> Result<(), String> {
    let view = match system.get(id) {
        Ok(v) => v,
        Err(e) if crate::error_id(&e).as_deref() == Some("object.not_found") => return Ok(()),
        Err(e) => return Err(e),
    };
    if !refs(&view, "edition").is_empty() {
        return Ok(());
    }
    if frozen(&view) {
        run.report.documents_frozen += 1;
        return Ok(());
    }
    let (Some(hash), Some(series_id)) = (
        legacy::generated_hash(&view),
        legacy::generated_template(&view),
    ) else {
        return Ok(());
    };
    let Ok(series) = system.get(&series_id) else {
        return Ok(());
    };
    match published_by_hash(system, &series, hash) {
        Some((e, _)) => {
            system.order(&json!({ "ops": [
                { "op": "link", "reference": LINK_GENERATED_EDITION, "from": id, "to": e }
            ], "expectVersions": { id: version(&view) } }))?;
            run.report.documents_linked += 1;
        }
        None => run.report.documents_kept += 1,
    }
    Ok(())
}

/// The step `openRuns` for one run.
fn handle_open_run(system: &dyn Host, run: &mut Run, id: &str) -> Result<(), String> {
    let view = match system.get(id) {
        Ok(v) => v,
        Err(e) if crate::error_id(&e).as_deref() == Some("object.not_found") => return Ok(()),
        Err(e) => return Err(e),
    };
    if carries(&view, RUN_REPORT)
        || carries(&view, RUN_PENDING)
        || attr(&view, RUN, "targetRoom").is_some()
    {
        return Ok(());
    }
    let mut count = 0usize;
    loop {
        let page = system.ends(id, END_RUN_DOCUMENTS, count as u32, 500)?;
        let n = items(&page).len();
        count += n;
        if n < 500 {
            break;
        }
    }
    let closed = legacy::run_cursor(&view).is_some_and(|c| c != "!complete");
    let mut ops = vec![
        json!({ "op": "attach", "id": id, "type": RUN_REPORT, "values": {
        "created": count, "outcome": if closed { "closed" } else { "created" }, "endedAt": run.now } }),
    ];
    if legacy::run_cursor(&view).is_some() {
        ops.push(json!({ "op": "update", "id": id, "types": { RUN: legacy::clear_run_cursor() } }));
    }
    if let Some(series) = refs(&view, "template")
        .into_iter()
        .next()
        .and_then(|t| system.get(&t).ok())
        && let Some(first) = crate::series::editions(system, &series)
            .unwrap_or_default()
            .into_iter()
            .find(|e| {
                system
                    .get(e)
                    .ok()
                    .is_some_and(|v| crate::series::attr_number(&v) == Some(1))
            })
    {
        ops.push(json!({ "op": "link", "reference": LINK_RUN_EDITION, "from": id, "to": first }));
    }
    system.order(&json!({ "ops": ops, "expectVersions": { id: version(&view) } }))?;
    run.report.runs_reported += 1;
    if closed {
        run.report.runs_closed += 1;
        if run.report.runs_closed_ids.len() < REPORT_IDS {
            run.report.runs_closed_ids.push(id.to_string());
        }
    }
    Ok(())
}

/// The profile the steps over `tpl/active` move from there to `tpl`.
const PROFILE_USER: &str = "tpl:user";
/// The holder reference of an assignment.
const LINK_HOLDER: &str = "base:Assignment.holder";
/// Assignments the steps over `tpl/active` read per page, with their values and holder.
const ASSIGNMENT_PAGE: u32 = 100;
/// Pages of the `tpl:user` assignments at `tpl` read for the check against duplicates, at most.
const TPL_ASSIGNMENT_PAGES: usize = 200;
/// `tpl:user` assignments at `tpl` read per page.
const TPL_ASSIGNMENT_PAGE: u32 = 500;

/// The `tpl:user` assignments at `tpl` that cover a holder, by (holder, mask), with their id
/// (`None` for one created in this call).
type Covering = BTreeMap<(String, Option<String>), Option<String>>;

/// What the steps over `tpl/active` did with its assignments in this call.
#[derive(Default)]
struct ActiveTally {
    /// `tpl:user` assignments moved to `tpl`; of them, those whose holder had the same
    /// assignment at `tpl` already (nothing created, the old one ended).
    moved: u64,
    existing: u64,
    /// Assignments of other modules' profiles ended, by profile, and their first ids.
    ended: u64,
    ended_profiles: BTreeMap<String, u64>,
    ended_ids: Vec<String>,
    /// Assignments of other profiles of this module left in place (`tpl:author`, …), by profile.
    left: u64,
    left_profiles: BTreeMap<String, u64>,
    /// Assignments not moved or ended: the first as `{id, profile, reason}`.
    refused: u64,
    refused_items: Vec<Value>,
    /// The assignments counted under `left` or `refused` in this call: both steps read what
    /// stays, it counts once.
    seen: BTreeSet<String>,
}

impl ActiveTally {
    /// Whether `id` is counted for the first time in this call.
    fn first(&mut self, id: &str) -> bool {
        self.seen.insert(id.to_string())
    }

    fn refuse(&mut self, id: &str, profile: &str, reason: &str) {
        if !self.first(id) {
            return;
        }
        self.refused += 1;
        if self.refused_items.len() < MAX_FAILED_IDS {
            self.refused_items
                .push(json!({ "id": id, "profile": profile, "reason": reason }));
        }
    }

    fn leave(&mut self, id: &str, profile: &str) {
        if !self.first(id) {
            return;
        }
        self.left += 1;
        *self.left_profiles.entry(profile.to_string()).or_insert(0) += 1;
    }

    fn end(&mut self, id: &str, profile: &str) {
        self.ended += 1;
        *self.ended_profiles.entry(profile.to_string()).or_insert(0) += 1;
        if self.ended_ids.len() < MAX_FAILED_IDS {
            self.ended_ids.push(id.to_string());
        }
    }

    fn is_empty(&self) -> bool {
        self.moved == 0 && self.ended == 0 && self.left == 0 && self.refused == 0
    }

    /// `v` with the counters that are not zero.
    fn add_to(&self, mut v: Value) -> Value {
        if self.moved > 0 {
            v["moved"] = json!(self.moved);
        }
        if self.existing > 0 {
            v["existing"] = json!(self.existing);
        }
        if self.ended > 0 {
            v["ended"] = json!(self.ended);
            v["endedProfiles"] = json!(self.ended_profiles);
            v["endedIds"] = json!(self.ended_ids);
        }
        if self.left > 0 {
            v["left"] = json!(self.left);
            v["leftProfiles"] = json!(self.left_profiles);
        }
        if self.refused > 0 {
            v["refused"] = json!({ "count": self.refused, "items": self.refused_items });
        }
        v
    }
}

/// An assignment as `get` (or `query` with `references`) reads it.
struct OldAssignment {
    profile: String,
    profile_rooms: bool,
    /// `read`, or `None` for no mask.
    mask: Option<String>,
    origin: String,
    holders: Vec<String>,
}

impl OldAssignment {
    /// The values of the view of an assignment; `None` when the part cannot be read.
    fn of(view: &Value) -> Option<OldAssignment> {
        let p = part(view, ASSIGNMENT)?;
        let text = |k: &str| p.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        Some(OldAssignment {
            profile: text("profile"),
            profile_rooms: p.get("profileRooms").and_then(Value::as_bool) == Some(true),
            mask: Some(text("mask")).filter(|m| !m.is_empty()),
            origin: text("origin"),
            holders: refs(view, "holder"),
        })
    }

    /// A `tpl:user` with the mask `read`: the steps move these after all others, so that an
    /// assignment without a mask moved first covers them.
    fn masked_user(&self) -> bool {
        self.profile == PROFILE_USER && self.mask.is_some()
    }

    /// A `tpl:user` at `tpl` that covers its one holder: made by a person or an administrator
    /// (no origin) or by this module (`module:tpl`), not by a rule (which may end it), not by
    /// another module, not the copy of an invited agent; without the profile's rooms.
    fn covering(&self) -> Option<&str> {
        let made = self.origin.is_empty() || self.origin == "module:tpl";
        match self.holders.as_slice() {
            [h] if made && self.profile == PROFILE_USER && !self.profile_rooms => Some(h),
            _ => None,
        }
    }
}

/// What the steps over `tpl/active` do with one of its assignments.
enum Way {
    /// `tpl:user`: the same assignment at `tpl` for the same holder, the old one ended.
    Move(String),
    /// A profile of another module (or of the kernel): ended, where the kernel lets the carrier.
    End,
    /// Another profile of this module (`tpl:author`, …): left in place, the room stays.
    Leave,
    /// Not tried: `delegated` (the copy of an invited agent), `profile` (none named), `rule` (a
    /// rule made it), `profileRooms`, `holder` (none or several readable). The room stays.
    Refuse(&'static str),
}

/// The assignment `id` as `get` reads it; `None` when it is gone.
fn read_assignment(system: &dyn Host, id: &str) -> Result<Option<OldAssignment>, String> {
    match system.get(id) {
        Ok(v) => Ok(OldAssignment::of(&v)),
        Err(e) if crate::error_id(&e).as_deref() == Some("object.not_found") => Ok(None),
        Err(e) => Err(e),
    }
}

fn classify(a: &OldAssignment) -> Way {
    if a.origin == "agentCopy" {
        Way::Refuse("delegated")
    } else if a.profile.is_empty() {
        // nothing to tell what it grants: never ended blindly
        Way::Refuse("profile")
    } else if a.origin.starts_with("rule:") {
        // the rule's: it ends when the rule no longer holds
        Way::Refuse("rule")
    } else if a.profile_rooms {
        Way::Refuse("profileRooms")
    } else if a.profile == PROFILE_USER {
        match a.holders.as_slice() {
            [h] => Way::Move(h.clone()),
            _ => Way::Refuse("holder"),
        }
    } else if a.profile.starts_with("tpl:") {
        // a later version moves them, once the kernel moves an assignment of the module's own
        // profiles as one operation; ending `tpl:author` here would take its holder's rights
        // away
        Way::Leave
    } else {
        Way::End
    }
}

/// The reason in the parameters of a kernel error (`params.reason`), if any.
pub(crate) fn reason_of(e: &str) -> Option<String> {
    serde_json::from_str::<Value>(e)
        .ok()?
        .get("params")?
        .get("reason")?
        .as_str()
        .map(String::from)
}

/// Errors of the steps over `tpl/active` that concern the whole call: a lock on the room tree,
/// a busy tenant, the module held, a missing right of the carrier (`rights.denied` without the
/// reason `delegated`), a missing room. Passed on unchanged. Every other error is a refusal of
/// the one assignment (`grant.reserved`, `grant.beyond_own`, `grant.agent_reserved`, `seat.…`,
/// `lock.held`, `rights.denied` with `reason: delegated` for a holder that is an invited agent,
/// an unreadable holder, …).
pub(crate) fn active_whole_call(e: &str) -> bool {
    if reason_of(e).as_deref() == Some("delegated") {
        return false;
    }
    let Some(id) = crate::error_id(e) else {
        return false;
    };
    id == "order.retry"
        || id == "tenant.busy"
        || id == "rights.denied"
        || id == "placement.denied"
        || id == "placement.no_target"
        || id.starts_with("module.")
        || id.starts_with("room.")
        || id.starts_with("config.")
}

/// The phase of a step over `tpl/active` its `after` names, and the last assignment read in
/// it: `a:<id>` every assignment but the masked `tpl:user`, `m:<id>` those, `end` the room.
fn active_phase(after: Option<&str>) -> (char, Option<&str>) {
    match after {
        None => ('a', None),
        Some("end") => ('e', None),
        Some(s) => {
            let (phase, rest) = s.split_at(s.find(':').map_or(0, |i| i + 1));
            let phase = if phase == "m:" { 'm' } else { 'a' };
            (phase, Some(rest).filter(|r| !r.is_empty()))
        }
    }
}

/// The `tpl:user` assignments directly at `tpl` that cover a holder (see
/// [`OldAssignment::covering`]), by (holder, mask), read once per call: only that profile, with
/// values and holder in the query.
fn tpl_users<'a>(
    system: &dyn Host,
    tpl: &str,
    run: &'a mut Run,
) -> Result<&'a mut Covering, String> {
    if run.tpl_users.is_none() {
        let mut out = BTreeMap::new();
        let mut after: Option<String> = None;
        for _ in 0..TPL_ASSIGNMENT_PAGES {
            let mut q = json!({ "room": tpl, "where": format!("profile = '{PROFILE_USER}'"),
                "references": true, "limit": TPL_ASSIGNMENT_PAGE });
            if let Some(a) = &after {
                q["after"] = json!(a);
            }
            let page = system.query(ASSIGNMENT, &q)?;
            for item in items(&page) {
                let Some(id) = item.get("id").and_then(Value::as_str) else {
                    continue;
                };
                let Some(a) = OldAssignment::of(&item) else {
                    continue;
                };
                if let Some(h) = a.covering() {
                    out.insert((h.to_string(), a.mask.clone()), Some(id.to_string()));
                }
            }
            match page
                .get("next")
                .and_then(Value::as_str)
                .filter(|n| !n.is_empty() && after.as_deref() != Some(*n))
            {
                Some(n) => after = Some(n.to_string()),
                None => break,
            }
        }
        run.tpl_users = Some(out);
    }
    Ok(run.tpl_users.as_mut().expect("read above"))
}

/// Whether `holder` has a `tpl:user` at `tpl` that covers one with `mask` (the same mask, or
/// none). One read at the start of the call is read again before the old assignment ends on its
/// strength alone: one gone since, or no longer covering, does not count.
fn covered(
    system: &dyn Host,
    tpl: &str,
    run: &mut Run,
    holder: &str,
    mask: &Option<String>,
) -> Result<bool, String> {
    let mut keys = vec![(holder.to_string(), None)];
    if mask.is_some() {
        keys.push((holder.to_string(), mask.clone()));
    }
    for key in keys {
        let Some(id) = tpl_users(system, tpl, run)?.get(&key).cloned() else {
            continue;
        };
        let Some(id) = id else {
            // created in this call
            return Ok(true);
        };
        let still = read_assignment(system, &id)?
            .is_some_and(|a| a.covering() == Some(holder) && a.mask == key.1);
        if still {
            return Ok(true);
        }
        tpl_users(system, tpl, run)?.remove(&key);
    }
    Ok(false)
}

/// Moves one `tpl:user` assignment to `tpl` (create, holder link and the old one's delete in one
/// order; only the delete when the holder has the same assignment there, or one without a mask),
/// or ends one of another module's profiles.
fn move_or_end(
    system: &dyn Host,
    rooms_: &ModuleRooms,
    run: &mut Run,
    id: &str,
    a: &OldAssignment,
    holder: Option<&str>,
) -> Result<(), String> {
    let Some(holder) = holder else {
        system.order(&json!([{ "op": "delete", "id": id }]))?;
        run.active.end(id, &a.profile);
        return Ok(());
    };
    let exists = covered(system, &rooms_.tpl, run, holder, &a.mask)?;
    let mut ops = vec![];
    if !exists {
        let local = format!("tpl-user-{id}");
        let mut values = json!({ "profile": PROFILE_USER });
        if let Some(m) = &a.mask {
            values["mask"] = json!(m);
        }
        ops.push(json!({ "op": "create", "ref": local, "room": rooms_.tpl,
            "types": { ASSIGNMENT: values } }));
        ops.push(json!({ "op": "link", "reference": LINK_HOLDER, "from": local, "to": holder }));
    }
    ops.push(json!({ "op": "delete", "id": id }));
    system.order(&Value::Array(ops))?;
    if !exists {
        tpl_users(system, &rooms_.tpl, run)?.insert((holder.to_string(), a.mask.clone()), None);
    }
    run.active.moved += 1;
    if exists {
        run.active.existing += 1;
    }
    Ok(())
}

/// The answer of a call that stops within a step over `tpl/active`: its counters, `open`.
fn active_stop(run: &mut Run) -> bool {
    run.report.active_room = Some(run.active.add_to(json!({ "open": true })));
    true
}

/// The steps over `tpl/active`. `activeAssignments` runs before the series leave the room, so
/// that no holder of `tpl:user` there is without the series for a moment: the assignments in the
/// order of their ids, first all but the masked `tpl:user`, then those; `tpl:user` moves to
/// `tpl`, another module's profile ends, another profile of this module stays (see
/// [`classify`]). `activeRoom`, after the series left, does the same over what is left (nothing
/// but what stays, after a run that went through `activeAssignments`; everything, for a run that
/// began with a `next` of a version without that step), then deletes the room when it holds
/// nothing. `after` keeps the last assignment read, so what stays is read once per step. Only
/// moves and ends count against `limit`; the deadline stops the call once it moved or read
/// something. A refusal of the kernel fails the call (`tpl.upgrade_object_failed`, `skip`); the
/// call with that `next` marks the assignment (a lock held for the moment: no mark) and stops
/// after it, so `skip` never holds more than the one assignment of this step. A room below `tpl`
/// named `active` that the kernel did not make is not touched. Answers whether the call stops
/// here.
#[allow(clippy::too_many_arguments)]
fn active_room_step(
    system: &dyn Host,
    rooms_: &ModuleRooms,
    run: &mut Run,
    cursor: &mut Cursor,
    start: &Cursor,
    used: &mut usize,
    pages: &mut usize,
    handled: &mut usize,
) -> Result<bool, String> {
    let step = cursor.step;
    let room = match find_active_room(system)? {
        None => return Ok(false),
        Some((id, false)) => {
            if step == Step::ActiveRoom {
                run.report.active_room = Some(json!({ "removed": true, "unconfirmed": id }));
            }
            return Ok(false);
        }
        Some((id, true)) => id,
    };
    let mut passed = false;
    // an assignment read in this call: the deadline may stop it from here on
    let mut read = false;
    let late = |run: &Run, handled: usize, read: bool| {
        (handled > 0 || read) && system.clock_ms().saturating_sub(run.began) >= DEADLINE_MS
    };
    loop {
        let (phase, after) = active_phase(cursor.after.as_deref());
        if phase == 'e' {
            break;
        }
        if *pages >= PAGES_PER_CALL || late(run, *handled, read) {
            return Ok(active_stop(run));
        }
        let mut q = json!({ "room": room, "references": true, "limit": ASSIGNMENT_PAGE });
        if let Some(a) = after {
            q["after"] = json!(a);
        }
        let page = system.query(ASSIGNMENT, &q)?;
        *pages += 1;
        let list = items(&page);
        let ids: Vec<String> = list
            .iter()
            .filter_map(|o| o.get("id").and_then(Value::as_str).map(String::from))
            .collect();
        let marked: BTreeSet<String> = marked_among(system, &ids)?
            .into_iter()
            .filter(|i| !run.cleared.contains(i))
            .collect();
        for item in &list {
            let Some(id) = item.get("id").and_then(Value::as_str) else {
                continue;
            };
            // out of time: stop before the next assignment, the next call reads on after the last
            if late(run, *handled, read) {
                return Ok(active_stop(run));
            }
            if let Some(a) = OldAssignment::of(item).filter(|a| a.masked_user() == (phase == 'm')) {
                let is_marked = marked.contains(id) || run.marked.contains(id);
                if let Some(k) = cursor.take_skip(id) {
                    pass_failed(system, &rooms_.tpl, run, start, step, &k, is_marked)?;
                    let cause = if k.cause.is_empty() {
                        "unknown"
                    } else {
                        &k.cause
                    };
                    run.active.refuse(id, &a.profile, cause);
                    passed = true;
                } else if is_marked {
                    // counted once per call, though both steps read it
                    if !run.active.seen.contains(id) {
                        run.report.fail(id);
                    }
                    run.active.refuse(id, &a.profile, "marked");
                } else {
                    let holder = match classify(&a) {
                        Way::Refuse(reason) => {
                            run.active.refuse(id, &a.profile, reason);
                            None
                        }
                        Way::Leave => {
                            run.active.leave(id, &a.profile);
                            None
                        }
                        Way::End => Some(None),
                        Way::Move(h) => Some(Some(h)),
                    };
                    if let Some(holder) = holder {
                        // a move or an end: only within the budget
                        if *used >= run.limit {
                            return Ok(active_stop(run));
                        }
                        let split = crate::blocked::split(
                            system,
                            std::slice::from_ref(&id.to_string()),
                            &[],
                        )?;
                        if split.held.is_empty() {
                            match move_or_end(system, rooms_, run, id, &a, holder.as_deref()) {
                                Ok(()) => {}
                                Err(e) if active_whole_call(&e) => return Err(e),
                                Err(e) => return Err(object_failed(start, step, id, e)),
                            }
                        } else {
                            run.report.hold(step, &split.held);
                        }
                        *used += 1;
                        *handled += 1;
                    }
                }
            }
            cursor.after = Some(format!("{phase}:{id}"));
            read = true;
            // the call that passed over the assignments the call before failed at stops after the
            // last of them: their marks are written, and the next call begins after them
            if passed && !cursor.skip.iter().any(|k| k.step == step) {
                return Ok(active_stop(run));
            }
        }
        match page
            .get("next")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        {
            Some(n) if ids.is_empty() => cursor.after = Some(format!("{phase}:{n}")),
            Some(_) => {}
            None if phase == 'a' => cursor.after = Some("m:".into()),
            None => cursor.after = Some("end".into()),
        }
    }
    if step == Step::ActiveRoom {
        active_room_end(system, run, &room)?;
    } else if !run.active.is_empty() {
        run.report.active_room = Some(run.active.add_to(json!({ "open": true })));
    }
    Ok(false)
}

/// The end of the step `activeRoom`: the room goes when it holds nothing (no assignment, no
/// object, no room below it) and the kernel's trial does not refuse; else it stays, with what
/// holds it.
fn active_room_end(system: &dyn Host, run: &mut Run, room: &str) -> Result<(), String> {
    let page = system.room_children(room, ROOM_PAGE, "")?;
    let objects: Vec<Value> = page
        .get("objects")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let assignments = objects
        .iter()
        .filter(|o| types_of(o) == [ASSIGNMENT])
        .count();
    let others = objects.len() - assignments;
    let below = page
        .get("rooms")
        .and_then(Value::as_array)
        .is_some_and(|r| !r.is_empty());
    let more = page
        .get("next")
        .and_then(Value::as_str)
        .is_some_and(|n| !n.is_empty());
    if others > 0 || assignments > 0 || below || more {
        let mut v = json!({ "kept": true, "assignments": assignments, "objects": others });
        if more {
            v["more"] = json!(true);
        }
        run.report.active_room = Some(run.active.add_to(v));
        return Ok(());
    }
    if !held_room(system, run, Step::ActiveRoom, room, &[])? {
        run.report.active_room = Some(
            run.active
                .add_to(json!({ "kept": true, "assignments": 0, "objects": 0, "held": true })),
        );
        return Ok(());
    }
    system.order(&json!([{ "op": "delete", "id": room }]))?;
    run.report.active_room = Some(run.active.add_to(json!({ "removed": true })));
    Ok(())
}

/// The room `tpl/active` in the last call of a dry run: what the steps over it would do with the
/// first page of its assignments, read only. The trial transactions of the dry run are rolled
/// back, so the series of 0.4 and their assets still lie in the room: they are not counted in
/// `objects` (the step `templates` takes them out). `wouldEnd` and `wouldRemove` are upper
/// bounds: refusals only the kernel speaks (`grant.…` for a profile with rights the carrier does
/// not hold, an agent as holder whose assignment a person made) are not foreseen.
fn active_room_dry(system: &dyn Host, run: &mut Run) -> Result<(), String> {
    let room = match find_active_room(system)? {
        None => return Ok(()),
        Some((id, false)) => {
            run.report.active_room = Some(json!({ "dryRun": true, "unconfirmed": id }));
            return Ok(());
        }
        Some((id, true)) => id,
    };
    let page = system.query(
        ASSIGNMENT,
        &json!({ "room": room, "references": true, "limit": ASSIGNMENT_PAGE }),
    )?;
    let list = items(&page);
    let ids: Vec<String> = list
        .iter()
        .filter_map(|o| o.get("id").and_then(Value::as_str).map(String::from))
        .collect();
    let marked = marked_among(system, &ids)?;
    let (mut moves, mut ends, mut leaves, mut refuses) = (0u64, 0u64, 0u64, 0u64);
    let mut end_profiles: BTreeMap<String, u64> = BTreeMap::new();
    let mut leave_profiles: BTreeMap<String, u64> = BTreeMap::new();
    for item in &list {
        let Some(a) = OldAssignment::of(item) else {
            continue;
        };
        if item
            .get("id")
            .and_then(Value::as_str)
            .is_some_and(|id| marked.contains(id))
        {
            refuses += 1;
            continue;
        }
        match classify(&a) {
            Way::Move(_) => moves += 1,
            Way::End => {
                ends += 1;
                *end_profiles.entry(a.profile).or_insert(0) += 1;
            }
            Way::Leave => {
                leaves += 1;
                *leave_profiles.entry(a.profile).or_insert(0) += 1;
            }
            Way::Refuse(_) => refuses += 1,
        }
    }
    let children = system.room_children(&room, ROOM_PAGE, "")?;
    let objects = children
        .get("objects")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|o| {
            let t = types_of(o);
            t != [ASSIGNMENT]
                && !t
                    .iter()
                    .any(|t| t == TEMPLATE || t == RETIRED || t == ASSET)
        })
        .count();
    let below = children
        .get("rooms")
        .and_then(Value::as_array)
        .is_some_and(|r| !r.is_empty());
    let more = page
        .get("next")
        .and_then(Value::as_str)
        .is_some_and(|n| !n.is_empty())
        || children
            .get("next")
            .and_then(Value::as_str)
            .is_some_and(|n| !n.is_empty());
    let mut v = json!({ "dryRun": true, "wouldMove": moves, "wouldEnd": ends,
        "wouldEndProfiles": end_profiles, "wouldLeave": leaves, "wouldLeaveProfiles": leave_profiles,
        "wouldRefuse": refuses, "objects": objects,
        "wouldRemove": objects == 0 && !below && leaves == 0 && refuses == 0 && !more });
    if below {
        v["rooms"] = json!(true);
    }
    if more {
        v["more"] = json!(true);
    }
    run.report.active_room = Some(v);
    Ok(())
}

/// Whether a room may go with its `assignments` now: nothing points at them, and the kernel's
/// trial does not refuse (`blockers`). What holds it is noted in the report; an error that
/// concerns the whole call (`order.retry`, `rights.…`, `module.…`) stops the step.
fn held_room(
    system: &dyn Host,
    run: &mut Run,
    step: Step,
    room: &str,
    assignments: &[String],
) -> Result<bool, String> {
    let ids: Vec<String> = assignments
        .iter()
        .cloned()
        .chain(std::iter::once(room.to_string()))
        .collect();
    Ok(match crate::blocked::together(system, room, &ids, &[])? {
        None => true,
        Some(h) => {
            run.report.hold(step, &[h]);
            false
        }
    })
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
            json!({ "op": "create", "ref": "tpl-cfg", "room": rooms.tpl, "types": { CONFIG: { "dataOperations": ops_list } } })
        }
    }];
    // settings live references point at stay (merged again by the next call, which changes
    // nothing)
    let split = crate::blocked::split(system, &settings, &[])?;
    run.report.hold(Step::Config, &split.held);
    for s in &split.free {
        ops.push(json!({ "op": "delete", "id": s }));
    }
    system.order(&Value::Array(ops))?;
    run.report.config_merged += settings.len() as u64;
    run.report.config_removed += split.free.len() as u64;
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

/// What holds a job back from its delete, asked before anything of it is written: `None` when
/// nothing does (or the job is gone), else the error id of the mark (`tpl.referenced`, or the
/// refusal of the kernel's trial such as `blockers.unavailable`). An error that says nothing about
/// the job is passed on.
fn job_held(system: &dyn Host, id: &str) -> Result<Option<String>, String> {
    Ok(
        match crate::blocked::together(system, id, &[id.to_string()], &[])? {
            None => None,
            // gone since the listing: `handle_job` finds nothing to do
            Some(h) if h.reason == "object.not_found" => None,
            Some(h) => Some(h.reason),
        },
    )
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
    // a task on the job of 0.2 goes first, with its marker
    let delete = delete_ops(&view, id);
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
                    .map(|v| refs(&v, END_RUN_DOCUMENTS).contains(&doc))
                    .unwrap_or(false);
                if !linked {
                    ops.push(json!({ "op": "link", "reference": LINK_RUN_DOCUMENTS, "from": r, "to": doc }));
                }
            }
            ops.extend(delete);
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
                system.order(&guard(delete))?;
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
            let mut values = job_rendering_values(
                Some(&Failure {
                    attempts: attr_i64(&view, JOB, "attempts").unwrap_or(0),
                    error_id: attr(&view, JOB, "errorId").map(String::from),
                    final_: false,
                }),
                attr(&view, JOB, "templateHash").unwrap_or(""),
            );
            values["worker"] = json!(attr(&view, JOB, "worker").unwrap_or(WORKER));
            values["requestedAt"] = json!(requested_at);
            if let Some(h) = attr(&view, JOB, "dataHash") {
                values["dataHash"] = json!(h);
            }
            let local = format!("tpl-doc-{id}");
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
            ops.extend(delete);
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
            system.order(&guard(delete))?;
            run.report.jobs_dropped_failed += 1;
        }
        _ => {
            system.order(&guard(delete))?;
            run.report.jobs_dropped_incomplete += 1;
        }
    }
    Ok(true)
}

/// The sections of the step `report`, in order, with the type each reads.
const REPORT_SECTIONS: [(&str, &str); 6] = [
    ("marks", UPGRADE_FAILURE),
    ("jobs", JOB),
    ("renderings", RENDERING),
    ("templates", TEMPLATE),
    ("generated", GENERATED),
    ("runs", RUN),
];
/// Pairs of room and purpose the section `templates` keeps across calls; beyond, a shared
/// purpose of further pairs is not named.
const REPORT_PURPOSES: usize = 1000;

/// The counts of the step `report` so far: `{"section", "jobsLeft", "jobsFrozen", "rooms",
/// "roomsMore", "templatesLeft", "purposes", "duplicate", "docsLeft", "docsConverted",
/// "closed", "closedIds"}`.
fn new_count() -> Value {
    json!({ "section": "marks", "jobsLeft": 0, "jobsFrozen": 0, "rooms": [], "roomsMore": false,
        "templatesLeft": 0, "purposes": {}, "duplicate": [], "docsLeft": 0, "docsConverted": 0,
        "closed": 0, "closedIds": [] })
}

fn bump(c: &mut Value, key: &str) {
    c[key] = json!(c[key].as_u64().unwrap_or(0) + 1);
}

fn push_id(c: &mut Value, key: &str, id: &str) {
    if let Some(a) = c[key].as_array_mut()
        && a.len() < REPORT_IDS
        && !a.iter().any(|i| i == id)
    {
        a.push(json!(id));
    }
}

/// Counts one object of the section `section` of the step `report`.
fn count_one(
    system: &dyn Host,
    section: &str,
    view: &Value,
    id: &str,
    c: &mut Value,
    tally: &mut Tally,
) -> Result<(), String> {
    match section {
        "marks" => {
            if let Some(o) = attr(view, UPGRADE_FAILURE, "objectId") {
                tally.failed += 1;
                if tally.ids.len() < MAX_FAILED_IDS && !tally.ids.iter().any(|i| i == o) {
                    tally.ids.push(o.to_string());
                }
                if attr(view, UPGRADE_FAILURE, "step") == Some(Step::Jobs.name()) {
                    tally.jobs += 1;
                }
                if matches!(
                    attr(view, UPGRADE_FAILURE, "step"),
                    Some("templates" | "documents")
                ) {
                    tally.series += 1;
                }
            }
        }
        "jobs" => {
            bump(c, "jobsLeft");
            if frozen(view) {
                bump(c, "jobsFrozen");
            }
        }
        "renderings" => {
            // where documents wait, and whether they are brought over
            if let Some(room) = rooms(view).into_iter().next() {
                // failed: the kernel's failure is attached, or the document failed for good in 0.4
                let failed = carries(view, RENDERING_FAILURE) || failed_for_good(view);
                let slot = if failed { 2 } else { 1 };
                let list = c["rooms"].as_array_mut().expect("rooms");
                let full = list.len() == REPORT_ROOMS;
                match list.iter_mut().find(|r| r[0] == json!(room)) {
                    Some(r) => r[slot] = json!(r[slot].as_u64().unwrap_or(0) + 1),
                    None if full => c["roomsMore"] = json!(true),
                    None => list.push(json!([room, u64::from(!failed), u64::from(failed)])),
                }
            }
            let open =
                refs(view, "edition").is_empty() && attr(view, RENDERING, "rejectedWith").is_none();
            bump(c, if open { "docsLeft" } else { "docsConverted" });
        }
        "templates" => {
            if !converted(view) {
                bump(c, "templatesLeft");
            }
            if carries(view, RETIRED) || legacy::template_status(view) == Some("retired") {
                return Ok(());
            }
            if let Some(p) = attr(view, TEMPLATE, "purpose")
                .map(str::trim)
                .filter(|p| !p.is_empty())
            {
                for room in rooms(view) {
                    let key = format!("{room}\n{p}");
                    match c["purposes"]
                        .get(&key)
                        .and_then(Value::as_str)
                        .map(String::from)
                    {
                        Some(first) if first != id => {
                            push_id(c, "duplicate", &first);
                            push_id(c, "duplicate", id);
                        }
                        Some(_) => {}
                        None => {
                            let full =
                                c["purposes"].as_object().map_or(0, Map::len) >= REPORT_PURPOSES;
                            if !full {
                                c["purposes"][&key] = json!(id);
                            }
                        }
                    }
                }
            }
        }
        "generated" => {
            let open = refs(view, "edition").is_empty()
                && !frozen(view)
                && legacy::generated_hash(view).is_some_and(|h| {
                    legacy::generated_template(view)
                        .and_then(|t| system.get(&t).ok())
                        .and_then(|s| published_by_hash(system, &s, h))
                        .is_some()
                });
            bump(c, if open { "docsLeft" } else { "docsConverted" });
        }
        "runs" if attr(view, RUN_REPORT, "outcome") == Some("closed") => {
            bump(c, "closed");
            push_id(c, "closedIds", id);
        }
        _ => {}
    }
    Ok(())
}

/// The step `report`, in sections (marks, jobs, waiting documents, series, made documents, runs),
/// each read page by page to its end without a limit of count. A call reads nothing more once
/// [`DEADLINE_MS`] passed and goes on in the next one from the last object it counted; the last
/// call adds what is left of the stock ([`stock_of`]).
fn report(system: &dyn Host, run: &mut Run, mut cursor: Cursor) -> Result<Option<Cursor>, String> {
    let mut tally = cursor.tally.take().unwrap_or_default();
    let mut c = cursor.count.take().unwrap_or_else(new_count);
    let mut reads = 0usize;
    let late = |system: &dyn Host, reads: usize| {
        reads > 0 && system.clock_ms().saturating_sub(run.began) >= DEADLINE_MS
    };
    loop {
        let section = c["section"].as_str().unwrap_or("").to_string();
        let Some(n) = REPORT_SECTIONS.iter().position(|(s, _)| *s == section) else {
            run.stock = Some(stock_of(system, &c, &tally)?);
            run.tally = Some(tally);
            return Ok(None);
        };
        let type_ = REPORT_SECTIONS[n].1;
        if late(system, reads) {
            cursor.tally = Some(tally);
            cursor.count = Some(c);
            return Ok(Some(cursor));
        }
        let mut q = json!({ "where": "", "limit": MARKS_PER_PAGE });
        if let Some(a) = &cursor.after {
            q["after"] = json!(a);
        }
        let page = system.query(type_, &q)?;
        reads += 1;
        for o in items(&page) {
            let Some(id) = o.get("id").and_then(Value::as_str) else {
                continue;
            };
            if late(system, reads) {
                cursor.tally = Some(tally);
                cursor.count = Some(c);
                return Ok(Some(cursor));
            }
            // a query names ids only: read the object
            let view = match part(&o, type_) {
                Some(_) if section == "marks" => o.clone(),
                _ => match system.get(id) {
                    Ok(v) => v,
                    // gone since the page was read
                    Err(e) if crate::error_id(&e).as_deref() == Some("object.not_found") => {
                        cursor.after = Some(id.to_string());
                        continue;
                    }
                    Err(e) => return Err(e),
                },
            };
            reads += 1;
            count_one(system, &section, &view, id, &mut c, &mut tally)?;
            cursor.after = Some(id.to_string());
        }
        match page
            .get("next")
            .and_then(Value::as_str)
            .filter(|n| !n.is_empty())
        {
            Some(next) => cursor.after = Some(next.to_string()),
            None => {
                c["section"] = json!(REPORT_SECTIONS.get(n + 1).map_or("done", |(s, _)| *s));
                cursor.after = None;
            }
        }
    }
}

/// What is left of the stock, from the full counts of the step `report`: the jobs (whether the
/// type `tpl:Job` can go), the rooms where documents wait for their rendering (where the tenant
/// assigns `tpl:issuer`), the series and documents left, the closed runs, the room `tpl/active`;
/// `stock` is `"converted"` once nothing is left.
fn stock_of(system: &dyn Host, c: &Value, tally: &Tally) -> Result<Value, String> {
    let n = |k: &str| c[k].as_u64().unwrap_or(0);
    // `frozen` is a part of `left`: a frozen job is taken apart like any other by a further run
    // (the kernel deletes frozen objects since 0.13.0-alpha.2), it holds the type only as long as
    // it is left; the count stays in the answer for its readers
    let j = json!({ "left": n("jobsLeft"), "frozen": n("jobsFrozen"), "marked": tally.jobs });
    let free = n("jobsLeft") == 0 && tally.jobs == 0;
    let rooms: Vec<Value> = c["rooms"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|r| json!({ "room": r[0], "open": r[1], "failed": r[2] }))
        .collect();
    let mut r = json!({ "rooms": rooms });
    if c["roomsMore"] == true {
        r["more"] = json!(true);
    }
    let active = active_left(system)?;
    let converted_all = n("templatesLeft") == 0 && n("docsLeft") == 0 && tally.series == 0;
    Ok(json!({
        "jobs": j,
        "jobType": if free { "free" } else { "held" },
        "renderingRooms": r,
        "templates": { "left": n("templatesLeft"), "duplicatePurpose": c["duplicate"],
            "marked": tally.series },
        "documentsLeft": { "left": n("docsLeft"), "converted": n("docsConverted") },
        "runsClosed": { "closed": n("closed"), "ids": c["closedIds"] },
        "activeRoom": active,
        "stock": if converted_all { "converted" } else { "open" },
    }))
}

/// What is left of the room `tpl/active`, for the last answer of a run: `{"removed": true}`, or
/// `{"kept": true, "room", "assignments", "profiles", "more"?}` with the assignments still at
/// the room by profile (one page of them). A room of the tenant's of that name is named in
/// `unconfirmed`.
fn active_left(system: &dyn Host) -> Result<Value, String> {
    let room = match find_active_room(system)? {
        None => return Ok(json!({ "removed": true })),
        Some((id, false)) => return Ok(json!({ "removed": true, "unconfirmed": id })),
        Some((id, true)) => id,
    };
    let page = system.query(
        ASSIGNMENT,
        &json!({ "room": room, "references": true, "limit": TPL_ASSIGNMENT_PAGE }),
    )?;
    let list = items(&page);
    let mut profiles: BTreeMap<String, u64> = BTreeMap::new();
    for item in &list {
        let p = OldAssignment::of(item).map_or_else(String::new, |a| a.profile);
        *profiles.entry(p).or_insert(0) += 1;
    }
    let mut v = json!({ "kept": true, "room": room, "assignments": list.len(),
        "profiles": profiles });
    if page
        .get("next")
        .and_then(Value::as_str)
        .is_some_and(|n| !n.is_empty())
    {
        v["more"] = json!(true);
    }
    Ok(v)
}
