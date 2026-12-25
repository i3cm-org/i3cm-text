//! E-invoices: Factur-X EN16931 and BASIC, embedded in PDF/A-3b by the Typst engine.

use i3cm_templates::einvoice::{self, Profile};
use i3cm_templates::{Assets, Options, typst_engine};
use serde_json::{Value, json};

fn data() -> Value {
    serde_json::from_str(include_str!("../examples/data/einvoice.json")).unwrap()
}

fn opts(profile: &str) -> Options {
    Options {
        today: "2026-11-29".into(),
        e_invoice: Some(profile.into()),
        ..Options::default()
    }
}

fn logo() -> Assets {
    let mut a = Assets::new();
    a.insert(
        "logo.png".into(),
        include_bytes!("../examples/assets/logo.png").to_vec(),
    );
    a
}

const TEMPLATE: &str = include_str!("../examples/typst/einvoice.typ");

fn err(r: Result<impl std::fmt::Debug, i3cm_templates::Error>) -> String {
    r.unwrap_err().id.to_string()
}

#[test]
fn amounts_are_computed_once_and_shown_as_written() {
    let (d, xml) = einvoice::prepare(&data(), Profile::En16931).unwrap();
    assert_eq!(d["lines"][1]["total"], json!(250));
    assert_eq!(d["lines"][3]["total"], json!(39.9));
    assert_eq!(d["totals"]["net"], json!(1255.9));
    assert_eq!(
        d["totals"]["taxes"],
        json!([
            { "category": "S", "rate": 7, "base": 39.9, "amount": 2.79 },
            { "category": "S", "rate": 19, "base": 1216, "amount": 231.04 }
        ])
    );
    assert_eq!(d["totals"]["gross"], json!(1489.73));
    for s in [
        "<ram:LineTotalAmount>1255.90</ram:LineTotalAmount>",
        "<ram:TaxTotalAmount currencyID=\"EUR\">233.83</ram:TaxTotalAmount>",
        "<ram:GrandTotalAmount>1489.73</ram:GrandTotalAmount>",
        "<ram:DuePayableAmount>1489.73</ram:DuePayableAmount>",
        "<ram:Name>Muster &amp; Partner GmbH</ram:Name>",
        "<ram:ID schemeID=\"VA\">DE123456789</ram:ID>",
        "<ram:IBANID>DE02120300000000202051</ram:IBANID>",
        "<udt:DateTimeString format=\"102\">20261129</udt:DateTimeString>",
        "<ram:BilledQuantity unitCode=\"H87\">4</ram:BilledQuantity>",
        "<ram:ChargeAmount>62.5</ram:ChargeAmount>",
        "<ram:ID>urn:cen.eu:en16931:2017</ram:ID>",
        "<ram:Description>Gebäude A</ram:Description>",
        "<ram:BICID>BYLADEM1001</ram:BICID>",
    ] {
        assert!(xml.contains(s), "{s}");
    }
    // BASIC leaves out what the profile does not have
    let (_, basic) = einvoice::prepare(&data(), Profile::Basic).unwrap();
    assert!(basic.contains("#compliant#urn:factur-x.eu:1p0:basic"));
    for s in [
        "<ram:Description>Gebäude A",
        "<ram:SellerAssignedID>",
        "<ram:BICID>",
        "<ram:DefinedTradeContact>",
        "<ram:AccountName>",
    ] {
        assert!(!basic.contains(s), "{s}");
    }
}

#[test]
fn given_amounts_must_agree() {
    let mut d = data();
    d["lines"][1]["total"] = json!(251);
    assert_eq!(
        err(einvoice::prepare(&d, Profile::En16931)),
        "einvoice.amount_mismatch"
    );
    let mut d = data();
    d["totals"] = json!({ "gross": 1489.74 });
    assert_eq!(
        err(einvoice::prepare(&d, Profile::En16931)),
        "einvoice.amount_mismatch"
    );
    let mut d = data();
    d["totals"] = json!({ "net": "1255.90", "gross": 1489.73 });
    assert!(einvoice::prepare(&d, Profile::En16931).is_ok());
}

/// A gross price of 15.00 at 19 % books 12.61 and 2.39; base times rate gives 2.40.
fn gross_price() -> Value {
    let mut d = data();
    d["lines"] = json!([
        { "name": "Shirt", "quantity": 1, "unit": "H87", "unitPrice": "12.61", "vatRate": 19 },
        { "name": "Book", "quantity": 1, "unit": "H87", "unitPrice": "9.35", "vatRate": 7 }
    ]);
    d["totals"] = json!({ "taxes": [
        { "category": "S", "rate": "19.00", "base": "12.61", "amount": "2.39" },
        { "category": "S", "rate": "7.00", "base": "9.35", "amount": "0.65" }
    ] });
    d
}

