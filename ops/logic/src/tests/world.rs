//! A stateful test host: a model of the kernel's rooms, placements, assignments, rights,
//! visibility, orders, hooks and transactions, as far as the module uses them. It is a model for
//! unit tests, not a replacement for the kernel.
//!
//! * Rooms form a tree under `root`; the module's rooms come from the catalog with their path
//!   (`tpl/active` below `tpl`, `tpl` below `root`). Profiles lie as objects in a park room
//!   outside the tree, so only a guardian reads them.
//! * A right acts at its fixed room for an assignment with `profileRooms: true`, at the
//!   assignment's room otherwise, and in every room below.
//! * `World::call`, `World::order_as` and each `World::lifecycle` are one transaction each: a
//!   failure restores the state from their start, across all orders inside.
//! * Placements carry their origin, by hand or by the placement rule, and both can lie in the
//!   same room. The rule manages only its own (and moves an object to the rule's fallback room
//!   rather than take its last placement). `place` and `remove` by hand answer as the kernel
//!   does: `object.not_found` for an object the caller cannot read, `rights.denied` without the
//!   right (`room.unknown` at a room the caller cannot read), `object.not_in_room` for a room the
//!   object is not in, `placement.owned` where only
//!   the rule's placement lies (where one by hand lies next to it, only that one ends), and
//!   `object.last_room` for the last placement. `placement.denied` comes only from the rule.
//! * Every host call is recorded (`World::calls`), so tests can check the order of reads and
//!   writes.
//! * An account reads its own account object, as the kernel shows the caller its own account.
//! * An assignment names its profile in the attribute `profile`, carries no other type
//!   (`assignment.alone`), is linked to its holder in the order that creates it, and the granting
//!   identity holds every right of the profile at the assignment's room (`grant.beyond_own`).
//! * `may` on a room answers `create@…` without a right on the room object; a type with
//!   `@requires` only together with what it requires, as the kernel asks it.
//! * A frozen object refuses writes with `object.frozen` (after its rights); placing and
//!   removing stay free. As in the kernel since 0.13.0-alpha.2 a frozen object may be deleted as
//!   a whole, with its parts; a part of a frozen whole may not be deleted on its own.
//! * Read first, as the kernel since 0.13.0-alpha.2: every operation on an existing object needs
//!   read on it (an object the same order created counts as readable) before its rights, its
//!   state errors and its `before` hooks; otherwise `object.not_found`, as for an unknown id. A
//!   room the caller cannot read is not there for it either. A refusal at a room the caller
//!   cannot read (creating, placing or removing there, deleting a room below it) answers
//!   `room.unknown`; the park room keeps its own answer.
//! * On `delete` the `before` hooks run after the read check and before the rights of the
//!   delete.
//! * `room-children` hands out an opaque cursor (`next`) and refuses one it did not hand out
//!   (`query.bad_after`), as the kernel does; `query` pages by object id.
//! * A placement rule needs `place` in the target room for every type of the object and read on
//!   the object, as the module's carrier; it takes its own placement back without `remove`.
//!   [`World::rules_run`] runs the rules over the whole stock, as the kernel's sync does after
//!   the module's rules changed.
//! * Types are attached and taken off (`attach`, `detach`); the end state of every order is
//!   checked: a type whose `@requires` is gone (`type.precondition`) and a link of a type taken
//!   off (`reference.type_lost`) fail it with `integrity.violated`; a `tasks:Task` must name a
//!   role of a namespace the object carries, or a person in `assignees` (the task module's rule).
//! * Links made by an order are kept under their reference (`dms:Document.concerns`), so that
//!   `unlink` with a reference ends only those; links made by the builders lie under the bare end.
//! * Texts belong to the type that declares them: writing one needs `write` on that type and the
//!   type on the object (`type.no_such_part`); a text that is not there answers `text.none`.
//! * A failed order inside an operation poisons it: the operation fails even if the code goes on
//!   (the kernel has no savepoints).
//! * `content` takes a ticket an upload left (`ticket.invalid` otherwise) and needs a type with
//!   content.
//! * An order may link from and write texts to an object it created itself without `write` (and
//!   without reading it); attaching a type asks for `create` on that type only, not for `write` on
//!   the object. `may(room, "create@A+B")` asks for `create` on every type named.
//! * Hooks get a read-only handle in the order's identity and one of the carrier
//!   (`module.read_only` when they write); `create` hooks run for `attach` too, with `op` in the
//!   shape of a create. Hooks of phase `commit` run once per hook and object after all orders of
//!   an operation (after the order itself outside one), on the end state, in the identity of the
//!   operation; a failing one fails the whole operation.
//! * Filters read `a = 'v'`, `a.exists()`, `a.empty()`, `_frozen = …` and one `in (…)`, joined by
//!   `and`; attributes of types attachable to the filter's type count by their name, where the
//!   reader may read that part.
//! * An object records who created it (`created_by` of its view).
//! * References protect their target, as in the kernel since 0.13.0-beta.1: a delete still ends
//!   the links of the model, but every link a live object outside the deleted set held to the
//!   deleted object (or one of its parts) is noted, and at the end of the operation (the order
//!   from outside, or the operation called) a holder still there and not frozen refuses the whole
//!   operation with 409 `object.referenced` (`params.blockers` as `{object, type, field,
//!   target}` the identity reads, `total`, `more_hidden`; `target` named where the identity reads
//!   it). A holder frozen in the same operation no longer protects (the freeze comes before the
//!   check, as in the kernel). Links of assignments to their holder
//!   are the kernel's own and do not count; a link of the builders under a bare end counts where
//!   a type of its holder declares that end. `blockers` answers the same without failing, as a
//!   trial: with ids the references to them and their parts (`target` always named for the ids
//!   given, for a part only where the identity reads it), with the empty list what the
//!   operation's earlier deletes leave in the way; `object.not_found`
//!   for an id the identity cannot read that the operation did not delete, `object.frozen` for a
//!   part of a frozen whole, `room.not_empty` for a room that is not empty; [`World::fail_blockers`]
//!   prepares an error for an id (`blockers.unavailable`, …).
//! * Hooks of phase `transaction` run once per hook at the end of the transaction (the operation
//!   called, or the order from outside), as the carrier, read-only, in pages of 100, with
//!   `changed: [{id, kinds, deleted, attached, detached, by}]`; `kinds` hold every change of the
//!   object (over all its types), `part` reaches every whole above a changed part, `by` lists the
//!   identities that wrote the object. `before` hooks run on `update`, `link`, `unlink` and `text`
//!   as well (in the order's identity); `after` hooks on `attach` and `detach` run for every type
//!   of the object, with `typeName`.
//! * Processing types (`@retries`): [`World::fail`] counts an attempt for an identity with `write`
//!   on the type, sets the waiting time and attaches the failure type at the limit or on `final`,
//!   in the kernel's own identity (`kernel`); the lock of a drone filter on such a type leaves out
//!   objects with an open failure or in their waiting time. [`World::resolve`] resolves a failure
//!   for an identity with `delete` on the failure type at the root room. Only the kernel writes a
//!   failure type (`failure.kernel_only`); taking the processing type off while its failure hangs
//!   fails on the precondition of the failure type, unless [`World::detach_takes_failure`] is on.
//! * `freeze` marks the object; as in the kernel it is frozen with its parts at the end of the
//!   transaction (the operation called, or the order from outside), before the hooks of its end,
//!   so reads and writes later in the same operation still see it unfrozen. It is refused for an
//!   object with a `@noFreeze` type (`object.no_freeze`); `hold` needs `write` on one type of the object; `content-ticket` gives a
//!   ticket for an object's content that a `content` operation takes (the same file, no copy).

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value, json};

use super::catalog::{Catalog, Right};
use crate::{Host, Live};

pub const ROOT: &str = "root";
pub const PARK: &str = "park";
pub const SYSTEM: &str = "tpl:system";

/// The ends of `tasks:Task` held at the task that make it part of a series or a whole.
const TASK_SERIES_ENDS: [&str; 3] = ["series", "current", "parent"];
pub const NOW: &str = "2026-12-07T10:00:00Z";
const ROOM: &str = "base:Room";
const ASSIGNMENT: &str = "base:Assignment";
const PROFILE: &str = "base:Profile";
const ACCOUNT: &str = "base:Account";

#[derive(Clone, Debug)]
pub struct Room {
    pub id: String,
    pub name: String,
    pub parent: Option<String>,
    /// The account that made it: [`KERNEL_ACCOUNT`] for the rooms the kernel makes.
    pub created_by: String,
}

/// `created_by` of what the kernel makes (the rooms a module declares, among them).
pub const KERNEL_ACCOUNT: &str = "00000000-0000-0000-0000-000000000000";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Obj {
    pub id: String,
    pub types: Vec<String>,
    pub parts: BTreeMap<String, Map<String, Value>>,
    pub texts: BTreeMap<String, String>,
    pub content: Value,
    pub refs: BTreeMap<String, Vec<String>>,
    pub version: i64,
    pub rooms: Vec<String>,
    pub whole: Option<String>,
    pub frozen: bool,
    /// Hidden (`hide`): there only for a caller who may hide it, and never in lists (module code
    /// cannot ask for `?hidden=true`).
    pub hidden: bool,
    /// The identity whose order created it; empty for objects of the builders.
    pub created_by: String,
}

/// The key of the kernel's link of a clone to its source (`base:clonedFrom`, end `clonedFrom`).
const CLONED_FROM: &str = "base:Object.clonedFrom";

/// One object a `clone` makes: its source, and what it takes over.
struct ClonePart {
    from: String,
    types: Map<String, Value>,
    texts: BTreeMap<String, String>,
    content: Value,
    refs: Vec<(String, Vec<String>)>,
    whole: Option<String>,
}

/// The end a link key names: the part after the reference's type.
fn end_of(key: &str) -> &str {
    key.rsplit_once('.').map_or(key, |(_, e)| e)
}

/// The type a link key names, if it is a reference.
fn type_of_key(key: &str) -> Option<&str> {
    key.rsplit_once('.').map(|(t, _)| t)
}

impl Obj {
    /// The ids linked at `end`, under any reference.
    pub fn ends(&self, end: &str) -> Vec<String> {
        self.refs
            .iter()
            .filter(|(k, _)| end_of(k) == end)
            .flat_map(|(_, v)| v.clone())
            .collect()
    }

    pub fn carries(&self, type_: &str) -> bool {
        self.types.iter().any(|t| t == type_)
    }
}

/// What one transaction changed at one object.
#[derive(Clone, Debug, Default)]
struct Change {
    kinds: BTreeSet<String>,
    attached: Vec<String>,
    detached: Vec<String>,
    deleted: bool,
    by: Vec<String>,
    /// Every type the object carried at any change.
    types: BTreeSet<String>,
}

/// The identity of the kernel itself, in hooks it runs (resolving and counting failures).
pub const KERNEL: &str = "kernel";

#[derive(Clone, Default)]
struct State {
    rooms: BTreeMap<String, Room>,
    objects: BTreeMap<String, Obj>,
    module_rooms: BTreeMap<String, String>,
    next: u64,
    uploads: BTreeMap<(String, String), Vec<u8>>,
    guardians: BTreeSet<String>,
    /// Agent accounts a person invited: only a tenant administrator assigns for them.
    delegated: BTreeSet<String>,
    /// Ids of the objects of type `base:Assignment`.
    assignments: BTreeSet<String>,
    /// Agent accounts a module made, by module: only that module's carrier assigns for them.
    module_agents: BTreeMap<String, String>,
    /// A room created under `tpl/requests` with this name brings a second one with it, as if
    /// another transaction had committed it in the meantime.
    inject_room: Option<String>,
    /// The id of the room `inject_room` brought.
    injected: Option<String>,
    short_pages: Option<usize>,
    /// (object, room) placements the placement rule made.
    rule_placed: BTreeSet<(String, String)>,
    /// (object, room) where a placement by hand lies next to the rule's own.
    hand_too: BTreeSet<(String, String)>,
    /// Tickets for the content of an object: ticket -> content.
    tickets: BTreeMap<String, Value>,
    /// Attempts the kernel counted: (object, processing type) -> (attempts, waiting until).
    attempts: BTreeMap<(String, String), (u32, u64)>,
    /// Objects a `freeze` of the running transaction marked: frozen with their parts at its end,
    /// before the hooks of its end read the end state.
    to_freeze: BTreeSet<String>,
}

pub struct World {
    cat: RefCell<Catalog>,
    st: RefCell<State>,
    depth: Cell<u32>,
    /// The local references of the running frame (one run of an operation, a call or a hook):
    /// they hold across its orders (a second create with the same one is
    /// `order.duplicate_ref`); each frame starts with none.
    order_refs: RefCell<std::collections::BTreeSet<String>>,
    log: RefCell<Vec<String>>,
    /// Objects whose `get` fails with the given error id, for every identity.
    get_fails: RefCell<BTreeMap<String, String>>,
    /// `id art` -> error id of `may`
    may_fails: RefCell<BTreeMap<String, String>>,
    /// Objects every write to which fails with the given error id (a lock someone holds).
    write_fails: RefCell<BTreeMap<String, String>>,
    /// `content-ticket` for these objects fails with the error id.
    ticket_fails: RefCell<BTreeMap<String, String>>,
    /// Types whose creation fails with the given error id.
    create_fails: RefCell<BTreeMap<String, String>>,
    /// Texts a message of `fail` must not contain (`failure.bad_message`).
    bad_messages: RefCell<Vec<String>>,
    /// The clock of `clock_ms`, and how far each reading moves it on.
    clock: Cell<u64>,
    tick: Cell<u64>,
    /// The first error of an order inside the running operation.
    poison: RefCell<Option<String>>,
    /// Hooks of phase `commit` the running operation called for: (op, object, params).
    commits: RefCell<Vec<(String, String, Value)>>,
    /// Links that live objects held to what the running operation deleted: (holder, link key,
    /// target).
    doomed: RefCell<Vec<(String, String, String)>>,
    /// What the running operation deleted.
    deleted: RefCell<BTreeSet<String>>,
    /// Errors `blockers` answers for an id.
    blockers_fails: RefCell<BTreeMap<String, String>>,
    /// Objects someone else writes right after every read of module code (`unsettled`).
    unsettled: RefCell<BTreeSet<String>>,
    /// The id lists `blockers` was asked, in order.
    blockers_asked: RefCell<Vec<Vec<String>>>,
    /// What the running transaction changed, for the hooks of phase `transaction`.
    changes: RefCell<BTreeMap<String, Change>>,
    /// Tickets `content-ticket` made in the open order: as in the kernel, they are rows of the
    /// open order's database transaction, and a request of an explicit transaction (its own
    /// database transaction) does not find them before the open order is committed.
    fresh_tickets: RefCell<BTreeSet<String>>,
    /// Taking a processing type off takes its open failure along.
    detach_takes_failure: Cell<bool>,
    /// The tasks module keeps its marker `tasks:Open` on every open task and every task with a
    /// role (since tasks 0.8; off: an earlier version, without it).
    open_marker: Cell<bool>,
    /// Hook operations the test switched off.
    hooks_off: RefCell<BTreeSet<String>>,
    /// An order from outside, or the kernel's own work, is running: the operations it runs as
    /// hooks do not end the transaction.
    outer: Cell<bool>,
    /// The explicit transactions of module code and the locks by filter (see `tx`). They live
    /// outside the state: an operation that fails leaves them as they are.
    txw: RefCell<tx::Txs>,
    /// The states the running operation and its orders started from: what restoring after a
    /// failure goes back to. Work that must outlive a failure (the end of a transaction, a
    /// failed attempt counted from module code) is written into each of them as well.
    bases: RefCell<Vec<State>>,
    /// The transaction whose request or end is running.
    in_tx: RefCell<Option<String>>,
    /// `get` as the kernel since 0.13.0-beta.2: an object the running operation deleted answers
    /// its view from before the operation, with `"deleted": true` (off: `object.not_found`, as
    /// before).
    deleted_views: Cell<bool>,
}

#[path = "world_tx.rs"]
mod tx;

/// The object id an address in an operation names, in the canonical form (lower case, with
/// hyphens), as the kernel's UUID parser reads it: 32 hex digits, 36 with hyphens, the latter in
/// braces, or after `urn:uuid:` (in any case).
fn kernel_uuid(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let hyphenated = |h: &[u8]| {
        h.len() == 36
            && h.iter().enumerate().all(|(i, c)| match i {
                8 | 13 | 18 | 23 => *c == b'-',
                _ => c.is_ascii_hexdigit(),
            })
    };
    let hex: Vec<u8> = match b.len() {
        32 if b.iter().all(u8::is_ascii_hexdigit) => b.to_vec(),
        36 if hyphenated(b) => b.iter().copied().filter(|c| *c != b'-').collect(),
        38 if b[0] == b'{' && b[37] == b'}' && hyphenated(&b[1..37]) => {
            b[1..37].iter().copied().filter(|c| *c != b'-').collect()
        }
        45 if b[..9].eq_ignore_ascii_case(b"urn:uuid:") && hyphenated(&b[9..]) => {
            b[9..].iter().copied().filter(|c| *c != b'-').collect()
        }
        _ => return None,
    };
    let h = String::from_utf8(hex).ok()?.to_ascii_lowercase();
    Some(format!(
        "{}-{}-{}-{}-{}",
        &h[..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..]
    ))
}

fn kerr(id: &str, description: &str) -> String {
    json!({ "error_id": id, "description": description, "params": {} }).to_string()
}

fn denied(what: &str) -> String {
    kerr("rights.denied", what)
}

/// A kernel error with parameters (`reason`, `profile`, …), as module code reads them.
fn kerr_with(id: &str, description: &str, params: Value) -> String {
    json!({ "error_id": id, "description": description, "params": params }).to_string()
}

/// The opaque cursor of `room-children` after the object `id`.
fn room_cursor(id: &str) -> String {
    format!("rc~{}", id.chars().rev().collect::<String>())
}

/// The object a cursor of `room-children` names, `None` for anything this host did not hand out.
fn room_cursor_id(cursor: &str) -> Option<String> {
    cursor
        .strip_prefix("rc~")
        .filter(|r| !r.is_empty())
        .map(|r| r.chars().rev().collect())
}

fn not_found(id: &str) -> String {
    kerr("object.not_found", &format!("no readable object {id}"))
}

impl World {
    /// Reads TPL_CATALOG and the foreign profiles; panics with a message naming the variable.
    #[allow(clippy::new_without_default)]
    pub fn new() -> World {
        World::with_catalog(Catalog::load())
    }

    pub fn with_catalog(cat: Catalog) -> World {
        let mut st = State::default();
        // the kernel's own context (failure count and list) passes every right, as a guardian
        st.guardians.insert(KERNEL.to_string());
        st.rooms.insert(
            ROOT.into(),
            Room {
                id: ROOT.into(),
                name: ROOT.into(),
                parent: None,
                created_by: KERNEL_ACCOUNT.into(),
            },
        );
        st.rooms.insert(
            PARK.into(),
            Room {
                id: PARK.into(),
                name: PARK.into(),
                parent: None,
                created_by: KERNEL_ACCOUNT.into(),
            },
        );
        let w = World {
            cat: RefCell::new(cat.clone()),
            st: RefCell::new(st),
            depth: Cell::new(0),
            order_refs: RefCell::new(Default::default()),
            log: RefCell::new(vec![]),
            get_fails: RefCell::new(BTreeMap::new()),
            may_fails: RefCell::new(BTreeMap::new()),
            write_fails: RefCell::new(BTreeMap::new()),
            ticket_fails: RefCell::new(BTreeMap::new()),
            create_fails: RefCell::new(BTreeMap::new()),
            bad_messages: RefCell::new(vec![]),
            clock: Cell::new(0),
            tick: Cell::new(0),
            poison: RefCell::new(None),
            commits: RefCell::new(vec![]),
            doomed: RefCell::new(vec![]),
            deleted: RefCell::new(BTreeSet::new()),
            blockers_fails: RefCell::new(BTreeMap::new()),
            unsettled: RefCell::new(BTreeSet::new()),
            blockers_asked: RefCell::new(vec![]),
            changes: RefCell::new(BTreeMap::new()),
            fresh_tickets: RefCell::new(BTreeSet::new()),
            detach_takes_failure: Cell::new(false),
            open_marker: Cell::new(true),
            hooks_off: RefCell::new(BTreeSet::new()),
            outer: Cell::new(false),
            txw: RefCell::new(tx::Txs::default()),
            bases: RefCell::new(vec![]),
            in_tx: RefCell::new(None),
            deleted_views: Cell::new(false),
        };
        // the module's rooms, parents first
        for path in &cat.rooms {
            let parent = match path.rsplit_once('/') {
                Some((p, _)) => w.room(p),
                None => ROOT.to_string(),
            };
            let id = w.add_room(path, &parent);
            w.st.borrow_mut().module_rooms.insert(path.clone(), id);
        }
        for p in &cat.profiles {
            let mut o = Obj {
                id: p.name.clone(),
                types: vec![PROFILE.into()],
                rooms: vec![PARK.into()],
                version: 1,
                ..Obj::default()
            };
            o.parts.insert(PROFILE.into(), Map::new());
            w.st.borrow_mut().objects.insert(p.name.clone(), o);
        }
        w
    }

