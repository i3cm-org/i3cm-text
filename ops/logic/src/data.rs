//! The data rule of a template: how the data of a document are read. JSON in `dataRule`:
//!
//! * absent or `{}`: the object's readable attributes, all parts merged, plus `id`;
//! * `{"follow": {"customer": "customer", "items": "items[]"}}`: as above, and for each key the
//!   objects at a reference end, read the same way; `end[]` gives a list, a plain end the first
//!   object (or null);
//! * `{"op": "ns:op", "params": {...}}`: an operation of another module computes the data (for
//!   invoices, where amounts must match the e-invoice); `"$id"` in the parameters stands for the
//!   object, `"$ids"` for all objects of the job.
//!
//! Everything is read with the rights of the person asking: what they cannot read is not in the
//! data. Several objects without an operation give `{"items": [...]}`.

use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use crate::view::{merged, refs, truncated};
use crate::{Host, MAX_DATA_BYTES, error};

#[derive(Debug, Clone, PartialEq)]
pub enum Rule {
    Object { follow: Vec<(String, String, bool)> },
    Op { op: String, params: Value },
}

fn bad_rule(detail: &str) -> String {
    error(
        "tpl.bad_data_rule",
        "the template's data rule is not valid",
        json!({ "detail": detail, "hint": "fix dataRule of the template: {}, {\"follow\": {...}} or {\"op\": \"ns:op\"}" }),
    )
}

pub fn parse_rule(text: Option<&str>) -> Result<Rule, String> {
    let Some(text) = text.map(str::trim).filter(|t| !t.is_empty()) else {
        return Ok(Rule::Object { follow: vec![] });
    };
    let v: Value = serde_json::from_str(text).map_err(|e| bad_rule(&e.to_string()))?;
    let o = v.as_object().ok_or_else(|| bad_rule("not a JSON object"))?;
    if let Some(op) = o.get("op") {
        let op = op
            .as_str()
            .filter(|s| s.contains(':'))
            .ok_or_else(|| bad_rule("op must name ns:operation"))?;
        // The operation runs with the rights of whoever asks for a document, chosen by the
        // template's author. Only operations made to deliver document data qualify: by
        // convention their name ends in `Data` (`sales:invoiceData`); the module's own never do.
        let name = op.split_once(':').map_or("", |(_, n)| n);
        if op.starts_with("tpl:") || !name.ends_with("Data") || name.len() <= 4 {
            return Err(bad_rule(
                "op must be a data operation of another module, named ns:…Data",
            ));
        }
        if o.keys().any(|k| k != "op" && k != "params") {
            return Err(bad_rule("with op, only params may be given"));
        }
        let params = o.get("params").cloned().unwrap_or(json!({}));
        if !params.is_object() {
            return Err(bad_rule("params must be an object"));
        }
        return Ok(Rule::Op {
            op: op.to_string(),
            params,
        });
    }
    let mut follow = vec![];
    if let Some(f) = o.get("follow") {
        let f = f
            .as_object()
            .ok_or_else(|| bad_rule("follow must be an object"))?;
        for (key, end) in f {
            let end = end
                .as_str()
                .ok_or_else(|| bad_rule("each follow entry names a reference end"))?;
            let (end, many) = match end.strip_suffix("[]") {
                Some(e) => (e, true),
                None => (end, false),
            };
            if end.is_empty() || key.is_empty() {
                return Err(bad_rule("empty key or end in follow"));
            }
            follow.push((key.clone(), end.to_string(), many));
        }
    }
    if o.keys().any(|k| k != "follow") {
        return Err(bad_rule("unknown key; use follow or op"));
    }
    Ok(Rule::Object { follow })
}

/// An object as data: `id` and its merged attributes.
fn flat(view: &Value) -> Map<String, Value> {
    let mut m = merged(view);
    if let Some(id) = view.get("id") {
        m.insert("id".into(), id.clone());
    }
    m
}

fn object_data(
    host: &dyn Host,
    id: &str,
    follow: &[(String, String, bool)],
) -> Result<Value, String> {
    let view = host.get(id)?;
    let mut m = flat(&view);
    for (key, end, many) in follow {
        if truncated(&view, end) {
            return Err(error(
                "tpl.too_many_objects",
                "a reference end holds more objects than a document takes",
                json!({ "end": end, "max": 100, "hint": "use an operation as data rule for long lists" }),
            ));
        }
        let ids = refs(&view, end);
        let mut items = vec![];
        for rid in &ids {
            // what the caller cannot read is left out, as in every listing
            if let Ok(v) = host.get(rid) {
                items.push(Value::Object(flat(&v)));
            }
        }
        let value = if *many {
            Value::Array(items)
        } else {
            items.into_iter().next().unwrap_or(Value::Null)
        };
        m.insert(key.clone(), value);
    }
    Ok(Value::Object(m))
}

