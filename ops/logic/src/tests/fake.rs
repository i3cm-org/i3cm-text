use std::cell::RefCell;
use std::collections::HashMap;

use serde_json::{Value, json};

use crate::Host;

/// A host in one identity: serves the views and texts it can read, answers `may` from a list,
/// records orders and calls.
#[derive(Default)]
pub struct Fake {
    pub me: String,
    pub views: HashMap<String, Value>,
    pub texts: HashMap<(String, String), String>,
    pub query_items: Vec<Value>,
    pub created: Value,
    pub orders: RefCell<Vec<Value>>,
    pub calls: RefCell<Vec<(String, Value)>>,
    pub call_result: Value,
    /// When set, every `call` fails with this error.
    pub call_error: Option<String>,
    pub rooms: Value,
    /// `id art` pairs `may` answers true for.
    pub may: Vec<String>,
}

impl Fake {
    pub fn me(mut self, me: &str) -> Self {
        self.me = me.into();
        self
    }
    pub fn with(mut self, id: &str, view: Value) -> Self {
        self.views.insert(id.into(), view);
        self
    }
    pub fn text(mut self, id: &str, t: &str, s: &str) -> Self {
        self.texts.insert((id.into(), t.into()), s.into());
        self
    }
    pub fn may(mut self, id: &str, art: &str) -> Self {
        self.may.push(format!("{id} {art}"));
        self
    }
    /// The module's three rooms.
    pub fn rooms3(mut self) -> Self {
        self.rooms = json!({ "tpl": "R_TPL", "tpl/active": "R_ACT", "tpl/requests": "R_REQS" });
        self
    }
    pub fn creating(mut self, created: Value) -> Self {
        self.created = created;
        self
    }
    pub fn ops(&self) -> Vec<Value> {
        self.orders
            .borrow()
            .iter()
            .flat_map(|o| {
                o.get("ops")
                    .unwrap_or(o)
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
            })
            .collect()
    }
}

impl Host for Fake {
    fn me(&self) -> String {
        self.me.clone()
    }
    fn get(&self, id: &str) -> Result<Value, String> {
        self.views
            .get(id)
            .cloned()
            .ok_or_else(|| format!("object.not_found {id}"))
    }
    fn query(&self, type_: &str, filter: &Value) -> Result<Value, String> {
        // the caller's request room exists already
        if type_ == "base:Room" && filter.get("equals").is_some() {
            return Ok(json!([{ "id": "R_REQ" }]));
        }
        let limit = filter.get("limit").and_then(Value::as_u64).unwrap_or(100) as usize;
        let page: Vec<Value> = self.query_items.iter().take(limit).cloned().collect();
        let next = if page.len() < self.query_items.len() {
            page.last().map(|v| v["id"].clone())
        } else {
            None
        };
        Ok(json!({ "items": page, "next": next }))
    }
    fn order(&self, ops: &Value) -> Result<Value, String> {
        self.orders.borrow_mut().push(ops.clone());
        let mut out = if self.created.is_null() {
            json!({})
        } else {
            self.created.clone()
        };
        // local names `tpl-<hash>-<name>`: answered as the `created` entry `<name>`
        for o in ops
            .get("ops")
            .unwrap_or(ops)
            .as_array()
            .into_iter()
            .flatten()
        {
            if let Some(r) = o["ref"].as_str().filter(|r| r.starts_with("tpl-"))
                && let Some(d) = r.rsplit('-').next().and_then(|n| self.created.get(n))
            {
                out[r] = d.clone();
            }
        }
        Ok(out)
    }
    fn call(&self, op: &str, params: &Value) -> Result<Value, String> {
        self.calls.borrow_mut().push((op.into(), params.clone()));
        match &self.call_error {
            Some(e) => Err(e.clone()),
            None => Ok(self.call_result.clone()),
        }
    }
    fn text(&self, id: &str, t: &str) -> Result<String, String> {
        self.texts
            .get(&(id.into(), t.into()))
            .cloned()
            .ok_or_else(|| format!("text.not_found {id}"))
    }
    fn rooms(&self) -> Result<Value, String> {
        Ok(if self.rooms.is_null() {
            json!({})
        } else {
            self.rooms.clone()
        })
    }
    fn may(&self, id: &str, art: &str) -> Result<bool, String> {
        Ok(self.may.iter().any(|a| *a == format!("{id} {art}")))
    }
}

pub fn template(status: &str, rule: Option<&str>) -> Value {
    let mut a = json!({ "name": "Rechnung", "kind": "invoice", "engine": "typst", "output": "pdf", "status": status,
        "titlePattern": "Rechnung {number}", "locale": "de-DE", "pdfStandard": "a-3b" });
    if let Some(r) = rule {
        a["dataRule"] = json!(r);
    }
    json!({ "id": "T", "room": "R_TPL", "rooms": ["R_TPL"], "parts": [{ "type": "tpl:Template", "attributes": a }],
        "content": { "mediaType": "text/x-typst", "filename": "invoice.typ" },
        "references": { "assets": ["A2", "A1"] }, "_version": 7 })
}

pub fn invoice() -> Value {
    json!({ "id": "I", "room": "R_SALES", "rooms": ["R_SALES"], "parts": [
        { "type": "sales:Invoice", "attributes": { "number": "R-1", "total": 1447.04 } },
        { "type": "base:Thing", "attributes": { "number": "ignored", "note": "x" } } ],
        "references": { "customer": ["C"], "items": ["L1", "L2", "L3"] } })
}

/// A document `J` waiting for its rendering, as the module's carrier reads it.
pub fn rendering(state: &str, attempts: i64) -> Value {
    json!({ "id": "J", "room": "R_SALES", "rooms": ["R_SALES"],
        "types": [{ "type": "dms:Document" }, { "type": "tpl:Rendering" }],
        "parts": [
            { "type": "dms:Document", "attributes": { "title": "Rechnung R-1", "documentDate": "2026-11-29" } },
            { "type": "tpl:Rendering", "attributes": { "state": state, "worker": "templates", "attempts": attempts,
                "requestedAt": "2026-11-29T10:00:00Z", "templateHash": "set by with_hash", "dataHash": "sha256:ab" } } ],
        "references": { "template": ["T"], "requestedBy": ["U"], "concerns": ["I"] },
        "texts": ["tpl:renderingData"], "content": null, "_version": 12 })
}

/// Sets the rendering's `templateHash` to that of the template `T` as this host reads it.
pub fn with_hash(mut f: Fake) -> Fake {
    let t = f.views.get("T").cloned().expect("template T");
    let h = crate::data::template_hash(&f, &t).expect("hash");
    if let Some(j) = f.views.get_mut("J") {
        j["parts"][1]["attributes"]["templateHash"] = serde_json::json!(h);
    }
    f
}