    // ----- builders: write without checking rights -----

    fn fresh(st: &mut State) -> String {
        st.next += 1;
        // object ids look like the kernel's (UUIDs): module code tells them from local names
        format!("00000000-0000-4000-8000-{:012}", st.next)
    }

    /// The id of a module room by path, or of `root`.
    pub fn room(&self, path: &str) -> String {
        if path == ROOT {
            return ROOT.into();
        }
        self.st
            .borrow()
            .module_rooms
            .get(path)
            .cloned()
            .unwrap_or_else(|| panic!("no module room {path}"))
    }

    pub fn add_room(&self, name: &str, parent: &str) -> String {
        self.add_room_by(name, parent, KERNEL_ACCOUNT)
    }

    /// A room an account made (not the kernel).
    pub fn add_room_by(&self, name: &str, parent: &str, by: &str) -> String {
        let mut st = self.st.borrow_mut();
        let id = World::fresh(&mut st);
        st.rooms.insert(
            id.clone(),
            Room {
                id: id.clone(),
                name: name.into(),
                parent: Some(parent.into()),
                created_by: by.into(),
            },
        );
        id
    }

    /// Takes a module room out of `rooms()` (the room itself stays).
    pub fn forget_module_room(&self, path: &str) {
        self.st.borrow_mut().module_rooms.remove(path);
    }

    pub fn account(&self, id: &str) -> String {
        let mut o = Obj {
            id: id.into(),
            types: vec![ACCOUNT.into()],
            rooms: vec![ROOT.into()],
            version: 1,
            ..Obj::default()
        };
        o.parts.insert(ACCOUNT.into(), Map::new());
        self.st.borrow_mut().objects.insert(id.into(), o);
        id.into()
    }

    /// An agent account a person invited (a delegated account).
    #[allow(dead_code)]
    pub fn delegated(&self, id: &str) {
        self.st.borrow_mut().delegated.insert(id.into());
    }

    /// An agent account the module `module` made.
    #[allow(dead_code)]
    pub fn module_agent(&self, id: &str, module: &str) {
        self.st
            .borrow_mut()
            .module_agents
            .insert(id.into(), module.into());
    }

    pub fn guardian(&self, id: &str) {
        self.st.borrow_mut().guardians.insert(id.into());
    }

    /// An assignment of `profile` to `holder`: at `room` (`profileRooms: false`), or with the
    /// profile's rooms (`profileRooms: true`, lying in `root`) when `room` is `None`.
    pub fn assign(&self, holder: &str, profile: &str, room: Option<&str>) -> String {
        assert!(
            self.cat.borrow().profile(profile).is_some(),
            "no profile {profile}"
        );
        let mut st = self.st.borrow_mut();
        let id = World::fresh(&mut st);
        let mut o = Obj {
            id: id.clone(),
            types: vec![ASSIGNMENT.into()],
            rooms: vec![room.unwrap_or(ROOT).into()],
            version: 1,
            ..Obj::default()
        };
        let mut a = Map::new();
        a.insert("profile".into(), json!(profile));
        a.insert("profileRooms".into(), json!(room.is_none()));
        o.parts.insert(ASSIGNMENT.into(), a);
        o.refs.insert("holder".into(), vec![holder.into()]);
        st.objects.insert(id.clone(), o);
        st.assignments.insert(id.clone());
        id
    }

    /// An object with the given types and attributes, lying in `rooms`.
    pub fn object(&self, types: &[(&str, Value)], rooms: &[&str]) -> String {
        let mut st = self.st.borrow_mut();
        let id = World::fresh(&mut st);
        let mut o = Obj {
            id: id.clone(),
            rooms: rooms.iter().map(|r| r.to_string()).collect(),
            version: 1,
            ..Obj::default()
        };
        for (t, a) in types {
            o.types.push(t.to_string());
            o.parts
                .insert(t.to_string(), a.as_object().cloned().unwrap_or_default());
        }
        st.objects.insert(id.clone(), o);
        id
    }

    /// An object that is part of `whole` (it lies where its whole lies) and is linked at `end`.
    #[allow(dead_code)]
    pub fn part_of(&self, whole: &str, end: &str, types: &[(&str, Value)]) -> String {
        let id = self.object(types, &[]);
        let mut st = self.st.borrow_mut();
        st.objects.get_mut(&id).unwrap().whole = Some(whole.into());
        st.objects
            .get_mut(whole)
            .unwrap()
            .refs
            .entry(end.into())
            .or_default()
            .push(id.clone());
        id
    }

    /// Makes `part` a part of `whole` (`@partOf`): it lies where its whole lies.
    pub fn set_whole(&self, part: &str, whole: &str) {
        self.st.borrow_mut().objects.get_mut(part).unwrap().whole = Some(whole.into());
    }

    pub fn link(&self, from: &str, end: &str, to: &str) {
        self.st
            .borrow_mut()
            .objects
            .get_mut(from)
            .unwrap()
            .refs
            .entry(end.into())
            .or_default()
            .push(to.into());
    }

    /// From now on someone else writes `id` (a new version) right after every read of module code.
    pub fn unsettled(&self, id: &str) {
        self.unsettled.borrow_mut().insert(id.into());
    }

    /// The id lists `blockers` was asked so far, in order.
    pub fn blockers_asked(&self) -> Vec<Vec<String>> {
        self.blockers_asked.borrow().clone()
    }

    /// Ends a link `link` made (as someone else would, outside the module).
    pub fn unlink(&self, from: &str, end: &str, to: &str) {
        if let Some(v) = self
            .st
            .borrow_mut()
            .objects
            .get_mut(from)
            .unwrap()
            .refs
            .get_mut(end)
        {
            v.retain(|t| t != to);
        }
    }

    pub fn set_text(&self, id: &str, text_type: &str, text: &str) {
        self.st
            .borrow_mut()
            .objects
            .get_mut(id)
            .unwrap()
            .texts
            .insert(text_type.into(), text.into());
    }

    /// Takes a text off an object, without hooks or rights.
    pub fn remove_text(&self, id: &str, text_type: &str) {
        self.st
            .borrow_mut()
            .objects
            .get_mut(id)
            .unwrap()
            .texts
            .remove(text_type);
    }

    /// Deletes a room (and nothing in it).
    pub fn delete_room(&self, id: &str) {
        self.st.borrow_mut().rooms.remove(id);
    }

    pub fn set_content(&self, id: &str, content: Value) {
        self.st.borrow_mut().objects.get_mut(id).unwrap().content = content;
    }

    /// Attaches a type without hooks or rights: stock from before a hook existed.
    pub fn attach_raw(&self, id: &str, type_: &str) {
        let mut st = self.st.borrow_mut();
        let o = st.objects.get_mut(id).unwrap();
        o.types.push(type_.into());
        o.parts.insert(type_.into(), Default::default());
        o.version += 1;
    }

    pub fn set_attr(&self, id: &str, type_: &str, name: &str, value: Value) {
        let mut st = self.st.borrow_mut();
        let o = st.objects.get_mut(id).unwrap();
        o.parts
            .entry(type_.into())
            .or_default()
            .insert(name.into(), value);
        o.version += 1;
    }

    pub fn put_upload(&self, who: &str, handle: &str, data: Vec<u8>) {
        self.st
            .borrow_mut()
            .uploads
            .insert((who.into(), handle.into()), data);
    }

    /// Every reading of the clock moves it on by `ms`.
    pub fn tick_ms(&self, ms: u64) {
        self.tick.set(ms);
    }

    pub fn short_pages(&self, n: usize) {
        self.st.borrow_mut().short_pages = Some(n);
    }

    #[allow(dead_code)]
    pub fn inject_room_on_create(&self, name: &str) {
        self.st.borrow_mut().inject_room = Some(name.into());
    }

    /// The id of the room `inject_room_on_create` brought, once it exists.
    #[allow(dead_code)]
    pub fn injected_room(&self) -> Option<String> {
        self.st.borrow().injected.clone()
    }

    /// Marks a placement as made by the placement rule (for test data built without orders).
    #[allow(dead_code)]
    pub fn placed_by_rule(&self, id: &str, room: &str) {
        let mut st = self.st.borrow_mut();
        let o = st.objects.get_mut(id).unwrap();
        if !o.rooms.iter().any(|r| r == room) {
            o.rooms.push(room.into());
        }
        st.rule_placed.insert((id.into(), room.into()));
    }

    /// The host calls so far, in sequence, as `"<identity> <function> <argument>"`; an order
    /// lists the kinds of its operations and ends in ` expectVersions` if it carried them. Not
    /// rolled back with a transaction.
    /// `content-ticket` for object `id` fails with `error_id` (`None`: no more).
    pub fn fail_ticket(&self, id: &str, error_id: Option<&str>) {
        let mut f = self.ticket_fails.borrow_mut();
        match error_id {
            Some(e) => f.insert(id.into(), e.into()),
            None => f.remove(id),
        };
    }

    /// Hides object `id` past every hook and right (as a builder).
    pub fn hide(&self, id: &str) {
        self.st.borrow_mut().objects.get_mut(id).unwrap().hidden = true;
    }

    /// Every ticket `content-ticket` made lapses (expired), as after its 24 hours.
    pub fn expire_tickets(&self) {
        self.st.borrow_mut().tickets.clear();
    }

    pub fn calls(&self) -> Vec<String> {
        self.log.borrow().clone()
    }

    /// From now on every `get` of `id` fails with the kernel error `error_id` (as a room that
    /// vanished after a query, or a passing failure); `None` ends it.
    pub fn fail_get(&self, id: &str, error_id: Option<&str>) {
        let mut f = self.get_fails.borrow_mut();
        match error_id {
            Some(e) => f.insert(id.into(), e.into()),
            None => f.remove(id),
        };
    }

    /// Ends every assignment of `holder` (an account locked out).
    pub fn revoke(&self, holder: &str) {
        let mut st = self.st.borrow_mut();
        let gone: Vec<String> = st
            .assignments
            .iter()
            .filter(|a| {
                st.objects[*a]
                    .refs
                    .get("holder")
                    .is_some_and(|h| h.iter().any(|x| x == holder))
            })
            .cloned()
            .collect();
        for a in gone {
            st.assignments.remove(&a);
            st.objects.remove(&a);
        }
    }

    /// Every `may(id, art)` fails with the kernel error `error_id`; `None` ends it.
    pub fn fail_may(&self, id: &str, art: &str, error_id: Option<&str>) {
        let mut f = self.may_fails.borrow_mut();
        let key = format!("{id} {art}");
        match error_id {
            Some(e) => f.insert(key, e.into()),
            None => f.remove(&key),
        };
    }

    /// Every write to `id` fails with `error_id` (as with a lock someone else holds); `None`
    /// ends that.
    pub fn fail_write(&self, id: &str, error_id: Option<&str>) {
        let mut f = self.write_fails.borrow_mut();
        match error_id {
            Some(e) => f.insert(id.into(), e.into()),
            None => f.remove(id),
        };
    }

    /// From now on the kernel refuses a message of `fail` that contains `text`
    /// (`failure.bad_message`), as it refuses one it takes for content of the object.
    pub fn refuse_messages_with(&self, text: &str) {
        self.bad_messages.borrow_mut().push(text.into());
    }

    /// Creating an object of `type_` fails with `error_id`; `None` ends that.
    pub fn fail_create(&self, type_: &str, error_id: Option<&str>) {
        let mut f = self.create_fails.borrow_mut();
        match error_id {
            Some(e) => f.insert(type_.into(), e.into()),
            None => f.remove(type_),
        };
    }

    /// Whether the tasks module keeps its marker `tasks:Open` (tasks 0.8, the default) or not
    /// (tasks 0.7).
    pub fn tasks_open_marker(&self, on: bool) {
        self.open_marker.set(on);
    }

    /// As the tasks module from 0.8 (`onTaskStep`, as its own account, in the order that changes
    /// the task): the marker `tasks:Open` on a task that is open or has a role, none on others.
    fn sync_open_marker(&self, id: &str) {
        const OPEN: &str = "tasks:Open";
        if !self.open_marker.get() {
            return;
        }
        let mut st = self.st.borrow_mut();
        let Some(o) = st.objects.get_mut(id) else {
            return;
        };
        let want = o.parts.get(crate::TASK).is_some_and(|t| {
            t.get("role")
                .and_then(Value::as_str)
                .is_some_and(|r| !r.is_empty())
                || matches!(
                    t.get("status").and_then(Value::as_str),
                    Some("open" | "in_progress" | "waiting")
                )
        });
        let has = o.types.iter().any(|t| t == OPEN);
        if want && !has {
            o.types.push(OPEN.to_string());
            o.parts.insert(OPEN.to_string(), Map::new());
        } else if !want && has {
            o.types.retain(|t| t != OPEN);
            o.parts.remove(OPEN);
        }
    }

    /// From now on `blockers` answers the kernel error `error_id` when it is asked about `id`
    /// (alone or with others); `None` ends it.
    pub fn fail_blockers(&self, id: &str, error_id: Option<&str>) {
        let mut f = self.blockers_fails.borrow_mut();
        match error_id {
            Some(e) => f.insert(id.into(), e.into()),
            None => f.remove(id),
        };
    }

    /// Whether a link `key` held by `holder` protects its target: not a link of the kernel's
    /// records of rights, and under a bare end only where a type of the holder declares the end.
    fn protecting(&self, st: &State, holder: &Obj, key: &str) -> bool {
        if st.assignments.contains(&holder.id) {
            return false;
        }
        if type_of_key(key).is_some() {
            return true;
        }
        let cat = self.cat.borrow();
        holder.types.iter().any(|t| cat.declares(t, key))
    }

    /// The links live objects outside `set` hold to an object of `set`: (holder, key, target).
    fn links_into(&self, st: &State, set: &BTreeSet<String>) -> Vec<(String, String, String)> {
        let mut out = vec![];
        for o in st.objects.values() {
            if set.contains(&o.id) || o.frozen {
                continue;
            }
            for (k, list) in &o.refs {
                for t in list {
                    if set.contains(t) && self.protecting(st, o, k) {
                        out.push((o.id.clone(), k.clone(), t.clone()));
                    }
                }
            }
        }
        out
    }

    /// The answer of the kernel for blockers `found`, as `who` may see them.
    /// `target` is named for the ids `given`, for another target (a part) only where `who` reads
    /// it, else `null`.
    fn blockers_answer(
        &self,
        st: &State,
        who: &str,
        found: &[(String, String, String)],
        given: &[String],
    ) -> Value {
        let mut list = vec![];
        let mut hidden = false;
        for (holder, key, target) in found {
            let Some(o) = st.objects.get(holder) else {
                continue;
            };
            if !self.readable(st, who, o) {
                hidden = true;
                continue;
            }
            let type_ = type_of_key(key)
                .map(String::from)
                .or_else(|| {
                    let cat = self.cat.borrow();
                    o.types.iter().find(|t| cat.declares(t, key)).cloned()
                })
                .unwrap_or_default();
            let target = if given.contains(target)
                || st
                    .objects
                    .get(target)
                    .is_some_and(|t| self.readable(st, who, t))
            {
                json!(target)
            } else {
                Value::Null
            };
            list.push(
                json!({ "object": holder, "type": type_, "field": end_of(key), "target": target }),
            );
        }
        let total = list.len();
        list.truncate(100);
        json!({ "blockers": list, "total": total, "more_hidden": hidden })
    }

    /// The links noted by the deletes of the running operation whose holder is still there and
    /// not frozen.
    fn still_doomed(&self, st: &State) -> Vec<(String, String, String)> {
        let deleted = self.deleted.borrow();
        self.doomed
            .borrow()
            .iter()
            .filter(|(h, _, _)| {
                !deleted.contains(h) && st.objects.get(h).is_some_and(|o| !o.frozen)
            })
            .cloned()
            .collect()
    }

    /// The kernel's check at the end of an order: live references to what it deleted refuse it.
    fn check_referenced(&self, who: &str) -> Result<(), String> {
        let st = self.st.borrow();
        let found = self.still_doomed(&st);
        if found.is_empty() {
            return Ok(());
        }
        // the targets the order's deletes named (simplified: everything it deleted)
        let named: Vec<String> = self.deleted.borrow().iter().cloned().collect();
        let params = self.blockers_answer(&st, who, &found, &named);
        Err(json!({ "error_id": "object.referenced",
            "description": "live references point at what the order deletes",
            "params": params, "status": 409 })
        .to_string())
    }

    /// `blockers` of module code: what would stand in the way of deleting `ids` now.
    pub(super) fn blockers(&self, who: &str, ids: &[String]) -> Result<Value, String> {
        self.blockers_asked.borrow_mut().push(ids.to_vec());
        for id in ids {
            if let Some(e) = self.blockers_fails.borrow().get(id) {
                return Err(kerr(e, "prepared failure"));
            }
        }
        let st = self.st.borrow();
        let mut set: BTreeSet<String> = BTreeSet::new();
        for id in ids {
            if self.deleted.borrow().contains(id) {
                continue;
            }
            if st.rooms.contains_key(id) {
                let busy = st.rooms.values().any(|r| r.parent.as_deref() == Some(id))
                    || st
                        .objects
                        .values()
                        .any(|o| o.rooms.contains(id) && !ids.contains(&o.id));
                if busy {
                    return Err(kerr("room.not_empty", "the room is not empty"));
                }
                continue;
            }
            let o = st.objects.get(id).ok_or_else(|| not_found(id))?;
            if !self.readable(&st, who, o) {
                return Err(not_found(id));
            }
            if o.whole
                .as_ref()
                .and_then(|w| st.objects.get(w))
                .is_some_and(|w| w.frozen)
            {
                return Err(kerr("object.frozen", "the whole is frozen"));
            }
            set.insert(id.clone());
            for p in st
                .objects
                .values()
                .filter(|p| p.whole.as_deref() == Some(id))
            {
                set.insert(p.id.clone());
            }
        }
        // as the kernel: a list names only the references to its ids and the parts deleted with
        // them; what the operation's earlier deletes leave in the way comes with the empty list
        if ids.is_empty() {
            let named: Vec<String> = self.deleted.borrow().iter().cloned().collect();
            return Ok(self.blockers_answer(&st, who, &self.still_doomed(&st), &named));
        }
        let mut found = self.links_into(&st, &set);
        // an id the operation deleted already: what still points at it
        for d in self.still_doomed(&st) {
            if ids.contains(&d.2) && !found.contains(&d) {
                found.push(d);
            }
        }
        Ok(self.blockers_answer(&st, who, &found, ids))
    }

    /// A new operation from outside: nothing deleted yet.
    fn fresh_deletes(&self) {
        self.doomed.borrow_mut().clear();
        self.deleted.borrow_mut().clear();
    }

    /// Freezes an object.
    pub fn freeze(&self, id: &str) {
        self.st.borrow_mut().objects.get_mut(id).unwrap().frozen = true;
    }

    /// Taking a processing type off takes its open failure along (`true`), or fails on the
    /// failure type's precondition (`false`, the default).
    #[allow(dead_code)]
    pub fn detach_takes_failure(&self, on: bool) {
        self.detach_takes_failure.set(on);
    }

