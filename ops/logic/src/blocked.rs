//! Deleting while live references protect their target.
//!
//! The kernel refuses a whole order at its end with `object.referenced` when a live object outside
//! what the order deletes still points at something it deletes; the module cannot catch that
//! refusal, since it comes after the module's code has returned. So the module asks the kernel
//! first (`blockers`, read-only, the order goes on unchanged) and deletes only what nothing holds:
//!
//! * a batch ([`split`]) leaves out what is held and reports it as skipped, with the reason, so a
//!   later call can take it up once the reference is gone;
//! * a single delete a caller asked for ([`check_one`]) answers `tpl.referenced` instead.
//!
//! Neither names the referencing objects: the module asks with its carrier, whose answer may name
//! objects the caller cannot read. Only their number goes out, and whether there are others the
//! carrier does not see.

use serde_json::{Value, json};

use crate::{Host, error, error_id};

/// The reason of an object left out because live references point at it.
pub const REFERENCED: &str = "object.referenced";
/// The reason of an object left out because the kernel's answer could not be read.
pub const BLOCKERS_FAILED: &str = "tpl.blockers_failed";
/// Rounds of one batch in which the kernel names every blocker, before the batch is asked object
/// by object.
const ROUNDS: usize = 3;

/// An object a batch left out, and why: `object.referenced` with the number of references the
/// carrier sees (`total`) and whether there are others (`hidden`), or the error the kernel's
/// trial answered for it (`blockers.unavailable`, `object.frozen`, `room.not_empty`,
/// `object.not_found`, …).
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
    /// list).
    complete: bool,
    /// `total`, as the kernel counts it.
    total: u64,
    hidden: bool,
}

fn read(a: &Value, ids: &[String], released: &[Released]) -> Answer {
    let list: Vec<&Value> = a
        .get("blockers")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .collect();
    let s = |b: &Value, k: &str| b.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let total = a.get("total").and_then(Value::as_u64).unwrap_or(0);
    let hidden = a
        .get("more_hidden")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let capped = a
        .get("total_capped")
        .and_then(Value::as_bool)
        .unwrap_or(false);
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
    // a blocker whose target is none of the ids points at a part deleted with one of them, or
    // stands in the way of an earlier delete of the order: it cannot be laid at one id, so the
    // answer does not clear the set (asked one by one, it holds the id asked)
    Answer {
        named,
        complete: !hidden && !capped && total == list.len() as u64 && elsewhere == 0,
        total: total.saturating_sub(own),
        hidden: hidden || capped,
    }
}

/// Splits `ids` into what the open order may delete now and what live references (or another
/// refusal of the kernel's trial) hold back, asking `host` (the carrier) with `blockers`.
/// `released` are references the same order ends before the delete.
///
/// One question for the whole batch where nothing holds it; where something does and the kernel
/// names every blocker, the targets named are left out and the rest is asked again (a reference
/// from an object left out may hold another); otherwise, and after [`ROUNDS`] rounds, every
/// remaining id is asked on its own, which is stricter (references among the ids count then).
/// Never fails: an id the kernel's answer does not clear is left out, counted in `held`. That
/// holds for an error of the trial (`blockers.unavailable` among them) and for an answer with
/// blockers the carrier does not see (`more_hidden`) or that the kernel stopped counting
/// (`total_capped`): the module cannot tell whether leaving the object out would be enough.
pub fn split(host: &dyn Host, ids: &[String], released: &[Released]) -> Split {
    let mut rest: Vec<String> = vec![];
    for id in ids {
        if !rest.contains(id) {
            rest.push(id.clone());
        }
    }
    let mut held: Vec<Held> = vec![];
    for _ in 0..ROUNDS {
        if rest.is_empty() {
            return Split { free: rest, held };
        }
        let Ok(a) = host.blockers(&rest) else {
            break;
        };
        let a = read(&a, &rest, released);
        if a.named.is_empty() && a.complete {
            return Split { free: rest, held };
        }
        if !a.complete || a.named.is_empty() {
            break;
        }
        for (target, _, _) in &a.named {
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
        match one(host, &id, released) {
            None => free.push(id),
            Some(h) => held.push(h),
        }
    }
    Split { free, held }
}

/// What holds one object back, if anything: asked on its own.
fn one(host: &dyn Host, id: &str, released: &[Released]) -> Option<Held> {
    together(host, id, &[id.to_string()], released)
}

/// What holds `ids` back when they go together (an object with what has to go with it, such as
/// a room with its assignments), noted at `id`: one question, the whole set or nothing.
pub fn together(host: &dyn Host, id: &str, ids: &[String], released: &[Released]) -> Option<Held> {
    match host.blockers(ids) {
        Ok(a) => {
            let a = read(&a, ids, released);
            if a.named.is_empty() && a.complete {
                return None;
            }
            Some(Held {
                id: id.to_string(),
                reason: REFERENCED.into(),
                total: a.named.len().max(a.total as usize) as u64,
                hidden: a.hidden,
            })
        }
        Err(e) => Some(Held {
            id: id.to_string(),
            reason: error_id(&e).unwrap_or_else(|| BLOCKERS_FAILED.into()),
            total: 0,
            hidden: false,
        }),
    }
}

/// Before a single delete a caller asked for: `Ok(())` when nothing holds `id`, else
/// `tpl.referenced` (409) with the number of references the carrier sees and whether there are
/// others, or the error of the kernel's trial passed on (`object.frozen`, `room.not_empty`,
/// `blockers.unavailable`, …). `what` names the object in the error (`document`, `run`, …).
pub fn check_one(
    host: &dyn Host,
    what: &str,
    id: &str,
    released: &[Released],
) -> Result<(), String> {
    let ids = [id.to_string()];
    match host.blockers(&ids) {
        Ok(a) => {
            let a = read(&a, &ids, released);
            if a.named.is_empty() && a.complete {
                return Ok(());
            }
            Err(referenced(
                what,
                id,
                a.named.len().max(a.total as usize) as u64,
                a.hidden,
            ))
        }
        Err(e) => Err(e),
    }
}

/// The error of an object live references still point at, without naming them.
pub fn referenced(what: &str, id: &str, total: u64, hidden: bool) -> String {
    let mut params = json!({ what: id, "references": total,
        "hint": "something still points at it: remove that reference (GET /v1/objects/{id}/blockers lists what you may read), then try again" });
    if hidden {
        params["hidden"] = json!(true);
    }
    error(
        "tpl.referenced",
        "live references still point at the object",
        params,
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
    let mut v = json!({ what: h.id });
    if h.reason == REFERENCED {
        v["errorId"] = json!("tpl.referenced");
        v["references"] = json!(h.total);
        if h.hidden {
            v["hidden"] = json!(true);
        }
        v["hint"] = json!(format!(
            "something still points at the {what}: remove that reference, then try again"
        ));
    } else {
        v["errorId"] = json!(h.reason);
        v["hint"] = json!(format!(
            "the kernel would refuse to delete the {what} now: try again later"
        ));
    }
    v
}
