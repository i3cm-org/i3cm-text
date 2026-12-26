//! Deleting while live references protect their target.
//!
//! The kernel refuses a whole order at its end with `object.referenced` when a live object outside
//! what the order deletes still points at something it deletes; the module cannot catch that
//! refusal, since it comes after the module's code has returned. So the module asks the kernel
//! first (`blockers`, read-only, the order goes on unchanged) and deletes only what nothing holds:
//!
//! * a batch ([`split`]) leaves out what is held and reports it as skipped, with the reason, so a
//!   later call can take it up once the reference is gone;
//! * a single delete a caller asked for ([`check_one`]) answers `tpl.referenced` or
//!   `tpl.not_deletable` instead.
//!
//! Neither names the referencing objects: the module asks with its carrier, whose answer may name
//! objects the caller cannot read. Only their number goes out, and whether there are others the
//! carrier does not see. An error of the trial goes out as its error id only, without the
//! kernel's parameters (a held lock's holders, a part).
//!
//! The answer is a snapshot, not a promise: a reference made between the question and the end of
//! the order still makes the kernel refuse the order.

use serde_json::{Value, json};

use crate::{Host, error, error_id};

/// The reason of an object left out because live references point at it.
pub const REFERENCED: &str = "tpl.referenced";
/// The reason of an object left out because the kernel's answer could not be read.
pub const BLOCKERS_FAILED: &str = "tpl.blockers_failed";
/// Rounds of one batch in which the kernel names every blocker, before the batch is asked object
/// by object.
const ROUNDS: usize = 3;

/// Whether an error of the kernel's trial concerns the whole call (`order.retry`, `rights.…`,
/// `module.…`, or a host without `blockers`) and is passed on. Every other error id holds only
/// the object asked about (fail closed): the batch goes on without it, a single delete answers
/// `tpl.not_deletable` with the id alone.
fn whole_call(id: &str) -> bool {
    id == "order.retry"
        || id == "tpl.no_call"
        || id.starts_with("rights.")
        || id.starts_with("module.")
}

/// An object a batch left out, and why: `tpl.referenced` with the number of references the
/// carrier sees (`total`) and whether there are others (`hidden`), or the error id the kernel's
/// trial answered for it (`blockers.unavailable`, `object.frozen`, `room.not_empty`,
/// `lock.held`, `object.not_found`, or `tpl.blockers_failed` for an answer the module cannot
/// read).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Held {
    pub id: String,
    pub reason: String,
    pub total: u64,
    pub hidden: bool,
}

impl Held {
    /// The entry of a report: `{id, errorId, references?, hidden?}`.
    pub fn report(&self) -> Value {
        let mut v = json!({ "id": self.id, "errorId": self.reason });
        if self.reason == REFERENCED {
            v["references"] = json!(self.total);
            if self.hidden {
                v["hidden"] = json!(true);
            }
        }
        v
    }
}

/// A reference the same order releases before its delete: `(object, field, target)` as the
/// kernel names a blocker. It does not hold the target back.
pub type Released = (String, String, String);

/// What a batch may delete and what it leaves out.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Split {
    /// The ids nothing holds, in the order given.
    pub free: Vec<String>,
    pub held: Vec<Held>,
}

/// The kernel's answer for a set of ids, read.
struct Answer {
    /// The blockers named whose target is one of the ids, as `(target, object, field)`.
    named: Vec<(String, String, String)>,
    /// Whether every blocker is named (no others hidden, `total` not capped and as long as the
    /// list) and each at one of the ids.
    complete: bool,
    /// `total`, as the kernel counts it, without the references the order releases.
    total: u64,
    hidden: bool,
}

/// The answer read; `None` for an answer without its `blockers` list, `total` number or
/// `more_hidden` flag, which the module cannot trust to clear anything.
fn read(a: &Value, ids: &[String], released: &[Released]) -> Option<Answer> {
    let list: Vec<&Value> = a.get("blockers")?.as_array()?.iter().collect();
    let total = a.get("total")?.as_u64()?;
    let hidden = a.get("more_hidden")?.as_bool()?;
    let capped = a
        .get("total_capped")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let s = |b: &Value, k: &str| b.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let mut named = vec![];
    let mut own = 0u64;
    let mut elsewhere = 0u64;
    for b in &list {
        let (object, field, target) = (s(b, "object"), s(b, "field"), s(b, "target"));
        if released
            .iter()
            .any(|(o, f, t)| *o == object && *f == field && *t == target)
        {
            own += 1;
            continue;
        }
        if ids.contains(&target) {
            named.push((target, object, field));
        } else {
            elsewhere += 1;
        }
    }
    // a blocker whose target is none of the ids points at a part deleted with one of them (or is
    // `null` for a part the carrier cannot read): it cannot be laid at one id, so the answer does
    // not clear the set (asked one by one, it holds the id asked)
    Some(Answer {
        named,
        complete: !hidden && !capped && total == list.len() as u64 && elsewhere == 0,
        total: total.saturating_sub(own),
        hidden: hidden || capped,
    })
}