#[test]
fn given_taxes_stand_within_one_cent() {
    let (d, xml) = einvoice::prepare(&gross_price(), Profile::En16931).unwrap();
    assert_eq!(
        d["totals"]["taxes"],
        json!([
            { "category": "S", "rate": 7, "base": 9.35, "amount": 0.65 },
            { "category": "S", "rate": 19, "base": 12.61, "amount": 2.39 }
        ])
    );
    assert_eq!(d["totals"]["tax"], json!(3.04));
    assert_eq!(d["totals"]["gross"], json!(25));
    assert_eq!(d["totals"]["due"], json!(25));
    for s in [
        "<ram:CalculatedAmount>2.39</ram:CalculatedAmount>",
        "<ram:CalculatedAmount>0.65</ram:CalculatedAmount>",
        "<ram:TaxTotalAmount currencyID=\"EUR\">3.04</ram:TaxTotalAmount>",
        "<ram:GrandTotalAmount>25.00</ram:GrandTotalAmount>",
        "<ram:DuePayableAmount>25.00</ram:DuePayableAmount>",
    ] {
        assert!(xml.contains(s), "{s}");
    }
    // the totals follow the given taxes
    let mut d = gross_price();
    d["totals"]["gross"] = json!("25.00");
    d["totals"]["tax"] = json!(3.04);
    assert!(einvoice::prepare(&d, Profile::Basic).is_ok());
    d["totals"]["gross"] = json!("25.01");
    assert_eq!(
        err(einvoice::prepare(&d, Profile::En16931)),
        "einvoice.amount_mismatch"
    );
    // exactly the computed amount, and one cent above it
    for a in ["2.40", "2.41"] {
        let mut d = gross_price();
        d["totals"]["taxes"][0]["amount"] = json!(a);
        assert!(einvoice::prepare(&d, Profile::En16931).is_ok(), "{a}");
    }
}

type Change = Box<dyn Fn(&mut Value)>;

#[test]
fn given_taxes_are_checked() {
    let cases: Vec<(&str, Change, &str)> = vec![
        (
            "two cents",
            Box::new(|d| d["totals"]["taxes"][0]["amount"] = json!("2.38")),
            "einvoice.amount_mismatch",
        ),
        (
            "base",
            Box::new(|d| d["totals"]["taxes"][0]["base"] = json!(12.6)),
            "einvoice.amount_mismatch",
        ),
        (
            "missing rate",
            Box::new(|d| {
                d["totals"]["taxes"].as_array_mut().unwrap().remove(1);
            }),
            "einvoice.amount_mismatch",
        ),
        (
            "unknown rate",
            Box::new(|d| d["totals"]["taxes"][1]["rate"] = json!(16)),
            "einvoice.amount_mismatch",
        ),
        (
            "unknown category",
            Box::new(|d| d["totals"]["taxes"][1]["category"] = json!("Z")),
            "einvoice.amount_mismatch",
        ),
        (
            "twice",
            Box::new(|d| {
                let e = d["totals"]["taxes"][0].clone();
                d["totals"]["taxes"].as_array_mut().unwrap().push(e);
            }),
            "einvoice.bad_data",
        ),
        (
            "three decimals",
            Box::new(|d| d["totals"]["taxes"][0]["amount"] = json!("2.395")),
            "einvoice.bad_data",
        ),
        (
            "no amount",
            Box::new(|d| {
                d["totals"]["taxes"][0]
                    .as_object_mut()
                    .unwrap()
                    .remove("amount");
            }),
            "einvoice.missing",
        ),
        (
            "no rate",
            Box::new(|d| {
                d["totals"]["taxes"][0]
                    .as_object_mut()
                    .unwrap()
                    .remove("rate");
            }),
            "einvoice.missing",
        ),
        (
            "not a list",
            Box::new(|d| d["totals"]["taxes"] = json!({})),
            "einvoice.bad_data",
        ),
        (
            "entry not an object",
            Box::new(|d| d["totals"]["taxes"][0] = json!(2.39)),
            "einvoice.bad_data",
        ),
    ];
    for (name, change, id) in cases {
        let mut d = gross_price();
        change(&mut d);
        assert_eq!(err(einvoice::prepare(&d, Profile::En16931)), id, "{name}");
    }
    // without the base the amount alone stands
    let mut d = gross_price();
    d["totals"]["taxes"][0]
        .as_object_mut()
        .unwrap()
        .remove("base");
    assert!(einvoice::prepare(&d, Profile::En16931).is_ok());
    // a category without tax keeps 0
    let mut d = gross_price();
    d["lines"][1]["vatCategory"] = json!("Z");
    d["lines"][1]["vatRate"] = json!(0);
    d["totals"]["taxes"][1] =
        json!({ "category": "Z", "rate": "0.00", "base": "9.35", "amount": "0.01" });
    assert_eq!(
        err(einvoice::prepare(&d, Profile::En16931)),
        "einvoice.amount_mismatch"
    );
    d["totals"]["taxes"][1]["amount"] = json!("0.00");
    assert!(einvoice::prepare(&d, Profile::En16931).is_ok());
    // without taxes nothing changes: the computed 2.40
    let mut d = gross_price();
    d["totals"] = json!({ "gross": "25.01" });
    let (out, _) = einvoice::prepare(&d, Profile::En16931).unwrap();
    assert_eq!(out["totals"]["taxes"][1]["amount"], json!(2.4));
    // an empty list and null give nothing either
    for empty in [json!([]), Value::Null] {
        let mut d = gross_price();
        d["totals"] = json!({ "taxes": empty, "gross": "25.01" });
        assert!(einvoice::prepare(&d, Profile::En16931).is_ok());
    }
}

