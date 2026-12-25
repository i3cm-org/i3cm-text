//! Explicit transactions of module code and locks by filter in the test host, as the kernel
//! describes them for module code (WIT `i3cm:module@0.13.0`):
//!
//! * `begin` opens a transaction for the handle's account (`ttl` 1 to 3600 s, 900 by default,
//!   else `tx.bad_ttl`; at most 16 open per account, else `tx.too_many`). For any other account it
//!   does not exist (`tx.not_found`).
//! * A request (`order` with `transaction`) runs on the pending state of the transaction: the
//!   valid state with what the transaction wrote laid over it. What it writes stays pending:
//!   `get`, `query`, `ends` and the open order do not see it. Its `before` and `after` hooks run
//!   on the pending state (`before` hooks for every type of the object, as for any order); its
//!   `expectVersions` wait for the end.
//! * A temporary conflict (`lock.held`, `value.reserved`, `order.retry`, `tenant.busy`) refuses
//!   only the request; any other error of a request aborts the transaction (`cause` `rejected`,
//!   with the error). Either way the error comes back to the code, and the open order goes on.
//! * Locks: an existing object the transaction wrote takes its write lock (a write outside, also
//!   by its owner, is refused with `lock.held`); a link target takes a delete lock (deleting it
//!   outside is refused); nobody links to an object the transaction deletes. Objects it created
//!   take none.
//! * `objects` counts the distinct objects the transaction wrote, created or deleted and the
//!   targets of its links.
//! * `end` checks the expected versions against the valid state, runs the hooks of phase
//!   `transaction` once over all requests on the end state, and lays the pending objects over the
//!   valid state; that stays when the operation fails afterwards. Any error of the end aborts the
//!   transaction; `dry_run` runs the same and leaves it open, an error then only answers. A
//!   request, end or rollback that would use an object the open order wrote is refused
//!   (`tx.written_in_order`), as is `fail` there (`failure.written_in_order`).
//! * A deadline that passed aborts the transaction (`cause` `expired`) at its next use.
//! * `fail` from module code counts at once and stays counted when the operation fails later.
//! * Locks by filter ([`World::lock`]) need read and `write` on a type of the object or `create`
//!   on a type that could be attached to it and is not; they let their holder report one counted
//!   failure per object without `write` on the processing type.
//! * Knobs: [`World::crash_after`] (the operation fails after its n-th call of this kind),
//!   [`World::expire_tx`], [`World::end_runs_late`], [`World::break_tx`].

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value, json};

use super::{Change, Obj, State, World, kerr};

const TTL_DEFAULT: u64 = 900;
const TTL_MAX: u64 = 3600;
const OPEN_MAX: usize = 16;
const LIST_MAX: usize = 1000;
const LOCK_TTL_MS: u64 = 600_000;
/// Errors of a request that refuse only the request.
const TEMPORARY: [&str; 4] = ["lock.held", "value.reserved", "order.retry", "tenant.busy"];

#[derive(Default)]
pub(super) struct Txs {
    /// In the order they began.
    list: Vec<Tx>,
    locks: BTreeMap<String, FilterLock>,
    next: u64,
    seq: u64,
    crash_after: Option<u32>,
    steps: u32,
    end_late: Option<String>,
    /// Ends that run into a lock and answer `order.retry`, leaving the transaction open.
    end_retries: u32,
    /// The next end meets a lock of another account (`lock.held`) and aborts the transaction.
    end_held: bool,
    /// Ends that find the transaction past its deadline: `tx.expired`, and it is aborted.
    end_expired: u32,
}

#[derive(Clone, Default)]
struct Tx {
    id: String,
    owner: String,
    state: String,
    deadline: u64,
    created: u64,
    ended: Option<u64>,
    cause: Option<String>,
    error: Option<Value>,
    /// The pending objects; `None` for one the transaction deleted.
    objs: BTreeMap<String, Option<Obj>>,
    /// Objects of the valid state it wrote or deleted: its write locks.
    written: BTreeSet<String>,
    /// Targets of its links: its delete locks.
    linked: BTreeSet<String>,
    changes: BTreeMap<String, Change>,
    /// Objects its requests froze: frozen at its end, before the hooks of the end.
    to_freeze: BTreeSet<String>,
    /// Tickets its requests attached: held until its end; a commit uses them up, a rollback or
    /// an abort gives them back.
    held: BTreeSet<String>,
    expect: BTreeMap<String, i64>,
    txn: Option<u64>,
    seq: Option<u64>,
}