    /// `get` of an object the running operation deleted answers its view from before the
    /// operation, marked `"deleted": true`, as the kernel since 0.13.0-beta.2 (`true`), or
    /// `object.not_found` (`false`, the default).
    #[allow(dead_code)]
    pub fn deleted_views(&self, on: bool) {
        self.deleted_views.set(on);
    }

    /// The view `get` answers with [`World::deleted_views`] on for an object the running
    /// operation deleted: read in the state the operation started from, marked `deleted`.
    /// `None` where that does not apply (switched off, not deleted by it, there again, or no
    /// operation running).
    fn deleted_view(&self, who: &str, id: &str) -> Option<Result<Value, String>> {
        if !self.deleted_views.get()
            || !self.deleted.borrow().contains(id)
            || self.st.borrow().objects.contains_key(id)
        {
            return None;
        }
        let before = self.bases.borrow().first().cloned()?;
        let now = self.st.replace(before);
        let v = self.view(who, id);
        *self.st.borrow_mut() = now;
        Some(v.map(|mut v| {
            v["deleted"] = json!(true);
            v
        }))
    }

    /// Switches a hook operation off (`false`) or on again.
    #[allow(dead_code)]
    pub fn hook_on(&self, op: &str, on: bool) {
        let mut h = self.hooks_off.borrow_mut();
        if on {
            h.remove(op);
        } else {
            h.insert(op.into());
        }
    }

    /// Moves the clock on by `ms`.
    pub fn advance_ms(&self, ms: u64) {
        self.clock.set(self.clock.get() + ms);
    }

    /// The attempts the kernel counted for the object and processing type.
    pub fn attempts(&self, id: &str, type_: &str) -> u32 {
        self.st
            .borrow()
            .attempts
            .get(&(id.to_string(), type_.to_string()))
            .map_or(0, |a| a.0)
    }

    fn write_fail(&self, id: &str) -> Result<(), String> {
        if let Some(e) = self.write_fails.borrow().get(id) {
            return Err(kerr(e, "prepared failure"));
        }
        self.tx_write_lock(id)
    }

    pub fn clear_calls(&self) {
        self.log.borrow_mut().clear();
    }

    fn note(&self, who: &str, what: &str, arg: &str) {
        self.log.borrow_mut().push(format!("{who} {what} {arg}"));
    }

    // ----- inspection -----

    pub fn obj(&self, id: &str) -> Option<Obj> {
        self.st.borrow().objects.get(id).cloned()
    }

    pub fn rooms_named(&self, name: &str) -> Vec<Room> {
        self.st
            .borrow()
            .rooms
            .values()
            .filter(|r| r.name == name)
            .cloned()
            .collect()
    }

    /// The assignments of `holder` as (profile, room, profileRooms).
    #[allow(dead_code)]
    pub fn assignments(&self, holder: &str) -> Vec<(String, String, bool)> {
        self.st
            .borrow()
            .objects
            .values()
            .filter(|o| o.types.iter().any(|t| t == ASSIGNMENT))
            .filter(|o| {
                o.refs
                    .get("holder")
                    .is_some_and(|h| h.iter().any(|x| x == holder))
            })
            .map(|o| {
                (
                    o.parts[ASSIGNMENT]["profile"]
                        .as_str()
                        .unwrap_or("")
                        .to_string(),
                    o.rooms[0].clone(),
                    o.parts[ASSIGNMENT]["profileRooms"]
                        .as_bool()
                        .unwrap_or(false),
                )
            })
            .collect()
    }

    /// Ids of the objects of a type lying in a room.
    pub fn in_room(&self, room: &str, type_: &str) -> Vec<String> {
        let st = self.st.borrow();
        st.objects
            .values()
            .filter(|o| o.types.iter().any(|t| t == type_))
            .filter(|o| World::placements(&st, o).iter().any(|r| r == room))
            .map(|o| o.id.clone())
            .collect()
    }

    pub fn snapshot_ids(&self) -> (Vec<String>, Vec<String>) {
        let st = self.st.borrow();
        (
            st.rooms.keys().cloned().collect(),
            st.objects.keys().cloned().collect(),
        )
    }

    // ----- rights -----

    fn resolve_fixed(st: &State, room: &str) -> Option<String> {
        if room == ROOT {
            return Some(ROOT.into());
        }
        st.module_rooms.get(room).cloned().or_else(|| {
            st.rooms
                .values()
                .find(|r| r.name == room && r.parent.as_deref() == Some(ROOT))
                .map(|r| r.id.clone())
        })
    }

    fn rows(cat: &Catalog, profile: &str, out: &mut Vec<Right>, seen: &mut Vec<String>) {
        if seen.iter().any(|s| s == profile) {
            return;
        }
        seen.push(profile.into());
        if let Some(p) = cat.profile(profile) {
            out.extend(p.rights.iter().filter(|r| r.sign == "+").cloned());
            for i in &p.includes {
                World::rows(cat, i, out, seen);
            }
        }
    }

    /// (profile, room the rights act at, profileRooms) for every assignment of `who`.
    fn holdings(&self, st: &State, who: &str) -> Vec<(String, Option<String>, bool)> {
        let mut out = vec![];
        for (carrier, profiles) in &self.cat.borrow().carriers {
            if carrier == who {
                out.extend(profiles.iter().map(|p| (p.clone(), None, true)));
            }
        }
        for o in st.assignments.iter().filter_map(|a| st.objects.get(a)) {
            if !o
                .refs
                .get("holder")
                .is_some_and(|h| h.iter().any(|x| x == who))
            {
                continue;
            }
            let Some(profile) = o.parts[ASSIGNMENT].get("profile").and_then(Value::as_str) else {
                continue;
            };
            let pr = o.parts[ASSIGNMENT]
                .get("profileRooms")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            out.push((profile.to_string(), o.rooms.first().cloned(), pr));
        }
        out
    }

    fn below(st: &State, at: &str, room: &str) -> bool {
        let mut cur = Some(room.to_string());
        while let Some(r) = cur {
            if r == at {
                return true;
            }
            cur = st.rooms.get(&r).and_then(|x| x.parent.clone());
        }
        false
    }

    /// Whether `who` holds `art` on `type_` in `room`.
    fn grants(&self, st: &State, who: &str, art: &str, type_: &str, room: &str) -> bool {
        if st.guardians.contains(who) {
            return true;
        }
        let cat = self.cat.borrow();
        for (profile, at, profile_rooms) in self.holdings(st, who) {
            let mut rows = vec![];
            World::rows(&cat, &profile, &mut rows, &mut vec![]);
            for r in rows {
                if !r.art.iter().any(|a| a == art) {
                    continue;
                }
                if !r.types.iter().any(|t| t == type_ || t == "*") {
                    continue;
                }
                // a right without a room acts only where its profile is assigned
                let acts = match (r.room.is_empty(), profile_rooms) {
                    (true, true) => None,
                    (false, true) => World::resolve_fixed(st, &r.room),
                    (_, false) => at.clone(),
                };
                if acts.is_some_and(|a| World::below(st, &a, room)) {
                    return true;
                }
            }
        }
        false
    }

    /// The module whose carrier `who` is (`tpl:system` is the carrier of `tpl`).
    fn carrier_module(&self, who: &str) -> Option<String> {
        self.cat
            .borrow()
            .carriers
            .iter()
            .any(|(c, _)| c == who)
            .then(|| who.split(':').next().unwrap_or("").to_string())
    }

    /// As the kernel's limits of granting, for creating and ending an assignment of `profile` at
    /// `room` (after `grant` there): a profile that hands out `place`, `remove` or `grant` is
    /// reserved to guardians and to the module's carriers in the module's rooms
    /// (`grant.reserved`, reason `rights`); every right of the profile must be the actor's own
    /// there (`grant.beyond_own`).
    fn grant_limits(&self, st: &State, who: &str, profile: &str, room: &str) -> Result<(), String> {
        if !self.grants(st, who, "grant", ASSIGNMENT, room) {
            return Err(self.at_room(st, who, room, denied("grant base:Assignment")));
        }
        if st.guardians.contains(who) {
            return Ok(());
        }
        let mut rows = vec![];
        World::rows(&self.cat.borrow(), profile, &mut rows, &mut vec![]);
        let reserved = rows.iter().any(|r| {
            r.art
                .iter()
                .any(|a| matches!(a.as_str(), "place" | "remove" | "grant"))
        });
        let module = profile.split(':').next().unwrap_or("");
        let in_tree = module == self.cat.borrow().module
            && st.module_rooms.values().any(|m| World::below(st, m, room));
        if reserved && !in_tree {
            return Err(kerr_with(
                "grant.reserved",
                "only an administrator, or the module's carrier in the module's rooms, may assign this profile here",
                json!({ "profile": profile, "room": room, "reason": "rights" }),
            ));
        }
        for r in rows {
            for a in &r.art {
                for t in &r.types {
                    if !self.grants(st, who, a, t, room) {
                        return Err(kerr_with(
                            "grant.beyond_own",
                            &format!("the granting identity lacks {a} on {t}"),
                            json!({ "profile": profile, "art": a, "type": t, "room": room }),
                        ));
                    }
                }
            }
        }
        Ok(())
    }

    /// As the kernel's checks for an assignment that ends: one whose holder is an agent a person
    /// invited only a guardian ends (`rights.denied`, reason `delegated`); a carrier ends its own
    /// module's assignments with `grant` at their room alone; any other is checked as if it were
    /// created; one of a profile that no longer exists needs `grant` only.
    fn check_ending(&self, st: &State, who: &str, o: &Obj) -> Result<(), String> {
        let room = o.rooms[0].clone();
        let delegated = o
            .refs
            .get("holder")
            .is_some_and(|h| h.iter().any(|x| st.delegated.contains(x)));
        if delegated && !st.guardians.contains(who) {
            return Err(kerr_with(
                "rights.denied",
                "not allowed or not found",
                json!({ "art": "grant", "type": ASSIGNMENT, "reason": "delegated" }),
            ));
        }
        let profile = o.parts[ASSIGNMENT]
            .get("profile")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let own = self
            .carrier_module(who)
            .is_some_and(|m| profile.split(':').next() == Some(m.as_str()));
        if own || self.cat.borrow().profile(&profile).is_none() {
            if !self.grants(st, who, "grant", ASSIGNMENT, &room) {
                return Err(denied("grant base:Assignment"));
            }
            return Ok(());
        }
        self.grant_limits(st, who, &profile, &room)
    }

    fn placements(st: &State, o: &Obj) -> Vec<String> {
        match &o.whole {
            Some(w) => st
                .objects
                .get(w)
                .map(|w| World::placements(st, w))
                .unwrap_or_default(),
            None => o.rooms.clone(),
        }
    }

    /// `art` on one type of the object, in one of its rooms; a part inherits read, write and
    /// delete from its whole.
    fn type_art(&self, st: &State, who: &str, o: &Obj, art: &str, type_: &str) -> bool {
        if World::placements(st, o)
            .iter()
            .any(|r| self.grants(st, who, art, type_, r))
        {
            return true;
        }
        matches!(art, "read" | "write" | "delete")
            && o.whole
                .as_ref()
                .and_then(|w| st.objects.get(w))
                .is_some_and(|w| self.all_types(st, who, w, art))
    }

    fn all_types(&self, st: &State, who: &str, o: &Obj, art: &str) -> bool {
        if st.guardians.contains(who) {
            return true;
        }
        if art == "read" {
            return o.types.iter().any(|t| self.type_art(st, who, o, art, t));
        }
        o.types.iter().all(|t| self.type_art(st, who, o, art, t))
    }

    fn readable(&self, st: &State, who: &str, o: &Obj) -> bool {
        // an account reads its own account object (the kernel shows it as `base:Carrier`)
        if o.id == who && o.types.iter().any(|t| t == ACCOUNT) {
            return true;
        }
        if o.hidden && !self.may_hide(st, who, o) {
            return false;
        }
        self.all_types(st, who, o, "read")
    }

    /// As the kernel: a value of an `Enum` attribute is one of its values (`value.invalid`).
    fn enum_rule(&self, op: &Value) -> Result<(), String> {
        let mut written: Vec<(String, &Value)> = vec![];
        if let Some(m) = op["types"].as_object() {
            written.extend(m.iter().map(|(t, v)| (t.clone(), v)));
        }
        if let Some(t) = op["type"].as_str() {
            written.push((t.to_string(), &op["values"]));
        }
        let cat = self.cat.borrow();
        for (t, values) in written {
            for (a, v) in values.as_object().into_iter().flatten() {
                let (Some(allowed), Some(x)) = (cat.enum_values(&t, a), v.as_str()) else {
                    continue;
                };
                if !allowed.iter().any(|e| e == x) {
                    return Err(json!({ "error_id": "value.invalid",
                        "description": "value does not match the attribute type",
                        "params": { "attribute": a, "reason": "value not in enum",
                            "allowed": allowed.join(", ") } })
                    .to_string());
                }
            }
        }
        Ok(())
    }

    /// As the kernel: `hide` on one of the object's types in one of its rooms.
    fn may_hide(&self, st: &State, who: &str, o: &Obj) -> bool {
        st.guardians.contains(who) || o.types.iter().any(|t| self.type_art(st, who, o, "hide", t))
    }

    fn room_readable(&self, st: &State, who: &str, room: &str) -> bool {
        if st.guardians.contains(who) {
            return true;
        }
        let Some(r) = st.rooms.get(room) else {
            return false;
        };
        if let Some(parent) = &r.parent
            && self.grants(st, who, "read", ROOM, parent)
        {
            return true;
        }
        // an assignment at exactly this room
        self.holdings(st, who)
            .iter()
            .any(|(_, at, pr)| !pr && at.as_deref() == Some(room))
    }

    fn target_readable(&self, st: &State, who: &str, id: &str) -> bool {
        if st.rooms.contains_key(id) {
            return self.room_readable(st, who, id);
        }
        // lists leave hidden objects out, also for a caller who may hide them
        st.objects
            .get(id)
            .is_some_and(|o| !o.hidden && self.readable(st, who, o))
    }

    /// As the kernel since 0.13.0-alpha.2: every operation on an existing object first needs
    /// read on it (an object the same order created counts as readable), before the rights, the
    /// state errors and the `before` hooks; otherwise `object.not_found`, as for an unknown id.
    fn read_first(&self, who: &str, id: &str, created: &BTreeSet<String>) -> Result<(), String> {
        if created.contains(id) {
            return Ok(());
        }
        let st = self.st.borrow();
        if st.rooms.contains_key(id) {
            return if self.room_readable(&st, who, id) {
                Ok(())
            } else {
                Err(not_found(id))
            };
        }
        match st.objects.get(id) {
            Some(o) if self.readable(&st, who, o) => Ok(()),
            _ => Err(not_found(id)),
        }
    }

    /// A refusal at a room the caller cannot read answers `room.unknown` (kernel 0.13.0-alpha.2;
    /// park rooms keep their own error): it says nothing about what lies there.
    fn at_room(&self, st: &State, who: &str, room: &str, e: String) -> String {
        if room == PARK || self.room_readable(st, who, room) {
            e
        } else {
            kerr("room.unknown", &format!("no readable room {room}"))
        }
    }

    // ----- reading -----

    fn view(&self, who: &str, id: &str) -> Result<Value, String> {
        self.view_with(who, id, true)
    }

    /// The view of `id` for `who`; `cap` cuts each end to 100 ids as the kernel's view does
    /// (`ends` pages over the whole end).
    fn view_with(&self, who: &str, id: &str, cap: bool) -> Result<Value, String> {
        let st = self.st.borrow();
        if let Some(r) = st.rooms.get(id) {
            if !self.room_readable(&st, who, id) {
                return Err(not_found(id));
            }
            let rooms: Vec<String> = r
                .parent
                .iter()
                .filter(|p| self.room_readable(&st, who, p))
                .cloned()
                .collect();
            return Ok(json!({ "id": id, "room": rooms.first(), "rooms": rooms,
                "types": [{ "type": ROOM }], "parts": [{ "type": ROOM, "attributes": { "name": r.name } }],
                "references": {}, "_version": 1, "created_by": r.created_by }));
        }
        let o = st.objects.get(id).ok_or_else(|| not_found(id))?;
        if !self.readable(&st, who, o) {
            return Err(not_found(id));
        }
        let rooms: Vec<String> = World::placements(&st, o)
            .into_iter()
            .filter(|r| self.room_readable(&st, who, r))
            .collect();
        let parts: Vec<Value> = o
            .types
            .iter()
            .filter(|t| st.guardians.contains(who) || self.type_art(&st, who, o, "read", t))
            .map(
                |t| json!({ "type": t, "attributes": o.parts.get(t).cloned().unwrap_or_default() }),
            )
            .collect();
        let reads = |t: &str| st.guardians.contains(who) || self.type_art(&st, who, o, "read", t);
        let mut refs: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for (key, ids) in &o.refs {
            // a link under a reference shows only to whoever reads the type that declares it
            if let Some(t) = type_of_key(key)
                && o.carries(t)
                && !reads(t)
            {
                continue;
            }
            let list = refs.entry(end_of(key).to_string()).or_default();
            for i in ids {
                if self.target_readable(&st, who, i) && !list.contains(i) {
                    list.push(i.clone());
                }
            }
        }
        // links held at other objects show at their target end (links of the builders under a
        // bare end show only where they are held)
        for (from, other) in &st.objects {
            for (key, ids) in &other.refs {
                if !ids.contains(&id.to_string()) {
                    continue;
                }
                let Some((t, end)) = self.cat.borrow().target(key) else {
                    continue;
                };
                if (t == "*" || self.carries_chain(o, &t)) && self.target_readable(&st, who, from) {
                    let list = refs.entry(end).or_default();
                    if !list.contains(from) {
                        list.push(from.clone());
                    }
                }
            }
        }
        refs.retain(|_, v| !v.is_empty());
        // as the kernel, at most 100 ids per end; longer ends are named in referencesTruncated
        let mut truncated = vec![];
        for (end, v) in refs.iter_mut() {
            if cap && v.len() > 100 {
                v.truncate(100);
                truncated.push(end.clone());
            }
        }
        let cat = self.cat.borrow();
        let texts: Vec<&String> = o
            .texts
            .keys()
            .filter(|t| {
                let owners = cat.text_owners(t);
                owners.is_empty()
                    || owners.iter().any(|owner| o.carries(owner) && reads(owner))
                    || owners.iter().all(|owner| !o.carries(owner)) && reads(&owners[0])
            })
            .collect();
        Ok(json!({ "id": id, "room": rooms.first(), "rooms": rooms,
            "types": o.types.iter().map(|t| json!({ "type": t })).collect::<Vec<_>>(),
            "parts": parts, "content": o.content, "texts": texts,
            "references": refs, "referencesTruncated": truncated, "_version": o.version,
            "frozen": o.frozen, "_frozen": o.frozen,
            "created_by": if o.created_by.is_empty() { Value::Null } else { json!(o.created_by) } }))
    }

    /// The attributes a filter on `type_` reads at the object: the type's own, then those of the
    /// types attachable to it that the reader may read.
    fn filter_attrs(&self, st: &State, who: &str, o: &Obj, type_: &str) -> Map<String, Value> {
        let mut attrs = o.parts.get(type_).cloned().unwrap_or_default();
        let cat = self.cat.borrow();
        let chain = cat.chain(type_);
        for t in &o.types {
            let attachable = cat.requires(t).iter().any(|r| chain.contains(r));
            if !attachable || !(st.guardians.contains(who) || self.type_art(st, who, o, "read", t))
            {
                continue;
            }
            for (k, v) in o.parts.get(t).into_iter().flatten() {
                attrs.entry(k.clone()).or_insert_with(|| v.clone());
            }
        }
        attrs
    }

