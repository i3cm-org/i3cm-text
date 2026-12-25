//! The rules for every call that uses an explicit transaction of the kernel.
//!
//! * First every call at the transaction (`rollback`, `begin`, requests, `end`) and `fail`, then
//!   the writes of the open order; never both at the same object, except a link target.
//! * The owner is always the module's carrier: any later call takes the transaction up again.
//! * The id of an open transaction is kept at the server (`tpl:UpgradeState.tx` for
//!   `upgradeStock`), written in the call that opens it, as its last step.
//! * Module code cannot read the pending state. Whether a request was applied is told by the
//!   count of objects of the transaction (`objects`, link targets included): every request of the
//!   module touches at least one object the transaction does not know yet, and the module notes
//!   the count after each request. A count above the noted one means the next request was
//!   applied and only its note was lost.
//! * Transactions of the carrier older than [`ORPHAN_SECS`] that no state names are rolled back.

use serde_json::{Value, json};

use crate::{Host, error_id};

/// The time a transaction may stay open, in seconds; the kernel's limit per tenant may be lower.
pub const TTL_SECS: u64 = 3600;
/// Open transactions older than this, named by no state, are rolled back.
pub const ORPHAN_SECS: i64 = 60;

/// What an error of a call at a transaction means for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    /// A conflict of the moment: the transaction stays open, the call makes no progress.
    Temporary,
    /// The transaction is not open any more (or never was for this account).
    NotOpen,
    /// The transaction grew past the kernel's limit: final.
    TooLarge,
    /// Any other error: the transaction is aborted, the kernel's error names the cause.
    Aborted,
}

pub fn classify(e: &str) -> Class {
    match error_id(e).as_deref() {
        Some("lock.held" | "value.reserved" | "order.retry" | "tenant.busy" | "server.busy") => {
            Class::Temporary
        }
        Some("tx.not_open" | "tx.expired" | "tx.not_found") => Class::NotOpen,
        Some("tx.too_large") => Class::TooLarge,
        _ => Class::Aborted,
    }
}

/// The class of an error of `end-transaction`. The module repeats an end only after a conflict of
/// the moment of the end itself (`order.retry`, `tenant.busy`, `server.busy`); if the kernel
/// aborted the transaction meanwhile, the next call finds it so and marks the series with that
/// error. A lock or a reserved value met at the end aborts it (kernel 0.13.0-alpha.2), as any
/// other error does.
pub fn classify_end(e: &str) -> Class {
    match error_id(e).as_deref() {
        Some("order.retry" | "tenant.busy" | "server.busy") => Class::Temporary,
        Some("lock.held" | "value.reserved") => Class::Aborted,
        _ => classify(e),
    }
}

/// Opens a transaction for the carrier with [`TTL_SECS`], or with the tenant's limit when the
/// kernel names a lower one. Answers its id.
pub fn begin(system: &dyn Host) -> Result<String, String> {
    let answer = match system.begin_transaction(&json!({ "ttl": TTL_SECS })) {
        Err(e) if error_id(&e).as_deref() == Some("tx.bad_ttl") => {
            let max = serde_json::from_str::<Value>(&e)
                .ok()
                .and_then(|v| v.pointer("/params/max").and_then(Value::as_u64))
                .unwrap_or(900);
            system.begin_transaction(&json!({ "ttl": max }))?
        }
        r => r?,
    };
    answer
        .get("id")
        .and_then(Value::as_str)
        .map(String::from)
        .ok_or_else(|| {
            crate::error(
                "tpl.order_result",
                "the kernel did not name the transaction",
                json!({}),
            )
        })
}

