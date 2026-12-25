//! Request rooms of 0.4: one room per requesting account under `tpl/requests`, named by the
//! account's id, holding its runs (and, until `upgradeStock` has taken them apart, the jobs of
//! 0.2). The account holds the profile `tpl:requester` at its room. No new ones are made: a run
//! lies in its target room now; `upgradeStock` removes request rooms without runs.

use serde_json::{Value, json};

use crate::{Host, MODULE_ROOM, created, error};

/// The path of the room above all request rooms.
pub const REQUESTS_ROOM: &str = "tpl/requests";
/// The profile an account holds at its own request room.
pub const REQUESTER: &str = "tpl:requester";
const ROOM: &str = "base:Room";

/// The ids of the module's two rooms.
pub(crate) struct ModuleRooms {
    pub tpl: String,
    pub requests: String,
}

/// The ids of the module's two rooms, or `tpl.no_module_room`.
pub(crate) fn module_rooms(host: &dyn Host) -> Result<ModuleRooms, String> {
    let rooms = host.rooms()?;
    let one = |path: &str| {
        rooms
            .get(path)
            .and_then(Value::as_str)
            .map(String::from)
            .ok_or_else(|| {
                error(
                    "tpl.no_module_room",
                    "a room of the module is missing in this tenant",
                    json!({ "room": path, "hint": "activate the module again" }),
                )
            })
    };
    Ok(ModuleRooms {
        tpl: one(MODULE_ROOM)?,
        requests: one(REQUESTS_ROOM)?,
    })
}

/// The request rooms of an account: rooms named by its id that lie in `requests`, by id.
fn find(system: &dyn Host, requests: &str, account: &str) -> Result<Vec<String>, String> {
    let found = system.query(ROOM, &json!({ "equals": { "name": account } }))?;
    let items = match &found {
        Value::Array(a) => a.clone(),
        other => other
            .get("items")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default(),
    };
    let mut out = vec![];
    for item in items {
        let Some(id) = item.get("id").and_then(Value::as_str) else {
            continue;
        };
        // a room object lies in its parent room; a room gone since the query is skipped, any
        // other error ends the call (a room hidden by a passing error would be created twice)
        let view = match system.get(id) {
            Ok(v) => v,
            Err(e) if crate::error_id(&e).as_deref() == Some("object.not_found") => continue,
            Err(e) => return Err(e),
        };
        if crate::view::rooms(&view).iter().any(|r| r == requests) {
            out.push(id.to_string());
        }
    }
    out.sort();
    out.dedup();
    Ok(out)
}

/// Steps 1 to 4: the id of the account's request room, found or created. With more than one
/// room of the account the smallest id is taken, the same for every call.
pub(crate) fn request_room(
    system: &dyn Host,
    requests: &str,
    account: &str,
) -> Result<String, String> {
    if let Some(first) = find(system, requests, account)?.into_iter().next() {
        return Ok(first);
    }
    // local references hold for the whole module order, across its orders: one per account, so
    // an operation that creates the rooms of several accounts never uses a reference twice
    let local = format!("tpl-rr-{account}");
    let result = system.order(&json!([
        { "op": "create", "ref": local, "room": requests, "types": { ROOM: { "name": account } } }
    ]))?;
    let own = created(&result, &local)?;
    // the room-tree lock has ordered concurrent creations: a room another transaction committed
    // in the meantime is visible now
    let others: Vec<String> = find(system, requests, account)?
        .into_iter()
        .filter(|r| *r != own)
        .collect();
    match others.into_iter().next() {
        Some(other) => {
            // Deliberate: if deleting the own empty room fails, the whole operation fails and
            // its transaction takes the room back; it is not left standing. Nothing can point at
            // a room this call created (and the room tree is no reference), so `blockers` is not
            // asked.
            system.order(&json!([{ "op": "delete", "id": own }]))?;
            Ok(other)
        }
        None => Ok(own),
    }
}