    fn matches_where(&self, st: &State, who: &str, o: &Obj, type_: &str, expr: &str) -> bool {
        let expr = expr.trim();
        if expr.is_empty() {
            return true;
        }
        let attrs = self.filter_attrs(st, who, o, type_);
        let present = |k: &str| attrs.get(k.trim()).is_some_and(|v| !v.is_null());
        expr.split(" and ").all(|c| {
            let c = c.trim();
            if let Some(v) = c.strip_prefix("_frozen = ") {
                return o.frozen == (v.trim() == "true");
            }
            if let Some(k) = c.strip_suffix(".exists()") {
                return present(k);
            }
            if let Some(k) = c.strip_suffix(".empty()") {
                return !present(k);
            }
            if let Some((k, list)) = c.split_once(" in (") {
                let list = list
                    .strip_suffix(')')
                    .unwrap_or_else(|| panic!("not a list: {c}"));
                let v = attrs.get(k.trim()).and_then(Value::as_str);
                return list
                    .split(',')
                    .map(|x| x.trim().trim_matches('\''))
                    .any(|x| Some(x) == v);
            }
            let (k, v) = c
                .split_once('=')
                .unwrap_or_else(|| panic!("the test host evaluates only attr = 'value', not {c}"));
            let v = v.trim();
            assert!(
                v.starts_with('\'') && v.ends_with('\'') && v.len() >= 2,
                "the test host evaluates only attr = 'value', not {c}"
            );
            attrs.get(k.trim()).and_then(Value::as_str) == Some(&v[1..v.len() - 1])
        })
    }

    fn query(&self, who: &str, type_: &str, filter: &Value) -> Result<Value, String> {
        let st = self.st.borrow();
        if let Some(eq) = filter.get("equals") {
            if filter.get("limit").is_some() || filter.get("after").is_some() {
                return Err(kerr("query.bad_filter", "equals takes no limit or after"));
            }
            let eq = eq.as_object().cloned().unwrap_or_default();
            if type_ == ROOM {
                let out: Vec<Value> = st
                    .rooms
                    .values()
                    .filter(|r| {
                        eq.iter()
                            .all(|(k, v)| k == "name" && v.as_str() == Some(&r.name))
                    })
                    .filter(|r| self.room_readable(&st, who, &r.id))
                    .take(200)
                    .map(|r| json!({ "id": r.id }))
                    .collect();
                return Ok(json!(out));
            }
            let out: Vec<Value> = st
                .objects
                .values()
                .filter(|o| o.types.iter().any(|t| t == type_))
                .filter(|o| self.type_art(&st, who, o, "read", type_))
                .filter(|o| eq.iter().all(|(k, v)| o.parts[type_].get(k) == Some(v)))
                .take(200)
                .map(|o| json!({ "id": o.id }))
                .collect();
            return Ok(json!(out));
        }
        let mut expr = filter
            .get("where")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if let Some(name) = expr.strip_prefix('@') {
            let cat = self.cat.borrow();
            let (_, _, w) = cat
                .filters
                .iter()
                .find(|(n, _, _)| n == name)
                .unwrap_or_else(|| panic!("no filter {name} in the catalog"));
            expr = w.clone();
        }
        // as the kernel: the keys of a filter (`room` with the feature `query-room`)
        if let Some(k) = filter.as_object().and_then(|m| {
            m.keys().find(|k| {
                !matches!(
                    k.as_str(),
                    "where" | "after" | "limit" | "references" | "room"
                )
            })
        }) {
            return Err(kerr("query.bad_filter", &format!("unknown key {k}")));
        }
        let room = filter.get("room").and_then(Value::as_str);
        let after = filter.get("after").and_then(Value::as_str).unwrap_or("");
        let limit = filter.get("limit").and_then(Value::as_u64).unwrap_or(100) as usize;
        let all: Vec<&Obj> = st
            .objects
            .values()
            .filter(|o| o.id.as_str() > after)
            .filter(|o| o.types.iter().any(|t| t == type_))
            // `room`: objects placed in that room only, none in a room the caller cannot read
            .filter(|o| {
                room.is_none_or(|r| {
                    self.room_readable(&st, who, r)
                        && World::placements(&st, o).iter().any(|p| p == r)
                })
            })
            .filter(|o| !o.hidden && self.type_art(&st, who, o, "read", type_))
            .filter(|o| self.matches_where(&st, who, o, type_, &expr))
            .collect();
        // as the kernel: with `references`, each hit as `get` shows it, its references included
        let full = filter.get("references").and_then(Value::as_bool) == Some(true);
        let page: Vec<Value> = all
            .iter()
            .take(limit)
            .map(|o| {
                if full {
                    self.view(who, &o.id)
                        .unwrap_or_else(|_| json!({ "id": o.id }))
                } else {
                    json!({ "id": o.id })
                }
            })
            .collect();
        let next = if all.len() > limit {
            page.last().map(|p| p["id"].clone())
        } else {
            None
        };
        Ok(json!({ "items": page, "next": next }))
    }

    fn room_children(
        &self,
        who: &str,
        room: &str,
        limit: u32,
        cursor: &str,
    ) -> Result<Value, String> {
        let st = self.st.borrow();
        if !(1..=500).contains(&limit) {
            return Err(kerr("value.out_of_range", "limit 1 to 500"));
        }
        if !self.room_readable(&st, who, room) {
            return Err(not_found(room));
        }
        // the cursor is opaque, as the kernel's: what it hands out, never an id
        let after = if cursor.is_empty() {
            String::new()
        } else {
            room_cursor_id(cursor)
                .ok_or_else(|| kerr("query.bad_after", "not a cursor of room-children"))?
        };
        let limit = st
            .short_pages
            .map_or(limit as usize, |n| n.min(limit as usize));
        let all: Vec<&Obj> = st
            .objects
            .values()
            .filter(|o| o.id > after)
            .filter(|o| World::placements(&st, o).iter().any(|r| r == room))
            .filter(|o| self.readable(&st, who, o))
            .collect();
        let objects: Vec<Value> = all
            .iter()
            .take(limit)
            .map(|o| json!({ "id": o.id, "types": o.types }))
            .collect();
        let next = if all.len() > limit {
            objects
                .last()
                .and_then(|o| o["id"].as_str())
                .map(room_cursor)
        } else {
            None
        };
        let rooms: Vec<Value> = if cursor.is_empty() {
            st.rooms
                .values()
                .filter(|r| r.parent.as_deref() == Some(room))
                .filter(|r| self.room_readable(&st, who, &r.id))
                .map(|r| json!({ "id": r.id }))
                .collect()
        } else {
            vec![]
        };
        Ok(json!({ "objects": objects, "rooms": rooms, "roomsMore": false, "next": next }))
    }

    fn may(&self, who: &str, id: &str, art: &str) -> bool {
        let st = self.st.borrow();
        if st.rooms.contains_key(id) {
            // create@ on a room answers as an order creating there would, without a right on
            // the room object
            if let Some(t) = art.strip_prefix("create@") {
                // as the kernel: a type with `@requires` is created on a room only together with
                // what it requires (`create@<Mark>` alone on a room is false)
                let set: Vec<&str> = t.split('+').collect();
                let hostless = set.iter().any(|x| {
                    let req = self.cat.borrow().requires(x);
                    !req.is_empty() && !req.iter().any(|r| set.contains(&r.as_str()))
                });
                return !hostless && set.iter().all(|t| self.grants(&st, who, "create", t, id));
            }
            if !self.room_readable(&st, who, id) {
                return false;
            }
            return art == "read" || self.grants(&st, who, art, ROOM, id);
        }
        let Some(o) = st.objects.get(id) else {
            return false;
        };
        if !self.readable(&st, who, o) {
            return false;
        }
        if let Some((a, t)) = art.split_once('@')
            && a != "create"
        {
            return o.carries(t) && self.type_art(&st, who, o, a, t);
        }
        match art.strip_prefix("create@") {
            Some(t) => {
                // a type with `@requires` only where the object carries what it requires
                let req = self.cat.borrow().requires(t);
                if !req.is_empty() && !req.iter().any(|r| o.carries(r)) {
                    return false;
                }
                !o.carries(t)
                    && World::placements(&st, o)
                        .iter()
                        .any(|r| self.grants(&st, who, "create", t, r))
            }
            None => art == "read" || self.all_types(&st, who, o, art),
        }
    }

    // ----- writing -----

    fn order(&self, who: &str, v: &Value) -> Result<Value, String> {
        let outside = self.depth.get() == 0;
        if outside {
            // an order outside an operation is a module order of its own
            self.fresh_deletes();
            self.order_refs.borrow_mut().clear();
            self.changes.borrow_mut().clear();
            self.fresh_tickets.borrow_mut().clear();
        }
        if v.get("transaction").is_some_and(|t| !t.is_null()) {
            return self.tx_order(who, v);
        }
        self.bases.borrow_mut().push(self.st.borrow().clone());
        let prev = self.outer.replace(self.outer.get() || outside);
        let mut r = self.apply(who, v);
        self.outer.set(prev);
        // outside an operation the order is a transaction of its own: its hooks run now
        if r.is_ok()
            && outside
            && let Err(e) = self.finish(who)
        {
            r = Err(e);
        }
        let snap = self.bases.borrow_mut().pop().expect("the order's base");
        if let Err(e) = &r {
            *self.st.borrow_mut() = snap;
            if self.depth.get() > 0 && self.poison.borrow().is_none() {
                *self.poison.borrow_mut() = Some(e.clone());
            }
        }
        r
    }

    fn resolve_room(st: &State, room: &str) -> Result<String, String> {
        if st.rooms.contains_key(room) {
            return Ok(room.into());
        }
        st.module_rooms
            .get(room)
            .cloned()
            .ok_or_else(|| kerr("room.unknown", &format!("no room {room}")))
    }

