//! Pure parts of the module: data rules, titles, file names, the technique of an edition and the
//! worker it goes to. The flows themselves run against the stateful test host (`series_flow`).

use serde_json::{Value, json};

use crate::data::{Rule, parse_rule, title};
use crate::drone::clean_filename;
use crate::series::{technique_findings, worker_of};

fn err_id(e: &str) -> String {
    serde_json::from_str::<Value>(e).unwrap()["error_id"]
        .as_str()
        .unwrap()
        .to_string()
}

/// An edition view with these values over a plain Typst PDF.
fn edition(values: &[(&str, &str)]) -> Value {
    let mut a = json!({ "engine": "typst", "output": "pdf" });
    for (k, v) in values {
        a[*k] = json!(v);
    }
    json!({ "id": "E", "parts": [{ "type": "tpl:Edition", "attributes": a }] })
}

fn findings(values: &[(&str, &str)]) -> Vec<&'static str> {
    technique_findings(&edition(values))
        .into_iter()
        .map(|(reason, _, _)| reason)
        .collect()
}

#[test]
fn data_rules_are_checked() {
    assert_eq!(parse_rule(None).unwrap(), Rule::Object { follow: vec![] });
    for bad in [
        "[]",
        "{\"op\": \"x\"}",
        "{\"follow\": {\"a\": 1}}",
        "{\"what\": 1}",
        "nope",
        r#"{"op": "sales:invoiceData", "follow": {}}"#,
    ] {
        assert_eq!(
            err_id(&parse_rule(Some(bad)).unwrap_err()),
            "tpl.bad_data_rule",
            "{bad}"
        );
    }
}

#[test]
fn data_operations_follow_the_naming_rule() {
    assert!(parse_rule(Some(r#"{"op": "sales:invoiceData"}"#)).is_ok());
    for bad in [
        r#"{"op": "base:deleteAll"}"#,
        r#"{"op": "tpl:fakeData"}"#,
        r#"{"op": "x:Data"}"#,
    ] {
        assert_eq!(
            err_id(&parse_rule(Some(bad)).unwrap_err()),
            "tpl.bad_data_rule",
            "{bad}"
        );
    }
}

#[test]
fn titles() {
    let d = json!({ "number": "R-1", "n": 3, "o": {} });
    assert_eq!(title("Rechnung {number}", &d), "Rechnung R-1");
    assert_eq!(title("{n}. Mahnung {missing} {o}", &d), "3. Mahnung");
    assert_eq!(title("offen {", &d), "offen {");
    let inv = json!({ "invoice": { "number": "R-7" }, "a": { "b": { "c": { "d": 1 } } } });
    assert_eq!(title("Rechnung {invoice.number}", &inv), "Rechnung R-7");
    assert_eq!(title("{a.b.c.d}|{invoice}|{x.y}", &inv), "||");
}

#[test]
fn file_names_are_plain() {
    assert_eq!(clean_filename("Rechnung R-1", "pdf"), "Rechnung R-1.pdf");
    assert_eq!(
        clean_filename("../../etc/passwd", "pdf"),
        "_.._etc_passwd.pdf"
    );
    assert_eq!(clean_filename("..", "pdf"), "document.pdf");
    assert_eq!(clean_filename("a\nb", "docx"), "a_b.docx");
    assert_eq!(clean_filename("brief.PDF", "pdf"), "brief.PDF");
    assert_eq!(
        clean_filename("a:b*c?d\"e<f>g|h. ", "pdf"),
        "a_b_c_d_e_f_g_h.pdf"
    );
}

#[test]
fn editions_must_have_a_possible_engine_and_output() {
    assert!(findings(&[]).is_empty());
    assert_eq!(findings(&[("output", "docx")]), ["output"]);
    // odt to pdf only through office
    assert_eq!(
        findings(&[("engine", "odt"), ("pdfRoute", "worker")]),
        ["output"]
    );
    assert!(findings(&[("engine", "odt")]).is_empty());
}

#[test]
fn pdf_standards_must_fit_the_route() {
    assert_eq!(
        findings(&[("engine", "docx"), ("pdfStandard", "ua-1")]),
        ["pdfStandard"]
    );
    assert!(findings(&[("pdfStandard", "ua-1")]).is_empty());
    // the built-in DOCX converter writes PDF/A-2b only
    assert_eq!(
        findings(&[
            ("engine", "docx"),
            ("pdfRoute", "worker"),
            ("pdfStandard", "a-3b")
        ]),
        ["pdfStandard"]
    );
}

#[test]
fn e_invoices_need_typst_pdf_and_pdf_a_3b() {
    assert!(findings(&[("eInvoice", "factur-x-en16931")]).is_empty());
    assert!(findings(&[("eInvoice", "factur-x-basic"), ("pdfStandard", "a-3b")]).is_empty());
    for bad in [
        vec![("eInvoice", "factur-x-en16931"), ("pdfStandard", "a-2b")],
        vec![("eInvoice", "factur-x-en16931"), ("engine", "docx")],
        vec![("eInvoice", "xrechnung")],
    ] {
        assert!(findings(&bad).contains(&"eInvoice"), "{bad:?}");
    }
}

#[test]
fn latex_editions_go_to_their_worker() {
    for std in ["", "a-2b", "a-3b"] {
        assert!(
            findings(&[("engine", "latex"), ("pdfStandard", std)]).is_empty(),
            "{std}"
        );
    }
    for bad in [
        vec![("engine", "latex"), ("output", "docx")],
        vec![("engine", "latex"), ("pdfStandard", "ua-1")],
        vec![("engine", "latex"), ("eInvoice", "factur-x-en16931")],
    ] {
        assert!(!findings(&bad).is_empty(), "{bad:?}");
    }
    assert_eq!(
        worker_of(&edition(&[("engine", "latex")])),
        "templates-latex"
    );
}

#[test]
fn the_worker_follows_engine_output_and_route() {
    assert_eq!(worker_of(&edition(&[])), "templates");
    assert_eq!(
        worker_of(&edition(&[("engine", "docx")])),
        "templates-office"
    );
    assert_eq!(
        worker_of(&edition(&[("engine", "docx"), ("pdfRoute", "worker")])),
        "templates"
    );
    assert_eq!(
        worker_of(&edition(&[("engine", "odt"), ("output", "odt")])),
        "templates"
    );
}