/// The given amount against the band: below, at and above base times rate (2.40).
#[test]
fn given_taxes_band_bounds_and_forms() {
    let amount = |a: Value| {
        let mut d = gross_price();
        d["totals"]["taxes"][0]["amount"] = a;
        einvoice::prepare(&d, Profile::En16931)
    };
    for a in [json!("2.39"), json!(2.39), json!("2.40"), json!(2.41)] {
        assert!(amount(a.clone()).is_ok(), "{a}");
    }
    for a in [json!("2.38"), json!("2.42"), json!("-2.39")] {
        assert_eq!(err(amount(a.clone())), "einvoice.amount_mismatch", "{a}");
    }
    // the rate as a number, the category left out (S, as at the lines)
    let mut d = gross_price();
    d["totals"]["taxes"][0] = json!({ "rate": 19, "amount": 2.39 });
    assert!(einvoice::prepare(&d, Profile::En16931).is_ok());
    // a base with more than two decimals
    let mut d = gross_price();
    d["totals"]["taxes"][0]["base"] = json!("12.614");
    assert_eq!(
        err(einvoice::prepare(&d, Profile::En16931)),
        "einvoice.bad_data"
    );
    // a given total that does not follow the given taxes
    let mut d = gross_price();
    d["totals"]["tax"] = json!("3.05");
    assert_eq!(
        err(einvoice::prepare(&d, Profile::En16931)),
        "einvoice.amount_mismatch"
    );
    // BASIC carries the given amount as well
    let (_, xml) = einvoice::prepare(&gross_price(), Profile::Basic).unwrap();
    assert!(xml.contains("<ram:CalculatedAmount>2.39</ram:CalculatedAmount>"));
    assert!(xml.contains("<ram:GrandTotalAmount>25.00</ram:GrandTotalAmount>"));
    // the computed totals, given back, stand
    let (out, _) = einvoice::prepare(&data(), Profile::En16931).unwrap();
    let mut d = data();
    d["totals"] = out["totals"].clone();
    assert!(einvoice::prepare(&d, Profile::En16931).is_ok());
}

/// A returned line makes a negative base; a zero base has no VAT; the sign follows the base.
#[test]
fn given_taxes_follow_the_sign_of_the_base() {
    let mut d = data();
    d["lines"] = json!([
        { "name": "Returned shirt", "quantity": -1, "unit": "H87", "unitPrice": "12.61", "vatRate": 19 },
        { "name": "Book", "quantity": 1, "unit": "H87", "unitPrice": "100", "vatRate": 7 }
    ]);
    let with = |a: &str| {
        let mut d = d.clone();
        d["totals"] = json!({ "taxes": [
            { "category": "S", "rate": 19, "base": "-12.61", "amount": a },
            { "category": "S", "rate": 7, "amount": "7.00" }
        ] });
        einvoice::prepare(&d, Profile::En16931)
    };
    for a in ["-2.39", "-2.40", "-2.41"] {
        assert!(with(a).is_ok(), "{a}");
    }
    for a in ["-2.38", "2.39", "0"] {
        assert_eq!(err(with(a)), "einvoice.amount_mismatch", "{a}");
    }
    let (out, _) = with("-2.39").unwrap();
    assert_eq!(out["totals"]["tax"], json!(4.61));
    // lines that cancel out: base 0, so the amount is 0
    let mut z = data();
    z["lines"] = json!([
        { "name": "Shirt", "quantity": 1, "unit": "H87", "unitPrice": "10", "vatRate": 19 },
        { "name": "Returned shirt", "quantity": -1, "unit": "H87", "unitPrice": "10", "vatRate": 19 },
        { "name": "Book", "quantity": 1, "unit": "H87", "unitPrice": "100", "vatRate": 7 }
    ]);
    for (a, ok) in [("0.00", true), ("0.01", false), ("-0.01", false)] {
        let mut d = z.clone();
        d["totals"] = json!({ "taxes": [
            { "rate": 19, "amount": a },
            { "rate": 7, "amount": "7.00" }
        ] });
        assert_eq!(einvoice::prepare(&d, Profile::En16931).is_ok(), ok, "{a}");
    }
    // a small positive base whose VAT rounds to 0 does not take a negative amount
    let mut d = z.clone();
    d["lines"][0]["unitPrice"] = json!("10.02");
    d["totals"] = json!({ "taxes": [
        { "rate": 19, "amount": "-0.01" },
        { "rate": 7, "amount": "7.00" }
    ] });
    assert_eq!(
        err(einvoice::prepare(&d, Profile::En16931)),
        "einvoice.amount_mismatch"
    );
}