    fn apply(&self, who: &str, v: &Value) -> Result<Value, String> {
        let ops = v
            .get("ops")
            .unwrap_or(v)
            .as_array()
            .cloned()
            .ok_or_else(|| kerr("order.bad", "an order is a list of operations"))?;
        if let Some(ev) = v.get("expectVersions").and_then(Value::as_object) {
            let st = self.st.borrow();
            for (id, ver) in ev {
                if st.objects.get(id).map(|o| o.version) != ver.as_i64() {
                    return Err(kerr(
                        "version.changed",
                        "an object changed since it was read",
                    ));
                }
            }
        }
        let mut locals: BTreeMap<String, String> = BTreeMap::new();
        let mut created: BTreeSet<String> = BTreeSet::new();
        // objects a type was created on or attached to, with the types named: for the hooks of
        // phase `commit`
        let mut hooked: Vec<(String, Vec<String>)> = vec![];
        let mut status_written: Vec<String> = vec![];
        // objects the order wrote, and the types it took off
        let mut touched: BTreeSet<String> = BTreeSet::new();
        let mut detached: Vec<(String, String)> = vec![];
        // (object, attach | detach, type) for the `after` hooks
        let mut afters: Vec<(String, String, String)> = vec![];
        // values of `tasks:Task` the last operation wrote: checked right after it, as the hooks of
        // the tasks module do
        let mut task_writes: Vec<(String, Value)> = vec![];
        // tasks the order wrote or linked into a series: checked on the end state
        let mut task_checked: BTreeSet<String> = BTreeSet::new();
        // per local name of a `clone`: what it took and left out
        let mut cloned: Map<String, Value> = Map::new();
        // the objects clones made: checked for required values on the end state
        let mut clones: Vec<String> = vec![];
        let res = |locals: &BTreeMap<String, String>, x: &Value| -> String {
            let s = x.as_str().unwrap_or("").to_string();
            // as the kernel: a local name first, else every form its UUID parser takes
            locals
                .get(&s)
                .cloned()
                .or_else(|| kernel_uuid(&s))
                .unwrap_or(s)
        };
        for op in &ops {
            for (id, v) in task_writes.drain(..) {
                self.task_rule(who, &id, &v)?;
                self.sync_open_marker(&id);
                task_checked.insert(id);
            }
            let kind = op["op"].as_str().unwrap_or("");
            self.enum_rule(op)?;
            match kind {
                "create" => {
                    let names: Vec<String> = op["types"]
                        .as_object()
                        .into_iter()
                        .flatten()
                        .map(|(t, _)| t.clone())
                        .collect();
                    self.create_hooks(who, &names, None, op, None)?;
                    let mut st = self.st.borrow_mut();
                    let room = World::resolve_room(&st, op["room"].as_str().unwrap_or(""))?;
                    let types = op["types"].as_object().cloned().unwrap_or_default();
                    let local = op["ref"].as_str().map(String::from);
                    if let Some(l) = &local
                        && !self.order_refs.borrow_mut().insert(l.clone())
                    {
                        return Err(kerr("order.duplicate_ref", "local reference used twice"));
                    }
                    let id = if let Some(attrs) = types.get(ROOM) {
                        if !self.grants(&st, who, "create", ROOM, &room) {
                            return Err(self.at_room(&st, who, &room, denied("create base:Room")));
                        }
                        let name = attrs["name"].as_str().unwrap_or("").to_string();
                        if st.inject_room.as_deref() == Some(name.as_str())
                            && st.module_rooms.get("tpl/requests") == Some(&room)
                        {
                            st.inject_room = None;
                            let other = World::fresh(&mut st);
                            st.injected = Some(other.clone());
                            st.rooms.insert(
                                other.clone(),
                                Room {
                                    id: other,
                                    name: name.clone(),
                                    parent: Some(room.clone()),
                                    created_by: who.into(),
                                },
                            );
                        }
                        let id = World::fresh(&mut st);
                        st.rooms.insert(
                            id.clone(),
                            Room {
                                id: id.clone(),
                                name,
                                parent: Some(room.clone()),
                                created_by: who.into(),
                            },
                        );
                        id
                    } else {
                        if types.keys().any(|t| self.cat.borrow().is_failure(t)) {
                            return Err(kerr(
                                "failure.kernel_only",
                                "only the kernel writes a failure type",
                            ));
                        }
                        for t in types.keys() {
                            if let Some(e) = self.create_fails.borrow().get(t) {
                                return Err(kerr(e, "prepared failure"));
                            }
                            let art = if t == ASSIGNMENT { "grant" } else { "create" };
                            if !self.grants(&st, who, art, t, &room) {
                                return Err(self.at_room(
                                    &st,
                                    who,
                                    &room,
                                    denied(&format!("{art} {t}")),
                                ));
                            }
                        }
                        if let Some(a) = types.get(ASSIGNMENT) {
                            if types.len() > 1 {
                                return Err(kerr(
                                    "assignment.alone",
                                    "an assignment carries no other type",
                                ));
                            }
                            let profile = a["profile"].as_str().ok_or_else(|| {
                                kerr("value.required", "an assignment names its profile")
                            })?;
                            if self.cat.borrow().profile(profile).is_none() {
                                return Err(kerr("profile.unknown", "unknown profile"));
                            }
                            if a.get("origin").is_some() {
                                return Err(kerr("base.managed", "only the kernel sets origin"));
                            }
                            self.grant_limits(&st, who, profile, &room)?;
                        }
                        for t in types.keys() {
                            let cfg = self.cat.borrow().is_config(t);
                            if cfg && st.objects.values().any(|o| o.carries(t)) {
                                return Err(kerr(
                                    "config.exists",
                                    "the tenant has its configuration",
                                ));
                            }
                        }
                        let id = World::fresh(&mut st);
                        touched.insert(id.clone());
                        hooked.push((id.clone(), types.keys().cloned().collect()));
                        let mut o = Obj {
                            id: id.clone(),
                            rooms: vec![room.clone()],
                            version: 1,
                            created_by: who.to_string(),
                            ..Obj::default()
                        };
                        for (t, a) in &types {
                            o.types.push(t.clone());
                            let mut values = a.as_object().cloned().unwrap_or_default();
                            // as the kernel: an assignment made in an order of module code
                            // carries the module as its origin
                            if t == ASSIGNMENT
                                && let Some(m) = self.carrier_module(who)
                            {
                                values.insert("origin".into(), json!(format!("module:{m}")));
                            }
                            o.parts.insert(t.clone(), values);
                            if t == crate::TEMPLATE && a.get("status").is_some() {
                                status_written.push(id.clone());
                            }
                        }
                        if o.types.iter().any(|t| t == ASSIGNMENT) {
                            st.assignments.insert(id.clone());
                        }
                        if let Some(v) = types.get(crate::TASK) {
                            task_writes.push((id.clone(), v.clone()));
                        }
                        st.objects.insert(id.clone(), o);
                        self.record(&st, &id, "create", who, None);
                        id
                    };
                    created.insert(id.clone());
                    if let Some(l) = local {
                        locals.insert(l, id);
                    }
                }
                "clone" => {
                    let local = op["ref"]
                        .as_str()
                        .ok_or_else(|| kerr("order.bad", "a clone names its ref"))?
                        .to_string();
                    if !self.order_refs.borrow_mut().insert(local.clone()) {
                        return Err(kerr("order.duplicate_ref", "local reference used twice"));
                    }
                    let src = res(&locals, &op["id"]);
                    let (plan, room, omitted) = self.clone_plan(who, &src, op)?;
                    // the `create` hooks per object, parent first, with `op` in the shape of a
                    // create and `clonedFrom`
                    for (i, p) in plan.iter().enumerate() {
                        let mut shaped = json!({ "op": "create", "room": room, "types": p.types });
                        if i == 0 {
                            shaped["ref"] = json!(local);
                        }
                        let names: Vec<String> = p.types.keys().cloned().collect();
                        self.create_hooks(who, &names, None, &shaped, Some(&p.from))?;
                    }
                    let mut st = self.st.borrow_mut();
                    for p in &plan {
                        for t in p.types.keys() {
                            if !self.grants(&st, who, "create", t, &room) {
                                return Err(self.at_room(
                                    &st,
                                    who,
                                    &room,
                                    denied(&format!("create {t}")),
                                ));
                            }
                        }
                    }
                    let ids: BTreeMap<String, String> = plan
                        .iter()
                        .map(|p| (p.from.clone(), World::fresh(&mut st)))
                        .collect();
                    for (i, p) in plan.iter().enumerate() {
                        let id = ids[&p.from].clone();
                        let mut refs: BTreeMap<String, Vec<String>> = BTreeMap::new();
                        for (k, targets) in &p.refs {
                            refs.insert(
                                k.clone(),
                                targets
                                    .iter()
                                    .map(|t| ids.get(t).cloned().unwrap_or_else(|| t.clone()))
                                    .collect(),
                            );
                        }
                        if i == 0 {
                            refs.insert(CLONED_FROM.to_string(), vec![src.clone()]);
                        }
                        let o = Obj {
                            id: id.clone(),
                            types: p.types.keys().cloned().collect(),
                            parts: p
                                .types
                                .iter()
                                .map(|(t, v)| {
                                    (t.clone(), v.as_object().cloned().unwrap_or_default())
                                })
                                .collect(),
                            texts: p.texts.clone(),
                            content: p.content.clone(),
                            refs,
                            version: 1,
                            rooms: vec![room.clone()],
                            whole: p.whole.as_ref().map(|w| ids[w].clone()),
                            created_by: who.to_string(),
                            ..Obj::default()
                        };
                        st.objects.insert(id.clone(), o);
                        self.record(&st, &id, "create", who, None);
                        touched.insert(id.clone());
                        clones.push(id.clone());
                        hooked.push((id.clone(), p.types.keys().cloned().collect()));
                        created.insert(id.clone());
                        if i == 0 {
                            locals.insert(local.clone(), id);
                        }
                    }
                    cloned.insert(
                        local,
                        json!({ "from": src, "parts": plan.len() - 1, "omitted": omitted }),
                    );
                }
                "link" => {
                    let reference = op["reference"].as_str().unwrap_or("");
                    let (type_, end) = reference.rsplit_once('.').unwrap_or((reference, ""));
                    if reference == "base:clonedFrom" || end == "clonedFrom" {
                        return Err(kerr(
                            "reference.kernel_managed",
                            "only a clone makes this link",
                        ));
                    }
                    let from = res(&locals, &op["from"]);
                    let to = res(&locals, &op["to"]);
                    if type_ != ASSIGNMENT {
                        self.read_first(who, &from, &created)?;
                        // the target as well, except the caller's own account (the fake knows
                        // no groups) and the account an assignment is for
                        if to != who {
                            self.read_first(who, &to, &created)?;
                        }
                        self.before_hooks(who, "link", &from, Some(end), None, op)?;
                    }
                    let mut st = self.st.borrow_mut();
                    if type_ == crate::TASK && TASK_SERIES_ENDS.contains(&end) {
                        task_checked.insert(from.clone());
                        task_checked.insert(to.clone());
                    }
                    let key = if type_ == ASSIGNMENT {
                        if end != "holder" {
                            return Err(kerr("reference.unknown", "no such reference"));
                        }
                        if !created.contains(&from) {
                            return Err(kerr("assignment.fixed", "an assignment never changes"));
                        }
                        // as the kernel: an agent a person invited gets assignments from that
                        // person or a tenant administrator only
                        if st.delegated.contains(&to) && !st.guardians.contains(who) {
                            return Err(kerr_with(
                                "rights.denied",
                                "not allowed or not found",
                                json!({ "art": "grant", "type": ASSIGNMENT, "reason": "delegated" }),
                            ));
                        }
                        // as the kernel: an agent account of another module gets an assignment
                        // from that module's carrier or its sponsor only; the carrier of this
                        // module only on a request of the sponsor
                        if let Some(m) = st.module_agents.get(&to)
                            && !st.guardians.contains(who)
                            && self.carrier_module(who).as_ref() != Some(m)
                        {
                            return Err(kerr_with(
                                "grant.agent_reserved",
                                "an agent account of a module never holds this assignment or membership",
                                json!({ "reason": "notSponsorRequest", "module": m }),
                            ));
                        }
                        if !self.target_readable(&st, who, &to) {
                            return Err(not_found(&to));
                        }
                        end.to_string()
                    } else {
                        let o = st.objects.get(&from).ok_or_else(|| not_found(&from))?;
                        // an object the order created needs neither read nor write
                        let new = created.contains(&from);
                        if !new && !self.readable(&st, who, o) {
                            return Err(not_found(&from));
                        }
                        if !self.carries_chain(o, type_) {
                            return Err(kerr(
                                "type.no_such_part",
                                &format!("{from} does not carry {type_}"),
                            ));
                        }
                        if !new && !self.type_art(&st, who, o, "write", type_) {
                            return Err(denied(&format!("write {type_}")));
                        }
                        // the end that holds the link lies here
                        if o.frozen {
                            return Err(kerr("object.frozen", "the object is frozen"));
                        }
                        self.write_fail(&from)?;
                        self.tx_link_lock(&to)?;
                        if !self.target_readable(&st, who, &to) {
                            return Err(not_found(&to));
                        }
                        reference.to_string()
                    };
                    let part = self.cat.borrow().part_refs.iter().any(|r| r == reference);
                    // a `@partOf` link writes both ends: a frozen whole takes no new part
                    if part && st.objects.get(&to).is_some_and(|w| w.frozen) {
                        return Err(kerr("object.frozen", "the whole is frozen"));
                    }
                    let o = st.objects.get_mut(&from).unwrap();
                    let list = o.refs.entry(key).or_default();
                    if !list.contains(&to) {
                        list.push(to.clone());
                    }
                    o.version += 1;
                    if part {
                        // the part of a whole: changes before reach the old whole, after the new
                        self.record(&st, &from, "link", who, None);
                        st.objects.get_mut(&from).unwrap().whole = Some(to);
                    }
                    self.record(&st, &from, "link", who, None);
                    touched.insert(from);
                }
                "unlink" => {
                    let id = res(&locals, &op["id"]);
                    let end = op["end"].as_str().unwrap_or("").to_string();
                    self.read_first(who, &id, &created)?;
                    self.before_hooks(who, "unlink", &id, Some(&end), None, op)?;
                    let mut st = self.st.borrow_mut();
                    let o = st.objects.get(&id).ok_or_else(|| not_found(&id))?;
                    if !self.readable(&st, who, o) {
                        return Err(not_found(&id));
                    }
                    // the kernel's link of a clone to its source: write on the clone (an object
                    // the order created needs none)
                    if end == "clonedFrom" {
                        // as the kernel: write, also on a clone the same order made
                        if !self.all_types(&st, who, o, "write") {
                            return Err(denied("write"));
                        }
                        let o = st.objects.get_mut(&id).unwrap();
                        if o.refs.remove(CLONED_FROM).is_none() {
                            return Err(kerr("reference.not_found", "no such link"));
                        }
                        o.version += 1;
                        self.record(&st, &id, "unlink", who, None);
                        touched.insert(id);
                        continue;
                    }
                    let declaring: Vec<String> = o
                        .types
                        .iter()
                        .filter(|t| self.cat.borrow().declares(t, &end))
                        .cloned()
                        .collect();
                    let rtype = match op["reference"].as_str() {
                        Some(r) => {
                            let (t, e) = r.rsplit_once('.').unwrap_or((r, ""));
                            if e != end {
                                return Err(kerr(
                                    "reference.unknown",
                                    "the reference names another end",
                                ));
                            }
                            if !self.carries_chain(o, t) {
                                return Err(kerr(
                                    "type.no_such_part",
                                    &format!("{id} does not carry {t}"),
                                ));
                            }
                            t.to_string()
                        }
                        None if declaring.len() > 1 => {
                            return Err(kerr(
                                "path.ambiguous",
                                "two types of the object hold this end; name the reference",
                            ));
                        }
                        None => declaring.first().cloned().ok_or_else(|| {
                            kerr("reference.unknown", "no type of the object holds this end")
                        })?,
                    };
                    if !self.type_art(&st, who, o, "write", &rtype) {
                        return Err(denied(&format!("write {rtype}")));
                    }
                    if o.frozen {
                        return Err(kerr("object.frozen", "the object is frozen"));
                    }
                    self.write_fail(&id)?;
                    let mut keys = vec![format!("{rtype}.{end}")];
                    // links of the builders lie under the bare end
                    if declaring.iter().all(|t| *t == rtype) {
                        keys.push(end.clone());
                    }
                    let o = st.objects.get_mut(&id).unwrap();
                    match op["target"].as_str() {
                        Some(t) => {
                            let t = locals.get(t).cloned().unwrap_or(t.to_string());
                            let mut found = false;
                            for k in &keys {
                                if let Some(l) = o.refs.get_mut(k)
                                    && l.contains(&t)
                                {
                                    l.retain(|x| *x != t);
                                    found = true;
                                }
                            }
                            if !found {
                                return Err(kerr("reference.not_found", "no such link"));
                            }
                        }
                        None => {
                            for k in &keys {
                                o.refs.remove(k);
                            }
                        }
                    }
                    o.refs.retain(|_, v| !v.is_empty());
                    o.version += 1;
                    let part = self
                        .cat
                        .borrow()
                        .part_refs
                        .iter()
                        .any(|r| *r == format!("{rtype}.{end}"));
                    self.record(&st, &id, "unlink", who, None);
                    if part {
                        // the part stays with a whole it is still linked to under another
                        // reference with `@partOf`
                        let other = {
                            let cat = self.cat.borrow();
                            let o = &st.objects[&id];
                            o.refs
                                .iter()
                                .filter(|(k, _)| cat.part_refs.iter().any(|r| r == *k))
                                .find_map(|(_, v)| v.first().cloned())
                        };
                        // as the kernel: unlinking the optional whole neither deletes nor
                        // refuses the part while it has a placement of its own; one left in no
                        // room refuses the order
                        if other.is_none() && st.objects[&id].rooms.is_empty() {
                            return Err(kerr(
                                "object.last_room",
                                "the object would lie in no room",
                            ));
                        }
                        st.objects.get_mut(&id).unwrap().whole = other;
                    }
                    touched.insert(id);
                }
                "text" => {
                    let id = res(&locals, &op["id"]);
                    let tt0 = op["textType"].as_str().unwrap_or("").to_string();
                    self.read_first(who, &id, &created)?;
                    self.before_hooks(who, "text", &id, None, Some(&tt0), op)?;
                    let mut st = self.st.borrow_mut();
                    let o = st.objects.get(&id).ok_or_else(|| not_found(&id))?;
                    let new = created.contains(&id);
                    if !new && !self.readable(&st, who, o) {
                        return Err(not_found(&id));
                    }
                    let tt = op["textType"].as_str().unwrap_or("").to_string();
                    // a text name two types declare belongs to the one the object carries
                    let owners = self.cat.borrow().text_owners(&tt);
                    assert!(!owners.is_empty(), "no text type {tt} in the catalog");
                    let owner = owners
                        .iter()
                        .find(|ow| self.carries_chain(o, ow))
                        .cloned()
                        .unwrap_or_else(|| owners[0].clone());
                    if !self.carries_chain(o, &owner) {
                        return Err(kerr(
                            "type.no_such_part",
                            &format!("{id} does not carry {owner}"),
                        ));
                    }
                    if !new && !self.type_art(&st, who, o, "write", &owner) {
                        return Err(denied(&format!("write {owner}")));
                    }
                    if o.frozen {
                        return Err(kerr("object.frozen", "the object is frozen"));
                    }
                    self.write_fail(&id)?;
                    let o = st.objects.get_mut(&id).unwrap();
                    match op["content"].as_str() {
                        Some(c) => {
                            o.texts.insert(tt, c.into());
                        }
                        None => {
                            if o.texts.remove(&tt).is_none() {
                                return Err(kerr("text.none", "there is no such text to end"));
                            }
                        }
                    }
                    o.version += 1;
                    self.record(&st, &id, "text", who, None);
                    touched.insert(id);
                }
                "content" => {
                    let mut st = self.st.borrow_mut();
                    let id = res(&locals, &op["id"]);
                    let o = st.objects.get(&id).ok_or_else(|| not_found(&id))?;
                    if !self.readable(&st, who, o) {
                        return Err(not_found(&id));
                    }
                    let with: Vec<String> = o
                        .types
                        .iter()
                        .filter(|t| self.cat.borrow().has_content(t))
                        .cloned()
                        .collect();
                    if with.is_empty() {
                        return Err(kerr("content.none", "no type of the object has content"));
                    }
                    if !with.iter().all(|t| self.type_art(&st, who, o, "write", t)) {
                        return Err(denied("write content"));
                    }
                    if o.frozen {
                        return Err(kerr("object.frozen", "the object is frozen"));
                    }
                    self.write_fail(&id)?;
                    let ticket = op["ticket"].as_str().unwrap_or("").to_string();
                    // a ticket a transaction holds is used by nothing else until its end, a
                    // later order of the same transaction included
                    if self.ticket_held(&ticket) {
                        return Err(kerr(
                            "ticket.invalid",
                            "the ticket is unknown, used, released, expired or from another tenant",
                        ));
                    }
                    let content = if let Some(c) = st.tickets.remove(&ticket) {
                        // the content of another object: the same file
                        let mut c = c;
                        for k in ["mediaType", "filename"] {
                            if op[k].is_string() {
                                c[k] = op[k].clone();
                            }
                        }
                        c
                    } else {
                        let key = st.uploads.keys().find(|(_, h)| *h == ticket).cloned();
                        let Some(key) = key else {
                            return Err(kerr("ticket.invalid", "no upload left this ticket"));
                        };
                        st.uploads.remove(&key);
                        json!({ "mediaType": op["mediaType"], "filename": op["filename"] })
                    };
                    let o = st.objects.get_mut(&id).unwrap();
                    o.content = content;
                    o.version += 1;
                    self.record(&st, &id, "content", who, None);
                    touched.insert(id);
                }
                "update" | "attach" | "detach" => {
                    let id = res(&locals, &op["id"]);
                    let named: Vec<String> = match kind {
                        "update" => op["types"]
                            .as_object()
                            .into_iter()
                            .flatten()
                            .map(|(t, _)| t.clone())
                            .collect(),
                        _ => vec![op["type"].as_str().unwrap_or("").to_string()],
                    };
                    if named.iter().any(|t| self.cat.borrow().is_failure(t)) {
                        return Err(kerr(
                            "failure.kernel_only",
                            "only the kernel writes a failure type",
                        ));
                    }
                    self.read_first(who, &id, &created)?;
                    if kind == "update" {
                        self.before_hooks(who, "update", &id, None, None, op)?;
                    } else {
                        let t = op["type"].as_str().unwrap_or("").to_string();
                        self.type_hooks_before(who, kind, &id, &t, op)?;
                    }
                    if kind == "attach" {
                        // attaching runs the `create` hooks of the type named, with `op` in the
                        // shape of a create
                        let t = op["type"].as_str().unwrap_or("").to_string();
                        let shaped = json!({ "op": "attach", "id": id,
                            "types": { t.as_str(): op["values"].clone() } });
                        self.create_hooks(who, std::slice::from_ref(&t), Some(&id), &shaped, None)?;
                        hooked.push((id.clone(), vec![t]));
                    }
                    let mut st = self.st.borrow_mut();
                    let o = st.objects.get(&id).ok_or_else(|| not_found(&id))?;
                    if !self.readable(&st, who, o) {
                        return Err(not_found(&id));
                    }
                    let t = op["type"].as_str().unwrap_or("").to_string();
                    match kind {
                        "attach" => {
                            if o.carries(&t) {
                                return Err(kerr("type.already_attached", &t));
                            }
                            if !self.type_art(&st, who, o, "create", &t) {
                                return Err(denied(&format!("create {t}")));
                            }
                        }
                        "detach" => {
                            if !o.carries(&t) {
                                return Err(kerr("type.not_attached", &t));
                            }
                            if o.types.len() == 1 {
                                return Err(kerr("type.last", "an object keeps one type"));
                            }
                            if !self.type_art(&st, who, o, "delete", &t) {
                                return Err(denied(&format!("delete {t}")));
                            }
                        }
                        _ => {
                            for t in op["types"]
                                .as_object()
                                .into_iter()
                                .flatten()
                                .map(|(t, _)| t)
                            {
                                if !o.carries(t) {
                                    return Err(kerr(
                                        "type.no_such_part",
                                        &format!("{id} does not carry {t}"),
                                    ));
                                }
                                if !self.type_art(&st, who, o, "write", t) {
                                    return Err(denied(&format!("write {t}")));
                                }
                            }
                        }
                    }
                    if o.frozen {
                        return Err(kerr("object.frozen", "the object is frozen"));
                    }
                    self.write_fail(&id)?;
                    let owned: Vec<String> = {
                        let cat = self.cat.borrow();
                        o.texts
                            .keys()
                            .filter(|x| cat.text_owners(x).iter().any(|ow| *ow == *t))
                            .cloned()
                            .collect()
                    };
                    let failure_of_t = self
                        .cat
                        .borrow()
                        .type_def(&t)
                        .and_then(|d| d.failure_type.clone());
                    if kind == "detach" {
                        // the kernel's count ends with the processing type
                        st.attempts.remove(&(id.clone(), t.clone()));
                    }
                    let o = st.objects.get_mut(&id).unwrap();
                    match kind {
                        "attach" => {
                            if t == crate::TASK {
                                task_writes.push((id.clone(), op["values"].clone()));
                            }
                            o.types.push(t.clone());
                            o.parts.insert(
                                t.clone(),
                                op["values"].as_object().cloned().unwrap_or_default(),
                            );
                            afters.push((id.clone(), "attach".to_string(), t.clone()));
                        }
                        "detach" => {
                            o.types.retain(|x| *x != t);
                            o.parts.remove(&t);
                            if t == crate::TASK {
                                // the tasks module takes its marker and its record off with it
                                o.types
                                    .retain(|x| !crate::parts::TASK_MARKS.contains(&x.as_str()));
                                for m in crate::parts::TASK_MARKS {
                                    o.parts.remove(m);
                                }
                            }
                            for x in owned {
                                o.texts.remove(&x);
                            }
                            if let Some(f) = failure_of_t
                                .filter(|f| self.detach_takes_failure.get() && o.types.contains(f))
                            {
                                o.types.retain(|x| *x != f);
                                o.parts.remove(&f);
                            }
                            detached.push((id.clone(), t.clone()));
                            afters.push((id.clone(), "detach".to_string(), t.clone()));
                        }
                        _ => {
                            for (t, a) in op["types"].as_object().cloned().unwrap_or_default() {
                                if t == crate::TASK {
                                    task_writes.push((id.clone(), a.clone()));
                                }
                                let part = o.parts.entry(t.clone()).or_default();
                                for (k, v) in a.as_object().cloned().unwrap_or_default() {
                                    part.insert(k, v);
                                }
                                if t == crate::TEMPLATE && a.get("status").is_some() {
                                    status_written.push(id.clone());
                                }
                            }
                        }
                    }
                    o.version += 1;
                    match kind {
                        "attach" | "detach" => self.record(&st, &id, kind, who, Some(&t)),
                        _ => self.record(&st, &id, kind, who, None),
                    }
                    touched.insert(id);
                }
                "hold" => {
                    let id = res(&locals, &op["id"]);
                    let st = self.st.borrow();
                    let o = st.objects.get(&id).ok_or_else(|| not_found(&id))?;
                    if !self.readable(&st, who, o) {
                        return Err(not_found(&id));
                    }
                    if !o
                        .types
                        .iter()
                        .any(|t| self.type_art(&st, who, o, "write", t))
                    {
                        return Err(denied("write on a type of the object"));
                    }
                    self.write_fail(&id)?;
                }
                "place" | "remove" => {
                    let mut st = self.st.borrow_mut();
                    let id = res(&locals, &op["id"]);
                    let room = World::resolve_room(&st, op["room"].as_str().unwrap_or(""))?;
                    let o = st.objects.get(&id).ok_or_else(|| not_found(&id))?;
                    if !self.readable(&st, who, o) {
                        return Err(not_found(&id));
                    }
                    if !o
                        .types
                        .iter()
                        .all(|t| self.grants(&st, who, kind, t, &room))
                    {
                        return Err(self.at_room(
                            &st,
                            who,
                            &room,
                            denied(&format!("{kind} in {room}")),
                        ));
                    }
                    self.write_fail(&id)?;
                    let key = (id.clone(), room.clone());
                    let there = o.rooms.contains(&room);
                    let by_rule = st.rule_placed.contains(&key);
                    let by_hand = there && (!by_rule || st.hand_too.contains(&key));
                    if kind == "place" {
                        if !there {
                            st.objects.get_mut(&id).unwrap().rooms.push(room);
                        } else if !by_hand {
                            st.hand_too.insert(key);
                        }
                    } else if !there {
                        return Err(self.at_room(
                            &st,
                            who,
                            &room,
                            kerr("object.not_in_room", "the object is not in the room"),
                        ));
                    } else if !by_hand {
                        return Err(kerr("placement.owned", "the placement belongs to a rule"));
                    } else if by_rule {
                        // the placement by hand ends; the object stays through the rule
                        st.hand_too.remove(&key);
                    } else if o.rooms.len() == 1 {
                        return Err(kerr("object.last_room", "an object keeps one room"));
                    } else {
                        st.objects
                            .get_mut(&id)
                            .unwrap()
                            .rooms
                            .retain(|r| *r != room);
                    }
                }
                "hide" => {
                    let id = res(&locals, &op["id"]);
                    self.read_first(who, &id, &created)?;
                    let types = {
                        let st = self.st.borrow();
                        st.objects
                            .get(&id)
                            .ok_or_else(|| not_found(&id))?
                            .types
                            .clone()
                    };
                    let hooks: Vec<_> = self
                        .cat
                        .borrow()
                        .hooks
                        .iter()
                        .filter(|h| h.on == "hide" && h.phase == "before")
                        .filter(|h| h.type_.as_ref().is_some_and(|t| types.contains(t)))
                        .cloned()
                        .collect();
                    for h in hooks {
                        let params = json!({ "phase": "before", "on": "hide",
                            "type": h.type_, "id": id, "op": op });
                        self.run_op(who, &h.op, &params, true)?;
                    }
                    let mut st = self.st.borrow_mut();
                    let o = st.objects.get(&id).ok_or_else(|| not_found(&id))?;
                    if !self.may_hide(&st, who, o) {
                        return Err(denied("hide"));
                    }
                    st.objects.get_mut(&id).unwrap().hidden = true;
                }
                "freeze" => {
                    let id = res(&locals, &op["id"]);
                    self.read_first(who, &id, &created)?;
                    let types = {
                        let st = self.st.borrow();
                        st.objects
                            .get(&id)
                            .ok_or_else(|| not_found(&id))?
                            .types
                            .clone()
                    };
                    let hooks: Vec<_> = self
                        .cat
                        .borrow()
                        .hooks
                        .iter()
                        .filter(|h| h.on == "freeze" && h.phase == "before")
                        .filter(|h| h.type_.as_ref().is_some_and(|t| types.contains(t)))
                        .cloned()
                        .collect();
                    for h in hooks {
                        let params = json!({ "phase": "before", "on": "freeze",
                            "type": h.type_, "id": id, "op": op });
                        self.run_op(who, &h.op, &params, true)?;
                    }
                    let mut st = self.st.borrow_mut();
                    let o = st.objects.get(&id).ok_or_else(|| not_found(&id))?;
                    if !self.readable(&st, who, o) {
                        return Err(not_found(&id));
                    }
                    if !self.all_types(&st, who, o, "freeze") {
                        return Err(denied("freeze"));
                    }
                    if o.types.iter().any(|t| self.cat.borrow().no_freeze(t)) {
                        return Err(kerr(
                            "object.no_freeze",
                            "a type of the object holds it open",
                        ));
                    }
                    self.write_fail(&id)?;
                    // as in the kernel, frozen at the end of the transaction: later reads and
                    // writes of the same operation see it unfrozen
                    st.to_freeze.insert(id.clone());
                    self.record_no_part(&st, &id, "freeze", who);
                }
                "delete" => {
                    let id = res(&locals, &op["id"]);
                    let room = self.st.borrow().rooms.get(&id).cloned();
                    if let Some(room) = room {
                        let mut st = self.st.borrow_mut();
                        let parent = room.parent.clone().unwrap_or_default();
                        if !self.room_readable(&st, who, &id) {
                            return Err(not_found(&id));
                        }
                        if !self.grants(&st, who, "delete", ROOM, &parent) {
                            return Err(self.at_room(
                                &st,
                                who,
                                &parent,
                                denied("delete base:Room"),
                            ));
                        }
                        if let Some(e) = self.write_fails.borrow().get(&id) {
                            return Err(kerr(e, "prepared failure"));
                        }
                        let busy = st.rooms.values().any(|r| r.parent.as_deref() == Some(&id))
                            || st.objects.values().any(|o| o.rooms.contains(&id));
                        if busy {
                            return Err(kerr("room.not_empty", "the room is not empty"));
                        }
                        st.rooms.remove(&id);
                        continue;
                    }
                    self.read_first(who, &id, &created)?;
                    let types = {
                        let st = self.st.borrow();
                        st.objects
                            .get(&id)
                            .ok_or_else(|| not_found(&id))?
                            .types
                            .clone()
                    };
                    // the `before` hooks of the catalog, in the order's identity
                    let hooks: Vec<_> = self
                        .cat
                        .borrow()
                        .hooks
                        .iter()
                        .filter(|h| h.on == "delete" && h.phase == "before")
                        .filter(|h| !self.hooks_off.borrow().contains(&h.op))
                        .filter(|h| h.type_.as_ref().is_some_and(|t| types.contains(t)))
                        .cloned()
                        .collect();
                    for h in hooks {
                        let params = json!({ "phase": "before", "on": "delete",
                            "type": h.type_, "id": id, "op": op });
                        self.run_op(who, &h.op, &params, true)?;
                    }
                    let mut st = self.st.borrow_mut();
                    let o = st.objects.get(&id).ok_or_else(|| not_found(&id))?;
                    if !self.readable(&st, who, o) {
                        return Err(not_found(&id));
                    }
                    let assignment = st.assignments.contains(&id);
                    if assignment {
                        self.check_ending(&st, who, o)?;
                    } else if !self.all_types(&st, who, o, "delete") {
                        return Err(denied("delete"));
                    }
                    // as the kernel since 0.13.0-alpha.2: a frozen object as a whole may be
                    // deleted, with its parts; a part of a frozen whole on its own may not
                    if o.whole
                        .as_ref()
                        .and_then(|w| st.objects.get(w))
                        .is_some_and(|w| w.frozen)
                    {
                        return Err(kerr("object.frozen", "the whole is frozen"));
                    }
                    // as the kernel since 0.13.0-beta.1: the links live objects hold to the
                    // object and its parts are noted; the end of the operation refuses it while
                    // one of them stands (`object.referenced`). A required link counts like any
                    // other (no `cardinality.violated` any more: the holder keeps its link).
                    self.write_fail(&id)?;
                    if self.in_tx.borrow().is_none() {
                        let mut set: BTreeSet<String> = BTreeSet::from([id.clone()]);
                        set.extend(
                            st.objects
                                .values()
                                .filter(|p| p.whole.as_deref() == Some(id.as_str()))
                                .map(|p| p.id.clone()),
                        );
                        let found = self.links_into(&st, &set);
                        self.doomed.borrow_mut().extend(found);
                        self.deleted.borrow_mut().extend(set);
                    }
                    self.tx_delete_lock(&id)?;
                    self.record(&st, &id, "delete", who, None);
                    if let Some(c) = self.changes.borrow_mut().get_mut(&id) {
                        c.deleted = true;
                    }
                    st.attempts.retain(|(o, _), _| *o != id);
                    st.assignments.remove(&id);
                    st.objects.remove(&id);
                    st.objects.retain(|_, p| p.whole.as_deref() != Some(&id));
                    // deleting ends every link to it
                    for p in st.objects.values_mut() {
                        for l in p.refs.values_mut() {
                            l.retain(|x| *x != id);
                        }
                        p.refs.retain(|_, v| !v.is_empty());
                    }
                }
                other => panic!("the test host does not know the operation {other}"),
            }
        }
        for (id, v) in task_writes.drain(..) {
            self.task_rule(who, &id, &v)?;
            self.sync_open_marker(&id);
            task_checked.insert(id);
        }
        self.series_rule(who, &task_checked)?;
        self.clones_complete(&clones)?;
        self.end_state(&touched, &detached)?;
        self.placement_rule(&status_written)?;
        self.note_commits(&hooked);
        self.after_hooks(who, &afters)?;
        let mut out = Map::new();
        for (l, id) in locals {
            out.insert(l, json!(id));
        }
        out.insert("conflicts".into(), json!([]));
        if !cloned.is_empty() {
            out.insert("cloned".into(), Value::Object(cloned));
        }
        Ok(Value::Object(out))
    }