fn substitute(v: &Value, ids: &[String]) -> Value {
    match v {
        Value::String(s) if s == "$id" => ids.first().map_or(Value::Null, |i| json!(i)),
        Value::String(s) if s == "$ids" => json!(ids),
        Value::Array(a) => Value::Array(a.iter().map(|x| substitute(x, ids)).collect()),
        Value::Object(o) => Value::Object(
            o.iter()
                .map(|(k, x)| (k.clone(), substitute(x, ids)))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// The data of a job about `ids`, read in the caller's identity.
pub fn read(host: &dyn Host, rule: &Rule, ids: &[String]) -> Result<Value, String> {
    let data = match rule {
        Rule::Op { op, params } => host.call(op, &substitute(params, ids))?,
        Rule::Object { follow } => match ids {
            [] => json!({}),
            [one] => object_data(host, one, follow)?,
            many => {
                let items = many
                    .iter()
                    .map(|id| object_data(host, id, follow))
                    .collect::<Result<Vec<_>, _>>()?;
                json!({ "items": items })
            }
        },
    };
    if !data.is_object() {
        return Err(error(
            "tpl.bad_data_rule",
            "the data of a document must be a JSON object",
            json!({ "hint": "let the data operation answer a JSON object" }),
        ));
    }
    Ok(data)
}

/// The data as stored with the job (keys sorted, so equal data give equal text) and its hash.
pub fn serialize(data: &Value) -> Result<(String, String), String> {
    let text = data.to_string();
    if text.len() > MAX_DATA_BYTES {
        return Err(error(
            "tpl.data_too_large",
            "the data of the document are too large",
            json!({ "bytes": text.len(), "max": MAX_DATA_BYTES, "hint": "narrow the data rule" }),
        ));
    }
    let hash = Sha256::digest(text.as_bytes());
    let hex: String = hash.iter().map(|b| format!("{b:02x}")).collect();
    Ok((text, format!("sha256:{hex}")))
}

/// Fills `{name}` in a title pattern from top-level fields of the data; unknown names stay empty.
pub fn title(pattern: &str, data: &Value) -> String {
    let mut out = String::new();
    let mut rest = pattern;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('}') {
            Some(end) => {
                let key = after[..end].trim();
                // a field of the data, or a path of at most 3 object keys (`invoice.number`)
                let mut v = Some(data);
                for (i, k) in key.split('.').enumerate() {
                    v = if i < 3 {
                        v.and_then(|v| v.get(k))
                    } else {
                        None
                    };
                }
                match v {
                    Some(Value::String(s)) => out.push_str(s),
                    Some(Value::Number(n)) => out.push_str(&n.to_string()),
                    _ => {}
                }
                rest = &after[end + 1..];
            }
            None => {
                out.push_str(&rest[start..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(200)
        .collect()
}

/// Whether `s` is a calendar date `YYYY-MM-DD`.
pub fn is_date(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() != 10
        || b[4] != b'-'
        || b[7] != b'-'
        || !b
            .iter()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
    {
        return false;
    }
    let (y, m, d): (i32, u32, u32) = (
        s[0..4].parse().unwrap_or(0),
        s[5..7].parse().unwrap_or(0),
        s[8..10].parse().unwrap_or(0),
    );
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let days = match m {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => 0,
    };
    (1..=days).contains(&d)
}

/// The state of a template that decides what a drone renders, as one hash: the sha256 of its
/// file, the attributes `engine`, `output`, `pdfRoute`, `pdfStandard` and `locale`, and the name
/// and sha256 of each asset (sorted by name). Written as lines in this fixed order, so the hash
/// does not depend on how JSON keys are ordered. Other attributes (name, status, title pattern,
/// data rule) do not change the rendering and do not count. The object version cannot serve: it
/// also moves when a job is linked to the template.
pub fn template_hash(host: &dyn Host, template: &Value) -> Result<String, String> {
    let text = |v: Option<&Value>| match v {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Null) | None => String::new(),
        Some(other) => other.to_string(),
    };
    let attrs = crate::view::part(template, crate::TEMPLATE);
    let mut lines = vec![
        "tpl-template-v1".to_string(),
        format!("file {}", text(template.pointer("/content/sha256"))),
    ];
    // Values as they take effect: an unset attribute and its default are the same state.
    for (key, default) in [
        ("engine", "typst"),
        ("output", "pdf"),
        ("pdfRoute", "office"),
        ("pdfStandard", ""),
        ("locale", "de-DE"),
    ] {
        let v = text(attrs.and_then(|a| a.get(key)));
        lines.push(format!(
            "{key} {}",
            if v.is_empty() { default.to_string() } else { v }
        ));
    }
    // added only when set, so that the hash of templates without it stays as it was
    let e_invoice = text(attrs.and_then(|a| a.get("eInvoice")));
    if !e_invoice.trim().is_empty() {
        lines.push(format!("eInvoice {}", e_invoice.trim()));
    }
    let mut assets: Vec<(String, String)> = vec![];
    for aid in refs(template, "assets") {
        let a = host.get(&aid)?;
        let name = crate::view::attr(&a, crate::ASSET, "name")
            .unwrap_or("")
            .to_string();
        assets.push((name, text(a.pointer("/content/sha256"))));
    }
    assets.sort();
    for (name, sum) in assets {
        lines.push(format!("asset {name:?} {sum}"));
    }
    let hash = Sha256::digest(lines.join("\n").as_bytes());
    Ok(format!(
        "sha256:{}",
        hash.iter().map(|b| format!("{b:02x}")).collect::<String>()
    ))
}