/// Categories without VAT: the given amount is 0, nothing else.
#[test]
fn given_taxes_of_categories_without_vat() {
    for (category, reason) in [
        ("E", true),
        ("AE", true),
        ("G", true),
        ("O", true),
        ("Z", false),
    ] {
        let mut d = data();
        for l in d["lines"].as_array_mut().unwrap() {
            l["vatCategory"] = json!(category);
            l["vatRate"] = json!(0);
        }
        if reason {
            d["invoice"]["exemptionReasons"] = json!({ category: "Reason" });
        }
        if category == "AE" {
            d["buyer"]["vatId"] = json!("ATU12345678");
        }
        d["totals"] = json!({ "taxes": [{ "category": category, "rate": 0, "base": 1255.9, "amount": "0.00" }] });
        assert!(
            einvoice::prepare(&d, Profile::En16931).is_ok(),
            "{category}"
        );
        d["totals"]["taxes"][0]["amount"] = json!("0.01");
        assert_eq!(
            err(einvoice::prepare(&d, Profile::En16931)),
            "einvoice.amount_mismatch",
            "{category}"
        );
    }
}

#[test]
fn the_data_must_meet_the_rules() {
    let case = |f: &dyn Fn(&mut Value)| {
        let mut d = data();
        f(&mut d);
        err(einvoice::prepare(&d, Profile::En16931))
    };
    assert_eq!(
        case(&|d| {
            d["invoice"].as_object_mut().unwrap().remove("number");
        }),
        "einvoice.missing"
    );
    assert_eq!(
        case(&|d| d["seller"]["country"] = json!("de")),
        "einvoice.bad_data"
    );
    assert_eq!(
        case(&|d| d["invoice"]["currency"] = json!("Euro")),
        "einvoice.bad_data"
    );
    assert_eq!(
        case(&|d| d["invoice"]["date"] = json!("29.11.2026")),
        "einvoice.bad_data"
    );
    assert_eq!(case(&|d| d["lines"] = json!([])), "einvoice.bad_data");
    assert_eq!(
        case(&|d| d["lines"][0]["unitPrice"] = json!(-1)),
        "einvoice.bad_data"
    );
    assert_eq!(
        case(&|d| d["lines"][0]["quantity"] = json!(1e30)),
        "einvoice.bad_data"
    );
    assert_eq!(
        case(&|d| d["lines"][0]["quantity"] = json!("1.0000001")),
        "einvoice.bad_data"
    );
    assert_eq!(
        case(&|d| d["lines"][0]["unit"] = json!("Stück")),
        "einvoice.bad_data"
    );
    assert_eq!(
        case(&|d| d["lines"][0]["vatRate"] = json!(0)),
        "einvoice.bad_data"
    );
    assert_eq!(
        case(&|d| d["lines"][0]["vatCategory"] = json!("K")),
        "einvoice.bad_data"
    );
    assert_eq!(
        case(&|d| d["seller"]["vatId"] = json!("123456789")),
        "einvoice.bad_data"
    );
    assert_eq!(
        case(&|d| {
            d["seller"].as_object_mut().unwrap().remove("vatId");
        }),
        "einvoice.bad_data"
    );
    assert_eq!(
        case(&|d| d["payment"]["iban"] = json!(null)),
        "einvoice.missing"
    );
    assert_eq!(
        case(&|d| {
            d["invoice"].as_object_mut().unwrap().remove("dueDate");
            d["invoice"].as_object_mut().unwrap().remove("paymentTerms");
        }),
        "einvoice.bad_data"
    );
    assert_eq!(
        case(&|d| d["invoice"]["period"] = json!({ "start": "2026-11-30", "end": "2026-11-01" })),
        "einvoice.bad_data"
    );
    assert_eq!(
        case(&|d| d["seller"]["name"] = json!("a\u{0007}b")),
        "einvoice.bad_data"
    );
    // reverse charge needs the buyer's VAT identifier and a reason
    let ae = |d: &mut Value| {
        d["lines"][0]["vatCategory"] = json!("AE");
        d["lines"][0]["vatRate"] = json!(0);
    };
    assert_eq!(
        case(&|d| {
            ae(d);
            d["invoice"]["exemptionReasons"] =
                json!({ "AE": "Steuerschuldnerschaft des Leistungsempfängers" });
            d["buyer"].as_object_mut().unwrap().remove("vatId");
        }),
        "einvoice.bad_data"
    );
    assert_eq!(case(&|d| ae(d)), "einvoice.bad_data");
    let mut d = data();
    ae(&mut d);
    d["invoice"]["exemptionReasons"] =
        json!({ "AE": "Steuerschuldnerschaft des Leistungsempfängers" });
    let (_, xml) = einvoice::prepare(&d, Profile::En16931).unwrap();
    assert!(xml.contains("<ram:ExemptionReason>Steuerschuldnerschaft des Leistungsempfängers</ram:ExemptionReason><ram:BasisAmount>850.00</ram:BasisAmount><ram:CategoryCode>AE</ram:CategoryCode>"));
}