    /// As the kernel on the end state of an order with clones: every required attribute of a
    /// cloned object has a value, and every required reference that is no `@partOf` a target
    /// (`value.required`; a later operation of the order may have set it).
    fn clones_complete(&self, clones: &[String]) -> Result<(), String> {
        let st = self.st.borrow();
        let cat = self.cat.borrow();
        for id in clones {
            let Some(o) = st.objects.get(id) else {
                continue;
            };
            for t in &o.types {
                for c in cat.chain(t) {
                    let Some(d) = cat.type_def(&c) else { continue };
                    for a in &d.required_attrs {
                        if o.parts
                            .get(t)
                            .and_then(|p| p.get(a))
                            .is_none_or(Value::is_null)
                        {
                            return Err(json!({ "error_id": "value.required",
                                "description": "required attribute without value",
                                "params": { "attribute": a, "type": c, "id": id }, "status": 400 })
                            .to_string());
                        }
                    }
                }
            }
            for (name, holder, end) in &cat.required_refs {
                if o.types.iter().any(|t| cat.chain(t).contains(holder))
                    && o.refs.get(name).is_none_or(Vec::is_empty)
                    && o.refs.get(end).is_none_or(Vec::is_empty)
                {
                    return Err(json!({ "error_id": "value.required",
                        "description": "required reference without a target",
                        "params": { "attribute": end, "reference": name, "id": id }, "status": 400 })
                    .to_string());
                }
            }
        }
        Ok(())
    }