impl Tx {
    fn open(&self) -> bool {
        self.state == "open"
    }

    /// Open or ending: its locks hold.
    fn holds(&self) -> bool {
        self.open() || self.state == "ending"
    }

    fn objects(&self) -> usize {
        self.objs
            .keys()
            .chain(self.linked.iter())
            .collect::<BTreeSet<_>>()
            .len()
    }

    fn answer(&self) -> Value {
        json!({ "id": self.id, "state": self.state, "owner": self.owner, "module": "tpl",
            "deadline": iso(self.deadline), "objects": self.objects(),
            "created": iso(self.created), "ended": self.ended.map(iso), "cause": self.cause,
            "error": self.error, "txn": self.txn, "seq": self.seq })
    }

    fn abort(&mut self, cause: &str, error: Option<&str>, now: u64) {
        self.state = "aborted".into();
        self.cause = Some(cause.into());
        self.error = error.and_then(|e| serde_json::from_str(e).ok());
        self.ended = Some(now);
    }

    fn holder(&self) -> String {
        format!("tx_{}", self.id.replace('-', ""))
    }
}

pub(super) struct FilterLock {
    by: String,
    type_: String,
    objects: BTreeSet<String>,
    /// Objects a failure was counted for under this lock.
    counted: BTreeSet<String>,
    expires: u64,
}

/// An (object, processing type) the kernel counts attempts for.
type Attempt = (String, String);

/// What a request or the end swaps out of the world while it runs on the pending state.
struct Saved {
    st: State,
    changes: BTreeMap<String, Change>,
    commits: Vec<(String, String, Value)>,
    poison: Option<String>,
    refs: BTreeSet<String>,
}

/// The time of the test clock (milliseconds since the start of the world) in the kernel's form.
pub(super) fn iso(ms: u64) -> String {
    let secs = 36_000 + ms / 1000;
    let (day, rest) = (7 + secs / 86_400, secs % 86_400);
    format!(
        "2026-12-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60
    )
}

fn error_id(e: &str) -> String {
    serde_json::from_str::<Value>(e)
        .ok()
        .and_then(|v| v["error_id"].as_str().map(String::from))
        .unwrap_or_default()
}

fn kerr_p(id: &str, description: &str, params: Value) -> String {
    json!({ "error_id": id, "description": description, "params": params }).to_string()
}

impl World {
    // ----- knobs and inspection -----

    /// The running operation fails (as a trap would) after its n-th successful call of
    /// `begin`, a request, `end`, `rollback` or `fail`; what those calls did stays.
    pub fn crash_after(&self, n: u32) {
        let mut t = self.txw.borrow_mut();
        t.crash_after = Some(n);
        t.steps = 0;
    }

    /// The deadline of transaction `id` has passed.
    pub fn expire_tx(&self, id: &str) {
        let now = self.clock.get();
        if let Some(tx) = self.txw.borrow_mut().list.iter_mut().find(|x| x.id == id) {
            tx.deadline = now;
        }
    }

    /// The next end runs into the deadline of the calling code: the operation fails with
    /// `module.timeout`, and the transaction is left `open`, `aborted`, `committed` or `ending`
    /// (its end goes on: [`World::settle_tx`] brings it to `committed` or `aborted`).
    pub fn end_runs_late(&self, outcome: &str) {
        assert!(["open", "aborted", "committed", "ending"].contains(&outcome));
        self.txw.borrow_mut().end_late = Some(outcome.into());
    }

    /// The next `n` ends (also dry ones) run into a lock: `order.retry` (409), and the
    /// transaction stays open, as the kernel answers since 0.13.0-alpha.2 (before, the end
    /// aborted it).
    pub fn end_meets_locks(&self, n: u32) {
        self.txw.borrow_mut().end_retries = n;
    }

    /// The next end (also a dry one) meets a lock it cannot wait for: `lock.held`, and the
    /// transaction is aborted, as the kernel's transactions page says for the end.
    pub fn end_meets_held_lock(&self) {
        self.txw.borrow_mut().end_held = true;
    }

    /// Whether a transaction that has not ended holds ticket `t` (an order of it attached it).
    pub(super) fn ticket_held(&self, t: &str) -> bool {
        self.txw
            .borrow()
            .list
            .iter()
            .any(|x| (x.state == "open" || x.state == "ending") && x.held.contains(t))
    }

