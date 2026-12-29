//! Reading a series and its editions.
//!
//! A series (`tpl:Template`) is usable when it is brought over from 0.4 (or made in this version),
//! not retired, and names an edition in force (`current`). The edition is always read by its id,
//! never by a path through a frozen object, so the answer stays the same whatever the kernel does
//! with versions of frozen objects. Data rule, title pattern, data operation and the type check
//! read from the edition; `forType` and the name from the series.

use serde_json::{Value, json};

use crate::data::{self, Rule};
use crate::legacy;
use crate::view::{attr, carries, part, refs, truncated};
use crate::{ASSET, EDITION, Host, RETIRED, TEMPLATE, error};

/// A series checked for use, with its edition in force.
pub(crate) struct Usable {
    /// The series.
    pub id: String,
    /// The edition in force.
    pub edition: String,
    pub worker: &'static str,
    pub for_type: Option<String>,
    pub rule: Rule,
    pub title_pattern: String,
    pub name: String,
}

fn not_found(id: &str) -> String {
    error(
        "tpl.not_found",
        "no such template",
        json!({ "template": id, "hint": "give the id of a template you may read" }),
    )
}

/// Whether the series is brought over: a template of 0.4 (with `status`) has an edition once
/// `upgradeStock` has made edition 1.
pub(crate) fn converted(view: &Value) -> bool {
    legacy::template_status(view).is_none() || !refs(view, "editions").is_empty()
}

pub(crate) fn not_converted(id: &str) -> String {
    error(
        "tpl.not_converted",
        "the template is from an earlier version and not brought over yet",
        json!({ "template": id, "hint": "a module administrator runs tpl:upgradeStock until it answers without more" }),
    )
}

pub(crate) fn series_retired(id: &str) -> String {
    error(
        "tpl.series_retired",
        "the template is retired",
        json!({ "template": id, "hint": "an author revives it (tpl:revive), or choose another template" }),
    )
}

pub(crate) fn no_current(id: &str) -> String {
    error(
        "tpl.no_current",
        "the template has no edition in force",
        json!({ "template": id, "hint": "an author publishes a draft (tpl:publish)" }),
    )
}

/// The edition in force of a series view, if any.
pub(crate) fn current(view: &Value) -> Option<String> {
    refs(view, "current").into_iter().next()
}

/// The series the caller asks for, checked for use, with its edition in force.
pub(crate) fn usable(caller: &dyn Host, system: &dyn Host, id: &str) -> Result<Usable, String> {
    if !caller.may(id, "read").unwrap_or(false) {
        return Err(not_found(id));
    }
    let view = system.get(id).map_err(|_| not_found(id))?;
    if part(&view, TEMPLATE).is_none() {
        return Err(not_found(id));
    }
    if !converted(&view) {
        return Err(not_converted(id));
    }
    if carries(&view, RETIRED) {
        return Err(series_retired(id));
    }
    let Some(edition_id) = current(&view) else {
        return Err(no_current(id));
    };
    // the edition by its id, never through a frozen object
    let edition = system.get(&edition_id).map_err(|_| no_current(id))?;
    if !caller.may(&edition_id, "read").unwrap_or(false) {
        return Err(not_found(id));
    }
    let rule = data::parse_rule(attr(&edition, EDITION, "dataRule"))?;
    // A data operation runs with the rights of whoever asks for a document; the author chooses it.
    // Only operations the tenant's administrators listed are allowed.
    if let Rule::Op { op, .. } = &rule
        && !crate::request::allowed_operations(system)?
            .iter()
            .any(|a| a == op)
    {
        return Err(error(
            "tpl.operation_not_allowed",
            "the data operation of the template is not allowed in this tenant",
            json!({ "op": op, "hint": "an administrator adds it to dataOperations of the tpl settings" }),
        ));
    }
    let name = attr(&view, TEMPLATE, "name")
        .unwrap_or("")
        .trim()
        .to_string();
    Ok(Usable {
        id: id.to_string(),
        edition: edition_id,
        worker: worker_of(&edition),
        for_type: attr(&view, TEMPLATE, "forType")
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(String::from),
        rule,
        title_pattern: attr(&edition, EDITION, "titlePattern")
            .unwrap_or(&name)
            .to_string(),
        name,
    })
}

/// The worker that renders an edition (or a template of 0.4 in its view): LaTeX through its
/// runner, DOCX and ODT to PDF through LibreOffice unless the edition asks for the built-in
/// converter, everything else in `templates`.
pub(crate) fn worker_of(edition: &Value) -> &'static str {
    let t = if part(edition, EDITION).is_some() {
        EDITION
    } else {
        TEMPLATE
    };
    let engine = attr(edition, t, "engine").unwrap_or("typst");
    let output = attr(edition, t, "output").unwrap_or("pdf");
    let route = attr(edition, t, "pdfRoute").unwrap_or("office");
    if engine == "latex" {
        crate::WORKER_LATEX
    } else if engine != "typst" && output == "pdf" && route != "worker" {
        crate::WORKER_OFFICE
    } else {
        crate::WORKER
    }
}