    /// What a `clone` of `src` makes, as the kernel reads it: the source and its parts the caller
    /// reads (parent first), each with the types, values, texts, content and links taken over;
    /// the target room; and what is left out (`omitted`). The checks before any hook: an unknown
    /// or unreadable source (`object.not_found`), a type that cannot be cloned
    /// (`object.no_clone`), the room at a part (`clone.room_at_part`), nothing left to clone, the
    /// types of `types` (`clone.unknown_type`), the bound of parts (`clone.too_many_parts`).
    fn clone_plan(
        &self,
        who: &str,
        src: &str,
        op: &Value,
    ) -> Result<(Vec<ClonePart>, String, Value), String> {
        let st = self.st.borrow();
        let cat = self.cat.borrow();
        let o = st
            .objects
            .get(src)
            .filter(|o| self.readable(&st, who, o))
            .ok_or_else(|| not_found(src))?;
        if let Some(t) = o.types.iter().find(|t| cat.not_clonable(t)) {
            return Err(json!({ "error_id": "object.no_clone", "description": "the object cannot be cloned",
                "params": { "id": src, "type": t }, "status": 409 })
            .to_string());
        }
        if o.whole.is_some() && (op.get("room").is_some() || op.get("sameRoomsAs").is_some()) {
            return Err(kerr(
                "clone.room_at_part",
                "a clone of a part hangs at the same whole",
            ));
        }
        let room = match (op["room"].as_str(), op["sameRoomsAs"].as_str()) {
            (Some(r), _) => World::resolve_room(&st, r)?,
            (None, Some(s)) => st
                .objects
                .get(s)
                .and_then(|x| x.rooms.first().cloned())
                .ok_or_else(|| not_found(s))?,
            (None, None) => ROOT.to_string(),
        };
        let mut unreadable = 0;
        let mut no_clone: BTreeSet<String> = BTreeSet::new();
        let mut deleted_links: BTreeSet<String> = BTreeSet::new();
        // the source and its parts, parent first; a part of a type that cannot be cloned is left
        // out with what hangs at it
        let mut order = vec![(src.to_string(), None::<String>)];
        let mut i = 0;
        while i < order.len() {
            let (id, _) = order[i].clone();
            let mut parts: Vec<&Obj> = st
                .objects
                .values()
                .filter(|p| p.whole.as_deref() == Some(id.as_str()))
                .collect();
            parts.sort_by(|a, b| a.id.cmp(&b.id));
            for p in parts {
                if !self.readable(&st, who, p) {
                    unreadable += 1;
                } else if let Some(t) = p.types.iter().find(|t| cat.not_clonable(t)) {
                    no_clone.insert(t.clone());
                } else {
                    order.push((p.id.clone(), Some(id.clone())));
                }
            }
            i += 1;
            if order.len() > 10_001 {
                return Err(
                    json!({ "error_id": "clone.too_many_parts", "description": "too many parts",
                    "params": { "max": 10_000 }, "status": 409 })
                    .to_string(),
                );
            }
        }
        let mut plan = vec![];
        for (n, (id, whole)) in order.iter().enumerate() {
            let x = &st.objects[id];
            let mut types: Map<String, Value> = Map::new();
            for t in &x.types {
                if !self.type_art(&st, who, x, "read", t) {
                    unreadable += 1;
                    continue;
                }
                if cat.left_out_on_clone(t, &x.types) {
                    no_clone.insert(t.clone());
                    continue;
                }
                let values: Map<String, Value> = x
                    .parts
                    .get(t)
                    .cloned()
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|(a, v)| !v.is_null() && !cat.attr_no_clone(t, a))
                    .collect();
                types.insert(t.clone(), Value::Object(values));
            }
            if n == 0 {
                if types.is_empty() {
                    return Err(json!({ "error_id": "object.no_clone", "description": "nothing of the object is left to clone",
                        "params": { "id": src, "reason": "nothing_left" }, "status": 409 })
                    .to_string());
                }
                for (t, given) in op["types"].as_object().into_iter().flatten() {
                    let Some(v) = types.get_mut(t).and_then(Value::as_object_mut) else {
                        return Err(json!({ "error_id": "clone.unknown_type", "description": "the clone does not carry the type",
                            "params": { "type": t }, "status": 400 })
                        .to_string());
                    };
                    for (a, val) in given.as_object().into_iter().flatten() {
                        if val.is_null() {
                            v.remove(a);
                        } else {
                            v.insert(a.clone(), val.clone());
                        }
                    }
                }
            }
            let mut refs: Vec<(String, Vec<String>)> = vec![];
            for (k, targets) in &x.refs {
                if k == CLONED_FROM || cat.ref_no_clone(&x.types, k) {
                    continue;
                }
                // as the kernel: a `@partOf` link is no link taken over; a cloned part hangs at
                // the clone of its whole, and a link to another whole is not taken
                if cat.part_refs.iter().any(|r| r == k) {
                    let kept: Vec<String> = targets
                        .iter()
                        .filter(|t| whole.as_ref() == Some(*t))
                        .cloned()
                        .collect();
                    if !kept.is_empty() {
                        refs.push((k.clone(), kept));
                    }
                    continue;
                }
                let mut kept = vec![];
                for t in targets {
                    if order.iter().any(|(o, _)| o == t) {
                        kept.push(t.clone());
                    } else if !st.objects.contains_key(t) && !st.rooms.contains_key(t) {
                        deleted_links.insert(end_of(k).to_string());
                    } else if !self.target_readable(&st, who, t) {
                        unreadable += 1;
                    } else {
                        kept.push(t.clone());
                    }
                }
                if !kept.is_empty() {
                    refs.push((k.clone(), kept));
                }
            }
            // the texts of the types taken over only
            let texts: BTreeMap<String, String> = x
                .texts
                .iter()
                .filter(|(tt, _)| {
                    let owners = cat.text_owners(tt);
                    owners.is_empty()
                        || types
                            .keys()
                            .any(|t| owners.iter().any(|ow| cat.chain(t).contains(ow)))
                })
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            plan.push(ClonePart {
                from: id.clone(),
                types,
                texts,
                content: x.content.clone(),
                refs,
                whole: whole.clone(),
            });
        }
        let omitted = json!({ "unreadable": unreadable,
            "deletedLinks": deleted_links.into_iter().collect::<Vec<_>>(),
            "noClone": no_clone.into_iter().collect::<Vec<_>>() });
        Ok((plan, room, omitted))
    }

    /// Whether the object carries `type_` or a subtype of it.
    fn carries_chain(&self, o: &Obj, type_: &str) -> bool {
        let cat = self.cat.borrow();
        o.types
            .iter()
            .any(|t| cat.chain(t).iter().any(|c| c == type_))
    }

    /// The checks of the tasks module on what an operation wrote to `tasks:Task`: a written role
    /// must belong to a module whose type the object carries (`tasks.role_invalid`), and on an
    /// object of another module only that module's carrier writes it (`tasks.role_reserved`); a
    /// task with a role is never closed (`tasks.status_reserved`). The tasks module excepts nobody;
    /// the exception of the guardian from the last two exists only so that tests can set up data
    /// (a task of another module, a task closed on an earlier version).
    fn task_rule(&self, who: &str, id: &str, written: &Value) -> Result<(), String> {
        let st = self.st.borrow();
        let Some(o) = st.objects.get(id) else {
            return Ok(());
        };
        let Some(task) = o.parts.get(crate::TASK) else {
            return Ok(());
        };
        let role = task.get("role").and_then(Value::as_str);
        let guardian = st.guardians.contains(who);
        if let Some(r) = written.get("role") {
            let ns = r.as_str().and_then(|r| r.split_once(':')).map(|(n, _)| n);
            if let Some(ns) = ns
                && !o
                    .types
                    .iter()
                    .any(|t| t.split(':').next() == Some(ns) && ns != "tasks")
            {
                return Err(kerr(
                    "tasks.role_invalid",
                    "the role belongs to no type of the object",
                ));
            }
            let owners: Vec<&str> = o
                .types
                .iter()
                .filter_map(|t| t.split(':').next())
                .filter(|n| *n != "tasks" && *n != "base")
                .collect();
            // the carrier of this module is the only module carrier the test host knows
            let writer = (who == SYSTEM).then_some("tpl");
            let allowed = match (writer, ns) {
                (Some(w), Some(n)) => n == w && owners.contains(&w),
                (Some(w), None) => owners.contains(&w),
                (None, _) => false,
            };
            if !owners.is_empty() && !allowed && !guardian {
                return Err(kerr(
                    "tasks.role_reserved",
                    "the role of another module's object is set only by that module",
                ));
            }
        }
        let closed = matches!(
            task.get("status").and_then(Value::as_str),
            Some("done" | "cancelled")
        );
        if role.is_some_and(|r| !r.is_empty())
            && written.get("status").is_some()
            && closed
            && !guardian
        {
            return Err(kerr(
                "tasks.status_reserved",
                "a task with a role is not closed",
            ));
        }
        Ok(())
    }

    /// The commit check of the tasks module: a task with a role is no part of a whole or of a
    /// series (`tasks.role_not_allowed`), checked for every task the order wrote or linked so, on
    /// the end state; a task the order took off is not checked. As in `task_rule`, the guardian's
    /// exception is only for setting up test data.
    fn series_rule(&self, who: &str, ids: &BTreeSet<String>) -> Result<(), String> {
        let st = self.st.borrow();
        if st.guardians.contains(who) {
            return Ok(());
        }
        for id in ids {
            let Some(o) = st.objects.get(id) else {
                continue;
            };
            let role = o
                .parts
                .get(crate::TASK)
                .and_then(|t| t.get("role"))
                .and_then(Value::as_str)
                .unwrap_or("");
            if role.is_empty() {
                continue;
            }
            let own = TASK_SERIES_ENDS.iter().any(|e| !o.ends(e).is_empty());
            let held = st.objects.values().any(|x| {
                TASK_SERIES_ENDS.iter().any(|e| {
                    x.refs
                        .get(&format!("{}.{e}", crate::TASK))
                        .is_some_and(|v| v.contains(id))
                })
            });
            if own || held {
                return Err(kerr(
                    "tasks.role_not_allowed",
                    "a task with a role is no part of a whole or of a series",
                ));
            }
        }
        Ok(())
    }

    /// The end state of an order: preconditions, links of types taken off, the rule of tasks.
    fn end_state(
        &self,
        touched: &BTreeSet<String>,
        detached: &[(String, String)],
    ) -> Result<(), String> {
        let cat = self.cat.borrow();
        let st = self.st.borrow();
        let violated = |cause: &str, id: &str, t: &str| {
            json!({ "error_id": "integrity.violated", "description": "the order leaves the object in a state the types do not allow",
                "params": { "cause": cause, "id": id, "type": t } })
            .to_string()
        };
        for id in touched {
            let Some(o) = st.objects.get(id) else {
                continue;
            };
            for t in &o.types {
                let req = cat.requires(t);
                if !req.is_empty() && !req.iter().any(|r| o.carries(r)) {
                    return Err(violated("type.precondition", id, t));
                }
            }
            if let Some(task) = o.parts.get(crate::TASK) {
                let role = task.get("role").and_then(Value::as_str).unwrap_or("");
                if role.is_empty() && o.ends("assignees").is_empty() {
                    return Err(kerr(
                        "tasks.no_responsible",
                        "a task names a role or a person",
                    ));
                }
            }
        }
        for (id, t) in detached {
            let Some(o) = st.objects.get(id) else {
                continue;
            };
            // links held at the object, and links of other objects whose target is the type
            let held_elsewhere = || {
                st.objects.values().any(|x| {
                    x.refs.iter().any(|(k, v)| {
                        v.contains(id)
                            && self.cat.borrow().target(k).is_some_and(|(tt, _)| tt == *t)
                    })
                })
            };
            if !o.carries(t)
                && (o
                    .refs
                    .iter()
                    .any(|(k, v)| type_of_key(k) == Some(t.as_str()) && !v.is_empty())
                    || held_elsewhere())
            {
                return Err(violated("reference.type_lost", id, t));
            }
        }
        Ok(())
    }

    /// The kernel's rules run over the whole stock of the tenant (after a sync that changed the
    /// module's rules), as the module's carrier; a missing right fails it with
    /// `placement.denied`, and the kernel then holds the module.
    #[allow(dead_code)]
    pub fn rules_run(&self) -> Result<(), String> {
        let ids: Vec<String> = self.st.borrow().objects.keys().cloned().collect();
        let before = self.st.borrow().clone();
        let r = self.placement_rule(&ids);
        if r.is_err() {
            *self.st.borrow_mut() = before;
        }
        r
    }

    /// The rule `activeTemplate`, with the carrier's rights: an active template lies in
    /// `tpl/active` as well; any other status takes back the placement the rule made. A placement
    /// made by hand is not the rule's and stays. Were the rule's placement the last one, the
    /// object goes to the rule's fallback room instead.
    fn placement_rule(&self, templates: &[String]) -> Result<(), String> {
        let rules = self.cat.borrow().placements.clone();
        for rule in rules {
            let target_path = rule["target"]
                .as_str()
                .unwrap_or("")
                .trim_start_matches('@');
            let attr = rule["on"].as_str().unwrap_or("");
            let type_ = rule["type"].as_str().unwrap_or("");
            let is: Vec<String> = rule["is"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(String::from)
                .collect();
            let fallback_path = rule["fallback"]
                .as_str()
                .unwrap_or("")
                .trim_start_matches('@')
                .to_string();
            let mut st = self.st.borrow_mut();
            let Some(target) = st.module_rooms.get(target_path).cloned() else {
                continue;
            };
            let fallback = st.module_rooms.get(&fallback_path).cloned();
            for id in templates {
                let Some(o) = st.objects.get(id) else {
                    continue;
                };
                if !o.types.iter().any(|t| t == type_) {
                    continue;
                }
                let value = o.parts[type_]
                    .get(attr)
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let wanted = is.iter().any(|v| v == value);
                let key = (id.clone(), target.clone());
                let own = st.rule_placed.contains(&key);
                if wanted && !own {
                    if !self.readable(&st, SYSTEM, o)
                        || !o
                            .types
                            .iter()
                            .all(|t| self.grants(&st, SYSTEM, "place", t, &target))
                    {
                        return Err(kerr("placement.denied", "rule activeTemplate: place"));
                    }
                    if o.rooms.contains(&target) {
                        st.hand_too.insert(key.clone());
                    } else {
                        st.objects.get_mut(id).unwrap().rooms.push(target.clone());
                    }
                    st.rule_placed.insert(key);
                } else if !wanted && own {
                    // the rule takes back its own placement without a right
                    st.rule_placed.remove(&key);
                    if st.hand_too.remove(&key) {
                        // the placement by hand stays
                        continue;
                    }
                    let o = st.objects.get_mut(id).unwrap();
                    o.rooms.retain(|r| *r != target);
                    if o.rooms.is_empty() {
                        o.rooms
                            .push(fallback.clone().unwrap_or_else(|| ROOT.into()));
                    }
                }
            }
        }
        Ok(())
    }

    // ----- what a transaction changed, and its hooks -----

    /// Notes a change of `kind` at the object by `who`, with the type attached or taken off, and
    /// `part` at every whole above it.
    fn record(&self, st: &State, id: &str, kind: &str, who: &str, type_: Option<&str>) {
        self.record_at(st, id, kind, who, type_);
        let mut whole = st.objects.get(id).and_then(|o| o.whole.clone());
        let mut depth = 0;
        while let Some(w) = whole {
            if depth >= 4 {
                break;
            }
            depth += 1;
            self.record_at(st, &w, "part", who, None);
            whole = st.objects.get(&w).and_then(|o| o.whole.clone());
        }
    }

    /// Notes a change that does not reach the wholes (freezing).
    fn record_no_part(&self, st: &State, id: &str, kind: &str, who: &str) {
        self.record_at(st, id, kind, who, None);
    }

    fn record_at(&self, st: &State, id: &str, kind: &str, who: &str, type_: Option<&str>) {
        let mut ch = self.changes.borrow_mut();
        let c = ch.entry(id.to_string()).or_default();
        c.kinds.insert(kind.to_string());
        if !c.by.iter().any(|b| b == who) {
            c.by.push(who.to_string());
        }
        if let Some(o) = st.objects.get(id) {
            c.types.extend(o.types.iter().cloned());
        }
        if let Some(t) = type_ {
            c.types.insert(t.to_string());
            match kind {
                "attach" => c.attached.push(t.to_string()),
                "detach" => c.detached.push(t.to_string()),
                _ => {}
            }
        }
    }

    /// The `before` hooks on `update`, `link`, `unlink` and `text` of the types of the object, in
    /// the order's identity, as the kernel runs them: on `update` and `text` for every type the
    /// object carries, whatever part or text the operation writes; on `link` and `unlink` only at
    /// the hook's end of a type that declares it.
    fn before_hooks(
        &self,
        who: &str,
        on: &str,
        id: &str,
        end: Option<&str>,
        text_type: Option<&str>,
        op: &Value,
    ) -> Result<(), String> {
        let Some(types) = self.st.borrow().objects.get(id).map(|o| o.types.clone()) else {
            return Ok(());
        };
        let hooks: Vec<_> = {
            let cat = self.cat.borrow();
            let off = self.hooks_off.borrow();
            cat.hooks
                .iter()
                .filter(|h| h.phase == "before" && h.on == on && !off.contains(&h.op))
                .filter(|h| {
                    let Some(ht) = h.type_.as_deref() else {
                        return false;
                    };
                    let carried = types.iter().any(|t| cat.chain(t).iter().any(|c| c == ht));
                    carried
                        && match on {
                            "link" | "unlink" => {
                                h.end.as_deref() == end && end.is_some_and(|e| cat.declares(ht, e))
                            }
                            _ => true,
                        }
                })
                .cloned()
                .collect()
        };
        for h in hooks {
            let mut params =
                json!({ "phase": "before", "on": on, "type": h.type_, "id": id, "op": op });
            if let Some(e) = end {
                params["end"] = json!(e);
            }
            if let Some(tt) = text_type {
                params["textType"] = json!(tt);
            }
            self.run_op(who, &h.op, &params, true)?;
        }
        Ok(())
    }

    /// The `before` hooks on `attach` and `detach`: for every type of the object and the type
    /// named, with `typeName`, in the identity `who`, read-only.
    fn type_hooks_before(
        &self,
        who: &str,
        on: &str,
        id: &str,
        type_name: &str,
        op: &Value,
    ) -> Result<(), String> {
        let Some(mut types) = self.st.borrow().objects.get(id).map(|o| o.types.clone()) else {
            return Ok(());
        };
        if !types.iter().any(|t| t == type_name) {
            types.push(type_name.to_string());
        }
        let hooks: Vec<_> = {
            let cat = self.cat.borrow();
            let off = self.hooks_off.borrow();
            cat.hooks
                .iter()
                .filter(|h| h.phase == "before" && h.on == on && !off.contains(&h.op))
                .filter(|h| {
                    h.type_.as_deref().is_some_and(|ht| {
                        types.iter().any(|t| cat.chain(t).iter().any(|c| c == ht))
                    })
                })
                .cloned()
                .collect()
        };
        for h in hooks {
            let params = json!({ "phase": "before", "on": on, "type": h.type_, "id": id,
                "typeName": type_name, "op": op });
            self.run_op(who, &h.op, &params, true)?;
        }
        Ok(())
    }

    /// The `after` hooks on `attach` and `detach`: for every type of the object (and the type
    /// itself), with `typeName`, in the identity `who`; they may write.
    fn after_hooks(&self, who: &str, events: &[(String, String, String)]) -> Result<(), String> {
        for (id, on, t) in events {
            let Some(mut types) = self.st.borrow().objects.get(id).map(|o| o.types.clone()) else {
                continue;
            };
            // the hooks of every type the object carried before the operation: also of the types
            // detached in it
            for (other, o_on, o_t) in events {
                if other == id && o_on == "detach" && !types.contains(o_t) {
                    types.push(o_t.clone());
                }
            }
            let hooks: Vec<_> = {
                let cat = self.cat.borrow();
                let off = self.hooks_off.borrow();
                cat.hooks
                    .iter()
                    .filter(|h| h.phase == "after" && h.on == *on && !off.contains(&h.op))
                    .filter(|h| {
                        h.type_.as_deref().is_some_and(|ht| {
                            ht == t || types.iter().any(|x| cat.chain(x).iter().any(|c| c == ht))
                        })
                    })
                    .cloned()
                    .collect()
            };
            for h in hooks {
                let params =
                    json!({ "phase": "after", "on": on, "type": h.type_, "id": id, "typeName": t });
                self.run_op(who, &h.op, &params, false)?;
            }
        }
        Ok(())
    }

    /// The `after` hooks on `update`, for every type the object carries (only the kernel's own
    /// writes run them here; the module declares one, which reads the operation).
    fn after_update_hooks(&self, who: &str, id: &str, op: &Value) -> Result<(), String> {
        let Some(types) = self.st.borrow().objects.get(id).map(|o| o.types.clone()) else {
            return Ok(());
        };
        let hooks: Vec<_> = {
            let cat = self.cat.borrow();
            let off = self.hooks_off.borrow();
            cat.hooks
                .iter()
                .filter(|h| h.phase == "after" && h.on == "update" && !off.contains(&h.op))
                .filter(|h| {
                    h.type_.as_deref().is_some_and(|ht| {
                        types.iter().any(|x| cat.chain(x).iter().any(|c| c == ht))
                    })
                })
                .cloned()
                .collect()
        };
        for h in hooks {
            let params =
                json!({ "phase": "after", "on": "update", "type": h.type_, "id": id, "op": op });
            self.run_op(who, &h.op, &params, false)?;
        }
        Ok(())
    }

    /// The hooks of phase `transaction`, once per hook over what the transaction changed, as the
    /// carrier, read-only, in pages of 100.
    fn run_transaction_hooks(&self) -> Result<(), String> {
        self.freeze_marked();
        let changes: BTreeMap<String, Change> = std::mem::take(&mut *self.changes.borrow_mut());
        if changes.is_empty() {
            return Ok(());
        }
        let hooks: Vec<_> = self
            .cat
            .borrow()
            .hooks
            .iter()
            .filter(|h| h.phase == "transaction" && !self.hooks_off.borrow().contains(&h.op))
            .cloned()
            .collect();
        for h in hooks {
            let Some(t) = h.type_.clone() else {
                continue;
            };
            let entries: Vec<Value> = {
                let cat = self.cat.borrow();
                changes
                    .iter()
                    .filter(|(_, c)| {
                        c.types.iter().any(|x| cat.chain(x).contains(&t))
                            && (h.kinds.is_empty() || c.kinds.iter().any(|k| h.kinds.contains(k)))
                    })
                    .map(|(id, c)| {
                        let by = if c.by.len() == 1 {
                            json!(c.by[0])
                        } else {
                            json!(c.by)
                        };
                        let mut e =
                            json!({ "id": id, "kinds": c.kinds, "deleted": c.deleted, "by": by });
                        if !c.attached.is_empty() {
                            e["attached"] = json!(c.attached);
                        }
                        if !c.detached.is_empty() {
                            e["detached"] = json!(c.detached);
                        }
                        e
                    })
                    .collect()
            };
            if entries.is_empty() {
                continue;
            }
            let pages = entries.len().div_ceil(100);
            for (i, chunk) in entries.chunks(100).enumerate() {
                let params = json!({ "phase": "transaction", "type": t, "changed": chunk,
                    "page": i + 1, "pages": pages });
                self.note(SYSTEM, "hook", &format!("{} {}/{pages}", h.op, i + 1));
                self.run_op(SYSTEM, &h.op, &params, true)?;
            }
        }
        Ok(())
    }

    /// Freezes what the running transaction marked, with the parts at its end state.
    fn freeze_marked(&self) {
        let mut st = self.st.borrow_mut();
        let marked = std::mem::take(&mut st.to_freeze);
        for id in marked {
            let parts: Vec<String> = st
                .objects
                .values()
                .filter(|p| p.whole.as_deref() == Some(id.as_str()))
                .map(|p| p.id.clone())
                .collect();
            if let Some(o) = st.objects.get_mut(&id) {
                o.frozen = true;
            }
            for p in parts {
                if let Some(o) = st.objects.get_mut(&p) {
                    o.frozen = true;
                }
            }
        }
    }

    /// The end of a transaction: the hooks of phase `commit`, then of phase `transaction`.
    fn finish(&self, who: &str) -> Result<(), String> {
        self.freeze_marked();
        self.run_commits(who)?;
        self.check_referenced(who)?;
        self.run_transaction_hooks()
    }

    // ----- the kernel's failures of processing work -----

    /// `POST /v1/objects/{id}/fail` of the kernel: `by` needs read on the object and `write` on
    /// the processing type; one attempt more, a waiting time below the limit, the failure type
    /// (attached by the kernel, with the `after` hooks on `attach` in the kernel's identity) at
    /// the limit or on `final`.
    pub fn fail(
        &self,
        by: &str,
        id: &str,
        type_: &str,
        message: &str,
        final_: bool,
    ) -> Result<Value, String> {
        self.changes.borrow_mut().clear();
        self.fresh_tickets.borrow_mut().clear();
        self.transaction(|| self.count_failure(by, id, type_, message, final_))
    }

    /// The count of one failed attempt, as `POST /v1/objects/{id}/fail` and `fail` of module code
    /// make it: `by` needs read on the object and `write` on the processing type, or a valid lock
    /// of its own by a filter on that type (see [`World::lock`]); one lock covers one counted
    /// attempt, a repeat under it answers `counted: false` (`failure.open` once the failure hangs,
    /// after a final report or at the limit). A valid write lock of another
    /// (another's filter lock, or an open transaction that wrote the object) refuses it
    /// (`lock.held`).
    pub(super) fn count_failure(
        &self,
        by: &str,
        id: &str,
        type_: &str,
        message: &str,
        final_: bool,
    ) -> Result<Value, String> {
        {
            let def = self
                .cat
                .borrow()
                .type_def(type_)
                .cloned()
                .ok_or_else(|| kerr("type.unknown", type_))?;
            let (Some(retries), Some(ftype)) = (def.retries, def.failure_type.clone()) else {
                return Err(kerr("failure.not_processing", "not a processing type"));
            };
            let len = message.chars().count();
            if len == 0 || len > 1000 {
                return Err(kerr(
                    "failure.bad_message",
                    "a message has 1 to 1000 characters",
                ));
            }
            if self
                .bad_messages
                .borrow()
                .iter()
                .any(|t| message.contains(t.as_str()))
            {
                return Err(kerr("failure.bad_message", "the message is refused"));
            }
            let now = self.clock.get();
            let attempts;
            let failed;
            let lock;
            {
                let mut st = self.st.borrow_mut();
                let o = st.objects.get(id).ok_or_else(|| not_found(id))?;
                if !self.readable(&st, by, o) {
                    return Err(not_found(id));
                }
                if !o.carries(type_) {
                    return Err(kerr(
                        "failure.not_processing",
                        "the object does not carry the processing type",
                    ));
                }
                lock = self.own_lock(by, id, type_);
                if lock.is_none() && !self.type_art(&st, by, o, "write", type_) {
                    return Err(denied(&format!("write {type_}")));
                }
                self.foreign_lock(by, id)?;
                // as the kernel: an open failure first, the repeat under one lock after it
                if o.carries(&ftype) {
                    return Err(kerr("failure.open", "the object has an open failure"));
                }
                if let Some(l) = &lock
                    && self.lock_counted(l, id)
                {
                    let attempts = st
                        .attempts
                        .get(&(id.to_string(), type_.to_string()))
                        .map_or(0, |a| a.0);
                    return Ok(json!({ "attempts": attempts, "retries": retries,
                        "failed": false, "counted": false, "failureType": ftype }));
                }

                let e = st
                    .attempts
                    .entry((id.to_string(), type_.to_string()))
                    .or_insert((0, 0));
                e.0 += 1;
                attempts = e.0;
                failed = final_ || attempts >= retries;
                if failed {
                    e.1 = 0;
                    let mut v = Map::new();
                    v.insert("message".into(), json!(message));
                    v.insert("attempts".into(), json!(attempts));
                    v.insert("final".into(), json!(final_));
                    v.insert("failedAt".into(), json!(NOW));
                    v.insert("processingType".into(), json!(type_));
                    v.insert("context".into(), json!(def.failure_context));
                    let o = st.objects.get_mut(id).unwrap();
                    o.types.push(ftype.clone());
                    o.parts.insert(ftype.clone(), v);
                    o.version += 1;
                } else {
                    e.1 = now + (60_000u64 << (attempts - 1).min(6)).min(3_600_000);
                }
            }
            if failed {
                self.record(&self.st.borrow(), id, "attach", KERNEL, Some(&ftype));
                let prev = self.outer.replace(true);
                let r = self.after_hooks(KERNEL, &[(id.into(), "attach".into(), ftype.clone())]);
                self.outer.set(prev);
                r?;
                self.run_transaction_hooks()?;
            }
            if let Some(l) = &lock {
                self.note_counted(l, id);
            }
            Ok(
                json!({ "attempts": attempts, "retries": retries, "failed": failed, "counted": true,
                "failureType": ftype }),
            )
        }
    }

    /// Resolving a failure in the kernel's failure list (`retry` or `discard`): `by` needs
    /// `delete` on the failure type at the root room. `retry` takes the failure off and resets
    /// the attempts; `discard` takes the processing type off as well. The `after` hooks on
    /// `detach` run in the kernel's identity. As the kernel does it: one fixed list of
    /// operations, so a hook that deleted the object or took the processing type off fails the
    /// detach after it (`object.not_found`, `type.not_attached`), and one that deleted it fails
    /// the order after its hooks; the detach takes the type alone (its links and texts stay),
    /// and the end state is checked (`reference.type_lost`).
    pub fn resolve(&self, by: &str, id: &str, ftype: &str, action: &str) -> Result<Value, String> {
        self.changes.borrow_mut().clear();
        self.fresh_tickets.borrow_mut().clear();
        self.transaction(|| {
            let processing = self
                .cat
                .borrow()
                .types
                .iter()
                .find(|t| t.failure_type.as_deref() == Some(ftype))
                .map(|t| t.name.clone())
                .ok_or_else(|| kerr("failure.unknown_type", ftype))?;
            {
                let st = self.st.borrow();
                if !self.grants(&st, by, "delete", ftype, ROOT) {
                    return Err(denied(&format!("delete {ftype} at the root room")));
                }
                let o = st.objects.get(id).ok_or_else(|| not_found(id))?;
                if !o.carries(ftype) {
                    return Err(kerr("failure.not_found", "no open failure"));
                }
            }
            let resolution = if action == "discard" {
                "discarded"
            } else {
                "retried"
            };
            // the kernel's order, one operation after the other with its hooks: the resolution
            // noted in the failure, the failure taken off, on discard the processing type as well
            let update = json!({ "op": "update", "id": id,
                "types": { ftype: { "resolution": resolution, "resolvedAt": NOW } } });
            self.before_hooks(KERNEL, "update", id, None, None, &update)?;
            {
                let mut st = self.st.borrow_mut();
                st.attempts.remove(&(id.to_string(), processing.clone()));
                let o = st.objects.get_mut(id).unwrap();
                if let Some(p) = o.parts.get_mut(ftype) {
                    p.insert("resolution".into(), json!(resolution));
                }
                o.version += 1;
            }
            self.record(&self.st.borrow(), id, "update", KERNEL, Some(ftype));
            let prev = self.outer.replace(true);
            let r = self.after_update_hooks(KERNEL, id, &update);
            self.outer.set(prev);
            r?;
            let detach = json!({ "op": "detach", "id": id, "type": ftype });
            self.type_hooks_before(KERNEL, "detach", id, ftype, &detach)?;
            {
                let mut st = self.st.borrow_mut();
                let o = st.objects.get_mut(id).unwrap();
                o.types.retain(|t| t != ftype);
                o.parts.remove(ftype);
            }
            self.record(&self.st.borrow(), id, "detach", KERNEL, Some(ftype));
            let prev = self.outer.replace(true);
            let r = self.after_hooks(
                KERNEL,
                &[(id.to_string(), "detach".into(), ftype.to_string())],
            );
            self.outer.set(prev);
            r?;
            let mut detached = vec![(id.to_string(), ftype.to_string())];
            if action == "discard" {
                {
                    let st = self.st.borrow();
                    let o = st.objects.get(id).ok_or_else(|| not_found(id))?;
                    if !o.carries(&processing) {
                        return Err(kerr("type.not_attached", "type is not attached"));
                    }
                }
                let detach = json!({ "op": "detach", "id": id, "type": processing });
                self.type_hooks_before(KERNEL, "detach", id, &processing, &detach)?;
                {
                    let mut st = self.st.borrow_mut();
                    let o = st.objects.get_mut(id).ok_or_else(|| not_found(id))?;
                    if !o.carries(&processing) {
                        return Err(kerr("type.not_attached", "type is not attached"));
                    }
                    o.types.retain(|t| *t != processing);
                    o.parts.remove(&processing);
                }
                detached.push((id.to_string(), processing.clone()));
                self.record(&self.st.borrow(), id, "detach", KERNEL, Some(&processing));
                let prev = self.outer.replace(true);
                let r = self.after_hooks(
                    KERNEL,
                    &[(id.to_string(), "detach".into(), processing.clone())],
                );
                self.outer.set(prev);
                r?;
            }
            // the kernel's order goes on with the object after the hooks (its log, and the hooks
            // of other modules that read it, as tasks does at the end of the order): a hook that
            // deleted it fails the whole discard
            if !self.st.borrow().objects.contains_key(id) {
                return Err(not_found(id));
            }
            self.end_state(&BTreeSet::from([id.to_string()]), &detached)?;
            self.run_transaction_hooks()?;
            Ok(json!({}))
        })
    }

    /// What a drone's lock by the named filter takes: the objects of the filter, without those
    /// with an open failure or in their waiting time.
    pub fn lockable(&self, who: &str, filter: &str) -> Vec<String> {
        let type_ = self
            .cat
            .borrow()
            .filters
            .iter()
            .find(|(n, _, _)| n == filter)
            .map(|(_, t, _)| t.clone())
            .unwrap_or_else(|| panic!("no filter {filter}"));
        let page = self
            .query(
                who,
                &type_,
                &json!({ "where": format!("@{filter}"), "limit": 10000 }),
            )
            .unwrap();
        let ftype = self
            .cat
            .borrow()
            .type_def(&type_)
            .and_then(|d| d.failure_type.clone());
        let st = self.st.borrow();
        page["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|i| i["id"].as_str().map(String::from))
            .filter(|id| {
                let o = &st.objects[id];
                let open = ftype.as_ref().is_some_and(|f| o.carries(f));
                let waiting = st
                    .attempts
                    .get(&(id.clone(), type_.clone()))
                    .is_some_and(|a| a.1 > self.clock.get());
                !open && !waiting
            })
            .collect()
    }

    // ----- operations and transactions -----

    /// Runs `f` as one transaction: on an error the state from the start is restored.
    pub fn transaction<T>(&self, f: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
        self.bases.borrow_mut().push(self.st.borrow().clone());
        let r = f();
        // the base carries what had to outlive a failure meanwhile
        let snap = self
            .bases
            .borrow_mut()
            .pop()
            .expect("the transaction's base");
        if r.is_err() {
            *self.st.borrow_mut() = snap;
        }
        r
    }

    /// Notes the hooks of phase `commit` on `create` for the objects an order created a type on or
    /// attached one to: once per hook and object, every event in `triggers`.
    fn note_commits(&self, hooked: &[(String, Vec<String>)]) {
        let hooks: Vec<_> = self
            .cat
            .borrow()
            .hooks
            .iter()
            .filter(|h| h.on == "create" && h.phase == "commit")
            .cloned()
            .collect();
        let mut commits = self.commits.borrow_mut();
        for (id, types) in hooked {
            for h in &hooks {
                let Some(t) = h.type_.as_ref().filter(|t| types.contains(*t)) else {
                    continue;
                };
                let event = json!({ "phase": "commit", "on": "create", "type": t, "id": id });
                match commits.iter_mut().find(|(op, i, _)| *op == h.op && i == id) {
                    Some((_, _, p)) => p["triggers"].as_array_mut().unwrap().push(event),
                    None => {
                        let mut p = event.clone();
                        p["triggers"] = json!([event]);
                        commits.push((h.op.clone(), id.clone(), p));
                    }
                }
            }
        }
    }

    /// Runs the noted hooks of phase `commit` in the identity of the operation (or the order).
    fn run_commits(&self, who: &str) -> Result<(), String> {
        let todo: Vec<(String, String, Value)> = self.commits.borrow_mut().drain(..).collect();
        for (op, _, params) in todo {
            self.run_op(who, &op, &params, true)?;
        }
        Ok(())
    }

    /// The `before` hooks on `create` of the types named in a create or an attach, in the order's
    /// identity (types implied along with them run none).
    fn create_hooks(
        &self,
        who: &str,
        types: &[String],
        id: Option<&str>,
        op: &Value,
        cloned_from: Option<&str>,
    ) -> Result<(), String> {
        let hooks: Vec<_> = self
            .cat
            .borrow()
            .hooks
            .iter()
            .filter(|h| h.on == "create" && h.phase == "before")
            .filter(|h| h.type_.as_ref().is_some_and(|t| types.contains(t)))
            .cloned()
            .collect();
        for h in hooks {
            let mut params = json!({ "phase": "before", "on": "create",
                "type": h.type_, "id": id, "op": op });
            if let Some(s) = cloned_from {
                params["clonedFrom"] = json!(s);
            }
            self.run_op(who, &h.op, &params, true)?;
        }
        Ok(())
    }

    /// Runs an operation of the module; `hook`: as a hook, with read-only handles.
    fn run_op(&self, who: &str, op: &str, params: &Value, hook: bool) -> Result<Value, String> {
        let def = self
            .cat
            .borrow()
            .operations
            .iter()
            .find(|o| o.name == op)
            .cloned()
            .unwrap_or_else(|| panic!("no operation {op} in the catalog"));
        self.depth.set(self.depth.get() + 1);
        // as the kernel since 0.13.0-alpha.2: local names belong to the frame that makes them (one
        // run of an operation, a call or a hook); each frame starts with none, and the caller's
        // come back when it ends
        let outer_refs = self.order_refs.replace(Default::default());
        if self.depth.get() == 1 {
            // a new module order: no commit hook is due
            self.commits.borrow_mut().clear();
        }
        if self.depth.get() > 16 {
            self.depth.set(self.depth.get() - 1);
            self.order_refs.replace(outer_refs);
            return Err(kerr("module.depth", "hooks nested too deep"));
        }
        // as the component: the handles go through `Live`
        let caller = Live(Handle {
            w: self,
            who: who.into(),
            read_only: hook,
        });
        let system = || {
            assert!(
                def.impersonates.iter().any(|c| c == SYSTEM),
                "{op} does not impersonate the carrier"
            );
            Live(Handle {
                w: self,
                who: SYSTEM.into(),
                read_only: hook,
            })
        };
        if self.depth.get() == 1 {
            self.poison.borrow_mut().take();
        }
        let r = match op {
            "request" => crate::request(&caller, &system(), params, NOW),
            "startRun" => crate::start_run(&caller, &system(), params, NOW),
            "stepRun" => crate::step_run(&caller, &system(), params, NOW),
            "failRun" => crate::fail_run(&caller, &system(), params),
            "retryRun" => crate::retry_run(&caller, &system(), params),
            "cancelRun" => crate::cancel_run(&caller, &system(), params),
            "renderInput" => crate::render_input(&caller, &system(), params),
            "store" => crate::store(&caller, &system(), params, NOW),
            "state" => crate::state(&caller, &system(), params),
            "runState" => crate::run_state(&caller, &system(), params),
            "retry" => crate::retry(&caller, &system(), params),
            "discard" => crate::discard(&caller, &system(), params),
            "draft" => crate::draft(&caller, &system(), params),
            "check" => crate::check(&caller, &system(), params),
            "publish" => crate::publish(&caller, &system(), params),
            "discardDraft" => crate::discard_draft(&caller, &system(), params),
            "retire" => crate::retire(&caller, &system(), params, NOW),
            "revive" => crate::revive(&caller, &system(), params),
            "proof" => crate::proof(&caller, &system(), params, NOW),
            "cloneAsNew" => crate::clone_as_new(&caller, &system(), params),
            "upgradeStock" => {
                crate::upgrade_stock(&caller, &system(), params, &tx::iso(self.clock.get()))
            }
            "failRejected" => {
                crate::fail_rejected(&caller, &system(), params, &tx::iso(self.clock.get()))
            }
            "guardMarker" => crate::guard_marker(params),
            "guardRendering" => crate::guard_rendering(&caller, &system(), params),
            "guardRunWrite" => crate::guard_run_write(&caller, &system(), params),
            "guardRenderingFields" => crate::guard_rendering_fields(&caller, &system(), params),
            "guardRunDelete" => crate::guard_run_delete(&caller, &system(), params),
            "guardEditionDelete" => crate::guard_edition_delete(&caller, &system(), params),
            "guardTemplateDelete" => crate::guard_template_delete(&caller, &system(), params),
            "guardRunCancel" => crate::guard_run_cancel(&caller, &system(), params),
            "guardAsset" => crate::guard_asset(&caller, &system(), params),
            "checkRendering" => crate::check_rendering(&system(), params),
            "checkEdition" => crate::check_edition(&system(), params),
            "checkTemplate" => crate::check_template(&system(), params),
            "checkRun" => crate::check_run(&system(), params),
            "checkAsset" => crate::check_asset(&system(), params),
            "onFailure" => crate::on_failure(&system(), params),
            "onResolve" => crate::on_resolve(&caller, &system(), params, NOW),
            other => panic!("the test host cannot run {other}"),
        };
        // the end of the operation: the hooks of the end of the transaction, unless an order
        // from outside or the kernel's own work runs it as a hook
        let r = match r {
            Ok(v)
                if self.depth.get() == 1 && self.poison.borrow().is_none() && !self.outer.get() =>
            {
                self.finish(who).map(|_| v)
            }
            other => other,
        };
        if self.depth.get() == 1 {
            self.commits.borrow_mut().clear();
        }
        self.order_refs.replace(outer_refs);
        self.depth.set(self.depth.get() - 1);
        if self.depth.get() == 0
            && let Some(e) = self.poison.borrow_mut().take()
            && r.is_ok()
        {
            // no savepoints: a failed order fails the whole operation
            return Err(e);
        }
        r
    }

    /// A handle in one identity (account or carrier) as module code reads it (through `Live`,
    /// as the component wraps the kernel's connection); implements `Host`.
    pub fn handle(&self, identity: &str) -> Live<Handle<'_>> {
        Live(self.kernel_handle(identity))
    }

    /// A handle in one identity as the kernel answers, without `Live`.
    pub fn kernel_handle(&self, identity: &str) -> Handle<'_> {
        Handle {
            w: self,
            who: identity.into(),
            read_only: false,
        }
    }

    /// A read-only handle, as a hook gets it (through `Live`).
    pub fn hook_handle(&self, identity: &str) -> Live<Handle<'_>> {
        Live(Handle {
            w: self,
            who: identity.into(),
            read_only: true,
        })
    }

    /// One operation of the module as the kernel runs it: one transaction, impersonation as the
    /// catalog says, `module.hook_only` for operations marked `hookOnly`.
    pub fn call(&self, identity: &str, op: &str, params: Value) -> Result<Value, String> {
        let hook_only = self
            .cat
            .borrow()
            .operations
            .iter()
            .any(|o| o.name == op && o.hook_only);
        if hook_only {
            return Err(json!({ "error_id": "module.hook_only", "description": "runs only as a hook", "params": {}, "status": 400 }).to_string());
        }
        if self.depth.get() == 0 {
            self.changes.borrow_mut().clear();
            self.fresh_tickets.borrow_mut().clear();
            self.fresh_deletes();
        }
        self.transaction(|| self.run_op(identity, op, &params, false))
    }

    /// An operation of another module, called by `identity`, in one transaction: `f` runs its
    /// calls and orders (in whatever identity it hands them on, e.g. its carrier); the hooks of
    /// phase `commit` run at its end in `identity`, as the kernel runs them.
    pub fn operation_as<T>(
        &self,
        identity: &str,
        f: impl FnOnce() -> Result<T, String>,
    ) -> Result<T, String> {
        self.changes.borrow_mut().clear();
        self.fresh_tickets.borrow_mut().clear();
        self.fresh_deletes();
        self.transaction(|| {
            self.depth.set(self.depth.get() + 1);
            self.order_refs.borrow_mut().clear();
            self.commits.borrow_mut().clear();
            self.poison.borrow_mut().take();
            let mut r = f();
            let clean = self.poison.borrow().is_none();
            if r.is_ok()
                && clean
                && let Err(e) = self.finish(identity)
            {
                r = Err(e);
            }
            self.commits.borrow_mut().clear();
            self.depth.set(self.depth.get() - 1);
            if let Some(e) = self.poison.borrow_mut().take()
                && r.is_ok()
            {
                return Err(e);
            }
            r
        })
    }

    /// One order from outside (object API) in one transaction; runs the hooks of the catalog.
    pub fn order_as(&self, identity: &str, ops: Value) -> Result<Value, String> {
        self.transaction(|| self.order(identity, &ops))
    }

    /// The hooks of phase `transaction` that ran since the log was cleared, as `op page/pages`.
    #[allow(dead_code)]
    pub fn transaction_hooks_run(&self) -> Vec<String> {
        self.log
            .borrow()
            .iter()
            .filter_map(|l| l.strip_prefix(&format!("{SYSTEM} hook ")).map(String::from))
            .collect()
    }
}