    /// The next `n` ends find the transaction past its deadline: `tx.expired`, and the
    /// transaction is aborted (`cause` `expired`).
    pub fn end_finds_expired(&self, n: u32) {
        self.txw.borrow_mut().end_expired = n;
    }

    /// The end of transaction `id`, left `ending`, comes to `committed` (`true`) or `aborted`.
    pub fn settle_tx(&self, id: &str, commit: bool) {
        let now = self.clock.get();
        let i = self
            .txw
            .borrow()
            .list
            .iter()
            .position(|x| x.id == id && x.state == "ending");
        let Some(i) = i else {
            panic!("{id} is not ending")
        };
        if commit {
            self.txw.borrow_mut().list[i].state = "open".into();
            self.commit(i, now);
        } else {
            self.txw.borrow_mut().list[i].abort("rejected", None, now);
        }
    }

    /// Someone broke the lock of transaction `id`: it is aborted (`cause` `broken`).
    pub fn break_tx(&self, id: &str) {
        let now = self.clock.get();
        if let Some(tx) = self.txw.borrow_mut().list.iter_mut().find(|x| x.id == id) {
            tx.abort("broken", None, now);
        }
    }

    /// Transaction `id` as the kernel answers it.
    pub fn tx_info(&self, id: &str) -> Option<Value> {
        self.sweep();
        self.txw
            .borrow()
            .list
            .iter()
            .find(|x| x.id == id)
            .map(Tx::answer)
    }

    /// The pending state of object `obj` in transaction `id`: `None` where the transaction did
    /// not write it, `Some(None)` where it deleted it.
    pub fn tx_pending(&self, id: &str, obj: &str) -> Option<Option<Obj>> {
        self.txw
            .borrow()
            .list
            .iter()
            .find(|x| x.id == id)
            .and_then(|x| x.objs.get(obj).cloned())
    }

    /// The open transactions of `who`.
    pub fn open_txs(&self, who: &str) -> Vec<String> {
        self.sweep();
        self.txw
            .borrow()
            .list
            .iter()
            .filter(|x| x.owner == who && x.open())
            .map(|x| x.id.clone())
            .collect()
    }

    fn tx_step(&self) {
        let mut t = self.txw.borrow_mut();
        let Some(n) = t.crash_after else {
            return;
        };
        t.steps += 1;
        if t.steps >= n {
            t.crash_after = None;
            t.steps = 0;
            *self.poison.borrow_mut() = Some(kerr("module.trap", "the operation failed here"));
        }
    }

    fn sweep(&self) {
        let now = self.clock.get();
        for tx in self.txw.borrow_mut().list.iter_mut() {
            if tx.open() && tx.deadline <= now {
                tx.abort("expired", None, now);
            }
        }
    }

    // ----- locks -----

    /// A write outside transaction(s) that wrote the object: `lock.held`.
    pub(super) fn tx_write_lock(&self, id: &str) -> Result<(), String> {
        let now = self.clock.get();
        let mine = self.in_tx.borrow().clone();
        let t = self.txw.borrow();
        let held = t.list.iter().find(|x| {
            x.holds() && x.deadline > now && Some(&x.id) != mine.as_ref() && x.written.contains(id)
        });
        match held {
            Some(tx) => Err(kerr_p(
                "lock.held",
                "an open transaction holds the object",
                json!({ "id": id, "holder": tx.holder(), "mode": "write" }),
            )),
            None => Ok(()),
        }
    }

    /// Deleting an object an open transaction links to: `lock.held`.
    pub(super) fn tx_delete_lock(&self, id: &str) -> Result<(), String> {
        let now = self.clock.get();
        let mine = self.in_tx.borrow().clone();
        let t = self.txw.borrow();
        let holders: Vec<String> = t
            .list
            .iter()
            .filter(|x| {
                x.open()
                    && x.deadline > now
                    && Some(&x.id) != mine.as_ref()
                    && x.linked.contains(id)
            })
            .map(Tx::holder)
            .collect();
        if holders.is_empty() {
            return Ok(());
        }
        Err(kerr_p(
            "lock.held",
            "an open transaction links to the object",
            json!({ "id": id, "holders": holders, "mode": "delete" }),
        ))
    }

