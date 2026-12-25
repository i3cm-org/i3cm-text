//! The fields of 0.4 that stay declared for the stock: only `upgradeStock` and the old path of
//! `renderInput` read them, and only through this file. Their names are private here, so no other
//! code can reach them past these functions:
//!
//! * at `tpl:Template`: `status`, the technique, `dataRule`, `titlePattern` (and the content and
//!   texts of the template, read through the view as any content);
//! * at `tpl:Asset`: the end `template`;
//! * at `tpl:Rendering`: `state`, `attempts`, `errorId`, `templateHash` and the text
//!   `renderingError`;
//! * at `tpl:Generated`: `template` and `templateHash` (these stay declared for good: frozen
//!   documents of 0.4 carry them);
//! * at `tpl:Run`: `filter`, `cursor` and the end `renderedDocuments`.

use serde_json::{Map, Value, json};
use sha2::Digest;

use crate::view::{attr, attr_i64, part, refs};
use crate::{GENERATED, Host, RENDERING, RUN, TEMPLATE};

/// The status of a template of 0.4.
const STATUS: &str = "status";
/// The failure state of a rendering of 0.4.
const STATE: &str = "state";
const ATTEMPTS: &str = "attempts";
const ERROR_ID: &str = "errorId";
const TEMPLATE_HASH: &str = "templateHash";
/// The error text of a rendering of 0.4.
pub(crate) const TEXT_ERROR: &str = "tpl:renderingError";
const CURSOR: &str = "cursor";
/// The end of a run of 0.4 that holds its documents.
pub(crate) const END_RUN_DOCUMENTS: &str = "renderedDocuments";
/// The reference of a run of 0.4 that holds its documents.
pub(crate) const LINK_RUN_DOCUMENTS: &str = "tpl:Run.renderedDocuments";
/// The end at a document that names the runs of 0.4 holding it.
pub(crate) const END_RUN_OF_DOCUMENT: &str = "templateRun";
/// The reference of an asset of 0.4 to its template.
pub(crate) const LINK_ASSET_TEMPLATE: &str = "tpl:Asset.template";
/// The technique of a template of 0.4, copied to its edition 1.
pub(crate) const TECHNIQUE: [&str; 8] = [
    "engine",
    "output",
    "pdfRoute",
    "pdfStandard",
    "eInvoice",
    "locale",
    "dataRule",
    "titlePattern",
];

/// The status of a template of 0.4 (`draft`, `active`, `retired`); none for a series of 0.5.
pub(crate) fn template_status(view: &Value) -> Option<&str> {
    attr(view, TEMPLATE, STATUS)
}

/// The technique of a template of 0.4, as attributes of its edition 1.
pub(crate) fn template_technique(view: &Value) -> Map<String, Value> {
    let mut out = Map::new();
    if let Some(p) = part(view, TEMPLATE) {
        for k in TECHNIQUE {
            if let Some(v) = p.get(k).filter(|v| !v.is_null()) {
                out.insert(k.into(), v.clone());
            }
        }
    }
    out
}

/// The template hash of a rendering of 0.4 (none on a rendering of 0.5).
pub(crate) fn rendering_hash(view: &Value) -> Option<&str> {
    attr(view, RENDERING, TEMPLATE_HASH)
}

/// The template hash of a document of 0.4 (`tpl:Generated`).
pub(crate) fn generated_hash(view: &Value) -> Option<&str> {
    attr(view, GENERATED, TEMPLATE_HASH)
}

/// The template a document of 0.4 was made from (`tpl:Generated.template`).
pub(crate) fn generated_template(view: &Value) -> Option<String> {
    part(view, GENERATED)?;
    refs(view, "template").into_iter().next()
}

/// Whether a rendering carries any field of 0.4.
pub(crate) fn rendering_has_legacy(view: &Value) -> bool {
    part(view, RENDERING).is_some_and(|p| {
        [STATE, ATTEMPTS, ERROR_ID, TEMPLATE_HASH]
            .iter()
            .any(|k| p.get(*k).is_some_and(|v| !v.is_null()))
    })
}

/// The failure state of a rendering of 0.4.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    /// Attempts of the drones so far.
    pub attempts: i64,
    /// The error id of the last failure, if one is recorded.
    pub error_id: Option<String>,
    /// Failed for good: no drone took it any more.
    pub final_: bool,
}