pub struct Handle<'a> {
    w: &'a World,
    who: String,
    /// A hook's handle: it reads only.
    read_only: bool,
}

impl Host for Handle<'_> {
    fn me(&self) -> String {
        self.w.note(&self.who, "me", "");
        self.who.clone()
    }
    fn get(&self, id: &str) -> Result<Value, String> {
        self.w.note(&self.who, "get", id);
        if let Some(e) = self.w.get_fails.borrow().get(id) {
            return Err(kerr(e, "prepared failure"));
        }
        if let Some(v) = self.w.deleted_view(&self.who, id) {
            return v;
        }
        let v = self.w.view(&self.who, id);
        // someone else writes the object right after every read of it
        if self.w.unsettled.borrow().contains(id)
            && let Some(o) = self.w.st.borrow_mut().objects.get_mut(id)
        {
            o.version += 1;
        }
        v
    }
    fn ends(&self, id: &str, end: &str, offset: u32, limit: u32) -> Result<Value, String> {
        self.w.note(&self.who, "ends", &format!("{id} {end}"));
        // An end name an object has twice, as an end its type holds and as the target end of a
        // reference that may point at it (`AnyObject` included), is ambiguous: such a catalog is
        // refused (`reference.duplicate_end`); before that, the kernel answered the wrong end.
        if let Some(o) = self.w.st.borrow().objects.get(id) {
            let cat = self.w.cat.borrow();
            let held = o.types.iter().any(|t| cat.declares(t, end));
            let target = cat
                .targets
                .iter()
                .any(|(_, t, e)| e == end && (t == "*" || self.w.carries_chain(o, t)));
            if held && target {
                return Err(kerr(
                    "reference.duplicate_end",
                    "the object has two ends of this name",
                ));
            }
        }
        let v = self.w.view_with(&self.who, id, false)?;
        let ids: Vec<Value> = v["references"][end]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .skip(offset as usize)
            .take(limit as usize)
            .collect();
        Ok(json!(ids))
    }
    fn query(&self, type_: &str, filter: &Value) -> Result<Value, String> {
        self.w.note(&self.who, "query", type_);
        self.w.query(&self.who, type_, filter)
    }
    fn order(&self, ops: &Value) -> Result<Value, String> {
        let kinds: Vec<String> = ops
            .get("ops")
            .unwrap_or(ops)
            .as_array()
            .into_iter()
            .flatten()
            .map(|o| {
                let types: Vec<&String> = o["types"]
                    .as_object()
                    .into_iter()
                    .flatten()
                    .map(|(t, _)| t)
                    .collect();
                let op = o["op"].as_str().unwrap_or("");
                match types.first() {
                    Some(t) if op == "create" => format!("{op}:{t}"),
                    _ => op.to_string(),
                }
            })
            .collect();
        let guard = if ops.get("expectVersions").is_some() {
            " expectVersions"
        } else {
            ""
        };
        self.w
            .note(&self.who, "order", &format!("{}{guard}", kinds.join(",")));
        if self.read_only {
            return Err(json!({ "error_id": "module.read_only", "description": "a hook of this phase reads only",
                "params": { "reason": "hook" } }).to_string());
        }
        self.w.order(&self.who, ops)
    }
    fn text(&self, id: &str, text_type: &str) -> Result<String, String> {
        self.w.note(&self.who, "text", id);
        let v = self.w.view(&self.who, id)?;
        // only the texts of readable parts are there
        let listed = v["texts"]
            .as_array()
            .is_some_and(|a| a.iter().any(|t| t == text_type));
        if !listed {
            return Err(kerr("text.none", text_type));
        }
        Ok(self.w.st.borrow().objects[id].texts[text_type].clone())
    }
    fn rooms(&self) -> Result<Value, String> {
        self.w.note(&self.who, "rooms", "");
        Ok(json!(self.w.st.borrow().module_rooms))
    }
    fn may(&self, id: &str, art: &str) -> Result<bool, String> {
        self.w.note(&self.who, "may", &format!("{id} {art}"));
        if let Some(e) = self.w.may_fails.borrow().get(&format!("{id} {art}")) {
            return Err(kerr(e, "injected"));
        }
        // as the kernel: an id it cannot read as one is an error, not `false`
        if id.contains(char::is_whitespace) {
            return Err(kerr("request.bad_id", "not an object id"));
        }
        Ok(self.w.may(&self.who, id, art))
    }
    fn content_ticket(&self, id: &str) -> Result<String, String> {
        self.w.note(&self.who, "content_ticket", id);
        if let Some(e) = self.w.ticket_fails.borrow().get(id) {
            return Err(kerr(e, "the ticket fails (test)"));
        }
        let mut st = self.w.st.borrow_mut();
        let o = st.objects.get(id).ok_or_else(|| not_found(id))?;
        if !self.w.readable(&st, &self.who, o) {
            return Err(not_found(id));
        }
        if o.content.is_null() {
            return Err(kerr("content.none", "the object has no content"));
        }
        let content = o.content.clone();
        let ticket = format!("ct-{id}-{}", st.tickets.len() + st.next as usize);
        st.next += 1;
        st.tickets.insert(ticket.clone(), content);
        if self.w.depth.get() > 0 {
            self.w.fresh_tickets.borrow_mut().insert(ticket.clone());
        }
        Ok(ticket)
    }
    fn clock_ms(&self) -> u64 {
        let now = self.w.clock.get();
        self.w.clock.set(now + self.w.tick.get());
        now
    }

    fn room_children(&self, room: &str, limit: u32, cursor: &str) -> Result<Value, String> {
        self.w.note(&self.who, "room_children", room);
        self.w.room_children(&self.who, room, limit, cursor)
    }

    fn begin_transaction(&self, request: &Value) -> Result<Value, String> {
        self.w.note(&self.who, "begin_transaction", "");
        if self.read_only {
            return Err(read_only());
        }
        self.w.begin_tx(&self.who, request)
    }
    fn end_transaction(&self, id: &str, request: &Value) -> Result<Value, String> {
        let dry = if request["dry_run"] == true {
            " dry_run"
        } else {
            ""
        };
        self.w
            .note(&self.who, "end_transaction", &format!("{id}{dry}"));
        if self.read_only {
            return Err(read_only());
        }
        self.w.end_tx(&self.who, id, request)
    }
    fn rollback_transaction(&self, id: &str) -> Result<Value, String> {
        self.w.note(&self.who, "rollback_transaction", id);
        if self.read_only {
            return Err(read_only());
        }
        self.w.rollback_tx(&self.who, id)
    }
    fn transactions(&self, request: &Value) -> Result<Value, String> {
        self.w.note(&self.who, "transactions", "");
        self.w.list_tx(&self.who, request)
    }
    fn fail(&self, id: &str, request: &Value) -> Result<Value, String> {
        self.w.note(&self.who, "fail", id);
        if self.read_only {
            return Err(read_only());
        }
        self.w.module_fail(&self.who, id, request)
    }
    fn blockers(&self, ids: &[String]) -> Result<Value, String> {
        self.w.note(&self.who, "blockers", &ids.join(","));
        self.w.blockers(&self.who, ids)
    }
}

fn read_only() -> String {
    json!({ "error_id": "module.read_only", "description": "a hook of this phase reads only",
        "params": { "reason": "hook" } })
    .to_string()
}