    /// Linking to an object an open transaction deletes: `lock.held`.
    pub(super) fn tx_link_lock(&self, to: &str) -> Result<(), String> {
        let now = self.clock.get();
        let mine = self.in_tx.borrow().clone();
        let t = self.txw.borrow();
        let held = t.list.iter().find(|x| {
            x.open()
                && x.deadline > now
                && Some(&x.id) != mine.as_ref()
                && matches!(x.objs.get(to), Some(None))
        });
        match held {
            Some(tx) => Err(kerr_p(
                "lock.held",
                "an open transaction deletes the object",
                json!({ "id": to, "holder": tx.holder(), "mode": "write" }),
            )),
            None => Ok(()),
        }
    }

    /// Whether `who` may lock object `id`: read and `write` on one of its types, or `create` on a
    /// type that could be attached to it and is not (a marker).
    fn may_lock(&self, who: &str, id: &str) -> bool {
        let st = self.st.borrow();
        let Some(o) = st.objects.get(id) else {
            return false;
        };
        if !self.readable(&st, who, o) {
            return false;
        }
        if o.types
            .iter()
            .any(|t| self.type_art(&st, who, o, "write", t))
        {
            return true;
        }
        let cat = self.cat.borrow();
        cat.types.iter().any(|t| {
            !o.carries(&t.name)
                && !t.requires.is_empty()
                && t.requires.iter().any(|r| o.carries(r))
                && self.type_art(&st, who, o, "create", &t.name)
        })
    }

    /// A drone's lock by the named filter (`POST /v1/locks` with `filter`): every object of
    /// [`World::lockable`] that `who` may lock and nobody else holds. Answers the lock's id and
    /// its objects.
    pub fn lock(&self, who: &str, filter: &str) -> (String, Vec<String>) {
        let ids = self.lockable(who, filter);
        self.lock_these(who, filter, &ids)
    }

    fn lock_these(&self, who: &str, filter: &str, ids: &[String]) -> (String, Vec<String>) {
        let type_ = self
            .cat
            .borrow()
            .filters
            .iter()
            .find(|(n, _, _)| n == filter)
            .map(|(_, t, _)| t.clone())
            .unwrap_or_else(|| panic!("no filter {filter}"));
        let now = self.clock.get();
        let taken: Vec<String> = ids
            .iter()
            .filter(|id| self.may_lock(who, id))
            .filter(|id| self.foreign_lock(who, id).is_ok())
            .cloned()
            .collect();
        let mut t = self.txw.borrow_mut();
        t.next += 1;
        let lock = format!("lock-{}", t.next);
        t.locks.insert(
            lock.clone(),
            FilterLock {
                by: who.into(),
                type_,
                objects: taken.iter().cloned().collect(),
                counted: BTreeSet::new(),
                expires: now + LOCK_TTL_MS,
            },
        );
        (lock, taken)
    }

    /// The drone releases its lock.
    pub fn unlock(&self, lock: &str) {
        self.txw.borrow_mut().locks.remove(lock);
    }

    /// The drone's report of a failed attempt as a drone makes it: it locks the object by a
    /// filter on the processing type (if it can), reports, and releases the lock. Without such a
    /// lock the report needs `write` on the processing type.
    pub fn fail_locked(
        &self,
        by: &str,
        id: &str,
        type_: &str,
        message: &str,
        final_: bool,
    ) -> Result<Value, String> {
        let filters: Vec<String> = self
            .cat
            .borrow()
            .filters
            .iter()
            .filter(|(_, t, _)| t == type_)
            .map(|(n, _, _)| n.clone())
            .collect();
        for f in filters {
            if self.lockable(by, &f).iter().any(|x| x == id) && self.may_lock(by, id) {
                let (lock, _) = self.lock_these(by, &f, &[id.to_string()]);
                let r = self.fail(by, id, type_, message, final_);
                self.unlock(&lock);
                return r;
            }
        }
        self.fail(by, id, type_, message, final_)
    }

    /// The valid lock of `by` by a filter on `type_` that holds `id`.
    pub(super) fn own_lock(&self, by: &str, id: &str, type_: &str) -> Option<String> {
        let now = self.clock.get();
        self.txw
            .borrow()
            .locks
            .iter()
            .find(|(_, l)| {
                l.by == by && l.type_ == type_ && l.expires > now && l.objects.contains(id)
            })
            .map(|(k, _)| k.clone())
    }

