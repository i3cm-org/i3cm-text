//! The tpl module's code as a WebAssembly component (world `i3cm:module`): dispatches operations by
//! name to `tpl-logic`, with the kernel's connection as host.

wit_bindgen::generate!({ path: "../wit", world: "module" });

use serde_json::Value;
use tpl_logic::{CARRIER_SYSTEM, Live};

struct Tpl;

struct Kernel<'a>(&'a Connection);

fn parse(text: String) -> Result<Value, String> {
    serde_json::from_str(&text).map_err(|e| e.to_string())
}

impl tpl_logic::Host for Kernel<'_> {
    fn me(&self) -> String {
        self.0.me()
    }
    fn get(&self, id: &str) -> Result<Value, String> {
        parse(self.0.get(id)?)
    }
    fn ends(&self, id: &str, end: &str, offset: u32, limit: u32) -> Result<Value, String> {
        parse(self.0.ends(id, end, offset, limit)?)
    }
    fn query(&self, type_: &str, filter: &Value) -> Result<Value, String> {
        parse(self.0.query(type_, &filter.to_string())?)
    }
    fn order(&self, ops: &Value) -> Result<Value, String> {
        parse(self.0.order(&ops.to_string())?)
    }
    fn call(&self, op: &str, params: &Value) -> Result<Value, String> {
        parse(self.0.call(op, &params.to_string())?)
    }
    fn text(&self, id: &str, text_type: &str) -> Result<String, String> {
        self.0.text(id, text_type)
    }
    fn rooms(&self) -> Result<Value, String> {
        parse(self.0.rooms()?)
    }
    fn may(&self, id: &str, art: &str) -> Result<bool, String> {
        // no fallback room: the module asks `create@…` on rooms, and on documents only for the
        // marker types, which need a host (`@requires`) and so never a room
        self.0.may(id, art, None)
    }
    fn room_children(&self, room: &str, limit: u32, cursor: &str) -> Result<Value, String> {
        parse(self.0.room_children(room, limit, cursor)?)
    }
    fn content_ticket(&self, id: &str) -> Result<String, String> {
        self.0.content_ticket(id)
    }
    fn begin_transaction(&self, request: &Value) -> Result<Value, String> {
        parse(self.0.begin_transaction(&request.to_string())?)
    }
    fn end_transaction(&self, id: &str, request: &Value) -> Result<Value, String> {
        parse(self.0.end_transaction(id, &request.to_string())?)
    }
    fn rollback_transaction(&self, id: &str) -> Result<Value, String> {
        parse(self.0.rollback_transaction(id)?)
    }
    fn transactions(&self, request: &Value) -> Result<Value, String> {
        parse(self.0.transactions(&request.to_string())?)
    }
    fn fail(&self, id: &str, request: &Value) -> Result<Value, String> {
        parse(self.0.fail(id, &request.to_string())?)
    }
    fn blockers(&self, ids: &[String]) -> Result<Value, String> {
        parse(self.0.blockers(ids)?)
    }
    fn clock_ms(&self) -> u64 {
        // WASI monotonic clock; the instance lives for one order at most
        static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
        START
            .get_or_init(std::time::Instant::now)
            .elapsed()
            .as_millis() as u64
    }
}

/// The current time as RFC 3339 (WASI wall clock), whole seconds.
fn now() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = (secs / 86_400) as i64;
    let rest = secs % 86_400;
    // civil from days (Howard Hinnant)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rest / 3600,
        rest / 60 % 60,
        rest % 60
    )
}

impl Guest for Tpl {
    fn run(conn: &Connection, op: String, params: String) -> Result<String, String> {
        let params: Value = serde_json::from_str(&params).unwrap_or(Value::Null);
        // an object the running order deleted reads as not found (kernel 0.13.0-beta.2)
        let caller = Live(Kernel(conn));
        // every operation impersonates the carrier; a hook's handles are read-only, except those
        // of an `after` hook
        let system = conn.impersonate(CARRIER_SYSTEM)?;
        let system = Live(Kernel(&system));
        let p = &params;
        let result = match op.as_str() {
            "request" => tpl_logic::request(&caller, &system, p, &now()),
            "startRun" => tpl_logic::start_run(&caller, &system, p, &now()),
            "stepRun" => tpl_logic::step_run(&caller, &system, p, &now()),
            "failRun" => tpl_logic::fail_run(&caller, &system, p),
            "retryRun" => tpl_logic::retry_run(&caller, &system, p),
            "cancelRun" => tpl_logic::cancel_run(&caller, &system, p),
            "renderInput" => tpl_logic::render_input(&caller, &system, p),
            "store" => tpl_logic::store(&caller, &system, p, &now()),
            "state" => tpl_logic::state(&caller, &system, p),
            "runState" => tpl_logic::run_state(&caller, &system, p),
            "retry" => tpl_logic::retry(&caller, &system, p),
            "discard" => tpl_logic::discard(&caller, &system, p),
            "draft" => tpl_logic::draft(&caller, &system, p),
            "check" => tpl_logic::check(&caller, &system, p),
            "publish" => tpl_logic::publish(&caller, &system, p),
            "discardDraft" => tpl_logic::discard_draft(&caller, &system, p),
            "retire" => tpl_logic::retire(&caller, &system, p, &now()),
            "revive" => tpl_logic::revive(&caller, &system, p),
            "proof" => tpl_logic::proof(&caller, &system, p, &now()),
            "cloneAsNew" => tpl_logic::clone_as_new(&caller, &system, p),
            "upgradeStock" => tpl_logic::upgrade_stock(&caller, &system, p, &now()),
            "failRejected" => tpl_logic::fail_rejected(&caller, &system, p, &now()),
            // hooks
            "guardMarker" => tpl_logic::guard_marker(p),
            "guardRendering" => tpl_logic::guard_rendering(&caller, &system, p),
            "guardRunWrite" => tpl_logic::guard_run_write(&caller, &system, p),
            "guardRenderingFields" => tpl_logic::guard_rendering_fields(&caller, &system, p),
            "guardRunDelete" => tpl_logic::guard_run_delete(&caller, &system, p),
            "guardEditionDelete" => tpl_logic::guard_edition_delete(&caller, &system, p),
            "guardTemplateDelete" => tpl_logic::guard_template_delete(&caller, &system, p),
            "guardRunCancel" => tpl_logic::guard_run_cancel(&caller, &system, p),
            "guardAsset" => tpl_logic::guard_asset(&caller, &system, p),
            "checkRendering" => tpl_logic::check_rendering(&system, p),
            "checkEdition" => tpl_logic::check_edition(&system, p),
            "checkTemplate" => tpl_logic::check_template(&system, p),
            "checkRun" => tpl_logic::check_run(&system, p),
            "checkAsset" => tpl_logic::check_asset(&system, p),
            "onFailure" => tpl_logic::on_failure(&system, p),
            "onResolve" => tpl_logic::on_resolve(&caller, &system, p, &now()),
            other => Err(tpl_logic::error(
                "tpl.unknown_operation",
                "no such operation",
                serde_json::json!({ "op": other, "hint": "see the module's description for its operations" }),
            )),
        }?;
        Ok(result.to_string())
    }
}

export!(Tpl);
