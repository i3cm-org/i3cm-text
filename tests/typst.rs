use i3cm_templates::typst_engine::{count_images, render, render_text};
use i3cm_templates::{Assets, Options};
use serde_json::json;

fn opts() -> Options {
    Options {
        today: "2026-11-29".into(),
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

fn text(template: &str, data: serde_json::Value) -> String {
    render_text(template, &data, &Assets::new(), &opts())
        .unwrap()
        .join("\n")
}

#[test]
fn placeholder() {
    let t = text(
        "#import \"/i3cm.typ\": data\nHallo #data.name!",
        json!({"name": "Erika"}),
    );
    assert!(t.contains("Erika"), "{t}");
}

#[test]
fn data_is_never_markup() {
    // A value that looks like Typst code stays text.
    let t = text(
        "#import \"/i3cm.typ\": data\n#data.name",
        json!({"name": "#panic(\"boom\") *x*"}),
    );
    assert!(t.contains("panic"), "{t}");
}

#[test]
fn loop_over_table_rows() {
    let tpl = r#"#import "/i3cm.typ": data, money
#table(columns: 2, ..data.items.map(i => (i.name, money(i.price))).flatten())"#;
    let t = text(
        tpl,
        json!({"items": [{"name": "Apfel", "price": 1.5}, {"name": "Birne", "price": 1234.5}]}),
    );
    assert!(t.contains("Apfel") && t.contains("Birne"), "{t}");
    assert!(t.contains("1,50") && t.contains("1.234,50"), "{t}");
}

#[test]
fn condition() {
    let tpl = "#import \"/i3cm.typ\": data\n#if data.overdue [ÜBERFÄLLIG] else [offen]";
    assert!(text(tpl, json!({"overdue": true})).contains("ÜBERFÄLLIG"));
    assert!(text(tpl, json!({"overdue": false})).contains("offen"));
}

#[test]
fn helpers_follow_the_locale() {
    let tpl = "#import \"/i3cm.typ\": *\n#money(1234.5) #number(0.125) #date(\"2026-03-01\", style: \"long\") #today";
    let de = render_text(tpl, &json!({}), &Assets::new(), &opts())
        .unwrap()
        .join(" ");
    assert!(
        de.contains("1.234,50")
            && de.contains("0,13")
            && de.contains("März")
            && de.contains("2026-11-29"),
        "{de}"
    );
    let en_opts = Options {
        locale: "en-US".into(),
        ..opts()
    };
    let en = render_text(tpl, &json!({}), &Assets::new(), &en_opts)
        .unwrap()
        .join(" ");
    assert!(en.contains("1,234.50") && en.contains("March"), "{en}");
}

#[test]
fn helpers_match_the_rust_formatter() {
    use i3cm_templates::format::{Locale, money, number};
    for loc in ["de-DE", "en-US", "de-CH", "fr-FR"] {
        let l = Locale::parse(loc);
        for v in [
            0.0,
            0.005,
            1.005,
            1.004999999,
            2.675,
            9.995,
            12.5,
            -1234.567,
            999999.995,
            1e9,
            1e21,
            0.00005,
        ] {
            let tpl = format!(
                "#import \"/i3cm.typ\": *\n#money({v:?}, currency: \"EUR\") | #number({v:?}, decimals: 3)"
            );
            let o = Options {
                locale: loc.into(),
                ..opts()
            };
            let got = render_text(&tpl, &json!({}), &Assets::new(), &o)
                .unwrap()
                .join("");
            let want_m = money(v, "EUR", &l);
            let want_n = number(v, 3, &l);
            // Layout may split text into several items; compare without spaces.
            let squash = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>();
            assert!(
                squash(&got).contains(&squash(&want_m)),
                "{loc} {v}: {got} vs {want_m}"
            );
            assert!(
                squash(&got).contains(&squash(&want_n)),
                "{loc} {v}: {got} vs {want_n}"
            );
        }
    }
}

#[test]
fn image_from_assets() {
    let n = count_images(
        "#image(\"logo.png\", width: 40mm)",
        &json!({}),
        &logo(),
        &opts(),
    )
    .unwrap();
    assert_eq!(n, 1);
}

#[test]
fn pdf_and_pdf_a() {
    let tpl = "#set document(title: \"T\")\n#import \"/i3cm.typ\": data\n#data.x";
    let r = render(tpl, &json!({"x": "Text"}), &Assets::new(), &opts()).unwrap();
    assert!(r.pdf.starts_with(b"%PDF-"));
    assert_eq!(r.pages, 1);
    let a = Options {
        pdf_standard: Some("a-3b".into()),
        ..opts()
    };
    let r = render(tpl, &json!({"x": "Text"}), &Assets::new(), &a).unwrap();
    let s = String::from_utf8_lossy(&r.pdf);
    assert!(s.contains("pdfaid"), "PDF/A metadata expected");
}

#[test]
fn output_is_deterministic() {
    let tpl = "#import \"/i3cm.typ\": data\n#data.x #datetime.today().display()";
    let a = render(tpl, &json!({"x": 1}), &Assets::new(), &opts())
        .unwrap()
        .pdf;
    let b = render(tpl, &json!({"x": 1}), &Assets::new(), &opts())
        .unwrap()
        .pdf;
    assert_eq!(a, b);
}

#[test]
fn compile_errors_name_the_line() {
    let e = render(
        "Zeile eins\n#data.missing",
        &json!({}),
        &Assets::new(),
        &opts(),
    )
    .unwrap_err();
    assert_eq!(e.id, "template.compile_failed");
    assert!(e.description.contains("main.typ:2:"), "{}", e.description);
}

#[test]
fn no_packages() {
    let e = render(
        "#import \"@preview/oxifmt:0.2.1\": strfmt",
        &json!({}),
        &Assets::new(),
        &opts(),
    )
    .unwrap_err();
    assert_eq!(e.id, "template.compile_failed");
}

#[test]
fn no_plugins() {
    // Refused by content, whatever the asset is called.
    for name in ["evil.wasm", "evil.WASM", "x.bin", "logo.png"] {
        let mut a = Assets::new();
        a.insert(name.into(), b"\0asm\x01\0\0\0".to_vec());
        let tpl = format!("#let p = plugin(\"{name}\")");
        let e = render(&tpl, &json!({}), &a, &opts()).unwrap_err();
        assert_eq!(e.id, "template.bad_asset", "{name}");
    }
}

#[test]
fn no_plugins_from_bytes() {
    // The minimal WebAssembly module, built inside the template.
    for call in ["plugin", "std.plugin"] {
        let tpl = format!("#let p = {call}(bytes((0, 97, 115, 109, 1, 0, 0, 0)))");
        let e = render(&tpl, &json!({}), &Assets::new(), &opts()).unwrap_err();
        assert_eq!(e.id, "template.compile_failed", "{call}");
    }
}

#[test]
fn date_helper_checks_the_date() {
    let e = render(
        "#import \"/i3cm.typ\": date\n#date(\"2026-02-31\")",
        &json!({}),
        &Assets::new(),
        &opts(),
    )
    .unwrap_err();
    assert!(e.description.contains("no such day"), "{}", e.description);
}

#[test]
fn locale_tags_are_read_like_in_rust() {
    use i3cm_templates::format::{Locale, number};
    for loc in ["de-CH-1996", "den", "de_AT", "fr-CA"] {
        let o = Options {
            locale: loc.into(),
            ..opts()
        };
        let got = render_text(
            "#import \"/i3cm.typ\": number\n#number(1234.5)",
            &json!({}),
            &Assets::new(),
            &o,
        )
        .unwrap()
        .join("");
        let want = number(1234.5, 2, &Locale::parse(loc));
        let squash = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>();
        assert_eq!(squash(&got), squash(&want), "{loc}");
    }
}

#[test]
fn template_size_limit_holds_for_every_entry_point() {
    let o = Options {
        limits: i3cm_templates::Limits {
            max_template_bytes: 10,
            ..Default::default()
        },
        ..opts()
    };
    let big = "x".repeat(100);
    assert_eq!(
        render(&big, &json!({}), &Assets::new(), &o).unwrap_err().id,
        "template.too_large"
    );
    assert_eq!(
        render_text(&big, &json!({}), &Assets::new(), &o)
            .unwrap_err()
            .id,
        "template.too_large"
    );
    assert_eq!(
        count_images(&big, &json!({}), &Assets::new(), &o)
            .unwrap_err()
            .id,
        "template.too_large"
    );
}

#[test]
fn no_host_files() {
    for path in ["/etc/passwd", "../../etc/passwd", "/proc/self/environ"] {
        let tpl = format!("#read(\"{path}\")");
        assert!(
            render(&tpl, &json!({}), &Assets::new(), &opts()).is_err(),
            "{path}"
        );
    }
}

#[test]
fn page_limit() {
    let o = Options {
        limits: i3cm_templates::Limits {
            max_pages: 3,
            ..Default::default()
        },
        ..opts()
    };
    let e = render(
        "#for i in range(10) [x #pagebreak()]",
        &json!({}),
        &Assets::new(),
        &o,
    )
    .unwrap_err();
    assert_eq!(e.id, "template.too_many_pages");
}

#[test]
fn tenant_font_from_assets() {
    // Any font file among the assets becomes available; here one of Typst's own fonts under
    // another name stands in for a tenant's font.
    let font = typst_assets::fonts().next().unwrap().to_vec();
    let mut a = Assets::new();
    a.insert("fonts/brand.otf".into(), font);
    assert!(render("Text", &json!({}), &a, &opts()).is_ok());
    let mut bad = Assets::new();
    bad.insert("broken.ttf".into(), b"not a font".to_vec());
    assert_eq!(
        render("Text", &json!({}), &bad, &opts()).unwrap_err().id,
        "template.bad_font"
    );
}

#[test]
fn example_letter_and_invoice() {
    for name in ["letter", "invoice"] {
        let tpl = std::fs::read_to_string(format!("examples/typst/{name}.typ")).unwrap();
        let data: serde_json::Value =
            serde_json::from_slice(&std::fs::read(format!("examples/data/{name}.json")).unwrap())
                .unwrap();
        let r = render(&tpl, &data, &logo(), &opts()).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(r.pdf.starts_with(b"%PDF-"));
        let t = render_text(&tpl, &data, &logo(), &opts())
            .unwrap()
            .join(" ");
        if name == "invoice" {
            for want in [
                "R-2026-0815",
                "850,00",
                "1.447,04",
                "Filtersatz",
                "29.11.2026",
            ] {
                assert!(t.contains(want), "{want} missing in {t}");
            }
        } else {
            assert!(t.contains("Mustermann") && t.contains("November"), "{t}");
        }
    }
}

#[test]
fn impossible_today_is_an_error_not_a_panic() {
    for today in ["2026-02-31", "2026-13-01", "nonsense"] {
        let o = Options {
            today: today.into(),
            ..opts()
        };
        let e = render("x", &json!({}), &Assets::new(), &o).unwrap_err();
        assert_eq!(e.id, "template.bad_option", "{today}");
    }
}

#[test]
fn asset_names_must_be_plain_relative_paths() {
    for name in [
        "../data.json",
        "a/../main.typ",
        "/main.typ",
        "//x.png",
        "a\\b.png",
        "./x.png",
        "",
        "a//b.png",
    ] {
        let mut a = Assets::new();
        a.insert(name.into(), b"x".to_vec());
        let e = render("x", &json!({}), &a, &opts()).unwrap_err();
        assert_eq!(e.id, "template.bad_asset", "{name:?}");
    }
    let mut a = Assets::new();
    a.insert("data.json".into(), b"{}".to_vec());
    assert_eq!(
        render("x", &json!({}), &a, &opts()).unwrap_err().id,
        "template.bad_asset"
    );
}

#[test]
fn number_decimals_are_bounded() {
    let e = render(
        "#import \"/i3cm.typ\": number\n#number(1, decimals: 100000000)",
        &json!({}),
        &Assets::new(),
        &opts(),
    )
    .unwrap_err();
    assert!(
        e.description.contains("decimals must be 0 to 10"),
        "{}",
        e.description
    );
}