/// What one question says about a set of ids.
enum Outcome {
    /// Nothing holds them.
    Clear,
    /// Every blocker is named and lies at one of the ids: the targets named.
    Named(Vec<(String, String, String)>),
    /// Something holds them that cannot be laid at one of them, or the trial refused.
    Held {
        reason: String,
        total: u64,
        hidden: bool,
    },
}

fn held(reason: &str) -> Outcome {
    Outcome::Held {
        reason: reason.to_string(),
        total: 0,
        hidden: false,
    }
}

/// One question to the kernel. `Err` for an error that concerns the whole call (passed on as the
/// kernel answered it); an object's error and an answer that cannot be read are `Held`.
fn ask(host: &dyn Host, ids: &[String], released: &[Released]) -> Result<Outcome, String> {
    let answer = match host.blockers(ids) {
        Ok(a) => a,
        Err(e) => {
            return match error_id(&e) {
                Some(i) if whole_call(&i) => Err(e),
                Some(i) => Ok(held(&i)),
                None => Ok(held(BLOCKERS_FAILED)),
            };
        }
    };
    let Some(a) = read(&answer, ids, released) else {
        return Ok(held(BLOCKERS_FAILED));
    };
    Ok(if a.named.is_empty() && a.complete {
        Outcome::Clear
    } else if a.complete {
        Outcome::Named(a.named)
    } else {
        Outcome::Held {
            reason: REFERENCED.into(),
            total: a.named.len().max(a.total as usize) as u64,
            hidden: a.hidden,
        }
    })
}

/// Splits `ids` into what the open order may delete now and what live references (or another
/// refusal of the kernel's trial) hold back, asking `host` (the carrier) with `blockers`.
/// `released` are references the same order ends before the delete.
///
/// One question for the whole batch where nothing holds it; where something does and the kernel
/// names every blocker, the targets named are left out and the rest is asked again (a reference
/// from an object left out may hold another); otherwise, and after [`ROUNDS`] rounds, every
/// remaining id is asked on its own, which is stricter (references among the ids count then).
/// An id the kernel's answer does not clear is left out, counted in `held`: for any error of the
/// trial but those of the whole call (`blockers.unavailable`, `lock.held`, `object.frozen`, …), for
/// an answer the module cannot read, and for an answer with blockers the carrier does not see
/// (`more_hidden`) or that the kernel stopped counting (`total_capped`). An error that concerns the
/// whole call (`order.retry`, `module.…`, `rights.…`) is passed on.
pub fn split(host: &dyn Host, ids: &[String], released: &[Released]) -> Result<Split, String> {
    let mut rest: Vec<String> = vec![];
    for id in ids {
        if !rest.contains(id) {
            rest.push(id.clone());
        }
    }
    let mut held: Vec<Held> = vec![];
    for _ in 0..ROUNDS {
        if rest.is_empty() {
            return Ok(Split { free: rest, held });
        }
        let named = match ask(host, &rest, released)? {
            Outcome::Clear => return Ok(Split { free: rest, held }),
            Outcome::Named(n) => n,
            Outcome::Held { .. } => break,
        };
        for (target, _, _) in &named {
            if let Some(h) = held.iter_mut().find(|h| h.id == *target) {
                h.total += 1;
            } else {
                held.push(Held {
                    id: target.clone(),
                    reason: REFERENCED.into(),
                    total: 1,
                    hidden: false,
                });
            }
        }
        rest.retain(|i| !held.iter().any(|h| h.id == *i));
    }
    let mut free = vec![];
    for id in rest {
        match together(host, &id, std::slice::from_ref(&id), released)? {
            None => free.push(id),
            Some(h) => held.push(h),
        }
    }
    Ok(Split { free, held })
}