#[test]
fn the_pdf_carries_the_invoice() {
    for (name, profile) in [
        ("factur-x-en16931", Profile::En16931),
        ("factur-x-basic", Profile::Basic),
    ] {
        let r = typst_engine::render(TEMPLATE, &data(), &logo(), &opts(name)).unwrap();
        einvoice::check_pdf(&r.pdf, profile).unwrap();
        let text = String::from_utf8_lossy(&r.pdf);
        assert!(
            text.contains("<pdfaid:part>3</pdfaid:part><pdfaid:conformance>B</pdfaid:conformance>")
        );
        // the same input gives the same file
        assert_eq!(
            r.pdf,
            typst_engine::render(TEMPLATE, &data(), &logo(), &opts(name))
                .unwrap()
                .pdf
        );
        // the picture shows the computed amounts
        let pages = typst_engine::render_text(
            TEMPLATE,
            &einvoice::prepare(&data(), profile).unwrap().0,
            &logo(),
            &Options {
                today: "2026-11-29".into(),
                ..Options::default()
            },
        )
        .unwrap();
        assert!(pages.join(" ").contains("1.489,73"), "{pages:?}");
        if let Ok(dir) = std::env::var("I3CM_EINVOICE_OUT") {
            std::fs::write(format!("{dir}/{name}.pdf"), &r.pdf).unwrap();
        }
    }
}

#[test]
fn the_xref_table_still_points_at_every_object() {
    let r = typst_engine::render(TEMPLATE, &data(), &logo(), &opts("factur-x-en16931")).unwrap();
    let pdf = &r.pdf;
    let at = pdf.windows(10).rposition(|w| w == b"startxref\n").unwrap();
    let tail = std::str::from_utf8(&pdf[at + 10..]).unwrap();
    let sx: usize = tail.lines().next().unwrap().parse().unwrap();
    assert!(pdf[sx..].starts_with(b"xref\n0 "));
    let table = std::str::from_utf8(&pdf[sx..at]).unwrap();
    let count: usize = table
        .lines()
        .nth(1)
        .unwrap()
        .split_whitespace()
        .nth(1)
        .unwrap()
        .parse()
        .unwrap();
    for (n, line) in table.lines().skip(2).take(count).enumerate() {
        if line.ends_with('n') || line.trim_end().ends_with('n') {
            let off: usize = line[..10].parse().unwrap();
            assert!(
                pdf[off..].starts_with(format!("{n} 0 obj").as_bytes()),
                "object {n} at {off}"
            );
        }
    }
}

#[test]
fn templates_cannot_attach_files() {
    let attach = "#pdf.attach(\"x.xml\", bytes(\"<a/>\"))\nHallo";
    let plain = Options {
        today: "2026-11-29".into(),
        ..Options::default()
    };
    assert_eq!(
        err(typst_engine::render(
            attach,
            &json!({}),
            &Assets::new(),
            &plain
        )),
        "template.attachment"
    );
    assert_eq!(
        err(typst_engine::render_text(
            attach,
            &json!({}),
            &Assets::new(),
            &plain
        )),
        "template.attachment"
    );
    assert_eq!(
        err(typst_engine::count_images(
            attach,
            &json!({}),
            &Assets::new(),
            &plain
        )),
        "template.attachment"
    );
    let fake = format!(
        "{TEMPLATE}\n#pdf.attach(\"factur-x.xml\", bytes(\"<forged/>\"), relationship: \"alternative\")"
    );
    assert_eq!(
        err(typst_engine::render(
            &fake,
            &data(),
            &logo(),
            &opts("factur-x-en16931")
        )),
        "template.attachment"
    );
    // shadowing std breaks the engine's own attachment: refused, not silently without invoice
    let shadow = format!("#let std = (pdf: (attach: (..a) => none))\n{TEMPLATE}");
    assert!(typst_engine::render(&shadow, &data(), &logo(), &opts("factur-x-en16931")).is_err());
    // the file name is reserved
    let mut a = logo();
    a.insert("factur-x.xml".into(), b"<x/>".to_vec());
    assert_eq!(
        err(typst_engine::render(
            TEMPLATE,
            &data(),
            &a,
            &opts("factur-x-en16931")
        )),
        "template.bad_asset"
    );
}