    /// A valid write lock of another on `id`: `lock.held`.
    pub(super) fn foreign_lock(&self, by: &str, id: &str) -> Result<(), String> {
        let now = self.clock.get();
        let t = self.txw.borrow();
        if let Some((k, _)) = t
            .locks
            .iter()
            .find(|(_, l)| l.by != by && l.expires > now && l.objects.contains(id))
        {
            return Err(kerr_p(
                "lock.held",
                "another holds a lock on the object",
                json!({ "id": id, "holder": k, "mode": "write" }),
            ));
        }
        if let Some(tx) = t
            .list
            .iter()
            .find(|x| x.holds() && x.deadline > now && x.owner != by && x.written.contains(id))
        {
            return Err(kerr_p(
                "lock.held",
                "an open transaction holds the object",
                json!({ "id": id, "holder": tx.holder(), "mode": "write" }),
            ));
        }
        Ok(())
    }

    pub(super) fn lock_counted(&self, lock: &str, id: &str) -> bool {
        self.txw
            .borrow()
            .locks
            .get(lock)
            .is_some_and(|l| l.counted.contains(id))
    }

    pub(super) fn note_counted(&self, lock: &str, id: &str) {
        if let Some(l) = self.txw.borrow_mut().locks.get_mut(lock) {
            l.counted.insert(id.to_string());
        }
    }

    // ----- what outlives a failed operation -----

    /// Writes what changed against `before` into every base the running operation and its
    /// orders would go back to: it stays when they fail.
    fn durable(&self, before: &State) {
        let st = self.st.borrow();
        let ids: BTreeSet<&String> = st.objects.keys().chain(before.objects.keys()).collect();
        let objects: Vec<(String, Option<Obj>)> = ids
            .into_iter()
            .filter(|id| st.objects.get(*id) != before.objects.get(*id))
            .map(|id| (id.clone(), st.objects.get(id).cloned()))
            .collect();
        let keys: BTreeSet<&(String, String)> =
            st.attempts.keys().chain(before.attempts.keys()).collect();
        let attempts: Vec<(Attempt, Option<(u32, u64)>)> = keys
            .into_iter()
            .filter(|k| st.attempts.get(*k) != before.attempts.get(*k))
            .map(|k| (k.clone(), st.attempts.get(k).copied()))
            .collect();
        for b in self.bases.borrow_mut().iter_mut() {
            for (id, o) in &objects {
                match o {
                    Some(o) => {
                        b.objects.insert(id.clone(), o.clone());
                    }
                    None => {
                        b.objects.remove(id);
                    }
                }
            }
            for (k, a) in &attempts {
                match a {
                    Some(a) => {
                        b.attempts.insert(k.clone(), *a);
                    }
                    None => {
                        b.attempts.remove(k);
                    }
                }
            }
            b.next = b.next.max(st.next);
        }
    }