/// The failure state of a rendering of 0.4: `None` for one waiting without a failed attempt.
pub(crate) fn failure(view: &Value) -> Option<Failure> {
    part(view, RENDERING)?;
    let final_ = attr(view, RENDERING, STATE) == Some("failed");
    let attempts = attr_i64(view, RENDERING, ATTEMPTS).unwrap_or(0);
    let error_id = attr(view, RENDERING, ERROR_ID).map(String::from);
    if !final_ && attempts == 0 && error_id.is_none() {
        return None;
    }
    Some(Failure {
        attempts,
        error_id,
        final_,
    })
}

/// Whether a rendering of 0.4 failed for good.
pub(crate) fn failed_for_good(view: &Value) -> bool {
    failure(view).is_some_and(|f| f.final_)
}

/// The failure state of 0.4 for a rendering made from a job of 0.2 (`upgradeStock`, step `jobs`),
/// with its template hash: the step `documents` brings it to 0.5 afterwards.
pub(crate) fn job_rendering_values(failure: Option<&Failure>, template_hash: &str) -> Value {
    let mut v = Map::new();
    match failure {
        None => {
            v.insert(STATE.into(), json!("open"));
            v.insert(ATTEMPTS.into(), json!(0));
        }
        Some(f) => {
            v.insert(
                STATE.into(),
                json!(if f.final_ { "failed" } else { "open" }),
            );
            v.insert(ATTEMPTS.into(), json!(f.attempts));
            if let Some(e) = &f.error_id {
                v.insert(ERROR_ID.into(), json!(e));
            }
        }
    }
    v.insert(TEMPLATE_HASH.into(), json!(template_hash));
    Value::Object(v)
}

/// Writes the error text of 0.4 (on a rendering made from a failed job of 0.2).
pub(crate) fn error_text_op(id: &str, text: &str) -> Value {
    json!({ "op": "text", "id": id, "textType": TEXT_ERROR, "content": text })
}

/// The error text of a rendering of 0.4, if the reader sees it.
pub(crate) fn error_text(host: &dyn Host, view: &Value, id: &str) -> Option<String> {
    crate::view::has_text(view, TEXT_ERROR)
        .then(|| host.text(id, TEXT_ERROR).ok())
        .flatten()
}

/// The values that end every field of 0.4 at a rendering (written by the step `documents`).
/// The field of 0.4 of a template cleared: the series counts as brought over by its editions.
pub(crate) fn clear_template_status() -> Value {
    json!({ STATUS: null })
}

pub(crate) fn clear_rendering_values() -> Value {
    json!({ STATE: null, ATTEMPTS: null, ERROR_ID: null, TEMPLATE_HASH: null })
}

/// Ends the error text of 0.4, if the rendering holds it.
pub(crate) fn end_error_text(view: &Value, id: &str) -> Option<Value> {
    crate::parts::end_text(view, id, TEXT_ERROR)
}

/// The texts of `tpl:Rendering` of 0.4 that end with the part.
pub(crate) fn rendering_texts() -> [&'static str; 1] {
    [TEXT_ERROR]
}

/// The cursor of a run of 0.4 (where its next page would have started).
pub(crate) fn run_cursor(view: &Value) -> Option<&str> {
    attr(view, RUN, CURSOR).filter(|c| !c.is_empty())
}

/// Ends the cursor of a run of 0.4.
pub(crate) fn clear_run_cursor() -> Value {
    json!({ CURSOR: null })
}

/// The template hash of 0.4: sha256 over the file, the rendering attributes and the assets of a
/// template of 0.4 (see MODULE.md). `upgradeStock` keeps it as `legacyHash` of edition 1, so the
/// documents of 0.4 find the edition they were asked from.
pub(crate) fn template_hash(host: &dyn Host, template: &Value) -> Result<String, String> {
    template_hash_04(host, template)
}

fn template_hash_04(host: &dyn Host, template: &Value) -> Result<String, String> {
    let text = |v: Option<&Value>| match v {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Null) | None => String::new(),
        Some(other) => other.to_string(),
    };
    let attrs = part(template, TEMPLATE);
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
    let hash = sha2::Sha256::digest(lines.join("\n").as_bytes());
    Ok(format!(
        "sha256:{}",
        hash.iter().map(|b| format!("{b:02x}")).collect::<String>()
    ))
}