/// What is wrong with the technique of an edition: `(reason, description, hint)`, empty when it
/// can be rendered. The same rules for `check`, `publish` and the hook `checkEdition`.
pub(crate) fn technique_findings(
    edition: &Value,
) -> Vec<(&'static str, &'static str, &'static str)> {
    let mut out = vec![];
    let a = |k: &str| attr(edition, EDITION, k).map(str::trim).unwrap_or("");
    let engine = if a("engine").is_empty() {
        "typst"
    } else {
        a("engine")
    };
    let output = if a("output").is_empty() {
        "pdf"
    } else {
        a("output")
    };
    if !matches!(
        (engine, output),
        ("typst", "pdf")
            | ("docx", "docx")
            | ("docx", "pdf")
            | ("odt", "odt")
            | ("odt", "pdf")
            | ("latex", "pdf")
    ) || (engine == "odt" && output == "pdf" && a("pdfRoute") == "worker")
    {
        out.push((
            "output",
            "the engine cannot write its output",
            "typst and latex write pdf; docx and odt write themselves or pdf (odt to pdf only through office)",
        ));
    }
    let worker = worker_of(edition);
    // a PDF standard the worker cannot write would fail every document later at the drone
    let standard = a("pdfStandard");
    let standards: &[&str] = if worker == crate::WORKER_LATEX {
        &["", "a-2b", "a-3b"]
    } else if worker == crate::WORKER_OFFICE {
        &["", "a-1b", "a-2b", "a-3b"]
    } else if engine == "docx" && output == "pdf" {
        // the built-in DOCX converter of the worker `templates` writes PDF/A-2b only
        &["", "a-2b"]
    } else {
        &[
            "", "a-1b", "a-2b", "a-2u", "a-2a", "a-3b", "a-3u", "a-3a", "a-4", "ua-1",
        ]
    };
    if !standards.contains(&standard) {
        out.push((
            "pdfStandard",
            "the PDF standard cannot be written on the edition's route",
            "LibreOffice writes a-1b, a-2b, a-3b; LaTeX a-2b, a-3b; Typst also a-1b, a-2u, a-2a, a-3u, a-3a, a-4, ua-1",
        ));
    }
    let e_invoice = a("eInvoice");
    if !matches!(e_invoice, "" | "factur-x-en16931" | "factur-x-basic") {
        out.push((
            "eInvoice",
            "the e-invoice profile is unknown",
            "use factur-x-en16931 or factur-x-basic",
        ));
    } else if !e_invoice.is_empty()
        && (engine != "typst" || output != "pdf" || !matches!(standard, "" | "a-3b"))
    {
        out.push((
            "eInvoice",
            "an e-invoice is embedded only by the Typst engine in PDF/A-3b",
            "set engine typst, output pdf and leave pdfStandard empty or a-3b",
        ));
    }
    out
}

/// The assets of an edition with their names, or `tpl.asset_name` / `tpl.too_many_assets`: names
/// set, unique and not `template`.
pub(crate) fn assets(host: &dyn Host, edition: &Value) -> Result<Vec<(String, String)>, String> {
    if truncated(edition, "assets") {
        return Err(error(
            "tpl.too_many_assets",
            "the edition has more than 100 assets",
            json!({ "hint": "remove assets the template does not use" }),
        ));
    }
    let mut out: Vec<(String, String)> = vec![];
    for aid in refs(edition, "assets") {
        let a = host.get(&aid).map_err(|_| {
            error(
                "tpl.bad_asset",
                "an asset of the edition cannot be read",
                json!({ "asset": aid, "hint": "an author fixes the edition's assets" }),
            )
        })?;
        let n = attr(&a, ASSET, "name").unwrap_or("").trim().to_string();
        if n.is_empty() || n == "template" || out.iter().any(|(x, _)| *x == n) {
            return Err(error(
                "tpl.asset_name",
                "asset names must be set, unique and not `template`",
                json!({ "asset": aid, "name": n, "hint": "rename the asset" }),
            ));
        }
        out.push((n, aid));
    }
    Ok(out)
}

/// The number of an edition.
pub(crate) fn attr_number(edition: &Value) -> Option<i64> {
    crate::view::attr_i64(edition, EDITION, "number")
}

/// Whether an edition is a proof.
pub(crate) fn is_proof(edition: &Value) -> bool {
    part(edition, EDITION)
        .and_then(|p| p.get("proof"))
        .and_then(Value::as_bool)
        == Some(true)
}

/// The series of an edition.
pub(crate) fn series_of(edition: &Value) -> Option<String> {
    refs(edition, "template").into_iter().next()
}

/// Every edition of a series, also past the 100 ids the object view shows per end.
pub(crate) fn editions(system: &dyn Host, series: &Value) -> Result<Vec<String>, String> {
    all_refs(system, series, "editions")
}

/// Every id at an end of the object, also past the 100 ids the object view shows per end.
pub(crate) fn all_refs(system: &dyn Host, view: &Value, end: &str) -> Result<Vec<String>, String> {
    if !crate::view::truncated(view, end) {
        return Ok(refs(view, end));
    }
    let id = view.get("id").and_then(Value::as_str).unwrap_or("");
    let mut out = vec![];
    let mut at = 0u32;
    loop {
        let got = crate::run::ids_of(&system.ends(id, end, at, 100)?);
        let n = got.len() as u32;
        out.extend(got);
        if n < 100 {
            return Ok(out);
        }
        at += n;
    }
}