/// What holds `ids` back when they go together (an object with what has to go with it, such as
/// a room with its assignments), noted at `id`: one question, the whole set or nothing. `Err` as
/// in [`split`].
pub fn together(
    host: &dyn Host,
    id: &str,
    ids: &[String],
    released: &[Released],
) -> Result<Option<Held>, String> {
    Ok(match ask(host, ids, released)? {
        Outcome::Clear => None,
        Outcome::Named(n) => Some(Held {
            id: id.to_string(),
            reason: REFERENCED.into(),
            total: n.len() as u64,
            hidden: false,
        }),
        Outcome::Held {
            reason,
            total,
            hidden,
        } => Some(Held {
            id: id.to_string(),
            reason,
            total,
            hidden,
        }),
    })
}

/// Before a single delete a caller asked for: `Ok(())` when nothing holds `id`, else
/// `tpl.referenced` (409) with the number of references the carrier sees and whether there are
/// others, or `tpl.not_deletable` (409) with the error id of the kernel's trial as `cause`
/// (`object.frozen`, `room.not_empty`, `lock.held`, `blockers.unavailable`, …), without the
/// kernel's parameters. An error that concerns the whole call (`order.retry`, `rights.…`,
/// `module.…`) goes on unchanged. `what` names the object in the error (`edition`, `run`, …).
pub fn check_one(
    host: &dyn Host,
    what: &str,
    id: &str,
    released: &[Released],
) -> Result<(), String> {
    check_set(host, what, id, &[id.to_string()], released)
}

/// [`check_one`] for `id` with what goes in the same order (the assets of a draft): one
/// question for all of `ids`, answered at `id`.
pub fn check_set(
    host: &dyn Host,
    what: &str,
    id: &str,
    ids: &[String],
    released: &[Released],
) -> Result<(), String> {
    match together(host, id, ids, released)? {
        None => Ok(()),
        Some(h) if h.reason == REFERENCED => Err(referenced(what, id, h.total, h.hidden)),
        Some(h) => Err(not_deletable(what, id, &h.reason)),
    }
}

/// The hint of an object something still points at.
const REFERENCED_HINT: &str = "something still points at it: remove that reference, then try again (whoever may delete the object lists the references with GET /v1/objects/{id}/blockers)";

/// The error of an object live references still point at, without naming them.
pub fn referenced(what: &str, id: &str, total: u64, hidden: bool) -> String {
    let mut params = json!({ what: id, "references": total, "hint": REFERENCED_HINT });
    if hidden {
        params["hidden"] = json!(true);
    }
    error(
        "tpl.referenced",
        "live references still point at the object",
        params,
    )
}

/// The error of an object the kernel's trial would not delete now, by its error id only.
pub fn not_deletable(what: &str, id: &str, cause: &str) -> String {
    let hint = match cause {
        "lock.held" => "someone holds the object: try again later",
        "object.frozen" => "the object or its whole is frozen",
        "room.not_empty" => "the room is not empty",
        _ => "the kernel would not delete the object now: try again later",
    };
    error(
        "tpl.not_deletable",
        "the object cannot be deleted now",
        json!({ what: id, "cause": cause, "hint": hint }),
    )
}

/// The references an order's `unlink` operations with a `target` end: `(id, end, target)`.
pub fn released_by(ops: &[Value]) -> Vec<Released> {
    ops.iter()
        .filter(|o| o.get("op").and_then(Value::as_str) == Some("unlink"))
        .filter_map(|o| {
            let s = |k: &str| o.get(k).and_then(Value::as_str).map(String::from);
            Some((s("id")?, s("end")?, s("target")?))
        })
        .collect()
}

/// The entry of a `refused` list for an object a batch left out: `{<what>: id, errorId,
/// references?, hidden?, hint}`, with `tpl.referenced` for live references.
pub fn refusal(what: &str, h: &Held) -> Value {
    let mut v = json!({ what: h.id, "errorId": h.reason });
    if h.reason == REFERENCED {
        v["references"] = json!(h.total);
        if h.hidden {
            v["hidden"] = json!(true);
        }
        v["hint"] = json!(format!(
            "something still points at the {what}: remove that reference, then try again"
        ));
    } else {
        v["hint"] = json!(format!(
            "the kernel would not delete the {what} now: try again later"
        ));
    }
    v
}