    /// A call that would use an object the open order wrote.
    fn written_in_order<'a>(
        &self,
        ids: impl IntoIterator<Item = &'a String>,
        error_id: &str,
    ) -> Result<(), String> {
        // outside an operation there is no open order
        if self.depth.get() == 0 {
            return Ok(());
        }
        let ch = self.changes.borrow();
        for id in ids {
            if ch.contains_key(id) {
                return Err(kerr_p(
                    error_id,
                    "the open order wrote the object",
                    json!({ "id": id }),
                ));
            }
        }
        Ok(())
    }

    // ----- transactions -----

    /// The index of `who`'s transaction `id`, open and within its deadline.
    fn usable(&self, who: &str, id: &str) -> Result<usize, String> {
        let now = self.clock.get();
        let mut t = self.txw.borrow_mut();
        let i = t
            .list
            .iter()
            .position(|x| x.id == id && x.owner == who)
            .ok_or_else(|| kerr("tx.not_found", "no such transaction"))?;
        let tx = &mut t.list[i];
        if !tx.open() {
            return Err(kerr_p(
                "tx.not_open",
                "the transaction is not open",
                json!({ "state": tx.state }),
            ));
        }
        if tx.deadline <= now {
            let e = kerr("tx.expired", "the deadline of the transaction has passed");
            tx.abort("expired", None, now);
            return Err(e);
        }
        Ok(i)
    }

    /// The valid state with what transaction `i` wrote laid over it.
    fn pending(&self, i: usize, valid: &State) -> State {
        let mut p = valid.clone();
        p.to_freeze = self.txw.borrow().list[i].to_freeze.clone();
        for (id, o) in &self.txw.borrow().list[i].objs {
            match o {
                Some(o) => {
                    p.objects.insert(id.clone(), o.clone());
                }
                None => {
                    p.objects.remove(id);
                }
            }
        }
        p
    }

    fn enter(&self, tx: &str, pending: State, changes: BTreeMap<String, Change>) -> Saved {
        *self.in_tx.borrow_mut() = Some(tx.into());
        Saved {
            st: self.st.replace(pending),
            changes: self.changes.replace(changes),
            commits: self.commits.take(),
            poison: self.poison.take(),
            refs: self.order_refs.take(),
        }
    }

    /// Back to the valid state; answers the pending state and the changes of the request.
    fn leave(&self, s: Saved) -> (State, BTreeMap<String, Change>) {
        *self.in_tx.borrow_mut() = None;
        *self.commits.borrow_mut() = s.commits;
        *self.poison.borrow_mut() = s.poison;
        *self.order_refs.borrow_mut() = s.refs;
        (self.st.replace(s.st), self.changes.replace(s.changes))
    }

    pub(super) fn begin_tx(&self, who: &str, req: &Value) -> Result<Value, String> {
        self.sweep();
        let ttl = match req.get("ttl") {
            None | Some(Value::Null) => TTL_DEFAULT,
            Some(v) => v
                .as_u64()
                .filter(|t| (1..=TTL_MAX).contains(t))
                .ok_or_else(|| {
                    kerr_p(
                        "tx.bad_ttl",
                        "ttl out of range",
                        json!({ "min": 1, "max": TTL_MAX }),
                    )
                })?,
        };
        let now = self.clock.get();
        let answer = {
            let mut t = self.txw.borrow_mut();
            if t.list.iter().filter(|x| x.owner == who && x.open()).count() >= OPEN_MAX {
                return Err(kerr_p(
                    "tx.too_many",
                    "too many open transactions",
                    json!({ "max": OPEN_MAX }),
                ));
            }
            t.next += 1;
            let mut tx = Tx {
                id: format!("00000000-0000-4000-8000-{:012x}", t.next),
                owner: who.into(),
                state: "open".into(),
                deadline: now + ttl * 1000,
                created: now,
                ..Tx::default()
            };
            for (k, v) in req["expect"].as_object().into_iter().flatten() {
                if let Some(v) = v.as_i64() {
                    tx.expect.entry(k.clone()).or_insert(v);
                }
            }
            let a = tx.answer();
            t.list.push(tx);
            a
        };
        self.tx_step();
        Ok(answer)
    }

    /// A request of a transaction: `{"ops", "expectVersions", "transaction"}`.
    pub(super) fn tx_order(&self, who: &str, v: &Value) -> Result<Value, String> {
        let id = v["transaction"]
            .as_str()
            .ok_or_else(|| kerr("tx.bad_id", "not an id"))?
            .to_string();
        let i = self.usable(who, &id)?;
        let ops = v["ops"].as_array().cloned().unwrap_or_default();
        let named: BTreeSet<String> = ops
            .iter()
            .flat_map(|o| {
                ["id", "from", "to"]
                    .iter()
                    .filter_map(|k| o[*k].as_str().map(String::from))
                    .collect::<Vec<_>>()
            })
            .collect();
        self.written_in_order(named.iter(), "tx.written_in_order")?;
        // a ticket the open order made is not committed yet: the request does not find it
        if ops.iter().any(|o| {
            o["ticket"]
                .as_str()
                .is_some_and(|t| self.fresh_tickets.borrow().contains(t))
        }) {
            // the request entered the transaction: the kernel aborts it (`rejected`)
            let e = kerr(
                "ticket.invalid",
                "the ticket is unknown, used, released, expired or from another tenant",
            );
            let now = self.clock.get();
            self.txw.borrow_mut().list[i].abort("rejected", Some(&e), now);
            return Err(e);
        }
        let mut req = v.clone();
        let expect = req
            .as_object_mut()
            .and_then(|m| {
                m.remove("transaction");
                m.remove("expectVersions")
            })
            .unwrap_or(Value::Null);
        let valid = self.st.borrow().clone();
        let pending = self.pending(i, &valid);
        let changes = self.txw.borrow().list[i].changes.clone();
        let saved = self.enter(&id, pending.clone(), changes);
        let r = self.apply(who, &req).and_then(|out| {
            self.run_commits(who)?;
            Ok(out)
        });
        let (after, changes) = self.leave(saved);
        let now = self.clock.get();
        let mut t = self.txw.borrow_mut();
        let tx = &mut t.list[i];
        match r {
            Ok(out) => {
                let ids: BTreeSet<&String> =
                    pending.objects.keys().chain(after.objects.keys()).collect();
                for oid in ids {
                    let (b, a) = (pending.objects.get(oid), after.objects.get(oid));
                    if b == a {
                        continue;
                    }
                    tx.objs.insert(oid.clone(), a.cloned());
                    if valid.objects.contains_key(oid) {
                        tx.written.insert(oid.clone());
                    }
                    if let Some(a) = a {
                        let had = |x: &String| {
                            b.is_some_and(|b| {
                                b.refs.values().flatten().any(|y| y == x)
                                    || b.whole.as_ref() == Some(x)
                            })
                        };
                        for target in a.refs.values().flatten().chain(a.whole.iter()) {
                            if !had(target) {
                                tx.linked.insert(target.clone());
                            }
                        }
                    }
                }
                tx.changes = changes;
                tx.to_freeze.extend(after.to_freeze.iter().cloned());
                tx.held.extend(
                    ops.iter()
                        .filter_map(|o| o["ticket"].as_str().map(String::from)),
                );
                if let Some(ev) = expect.as_object() {
                    for (k, v) in ev {
                        if let Some(v) = v.as_i64() {
                            tx.expect.entry(k.clone()).or_insert(v);
                        }
                    }
                }
                drop(t);
                self.st.borrow_mut().next = after.next;
                self.tx_step();
                Ok(out)
            }
            Err(e) => {
                if !TEMPORARY.contains(&error_id(&e).as_str()) {
                    tx.abort("rejected", Some(&e), now);
                }
                Err(e)
            }
        }
    }

    pub(super) fn end_tx(&self, who: &str, id: &str, req: &Value) -> Result<Value, String> {
        if self.in_tx.borrow().is_some() {
            return Err(kerr_p(
                "tx.nested_end",
                "code inside the end of a transaction ends a transaction",
                json!({ "transaction": id }),
            ));
        }
        let i = self.usable(who, id)?;
        let (objs, linked, mut expect, changes) = {
            let t = self.txw.borrow();
            let tx = &t.list[i];
            (
                tx.objs.keys().cloned().collect::<Vec<_>>(),
                tx.linked.clone(),
                tx.expect.clone(),
                tx.changes.clone(),
            )
        };
        self.written_in_order(objs.iter(), "tx.written_in_order")?;
        for (k, v) in req["expect"].as_object().into_iter().flatten() {
            if let Some(v) = v.as_i64() {
                expect.entry(k.clone()).or_insert(v);
            }
        }
        let dry = req["dry_run"].as_bool().unwrap_or(false);
        if self.txw.borrow().end_expired > 0 {
            self.txw.borrow_mut().end_expired -= 1;
            let now = self.clock.get();
            self.txw.borrow_mut().list[i].abort("expired", None, now);
            return Err(kerr(
                "tx.expired",
                "the deadline of the transaction has passed",
            ));
        }
        if std::mem::take(&mut self.txw.borrow_mut().end_held) {
            let e = kerr(
                "lock.held",
                "an object of the transaction is locked by another order",
            );
            let now = self.clock.get();
            self.txw.borrow_mut().list[i].abort("aborted", Some(&e), now);
            return Err(e);
        }
        if self.txw.borrow().end_retries > 0 {
            self.txw.borrow_mut().end_retries -= 1;
            return Err(kerr(
                "order.retry",
                "the end ran into a lock; end the transaction again",
            ));
        }
        let valid = self.st.borrow().clone();
        let pending = self.pending(i, &valid);
        let saved = self.enter(id, pending.clone(), changes);
        let r = (|| {
            for (oid, ver) in &expect {
                let have = valid.objects.get(oid).map(|o| o.version);
                if have != Some(*ver) {
                    return Err(kerr_p(
                        "version.changed",
                        "the object has another version",
                        json!({ "id": oid, "expected": ver, "actual": have }),
                    ));
                }
            }
            for target in &linked {
                if !pending.objects.contains_key(target) {
                    return Err(kerr_p(
                        "reference.target_deleted",
                        "a link target is gone",
                        json!({ "id": target }),
                    ));
                }
            }
            self.run_transaction_hooks()
        })();
        self.leave(saved);
        let now = self.clock.get();
        if dry {
            return r.map(|_| self.txw.borrow().list[i].answer());
        }
        if let Err(e) = r {
            self.txw.borrow_mut().list[i].abort("rejected", Some(&e), now);
            return Err(e);
        }
        let late = self.txw.borrow_mut().end_late.take();
        let timeout = || kerr("module.timeout", "the operation ran out of time");
        match late.as_deref() {
            Some("open") => {}
            Some("aborted") => {
                self.txw.borrow_mut().list[i].abort("rejected", Some(&timeout()), now);
            }
            Some("ending") => self.txw.borrow_mut().list[i].state = "ending".into(),
            _ => self.commit(i, now),
        }
        if late.is_some() {
            *self.poison.borrow_mut() = Some(timeout());
            return Err(timeout());
        }
        self.tx_step();
        Ok(self.txw.borrow().list[i].answer())
    }

    fn commit(&self, i: usize, now: u64) {
        let before = self.st.borrow().clone();
        let objs = self.txw.borrow().list[i].objs.clone();
        {
            let mut st = self.st.borrow_mut();
            for (id, o) in objs {
                match o {
                    Some(o) => {
                        st.objects.insert(id, o);
                    }
                    None => {
                        st.objects.remove(&id);
                        st.attempts.retain(|(x, _), _| *x != id);
                    }
                }
            }
        }
        // the commit uses the tickets it held up
        let held = self.txw.borrow().list[i].held.clone();
        self.st
            .borrow_mut()
            .tickets
            .retain(|k, _| !held.contains(k));
        // what its requests froze is frozen with its end
        let marked = self.txw.borrow().list[i].to_freeze.clone();
        self.st.borrow_mut().to_freeze.extend(marked);
        self.freeze_marked();
        self.durable(&before);
        let mut t = self.txw.borrow_mut();
        t.seq += 1;
        let seq = t.seq;
        let tx = &mut t.list[i];
        tx.state = "committed".into();
        tx.ended = Some(now);
        tx.txn = Some(seq);
        tx.seq = Some(seq);
    }

    pub(super) fn rollback_tx(&self, who: &str, id: &str) -> Result<Value, String> {
        let i = self.usable(who, id)?;
        let objs: Vec<String> = self.txw.borrow().list[i].objs.keys().cloned().collect();
        self.written_in_order(objs.iter(), "tx.written_in_order")?;
        let now = self.clock.get();
        let answer = {
            let mut t = self.txw.borrow_mut();
            let tx = &mut t.list[i];
            tx.state = "rolledBack".into();
            tx.ended = Some(now);
            tx.answer()
        };
        self.tx_step();
        Ok(answer)
    }

    pub(super) fn list_tx(&self, who: &str, req: &Value) -> Result<Value, String> {
        self.sweep();
        let state = req["state"].as_str();
        let t = self.txw.borrow();
        let items: Vec<Value> = t
            .list
            .iter()
            .rev()
            .filter(|x| x.owner == who && state.is_none_or(|s| x.state == s))
            .take(LIST_MAX)
            .map(Tx::answer)
            .collect();
        Ok(json!({ "items": items }))
    }

    /// `fail` of module code: counted at once, beside the open order, and it stays counted when
    /// the operation fails afterwards.
    pub(super) fn module_fail(&self, who: &str, id: &str, req: &Value) -> Result<Value, String> {
        let type_ = req["type"]
            .as_str()
            .ok_or_else(|| kerr("value.required", "fail names the processing type"))?;
        let message = req["message"].as_str().unwrap_or("");
        let final_ = req["final"].as_bool().unwrap_or(false);
        self.written_in_order([id.to_string()].iter(), "failure.written_in_order")?;
        let before = self.st.borrow().clone();
        let changes = self.changes.take();
        let commits = self.commits.take();
        let poison = self.poison.take();
        let prev = self.outer.replace(true);
        let r = self.count_failure(who, id, type_, message, final_);
        self.outer.set(prev);
        *self.changes.borrow_mut() = changes;
        *self.commits.borrow_mut() = commits;
        *self.poison.borrow_mut() = poison;
        match r {
            Ok(v) => {
                self.durable(&before);
                self.tx_step();
                Ok(v)
            }
            Err(e) => {
                *self.st.borrow_mut() = before;
                Err(e)
            }
        }
    }
}
