//! Request rooms: one room per requesting account under `tpl/requests`, named by the account's
//! id, holding its jobs and runs. The account gets the profile `tpl:requester` at its room, so
//! it reads its own jobs and runs there and nobody else's.
//!
//! The room work runs at the end of `request` and `startRun`, after every check and every read,
//! right before the jobs are created: creating a room holds the tenant's room-tree lock until the
//! end of the transaction.

use serde_json::{Value, json};

use crate::{Host, MODULE_ROOM, created, error};

/// The path of the room for active templates.
pub const ACTIVE_ROOM: &str = "tpl/active";
/// The path of the room above all request rooms.
pub const REQUESTS_ROOM: &str = "tpl/requests";
/// The profile an account holds at its own request room.
pub const REQUESTER: &str = "tpl:requester";
const ROOM: &str = "base:Room";
const ASSIGNMENT: &str = "base:Assignment";

/// The ids of the module's three rooms.
pub(crate) struct ModuleRooms {
    pub tpl: String,
    #[allow(dead_code)]
    pub active: String,
    pub requests: String,
}

/// The ids of the module's three rooms, or `tpl.no_module_room`.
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
        active: one(ACTIVE_ROOM)?,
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
    let local = format!("rr-{account}");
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
            // its transaction takes the room back; it is not left standing.
            system.order(&json!([{ "op": "delete", "id": own }]))?;
            Ok(other)
        }
        None => Ok(own),
    }
}

/// Step 5: the operations that assign `requester` at the room, or none. Checked by the effect,
/// with the caller's handle: an account with an assignment at the room reads the room.
pub(crate) fn requester_ops(
    caller: &dyn Host,
    room: &str,
    account: &str,
) -> Result<Vec<Value>, String> {
    if caller.may(room, "read")? {
        return Ok(vec![]);
    }
    // an assignment names its profile in the attribute `profile` and carries no other type; it
    // acts at the room it lies in
    Ok(vec![
        json!({ "op": "create", "ref": "as", "room": room, "types": { ASSIGNMENT: { "profile": REQUESTER, "profileRooms": false } } }),
        json!({ "op": "link", "reference": "base:Assignment.holder", "from": "as", "to": account }),
    ])
}

/// The error of an order that assigns `requester` for an account the kernel reserves to its
/// person and the tenant administrators (an agent a person invited): no module code may create
/// rights for it (`grant.reserved`). The order is rolled back as a whole, so nothing is written.
pub(crate) fn reserved(e: String) -> String {
    if crate::error_id(&e).as_deref() != Some("grant.reserved") {
        return e;
    }
    error(
        "tpl.requester_reserved",
        "the module may not assign tpl:requester to this account (an agent a person invited); nothing was written",
        json!({ "hint": "a tenant administrator creates the room tpl/requests/<account id> (a room below tpl/requests named by the account's id) and assigns tpl:requester to the account there; then repeat the call" }),
    )
}

/// Sets the room of every `create` in `ops` (jobs and runs) to `room`.
pub(crate) fn in_room(ops: &mut [Value], room: &str) {
    for op in ops.iter_mut().filter(|o| o["op"] == "create") {
        op["room"] = json!(room);
    }
}

/// The room work of `request` and `startRun`: the caller's request room and the operations
/// that assign `requester` there if needed.
pub(crate) fn prepare(
    caller: &dyn Host,
    system: &dyn Host,
) -> Result<(String, Vec<Value>), String> {
    let rooms = module_rooms(system)?;
    let account = caller.me();
    let room = request_room(system, &rooms.requests, &account)?;
    let ops = requester_ops(caller, &room, &account)?;
    Ok((room, ops))
}