/// The open transactions of the carrier.
pub fn open(system: &dyn Host) -> Result<Vec<Value>, String> {
    Ok(system
        .transactions(&json!({ "state": "open" }))?
        .get("items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default())
}

/// The state of transaction `id`: its entry among the open ones, else in the whole list (at most
/// the newest 1 000); `None` when it is in neither.
pub fn state(system: &dyn Host, id: &str) -> Result<Option<Value>, String> {
    let find = |items: Vec<Value>| {
        items
            .into_iter()
            .find(|t| t.get("id").and_then(Value::as_str) == Some(id))
    };
    if let Some(t) = find(open(system)?) {
        return Ok(Some(t));
    }
    Ok(find(
        system
            .transactions(&json!({}))?
            .get("items")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default(),
    ))
}

/// The count of objects of open transaction `id`; `None` when it is not open.
pub fn objects(system: &dyn Host, id: &str) -> Result<Option<u64>, String> {
    Ok(open(system)?
        .into_iter()
        .find(|t| t.get("id").and_then(Value::as_str) == Some(id))
        .map(|t| t.get("objects").and_then(Value::as_u64).unwrap_or(0)))
}

/// Seconds since 1970 of an RFC 3339 time in UTC (`YYYY-MM-DDTHH:MM:SS…`).
pub fn secs(time: &str) -> Option<i64> {
    let b = time.as_bytes();
    if b.len() < 19 {
        return None;
    }
    let n = |r: std::ops::Range<usize>| time.get(r)?.parse::<i64>().ok();
    let (y, m, d) = (n(0..4)?, n(5..7)?, n(8..10)?);
    let (hh, mm, ss) = (n(11..13)?, n(14..16)?, n(17..19)?);
    // days from civil (Howard Hinnant)
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400 + hh * 3600 + mm * 60 + ss)
}

/// Rolls back the open transactions of the carrier that are older than [`ORPHAN_SECS`] at `now`
/// and not among `keep`. Errors of a single rollback are passed over (another call may have
/// ended it). Answers how many it rolled back.
pub fn roll_back_orphans(system: &dyn Host, keep: &[String], now: &str) -> Result<usize, String> {
    let Some(now) = secs(now) else {
        return Ok(0);
    };
    let mut n = 0;
    for t in open(system)? {
        let Some(id) = t.get("id").and_then(Value::as_str) else {
            continue;
        };
        if keep.iter().any(|k| k == id) {
            continue;
        }
        let old = t
            .get("created")
            .and_then(Value::as_str)
            .and_then(secs)
            .is_some_and(|c| now - c > ORPHAN_SECS);
        if old && system.rollback_transaction(id).is_ok() {
            n += 1;
        }
    }
    Ok(n)
}

/// Whether the carrier has an open transaction younger than [`ORPHAN_SECS`] that `keep` does not
/// name: one a failed call left before it noted it.
pub fn young_unnamed(system: &dyn Host, keep: &[String], now: &str) -> Result<bool, String> {
    let Some(now) = secs(now) else {
        return Ok(false);
    };
    Ok(open(system)?.iter().any(|t| {
        t.get("id")
            .and_then(Value::as_str)
            .is_some_and(|id| !keep.iter().any(|k| k == id))
            && t.get("created")
                .and_then(Value::as_str)
                .and_then(secs)
                .is_some_and(|c| now - c <= ORPHAN_SECS)
    }))
}

/// Rolls back `id`, passing over that it is not open any more.
pub fn roll_back(system: &dyn Host, id: &str) -> Result<(), String> {
    match system.rollback_transaction(id) {
        Ok(_) => Ok(()),
        Err(e) if classify(&e) == Class::NotOpen => Ok(()),
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_and_classes() {
        assert_eq!(secs("1970-01-01T00:01:00Z"), Some(60));
        assert_eq!(
            secs("2026-12-07T10:01:00.123Z").unwrap() - secs("2026-12-07T10:00:00Z").unwrap(),
            60
        );
        assert_eq!(
            secs("2026-03-01T00:00:00Z").unwrap() - secs("2026-02-28T00:00:00Z").unwrap(),
            86_400
        );
        assert_eq!(secs("x"), None);
        let e = |id: &str| json!({ "error_id": id }).to_string();
        assert_eq!(classify(&e("lock.held")), Class::Temporary);
        assert_eq!(classify(&e("tx.expired")), Class::NotOpen);
        assert_eq!(classify(&e("tx.too_large")), Class::TooLarge);
        assert_eq!(classify(&e("version.changed")), Class::Aborted);
        assert_eq!(classify_end(&e("order.retry")), Class::Temporary);
        assert_eq!(classify_end(&e("server.busy")), Class::Temporary);
        assert_eq!(classify_end(&e("lock.held")), Class::Aborted);
        assert_eq!(classify_end(&e("value.reserved")), Class::Aborted);
        assert_eq!(classify_end(&e("tx.expired")), Class::NotOpen);
    }
}
