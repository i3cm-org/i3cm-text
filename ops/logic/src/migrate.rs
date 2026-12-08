//! `migrate012`: the lifecycle hook on `activate` and `upgrade`. Moves every `tpl:Job` and
//! `tpl:Run` that still lies in the room `tpl` into the request room of the account in
//! `requestedBy` (place there, remove from `tpl`), finding or creating the room. It assigns
//! nothing: an account gets `tpl:requester` at its next `request` or `startRun`. Objects without
//! a readable account stay in `tpl` and are counted as `orphans`.
//!
//! One call handles one page of the room and answers `{"more": true, "state": {...}}` while the
//! page carries a cursor; the kernel calls again with `state`. Where the kernel does not offer
//! this protocol, the hook counts first and moves everything in one call up to `LIMIT`.

use serde_json::{Value, json};

use crate::rooms::{module_rooms, request_room};
use crate::view::refs;
use crate::{Host, JOB, RUN, error, opt_str};

/// Where the hook may answer in sections (`more`, `state`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sections {
    /// For `activate` and `upgrade`.
    Both,
    /// Only for `upgrade`; `activate` moves everything in one call.
    UpgradeOnly,
    /// Never; every call moves everything at once.
    None,
}

/// What the kernel this package is built for offers. Set once against the kernel.
pub const SECTIONS: Sections = Sections::Both;
/// Most jobs and runs moved in one call without sections.
pub const LIMIT: usize = 1000;
/// Objects per page of the room.
const PAGE: u32 = 200;

pub fn migrate012(host: &dyn Host, params: &Value) -> Result<Value, String> {
    migrate(host, params, SECTIONS)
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

struct Page {
    /// Jobs and runs of the page.
    ids: Vec<String>,
    next: Option<String>,
}

fn page(host: &dyn Host, room: &str, cursor: &str) -> Result<Page, String> {
    let p = host.room_children(room, PAGE, cursor)?;
    let ids = p
        .get("objects")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|o| types_of(o).iter().any(|t| t == JOB || t == RUN))
        .filter_map(|o| o.get("id").and_then(Value::as_str).map(String::from))
        .collect();
    let next = p
        .get("next")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(String::from);
    Ok(Page { ids, next })
}

/// Moves the jobs and runs of one page; returns (moved, orphans, next).
fn move_page(
    host: &dyn Host,
    tpl: &str,
    requests: &str,
    cursor: &str,
) -> Result<(usize, usize, Option<String>), String> {
    let p = page(host, tpl, cursor)?;
    let mut orphans = 0;
    let mut by_account: Vec<(String, Vec<String>)> = vec![];
    for id in &p.ids {
        // Deliberate: an object that cannot be read now (gone since the listing, or a kernel
        // error) ends the call; nothing is left half done without an error.
        let view = host.get(id)?;
        match refs(&view, "requestedBy").into_iter().next() {
            None => orphans += 1,
            Some(account) => match by_account.iter_mut().find(|(a, _)| *a == account) {
                Some((_, list)) => list.push(id.clone()),
                None => by_account.push((account, vec![id.clone()])),
            },
        }
    }
    let mut ops = vec![];
    let mut moved = 0;
    for (account, ids) in &by_account {
        let room = request_room(host, requests, account)?;
        for id in ids {
            ops.push(json!({ "op": "place", "id": id, "room": room }));
            ops.push(json!({ "op": "remove", "id": id, "room": tpl }));
            moved += 1;
        }
    }
    if !ops.is_empty() {
        host.order(&Value::Array(ops))?;
    }
    Ok((moved, orphans, p.next))
}

/// The hook's logic with the protocol as a parameter, so that every kernel can be tested.
pub fn migrate(host: &dyn Host, params: &Value, sections: Sections) -> Result<Value, String> {
    // only an explicit `upgrade` counts as one: anything else takes the safe way
    let upgrade = opt_str(params, "on")? == Some("upgrade");
    let in_sections = match sections {
        Sections::Both => true,
        Sections::UpgradeOnly => upgrade,
        Sections::None => false,
    };
    let rooms = module_rooms(host)?;
    if in_sections {
        let state = params.get("state").cloned().unwrap_or(Value::Null);
        let cursor = state.get("cursor").and_then(Value::as_str).unwrap_or("");
        let before = |k: &str| state.get(k).and_then(Value::as_u64).unwrap_or(0) as usize;
        let (moved, orphans, next) = move_page(host, &rooms.tpl, &rooms.requests, cursor)?;
        let (moved, orphans) = (before("moved") + moved, before("orphans") + orphans);
        return Ok(match next {
            Some(next) => {
                json!({ "more": true, "state": { "cursor": next, "moved": moved, "orphans": orphans } })
            }
            None => json!({ "moved": moved, "orphans": orphans }),
        });
    }
    // without sections: count first, without writing, then move everything in this call
    let mut count = 0;
    let mut cursor = String::new();
    loop {
        let p = page(host, &rooms.tpl, &cursor)?;
        count += p.ids.len();
        match p.next {
            Some(n) => cursor = n,
            None => break,
        }
    }
    if count > LIMIT {
        return Err(error(
            "tpl.migration_too_large",
            "too many jobs and runs to move in one call",
            json!({ "count": count, "limit": LIMIT, "hint": "upgrade with a kernel that runs lifecycle hooks in sections" }),
        ));
    }
    let (mut moved, mut orphans) = (0, 0);
    let mut cursor = String::new();
    loop {
        let (m, o, next) = move_page(host, &rooms.tpl, &rooms.requests, &cursor)?;
        moved += m;
        orphans += o;
        match next {
            Some(n) => cursor = n,
            None => break,
        }
    }
    Ok(json!({ "moved": moved, "orphans": orphans }))
}