#[test]
fn options_of_an_e_invoice() {
    let mut o = opts("factur-x-en16931");
    o.pdf_standard = Some("a-2b".into());
    assert_eq!(
        err(typst_engine::render(TEMPLATE, &data(), &logo(), &o)),
        "template.bad_option"
    );
    o.pdf_standard = Some("A-3B".into());
    assert!(typst_engine::render(TEMPLATE, &data(), &logo(), &o).is_ok());
    assert_eq!(
        err(typst_engine::render(
            TEMPLATE,
            &data(),
            &logo(),
            &opts("xrechnung")
        )),
        "einvoice.bad_profile"
    );
}

/// Runs the free validators on the XML of both profiles when `I3CM_EINVOICE_CHECK` names a
/// command (for example `python3 tools/einvoice-check/check.py --xsd-root … --xslt …`); the
/// files are appended as arguments.
#[test]
#[ignore = "needs the validators: I3CM_EINVOICE_CHECK=… cargo test --test einvoice -- --ignored"]
fn external_validation() {
    let cmd = std::env::var("I3CM_EINVOICE_CHECK")
        .expect("I3CM_EINVOICE_CHECK names the check command (see the README)");
    let dir = std::env::temp_dir().join(format!("i3cm-einvoice-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut files = vec![];
    let mut cases = vec![("example", data())];
    let mut ae = data();
    ae["lines"][0]["vatCategory"] = json!("AE");
    ae["lines"][0]["vatRate"] = json!(0);
    ae["invoice"]["exemptionReasons"] =
        json!({ "AE": "Steuerschuldnerschaft des Leistungsempfängers" });
    cases.push(("reverse-charge", ae));
    let mut credit = data();
    credit["invoice"]["type"] = json!("381");
    cases.push(("credit-note", credit));
    let mut bare = data();
    for party in ["seller", "buyer"] {
        for k in ["street", "postcode", "city"] {
            bare[party].as_object_mut().unwrap().remove(k);
        }
    }
    cases.push(("country-only", bare));
    let mut returned = data();
    returned["lines"][2]["quantity"] = json!(-1);
    cases.push(("returned-line", returned));
    let mut cash = data();
    cash["payment"] = json!({ "means": "10" });
    cases.push(("cash", cash));
    let mut sme = data();
    {
        let s = sme["seller"].as_object_mut().unwrap();
        s.remove("vatId");
        s.remove("registration");
        s.insert("taxNumber".into(), json!("22/815/08150"));
        s.insert("id".into(), json!("L-4711"));
    }
    cases.push(("seller-id", sme));
    let mut outside = data();
    for l in outside["lines"].as_array_mut().unwrap() {
        l["vatCategory"] = json!("O");
        l["vatRate"] = json!(0);
    }
    outside["invoice"]["exemptionReasons"] = json!({ "O": "Nicht steuerbarer Mitgliedsbeitrag" });
    cases.push(("not-subject", outside));
    let mut small = data();
    small["lines"] = json!([{ "name": "x", "quantity": "3", "unit": "C62", "unitPrice": "0.333333", "vatRate": 19 }]);
    small["seller"].as_object_mut().unwrap().remove("contact");
    small["payment"] = json!({ "means": "30", "iban": "DE02120300000000202051" });
    cases.push(("rounding", small));
    cases.push(("gross-price", gross_price()));
    for (name, d) in &cases {
        for (p, profile) in [("en16931", Profile::En16931), ("basic", Profile::Basic)] {
            let (_, xml) = einvoice::prepare(d, profile).unwrap();
            let f = dir.join(format!("{name}-{p}.xml"));
            std::fs::write(&f, xml).unwrap();
            files.push(f);
        }
    }
    let status = std::process::Command::new("sh")
        .arg("-c")
        .arg(format!("{cmd} \"$@\""))
        .arg("check")
        .args(&files)
        .status()
        .unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(status.success(), "the validators found errors");
}

#[test]
fn numbers_texts_dates_and_totals_are_bounded() {
    let case = |f: &dyn Fn(&mut Value)| {
        let mut d = data();
        f(&mut d);
        einvoice::prepare(&d, Profile::En16931)
            .map(|_| ())
            .map_err(|e| e.id.to_string())
    };
    let bad = || Err("einvoice.bad_data".to_string());
    // non-ASCII in a VAT identifier is refused, not a panic
    assert_eq!(case(&|d| d["seller"]["vatId"] = json!("DÄ12")), bad());
    // amounts beyond any invoice, and rates above 100
    assert_eq!(
        case(&|d| {
            d["lines"][0]["quantity"] = json!("1000000000000");
            d["lines"][0]["unitPrice"] = json!("1000000000000");
        }),
        bad()
    );
    assert_eq!(
        case(&|d| d["lines"][0]["vatRate"] = json!("999999999999")),
        bad()
    );
    // exemption reasons are texts like any other
    let ae = |d: &mut Value, reason: Value| {
        d["lines"][0]["vatCategory"] = json!("AE");
        d["lines"][0]["vatRate"] = json!(0);
        d["invoice"]["exemptionReasons"] = json!({ "AE": reason });
    };
    assert_eq!(case(&|d| ae(d, json!("a\u{0001}b"))), bad());
    assert_eq!(case(&|d| ae(d, json!("a\u{FFFF}b"))), bad());
    assert_eq!(
        case(&|d| {
            ae(d, json!("x"));
            d["invoice"]["exemptionReasons"]["Q"] = json!("y");
        }),
        bad()
    );
    // a date is exactly YYYY-MM-DD
    assert_eq!(
        case(&|d| d["invoice"]["date"] = json!("2026-11-29T10:00")),
        bad()
    );
    // BR-CO-26: vatId or registration
    assert_eq!(
        case(&|d| {
            d["seller"].as_object_mut().unwrap().remove("vatId");
            d["seller"].as_object_mut().unwrap().remove("registration");
            d["seller"]["taxNumber"] = json!("22/815/08150");
        }),
        bad()
    );
    assert_eq!(
        case(&|d| {
            d["seller"].as_object_mut().unwrap().remove("vatId");
            d["seller"]["taxNumber"] = json!("22/815/08150");
        }),
        Ok(())
    );
    // a negative total is a credit note, not an invoice; a returned item on one line is fine
    assert_eq!(
        case(
            &|d| d["lines"] = json!([{ "name": "x", "quantity": -1, "unit": "C62", "unitPrice": 850, "vatRate": 19 }])
        ),
        bad()
    );
    assert_eq!(case(&|d| d["lines"][2]["quantity"] = json!(-1)), Ok(()));
    // totals: null is no totals
    assert_eq!(case(&|d| d["totals"] = json!(null)), Ok(()));
}

#[test]
fn marker_texts_in_the_data_do_not_disturb_the_pdf() {
    let mut d = data();
    for number in [
        "<x:xmpmeta startxref 0 xref %%EOF /Metadata 1 0 R",
        "/Type/Filespec /AF[1 0 R] /EmbeddedFiles",
        "</rdf:Description></rdf:RDF><rdf:Description ",
    ] {
        d["invoice"]["number"] = json!(number);
        let r = typst_engine::render(TEMPLATE, &d, &logo(), &opts("factur-x-en16931")).unwrap();
        einvoice::check_pdf(&r.pdf, Profile::En16931).unwrap();
    }
}

#[test]
fn payment_seller_id_code_lists_bounds_and_identifiers() {
    let case = |f: &dyn Fn(&mut Value)| {
        let mut d = data();
        f(&mut d);
        einvoice::prepare(&d, Profile::En16931)
            .map(|(_, x)| x)
            .map_err(|e| e.id.to_string())
    };
    // an account name or BIC needs the IBAN; means 42 too
    assert_eq!(
        case(&|d| d["payment"] = json!({ "means": "10", "accountName": "x" })),
        Err("einvoice.missing".into())
    );
    assert_eq!(
        case(&|d| d["payment"] = json!({ "means": "48", "bic": "BYLADEM1001" })),
        Err("einvoice.missing".into())
    );
    assert_eq!(
        case(&|d| d["payment"] = json!({ "means": "42" })),
        Err("einvoice.missing".into())
    );
    let cash = case(&|d| d["payment"] = json!({ "means": "10" })).unwrap();
    assert!(!cash.contains("PayeePartyCreditorFinancialAccount"));
    // a small business with only a tax number names itself by its seller id (BT-29)
    let small = |d: &mut Value| {
        let s = d["seller"].as_object_mut().unwrap();
        s.remove("vatId");
        s.remove("registration");
        s.insert("taxNumber".into(), json!("22/815/08150"));
    };
    assert_eq!(case(&small).unwrap_err(), "einvoice.bad_data");
    let x = case(&|d| {
        small(d);
        d["seller"]["id"] = json!("L-4711");
    })
    .unwrap();
    assert!(x.contains("<ram:SellerTradeParty><ram:ID>L-4711</ram:ID>"));
    // code lists
    assert_eq!(
        case(&|d| d["seller"]["country"] = json!("XX")).unwrap_err(),
        "einvoice.bad_data"
    );
    assert_eq!(
        case(&|d| d["invoice"]["currency"] = json!("EUX")).unwrap_err(),
        "einvoice.bad_data"
    );
    assert_eq!(
        case(&|d| d["lines"][0]["unit"] = json!("QQQ")).unwrap_err(),
        "einvoice.bad_data"
    );
    assert!(
        case(&|d| {
            d["seller"]["country"] = json!("CH");
            d["invoice"]["currency"] = json!("CHF");
            d["lines"][0]["unit"] = json!("KGM");
        })
        .is_ok()
    );
    // totals bounded
    assert_eq!(case(&|d| d["lines"] = json!([{ "name": "x", "quantity": 1, "unit": "C62", "unitPrice": "200000000000", "vatRate": 19 }])).unwrap_err(), "einvoice.bad_data");
    // JSON numbers that may have lost digits
    let n: Value = serde_json::from_str("999999999999.123456").unwrap();
    assert_eq!(
        case(&|d| d["lines"][0]["unitPrice"] = n.clone()).unwrap_err(),
        "einvoice.bad_data"
    );
    assert!(case(&|d| d["lines"][0]["unitPrice"] = json!("999999.123456")).is_ok());
    // identifiers on one line
    assert_eq!(
        case(&|d| d["invoice"]["number"] = json!("R-1\nR-2")).unwrap_err(),
        "einvoice.bad_data"
    );
    assert_eq!(
        case(&|d| d["invoice"]["buyerReference"] = json!("a\nb")).unwrap_err(),
        "einvoice.bad_data"
    );
}

#[test]
fn not_subject_to_vat() {
    let outside = |d: &mut Value| {
        for l in d["lines"].as_array_mut().unwrap() {
            l["vatCategory"] = json!("O");
            l["vatRate"] = json!(0);
        }
        d["invoice"]["exemptionReasons"] = json!({ "O": "Nicht steuerbarer Mitgliedsbeitrag" });
    };
    let mut d = data();
    outside(&mut d);
    let (out, xml) = einvoice::prepare(&d, Profile::En16931).unwrap();
    assert_eq!(out["totals"]["tax"], json!(0));
    assert!(!xml.contains("schemeID=\"VA\"") && !xml.contains("<ram:RateApplicablePercent>"));
    assert!(xml.contains("<ram:ExemptionReason>Nicht steuerbarer Mitgliedsbeitrag</ram:ExemptionReason><ram:BasisAmount>1255.90</ram:BasisAmount><ram:CategoryCode>O</ram:CategoryCode></ram:ApplicableTradeTax>"));
    // not together with other categories
    let mut mixed = d.clone();
    mixed["lines"][0]["vatCategory"] = json!("S");
    mixed["lines"][0]["vatRate"] = json!(19);
    assert_eq!(
        err(einvoice::prepare(&mixed, Profile::En16931)),
        "einvoice.bad_data"
    );
    // a reason is needed
    let mut no_reason = d.clone();
    no_reason["invoice"]["exemptionReasons"] = json!({});
    assert_eq!(
        err(einvoice::prepare(&no_reason, Profile::En16931)),
        "einvoice.bad_data"
    );
    // the VAT identifier does not name the seller here: id or registration
    let mut vat_only = d.clone();
    vat_only["seller"]
        .as_object_mut()
        .unwrap()
        .remove("registration");
    assert_eq!(
        err(einvoice::prepare(&vat_only, Profile::En16931)),
        "einvoice.bad_data"
    );
}

#[test]
fn the_example_template_needs_only_the_required_fields() {
    // a club invoice: not subject to VAT, no VAT identifier, no account, address by country only
    let d = json!({
        "invoice": { "number": "B-2027-001", "date": "2026-11-29", "currency": "EUR", "dueDate": "2026-12-31",
                     "exemptionReasons": { "O": "Nicht steuerbarer Mitgliedsbeitrag" } },
        "seller": { "name": "Sportverein Muster e. V.", "country": "DE", "registration": "VR 1234" },
        "buyer": { "name": "Erika Mustermann", "country": "DE" },
        "lines": [{ "name": "Mitgliedsbeitrag 2027", "quantity": "1", "unit": "C62", "unitPrice": "60.00", "vatCategory": "O", "vatRate": "0" }]
    });
    for profile in ["factur-x-en16931", "factur-x-basic"] {
        let r = typst_engine::render(TEMPLATE, &d, &logo(), &opts(profile)).unwrap();
        assert!(r.pdf.starts_with(b"%PDF-"));
    }
    let shown = typst_engine::render_text(
        TEMPLATE,
        &einvoice::prepare(&d, Profile::En16931).unwrap().0,
        &logo(),
        &Options {
            today: "2026-11-29".into(),
            ..Options::default()
        },
    )
    .unwrap()
    .join(" ");
    assert!(
        shown.contains("60,00")
            && shown.contains("Nicht steuerbarer Mitgliedsbeitrag")
            && !shown.contains("IBAN"),
        "{shown}"
    );
}
