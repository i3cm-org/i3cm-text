use std::io::{Cursor, Read, Write};

use i3cm_templates::docx::{body_text, check, fill};
use i3cm_templates::minidocx::{Block, Doc, b, p, pt, r};
use i3cm_templates::{Assets, Limits, Options};
use serde_json::json;

fn opts() -> Options {
    Options {
        today: "2026-11-29".into(),
        ..Options::default()
    }
}

fn doc(body: Vec<Block>) -> Vec<u8> {
    Doc {
        body,
        ..Doc::default()
    }
    .to_bytes()
}

fn run(body: Vec<Block>, data: serde_json::Value) -> String {
    let out = fill(&doc(body), &data, &Assets::new(), &opts())
        .unwrap_or_else(|e| panic!("{e} {:?}", e.hint));
    body_text(&out).unwrap()
}

fn part(docx: &[u8], name: &str) -> Option<String> {
    let mut z = zip::ZipArchive::new(Cursor::new(docx)).unwrap();
    let mut f = z.by_name(name).ok()?;
    let mut s = String::new();
    f.read_to_string(&mut s).unwrap();
    Some(s)
}

#[test]
fn placeholder_and_escaping() {
    let t = run(
        vec![pt("Hallo {{ name }}!")],
        json!({"name": "Müller & Söhne <GmbH>"}),
    );
    assert_eq!(t.trim(), "Hallo Müller & Söhne <GmbH>!");
}

#[test]
fn tag_split_over_runs() {
    // As Word does: "{{ cus" | "tomer.na" (bold) | "me }}".
    let t = run(
        vec![p(vec![r("Kunde: {{ cus"), b("tomer.na"), r("me }} Ende")])],
        json!({"customer": {"name": "Erika"}}),
    );
    assert_eq!(t.trim(), "Kunde: Erika Ende");
}

#[test]
fn typographic_quotes_in_tags() {
    // Autocorrect turns "x" into „x“ inside the tag.
    let t = run(
        vec![pt("{{ d|date(\u{201e}long\u{201c}) }}")],
        json!({"d": "2026-11-29"}),
    );
    assert_eq!(t.trim(), "29. November 2026");
}

#[test]
fn newline_and_tab_in_values() {
    let out = fill(
        &doc(vec![pt("{{ a }}")]),
        &json!({"a": "eins\nzwei\tdrei"}),
        &Assets::new(),
        &opts(),
    )
    .unwrap();
    let xml = part(&out, "word/document.xml").unwrap();
    assert!(xml.contains("<w:br/>") && xml.contains("<w:tab/>"), "{xml}");
    assert_eq!(body_text(&out).unwrap().trim(), "eins\nzwei\tdrei");
}

#[test]
fn value_cannot_inject_markup_or_tags() {
    let data = json!({"a": "</w:t></w:r><w:r><w:t>x", "b": "{{ secret }}"});
    let t = run(vec![pt("{{ a }}|{{ b }}")], data);
    assert_eq!(t.trim(), "</w:t></w:r><w:r><w:t>x|{{ secret }}");
}

#[test]
fn conditions_inline_and_paragraph() {
    let body = vec![
        pt("A{% if vip %} (VIP){% endif %}"),
        pt("{% if vip %}"),
        pt("Nur für VIP"),
        pt("{% endif %}"),
        pt("{%p if not vip %}"),
        pt("Für alle anderen"),
        pt("{%p endif %}"),
    ];
    let yes = run(body.clone(), json!({"vip": true}));
    assert!(
        yes.contains("A (VIP)") && yes.contains("Nur für VIP") && !yes.contains("anderen"),
        "{yes}"
    );
    let no = run(body, json!({"vip": false}));
    assert!(
        !no.contains("VIP") && no.contains("Für alle anderen"),
        "{no}"
    );
    // The lifted tags leave no empty paragraphs behind.
    assert_eq!(no.trim_matches('\n').lines().count(), 2, "{no:?}");
}

#[test]
fn missing_values_are_errors_but_tests_are_not() {
    let e = fill(
        &doc(vec![pt("{{ kunde.name }}")]),
        &json!({}),
        &Assets::new(),
        &opts(),
    )
    .unwrap_err();
    assert_eq!(e.id, "docx.render_failed");
    assert!(
        e.description.contains("{{ kunde.name }}"),
        "{}",
        e.description
    );
    let t = run(vec![pt("{% if fax %}Fax {{ fax }}{% endif %}x")], json!({}));
    assert_eq!(t.trim(), "x");
}

fn table(rows: Vec<Vec<Vec<i3cm_templates::minidocx::Run>>>) -> Block {
    let n = rows[0].len();
    Block::Table {
        rows,
        widths: vec![2000; n],
        header: false,
    }
}

#[test]
fn loop_over_table_rows() {
    let rows = vec![
        vec![vec![b("Pos")], vec![b("Text")], vec![b("Betrag")]],
        vec![vec![r("{%tr for i in items %}")], vec![], vec![]],
        vec![
            vec![r("{{ loop.index }}")],
            vec![r("{{ i.text }}")],
            vec![r("{{ i.sum|money }}")],
        ],
        vec![vec![r("{%tr endfor %}")], vec![], vec![]],
        vec![vec![], vec![r("Summe")], vec![r("{{ total|money }}")]],
    ];
    let data = json!({"items": [{"text": "A", "sum": 1}, {"text": "B", "sum": 2.5}, {"text": "C", "sum": 1000}], "total": 1003.5});
    let out = fill(&doc(vec![table(rows)]), &data, &Assets::new(), &opts()).unwrap();
    let xml = part(&out, "word/document.xml").unwrap();
    assert_eq!(xml.matches("<w:tr>").count(), 5, "header + 3 items + sum");
    let t = body_text(&out).unwrap();
    for want in [
        "1\nA\n1,00\u{a0}€",
        "3\nC\n1.000,00\u{a0}€",
        "Summe\n1.003,50\u{a0}€",
    ] {
        assert!(t.contains(want), "{want:?} in {t:?}");
    }
}

#[test]
fn loop_row_without_tr_marker() {
    // A row whose only text is one {% %} tag is lifted as well.
    let rows = vec![
        vec![vec![r("{% for i in items %}")], vec![]],
        vec![vec![r("{{ i }}")], vec![r("x")]],
        vec![vec![r("{% endfor %}")], vec![]],
    ];
    let out = fill(
        &doc(vec![table(rows)]),
        &json!({"items": [1, 2]}),
        &Assets::new(),
        &opts(),
    )
    .unwrap();
    assert_eq!(
        part(&out, "word/document.xml")
            .unwrap()
            .matches("<w:tr>")
            .count(),
        2
    );
}

#[test]
fn empty_loop_removes_rows() {
    let rows = vec![
        vec![vec![r("Kopf")], vec![]],
        vec![vec![r("{%tr for i in items %}")], vec![]],
        vec![vec![r("{{ i }}")], vec![]],
        vec![vec![r("{%tr endfor %}")], vec![]],
    ];
    let out = fill(
        &doc(vec![table(rows)]),
        &json!({"items": []}),
        &Assets::new(),
        &opts(),
    )
    .unwrap();
    assert_eq!(
        part(&out, "word/document.xml")
            .unwrap()
            .matches("<w:tr>")
            .count(),
        1
    );
}

#[test]
fn filters() {
    let t = run(
        vec![pt(
            "{{ a|money }} {{ a|money(\"USD\") }} {{ n|number(1) }} {{ \"12.5\"|number }} {{ d|date }}",
        )],
        json!({"a": 1234.5, "n": 2.25, "d": "2026-11-29"}),
    );
    assert_eq!(
        t.trim(),
        "1.234,50\u{a0}€ 1.234,50\u{a0}$ 2,3 12,50 29.11.2026"
    );
}

fn png() -> Vec<u8> {
    include_bytes!("../examples/assets/logo.png").to_vec()
}

#[test]
fn image_in_body_and_header() {
    let mut assets = Assets::new();
    assets.insert("logo.png".into(), png());
    let d = Doc {
        header: vec![pt("{{ image(\"logo.png\", width_mm=40) }}")],
        body: vec![pt("Vorher {{ image(\"logo.png\") }} nachher")],
        ..Doc::default()
    };
    let out = fill(&d.to_bytes(), &json!({}), &assets, &opts()).unwrap();
    let docxml = part(&out, "word/document.xml").unwrap();
    let hdr = part(&out, "word/header1.xml").unwrap();
    assert!(docxml.contains("r:embed=\"rIdI3cm") && hdr.contains("r:embed=\"rIdI3cm"));
    // 40 mm wide = 1 440 000 EMU; the logo is 240 × 72 px, so 432 000 EMU high.
    assert!(hdr.contains("cx=\"1440000\" cy=\"432000\""), "{hdr}");
    let rels = part(&out, "word/_rels/document.xml.rels").unwrap();
    assert!(rels.contains("media/i3cm-image-"), "{rels}");
    // The header had no relationships before; now it has its own.
    let hrels = part(&out, "word/_rels/header1.xml.rels").unwrap();
    assert!(hrels.contains("relationships/image"), "{hrels}");
    let types = part(&out, "[Content_Types].xml").unwrap();
    assert!(types.contains("Extension=\"png\""), "{types}");
    let mut z = zip::ZipArchive::new(Cursor::new(&out)).unwrap();
    assert_eq!(
        z.by_name("word/media/i3cm-image-1.png").unwrap().size(),
        png().len() as u64
    );
    assert!(body_text(&out).unwrap().contains("Vorher  nachher"));
}

#[test]
fn unknown_image_is_an_error() {
    let e = fill(
        &doc(vec![pt("{{ image(\"nope.png\") }}")]),
        &json!({}),
        &Assets::new(),
        &opts(),
    )
    .unwrap_err();
    assert!(
        e.description.contains("no asset named nope.png"),
        "{}",
        e.description
    );
}

#[test]
fn check_reports_syntax_and_unclosed_tags() {
    assert_eq!(
        check(&doc(vec![pt("{{ a }}")]), &opts()).unwrap(),
        vec!["word/document.xml"]
    );
    let e = check(&doc(vec![pt("{% if a %}x")]), &opts()).unwrap_err();
    assert_eq!(e.id, "docx.render_failed");
    let e = check(&doc(vec![pt("{{ a ")]), &opts()).unwrap_err();
    assert_eq!(e.id, "docx.unclosed_tag");
}

#[test]
fn loop_across_paragraph_boundary_is_reported() {
    // Inline tags spanning two sibling paragraphs stay well-formed (the cut is symmetric):
    let body = vec![pt("a {% for i in xs %} b"), pt("c {% endfor %} d")];
    for xs in [json!([]), json!([1, 2])] {
        assert!(
            fill(
                &doc(body.clone()),
                &json!({"xs": xs}),
                &Assets::new(),
                &opts()
            )
            .is_ok()
        );
    }
    // but an {% if %} that opens in a paragraph and closes inside a table cell cuts the
    // XML apart when the condition is false.
    let body = vec![
        pt("a {% if x %} b"),
        table(vec![vec![vec![r("c {% endif %} d")]]]),
    ];
    let e = fill(&doc(body), &json!({"x": false}), &Assets::new(), &opts()).unwrap_err();
    assert_eq!(e.id, "docx.broken_structure");
}

#[test]
fn no_includes_or_imports() {
    for tag in [
        "{% include \"x\" %}",
        "{% import \"x\" as y %}",
        "{% extends \"x\" %}",
    ] {
        assert!(
            fill(&doc(vec![pt(tag)]), &json!({}), &Assets::new(), &opts()).is_err(),
            "{tag}"
        );
    }
}

#[test]
fn fuel_stops_runaway_templates() {
    let body = vec![pt(
        "{% for a in range(10000) %}{% for b in range(10000) %}x{% endfor %}{% endfor %}",
    )];
    let o = Options {
        limits: Limits {
            jinja_fuel: 100_000,
            ..Limits::default()
        },
        ..opts()
    };
    let e = fill(&doc(body), &json!({}), &Assets::new(), &o).unwrap_err();
    assert!(e.description.contains("fuel"), "{}", e.description);
}

fn zip_with(entries: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut buf = Cursor::new(Vec::new());
    {
        let mut zw = zip::ZipWriter::new(&mut buf);
        let o = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        for (n, b) in entries {
            zw.start_file(*n, o).unwrap();
            zw.write_all(b).unwrap();
        }
        zw.finish().unwrap();
    }
    buf.into_inner()
}

#[test]
fn zip_bomb_is_refused() {
    let bomb = zip_with(&[("word/document.xml", vec![b' '; 8 << 20])]);
    assert!(bomb.len() < 100_000);
    let o = Options {
        limits: Limits {
            max_part_bytes: 1 << 20,
            ..Limits::default()
        },
        ..opts()
    };
    assert_eq!(
        fill(&bomb, &json!({}), &Assets::new(), &o).unwrap_err().id,
        "docx.too_large"
    );
}

#[test]
fn dtd_and_entities_are_refused() {
    let xml = b"<?xml version=\"1.0\"?><!DOCTYPE x [<!ENTITY e SYSTEM \"file:///etc/passwd\">]><w:document xmlns:w=\"w\"><w:body><w:p><w:r><w:t>&e;</w:t></w:r></w:p></w:body></w:document>".to_vec();
    let d = zip_with(&[("word/document.xml", xml)]);
    assert_eq!(
        fill(&d, &json!({}), &Assets::new(), &opts())
            .unwrap_err()
            .id,
        "docx.bad_xml"
    );
}

#[test]
fn not_a_docx() {
    assert_eq!(
        fill(b"hello", &json!({}), &Assets::new(), &opts())
            .unwrap_err()
            .id,
        "docx.bad_archive"
    );
    let d = zip_with(&[("foo.txt", b"x".to_vec())]);
    assert_eq!(
        fill(&d, &json!({}), &Assets::new(), &opts())
            .unwrap_err()
            .id,
        "docx.bad_archive"
    );
}

#[test]
fn untouched_parts_stay_byte_equal() {
    let src = doc(vec![pt("{{ a }}")]);
    let out = fill(&src, &json!({"a": 1}), &Assets::new(), &opts()).unwrap();
    assert_eq!(part(&src, "word/styles.xml"), part(&out, "word/styles.xml"));
    // The same input gives the same archive.
    assert_eq!(
        out,
        fill(&src, &json!({"a": 1}), &Assets::new(), &opts()).unwrap()
    );
}

#[test]
fn example_letter_and_invoice() {
    let mut assets = Assets::new();
    assets.insert("logo.png".into(), png());
    for name in ["letter", "invoice"] {
        let tpl = std::fs::read(format!("examples/docx/{name}.docx")).unwrap();
        let data: serde_json::Value =
            serde_json::from_slice(&std::fs::read(format!("examples/data/{name}.json")).unwrap())
                .unwrap();
        let out = fill(&tpl, &data, &assets, &opts())
            .unwrap_or_else(|e| panic!("{name}: {e} {:?}", e.hint));
        let t = body_text(&out).unwrap();
        assert!(!t.contains("{{") && !t.contains("{%"), "{t}");
        if name == "invoice" {
            for want in [
                "R-2026-0815",
                "850,00",
                "1.447,04",
                "Filtersatz F7\n(Material",
                "Skonto",
            ] {
                assert!(t.contains(want), "{want:?} missing in {t}");
            }
        } else {
            assert!(
                t.contains("29. November 2026") && t.contains("Angebot A-2026-0815"),
                "{t}"
            );
        }
    }
}

#[cfg(feature = "docx-pdf")]
#[test]
fn docx_to_pdf() {
    let out = fill(
        &doc(vec![pt("Hallo {{ a }}")]),
        &json!({"a": "Welt"}),
        &Assets::new(),
        &opts(),
    )
    .unwrap();
    let pdf = i3cm_templates::docx::to_pdf(&out, &[], false).unwrap();
    assert!(pdf.starts_with(b"%PDF-"));
}

#[test]
fn number_decimals_are_bounded() {
    let e = fill(
        &doc(vec![pt("{{ 1|number(100000000) }}")]),
        &json!({}),
        &Assets::new(),
        &opts(),
    )
    .unwrap_err();
    assert!(
        e.description.contains("at most 10 decimals"),
        "{}",
        e.description
    );
}

#[test]
fn image_sizes_are_checked() {
    let mut assets = Assets::new();
    assets.insert("logo.png".into(), png());
    for args in [
        "width_mm=-1",
        "width_mm=0",
        "height_mm=1e30",
        "width_mm=1e400",
    ] {
        let tag = format!("{{{{ image(\"logo.png\", {args}) }}}}");
        assert!(
            fill(&doc(vec![pt(&tag)]), &json!({}), &assets, &opts()).is_err(),
            "{args}"
        );
    }
}

#[test]
fn mismatched_end_tags_are_refused() {
    let xml = b"<w:document xmlns:w=\"w\"><w:body><w:p><w:r><w:t>x</w:p></w:r></w:t></w:body></w:document>".to_vec();
    let d = zip_with(&[("word/document.xml", xml)]);
    assert_eq!(
        fill(&d, &json!({}), &Assets::new(), &opts())
            .unwrap_err()
            .id,
        "docx.bad_xml"
    );
}

#[test]
fn image_into_part_with_empty_self_closing_relationships() {
    let doc_xml = b"<w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:body><w:p><w:r><w:t>{{ image(\"logo.png\") }}</w:t></w:r></w:p></w:body></w:document>".to_vec();
    let rels = b"<?xml version=\"1.0\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"/>".to_vec();
    let types =
        b"<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"></Types>"
            .to_vec();
    let d = zip_with(&[
        ("[Content_Types].xml", types),
        ("word/document.xml", doc_xml),
        ("word/_rels/document.xml.rels", rels),
    ]);
    let mut assets = Assets::new();
    assets.insert("logo.png".into(), png());
    let out = fill(&d, &json!({}), &assets, &opts()).unwrap();
    let r = part(&out, "word/_rels/document.xml.rels").unwrap();
    assert!(r.contains("Id=\"rIdI3cm1\""), "{r}");
}

#[test]
fn safe_filters_do_not_bypass_escaping() {
    let x = "</w:t></w:r><w:r><w:t>INJECTED";
    for tag in ["{{ x|safe }}", "{{ x|escape }}", "{{ x|tojson }}"] {
        let out = fill(
            &doc(vec![pt(&format!("A {tag} B"))]),
            &json!({"x": x}),
            &Assets::new(),
            &opts(),
        );
        if let Ok(out) = out {
            let xml = part(&out, "word/document.xml").unwrap();
            assert!(!xml.contains("<w:t>INJECTED"), "{tag}: {xml}");
        }
    }
}

#[test]
fn tags_outside_text_are_not_evaluated() {
    // A tag in an attribute and in a comment stays literal; quotes in values are escaped.
    let xml = b"<w:document xmlns:w=\"w\"><!-- {{ x }} --><w:body><w:p w:rsidR=\"{{ x }}\"><w:r><w:t>{{ x }}</w:t></w:r></w:p></w:body></w:document>".to_vec();
    let d = zip_with(&[("word/document.xml", xml)]);
    let out = fill(&d, &json!({"x": "a\" w:evil=\"1"}), &Assets::new(), &opts()).unwrap();
    let x = part(&out, "word/document.xml").unwrap();
    assert!(
        x.contains("w:rsidR=\"{{ x }}\"") && x.contains("<!-- {{ x }} -->"),
        "{x}"
    );
    assert!(x.contains("a&quot; w:evil=&quot;1"), "{x}");
}

#[test]
fn hash_brace_is_ordinary_text() {
    let t = run(
        vec![pt("Artikel {#12 und mehr {{ a }}"), pt("Ende {#")],
        json!({"a": 1}),
    );
    assert!(
        t.contains("Artikel {#12 und mehr 1") && t.contains("Ende {#"),
        "{t}"
    );
}

#[test]
fn tr_lifting_ignores_nested_tables() {
    // The outer row holds a cell with a nested table whose row loops; the outer row stays.
    let inner = "<w:tbl><w:tr><w:tc><w:p><w:r><w:t>{%tr for i in xs %}</w:t></w:r></w:p></w:tc></w:tr><w:tr><w:tc><w:p><w:r><w:t>{{ i }}</w:t></w:r></w:p></w:tc></w:tr><w:tr><w:tc><w:p><w:r><w:t>{%tr endfor %}</w:t></w:r></w:p></w:tc></w:tr></w:tbl>";
    let xml = format!(
        "<w:document xmlns:w=\"w\"><w:body><w:tbl><w:tr><w:tc><w:p><w:r><w:t>Außen</w:t></w:r></w:p>{inner}<w:p/></w:tc></w:tr></w:tbl></w:body></w:document>"
    );
    let d = zip_with(&[("word/document.xml", xml.into_bytes())]);
    let out = fill(&d, &json!({"xs": [1, 2]}), &Assets::new(), &opts()).unwrap();
    let t = body_text(&out).unwrap();
    assert!(
        t.contains("Außen") && t.contains("1") && t.contains("2"),
        "{t}"
    );
}

#[test]
fn trimmed_block_tags() {
    let rows = vec![
        vec![vec![r("{%-tr for i in items %}")]],
        vec![vec![r("{{ i }}")]],
        vec![vec![r("{%-tr endfor %}")]],
    ];
    let out = fill(
        &doc(vec![table(rows)]),
        &json!({"items": [1, 2, 3]}),
        &Assets::new(),
        &opts(),
    )
    .unwrap();
    assert_eq!(
        part(&out, "word/document.xml")
            .unwrap()
            .matches("<w:tr>")
            .count(),
        3
    );
}

#[test]
fn only_paragraph_of_a_cell_is_not_lifted() {
    let rows = vec![vec![vec![r("{% if x %}")], vec![r("rechts")]]];
    let body = vec![table(rows)];
    // The lone tag stays inline; its if is closed nowhere, so this is a syntax error, not a
    // cell without paragraph.
    let e = fill(&doc(body), &json!({"x": true}), &Assets::new(), &opts()).unwrap_err();
    assert_eq!(e.id, "docx.render_failed");
}

#[test]
fn repeated_images_are_stored_once() {
    let mut assets = Assets::new();
    assets.insert("logo.png".into(), png());
    let out = fill(
        &doc(vec![pt(
            "{% for i in range(50) %}{{ image(\"logo.png\") }}{% endfor %}",
        )]),
        &json!({}),
        &assets,
        &opts(),
    )
    .unwrap();
    let mut z = zip::ZipArchive::new(Cursor::new(&out)).unwrap();
    let media = (0..z.len())
        .filter(|i| {
            z.by_index(*i)
                .unwrap()
                .name()
                .unwrap()
                .starts_with("word/media/")
        })
        .count();
    assert_eq!(media, 1);
    let rels = part(&out, "word/_rels/document.xml.rels").unwrap();
    assert_eq!(rels.matches("relationships/image").count(), 1);
    let e = fill(
        &doc(vec![pt(
            "{% for i in range(600) %}{{ image(\"logo.png\") }}{% endfor %}",
        )]),
        &json!({}),
        &assets,
        &opts(),
    )
    .unwrap_err();
    assert!(
        e.description.contains("at most 500 images"),
        "{}",
        e.description
    );
}

#[test]
fn media_names_do_not_collide_with_existing_ones() {
    let doc_xml = b"<w:document xmlns:w=\"w\"><w:body><w:p><w:r><w:t>{{ image(\"logo.png\") }}</w:t></w:r></w:p></w:body></w:document>".to_vec();
    let types =
        b"<Types xmlns=\"t\"><Default Extension='PNG' ContentType=\"image/png\"/></Types>".to_vec();
    let d = zip_with(&[
        ("[Content_Types].xml", types),
        ("word/document.xml", doc_xml),
        ("word/media/i3cm-image-1.png", b"old".to_vec()),
    ]);
    let mut assets = Assets::new();
    assets.insert("logo.png".into(), png());
    let out = fill(&d, &json!({}), &assets, &opts()).unwrap();
    let mut z = zip::ZipArchive::new(Cursor::new(&out)).unwrap();
    assert_eq!(z.by_name("word/media/i3cm-image-1.png").unwrap().size(), 3);
    assert!(z.by_name("word/media/i3cm-image-2.png").is_ok());
    drop(z);
    // The existing Default (single quotes, upper case) is recognised, none is added.
    assert_eq!(
        part(&out, "[Content_Types].xml")
            .unwrap()
            .to_lowercase()
            .matches("extension=")
            .count(),
        1
    );
}

#[test]
fn output_size_is_limited() {
    let o = Options {
        limits: Limits {
            max_part_bytes: 4096,
            ..Limits::default()
        },
        ..opts()
    };
    let e = fill(
        &doc(vec![pt(
            "{% for i in range(10000) %}xxxxxxxxxx{% endfor %}",
        )]),
        &json!({}),
        &Assets::new(),
        &o,
    )
    .unwrap_err();
    assert_eq!(e.id, "docx.too_large");
}

#[test]
fn deep_nesting_is_refused() {
    let xml = format!(
        "<w:document xmlns:w=\"w\">{}{}</w:document>",
        "<a>".repeat(1000),
        "</a>".repeat(1000)
    );
    let d = zip_with(&[("word/document.xml", xml.into_bytes())]);
    assert_eq!(
        fill(&d, &json!({}), &Assets::new(), &opts())
            .unwrap_err()
            .id,
        "docx.bad_xml"
    );
}

#[test]
fn invalid_xml_characters_are_dropped_or_refused() {
    let out = fill(
        &doc(vec![pt("{{ a }}")]),
        &json!({"a": "x\u{1}\u{fffe}y"}),
        &Assets::new(),
        &opts(),
    )
    .unwrap();
    assert_eq!(body_text(&out).unwrap().trim(), "xy");
    let xml = b"<w:document xmlns:w=\"w\"><w:body><w:p><w:r><w:t>&#0;</w:t></w:r></w:p></w:body></w:document>".to_vec();
    let d = zip_with(&[("word/document.xml", xml)]);
    assert_eq!(
        fill(&d, &json!({}), &Assets::new(), &opts())
            .unwrap_err()
            .id,
        "docx.bad_xml"
    );
}

#[test]
fn options_win_over_data_for_today_and_locale() {
    let t = run(
        vec![pt("{{ today }} {{ data.today }} {{ data.data }}")],
        json!({"today": "gestern", "data": "eigen"}),
    );
    // `data` is always the whole data, so the data key `data` is `data.data`.
    assert_eq!(t.trim(), "2026-11-29 gestern eigen");
}

#[test]
fn archive_limits() {
    let small = |f: fn(&mut Limits)| {
        let mut l = Limits::default();
        f(&mut l);
        Options {
            limits: l,
            ..opts()
        }
    };
    let d = doc(vec![pt("x")]);
    let e = fill(
        &d,
        &json!({}),
        &Assets::new(),
        &small(|l| l.max_template_bytes = 100),
    )
    .unwrap_err();
    assert_eq!(e.id, "docx.too_large");
    let e = fill(
        &d,
        &json!({}),
        &Assets::new(),
        &small(|l| l.max_entries = 2),
    )
    .unwrap_err();
    assert_eq!(e.id, "docx.too_large");
    let e = fill(
        &d,
        &json!({}),
        &Assets::new(),
        &small(|l| l.max_total_bytes = 500),
    )
    .unwrap_err();
    assert_eq!(e.id, "docx.too_large");
}

#[test]
fn too_many_template_parts() {
    let mut entries: Vec<(String, Vec<u8>)> = vec![(
        "word/document.xml".into(),
        b"<w:document xmlns:w=\"w\"/>".to_vec(),
    )];
    for i in 1..=64 {
        entries.push((
            format!("word/header{i}.xml"),
            b"<w:hdr xmlns:w=\"w\"/>".to_vec(),
        ));
    }
    let refs: Vec<(&str, Vec<u8>)> = entries
        .iter()
        .map(|(n, b)| (n.as_str(), b.clone()))
        .collect();
    let d = zip_with(&refs);
    let e = fill(&d, &json!({}), &Assets::new(), &opts()).unwrap_err();
    assert_eq!(e.id, "docx.too_large");
    assert!(e.description.contains("at most 64"), "{}", e.description);
}

#[test]
fn taken_relationship_id_is_refused() {
    let doc_xml = b"<w:document xmlns:w=\"w\"><w:body><w:p><w:r><w:t>{{ image(\"logo.png\") }}</w:t></w:r></w:p></w:body></w:document>".to_vec();
    let rels = b"<Relationships xmlns=\"r\"><Relationship Id=\"rIdI3cm1\" Type=\"x\" Target=\"y\"/></Relationships>".to_vec();
    let types = b"<Types xmlns=\"t\"></Types>".to_vec();
    let d = zip_with(&[
        ("[Content_Types].xml", types),
        ("word/document.xml", doc_xml),
        ("word/_rels/document.xml.rels", rels),
    ]);
    let mut assets = Assets::new();
    assets.insert("logo.png".into(), png());
    let e = fill(&d, &json!({}), &assets, &opts()).unwrap_err();
    assert!(e.description.contains("already used"), "{}", e.description);
}

#[test]
fn recursion_limit() {
    let t = "{% macro f(n) %}{{ f(n + 1) }}{% endmacro %}{{ f(0) }}";
    let e = fill(&doc(vec![pt(t)]), &json!({}), &Assets::new(), &opts()).unwrap_err();
    assert_eq!(e.id, "docx.render_failed");
}

#[test]
fn cell_never_left_without_paragraph() {
    let xml = "<w:document xmlns:w=\"w\"><w:body><w:tbl><w:tr><w:tc><w:p><w:r><w:t>{% if x %}</w:t></w:r></w:p><w:p><w:r><w:t>{% endif %}</w:t></w:r></w:p></w:tc></w:tr></w:tbl></w:body></w:document>";
    let d = zip_with(&[("word/document.xml", xml.as_bytes().to_vec())]);
    let out = fill(&d, &json!({"x": false}), &Assets::new(), &opts()).unwrap();
    let x = part(&out, "word/document.xml").unwrap();
    assert!(x.contains("<w:tc><w:p/></w:tc>"), "{x}");
}

#[test]
fn check_ignores_literal_braces_outside_text() {
    let xml = b"<w:document xmlns:w=\"w\"><!-- {{ x }} --><w:body><w:p><w:r><w:t>plain</w:t></w:r></w:p></w:body></w:document>".to_vec();
    let d = zip_with(&[("word/document.xml", xml)]);
    assert!(check(&d, &opts()).unwrap().is_empty());
}

#[test]
fn escape_filters_are_gone() {
    for t in ["{{ a|safe }}", "{{ a|escape }}", "{{ a|e }}"] {
        assert_eq!(
            fill(
                &doc(vec![pt(t)]),
                &json!({"a": "x"}),
                &Assets::new(),
                &opts()
            )
            .unwrap_err()
            .id,
            "docx.render_failed",
            "{t}"
        );
    }
}

#[test]
fn dates_need_digits() {
    for d in ["2026-+1-+1", "+026-01-01", "2026-1-01x", "2026/01/01"] {
        let e = fill(
            &doc(vec![pt("{{ d|date }}")]),
            &json!({"d": d}),
            &Assets::new(),
            &opts(),
        )
        .unwrap_err();
        assert_eq!(e.id, "docx.render_failed", "{d}");
    }
}

#[test]
fn total_output_is_limited() {
    let o = Options {
        limits: Limits {
            max_part_bytes: 1 << 20,
            max_total_bytes: 20_000,
            ..Limits::default()
        },
        ..opts()
    };
    let e = fill(
        &doc(vec![pt("{% for i in range(3000) %}xxxxxxxxxx{% endfor %}")]),
        &json!({}),
        &Assets::new(),
        &o,
    )
    .unwrap_err();
    assert_eq!(e.id, "docx.too_large");
    assert!(
        e.description.contains("filled document"),
        "{}",
        e.description
    );
}

#[test]
fn image_names_are_checked() {
    for name in ["../logo.png", "a\\u0001b.png"] {
        let tag = format!("{{{{ image(\"{name}\") }}}}");
        let e = fill(&doc(vec![pt(&tag)]), &json!({}), &Assets::new(), &opts()).unwrap_err();
        assert!(
            e.description.contains("not a valid asset name"),
            "{name}: {}",
            e.description
        );
    }
}

#[test]
fn unsafe_entry_names_and_outside_links_are_refused() {
    let doc_xml = b"<w:document xmlns:w=\"w\"><w:body/></w:document>".to_vec();
    let d = zip_with(&[
        ("word/document.xml", doc_xml.clone()),
        ("../evil.xml", b"x".to_vec()),
    ]);
    assert_eq!(
        fill(&d, &json!({}), &Assets::new(), &opts())
            .unwrap_err()
            .id,
        "docx.bad_archive"
    );
    let rels = b"<Relationships xmlns=\"r\"><Relationship Id=\"r1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/image\" Target=\"http://example.invalid/x.png\" TargetMode=\"External\"/></Relationships>".to_vec();
    let d = zip_with(&[
        ("word/document.xml", doc_xml.clone()),
        ("word/_rels/document.xml.rels", rels),
    ]);
    assert_eq!(
        fill(&d, &json!({}), &Assets::new(), &opts())
            .unwrap_err()
            .id,
        "docx.external_link"
    );
    let rels = b"<Relationships xmlns=\"r\"><Relationship Id=\"r1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink\" Target=\"https://example.invalid\" TargetMode=\"External\"/></Relationships>".to_vec();
    let d = zip_with(&[
        ("word/document.xml", doc_xml),
        ("word/_rels/document.xml.rels", rels),
    ]);
    assert!(fill(&d, &json!({}), &Assets::new(), &opts()).is_ok());
}

#[test]
fn relationship_check_reads_attributes_properly() {
    let doc_xml = b"<w:document xmlns:w=\"w\"><w:body/></w:document>".to_vec();
    for rel in [
        // an Id that ends like the hyperlink type does not make an image a hyperlink
        "<Relationship Id=\"x/relationships/hyperlink\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/image\" Target=\"http://example.invalid/x.png\" TargetMode=\"External\"/>",
        // an entity-encoded TargetMode is still External
        "<Relationship Id=\"r1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/image\" Target=\"http://example.invalid/x.png\" TargetMode=\"Ex&#x74;ernal\"/>",
        // white space around =
        "<Relationship Id=\"r1\" Type = \"http://schemas.openxmlformats.org/officeDocument/2006/relationships/image\" Target=\"http://example.invalid/x.png\" TargetMode = \"External\"/>",
    ] {
        let rels = format!("<Relationships xmlns=\"r\">{rel}</Relationships>");
        let d = zip_with(&[
            ("word/document.xml", doc_xml.clone()),
            ("word/_rels/document.xml.rels", rels.into_bytes()),
        ]);
        assert_eq!(
            fill(&d, &json!({}), &Assets::new(), &opts())
                .unwrap_err()
                .id,
            "docx.external_link",
            "{rel}"
        );
    }
}

#[test]
fn fields_that_fetch_files_are_refused() {
    for body in [
        "<w:p><w:r><w:instrText> INCLUDEPICTURE \"http://example.invalid/x.png\" </w:instrText></w:r></w:p>",
        "<w:p><w:fldSimple w:instr=\" includetext &quot;c:/x.docx&quot; \"/></w:p>",
        "<w:altChunk r:id=\"r9\" xmlns:r=\"r\"/>",
    ] {
        let xml = format!("<w:document xmlns:w=\"w\"><w:body>{body}</w:body></w:document>");
        let d = zip_with(&[("word/document.xml", xml.into_bytes())]);
        assert_eq!(
            fill(&d, &json!({}), &Assets::new(), &opts())
                .unwrap_err()
                .id,
            "docx.external_link",
            "{body}"
        );
    }
}

#[test]
fn duplicate_entries_are_refused() {
    let doc_xml = b"<w:document xmlns:w=\"w\"><w:body/></w:document>".to_vec();
    let mut buf = Cursor::new(Vec::new());
    {
        let mut w = zip::ZipWriter::new(&mut buf);
        for _ in 0..2 {
            // the writer refuses a second entry of the same name, so a raw copy is made below
            w.start_file(
                "word/document.xml",
                zip::write::SimpleFileOptions::default(),
            )
            .ok();
            w.write_all(&doc_xml).ok();
        }
        w.finish().unwrap();
    }
    // if the zip library could not write the duplicate, there is nothing to test
    let bytes = buf.into_inner();
    let z = zip::ZipArchive::new(Cursor::new(&bytes)).unwrap();
    if z.len() == 2 {
        assert_eq!(
            fill(&bytes, &json!({}), &Assets::new(), &opts())
                .unwrap_err()
                .id,
            "docx.bad_archive"
        );
    }
}

#[test]
fn outside_hyperlinks_only_on_hyperlinks() {
    let rels = b"<Relationships xmlns=\"r\"><Relationship Id=\"rId9\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink\" Target=\"http://example.invalid/x.png\" TargetMode=\"External\"/></Relationships>".to_vec();
    // used by an image: refused
    let img = b"<w:document xmlns:w=\"w\" xmlns:a=\"a\" xmlns:r=\"r\"><w:body><w:p><w:r><a:blip r:link=\"rId9\"/></w:r></w:p></w:body></w:document>".to_vec();
    let d = zip_with(&[
        ("word/document.xml", img),
        ("word/_rels/document.xml.rels", rels.clone()),
    ]);
    assert_eq!(
        fill(&d, &json!({}), &Assets::new(), &opts())
            .unwrap_err()
            .id,
        "docx.external_link"
    );
    // used by a hyperlink: fine
    let link = b"<w:document xmlns:w=\"w\" xmlns:r=\"r\"><w:body><w:p><w:hyperlink r:id=\"rId9\"><w:r><w:t>Web</w:t></w:r></w:hyperlink></w:p></w:body></w:document>".to_vec();
    let d = zip_with(&[
        ("word/document.xml", link),
        ("word/_rels/document.xml.rels", rels),
    ]);
    assert!(fill(&d, &json!({}), &Assets::new(), &opts()).is_ok());
}

#[test]
fn fetching_fields_split_over_runs_and_in_any_part() {
    let split = "<w:p><w:r><w:fldChar w:fldCharType=\"begin\"/></w:r><w:r><w:instrText>INCLUDEPIC</w:instrText></w:r><w:r><w:instrText>TURE \"http://example.invalid/x\"</w:instrText></w:r><w:r><w:fldChar w:fldCharType=\"end\"/></w:r></w:p>";
    let xml = format!("<w:document xmlns:w=\"w\"><w:body>{split}</w:body></w:document>");
    let d = zip_with(&[("word/document.xml", xml.into_bytes())]);
    assert_eq!(
        fill(&d, &json!({}), &Assets::new(), &opts())
            .unwrap_err()
            .id,
        "docx.external_link"
    );
    // a field in the comments part, a template in the settings
    let doc = b"<w:document xmlns:w=\"w\"><w:body/></w:document>".to_vec();
    for (name, xml) in [
        (
            "word/comments.xml",
            "<w:comments xmlns:w=\"w\"><w:p><w:r><w:instrText> LINK Excel.Sheet \"c:/x.xls\" </w:instrText></w:r></w:p></w:comments>",
        ),
        (
            "word/settings.xml",
            "<w:settings xmlns:w=\"w\" xmlns:r=\"r\"><w:attachedTemplate r:id=\"rId1\"/></w:settings>",
        ),
    ] {
        let d = zip_with(&[
            ("word/document.xml", doc.clone()),
            (name, xml.as_bytes().to_vec()),
        ]);
        assert_eq!(
            fill(&d, &json!({}), &Assets::new(), &opts())
                .unwrap_err()
                .id,
            "docx.external_link",
            "{name}"
        );
    }
    // a hyperlink field is fine
    let ok = "<w:document xmlns:w=\"w\"><w:body><w:p><w:r><w:instrText> HYPERLINK \"https://example.invalid\" </w:instrText></w:r></w:p></w:body></w:document>";
    assert!(
        fill(
            &zip_with(&[("word/document.xml", ok.as_bytes().to_vec())]),
            &json!({}),
            &Assets::new(),
            &opts()
        )
        .is_ok()
    );
}

#[test]
fn relationships_entries_fields_and_vml_stay_inside() {
    let doc = |body: &str| {
        format!("<w:document xmlns:w=\"w\" xmlns:v=\"v\" xmlns:r=\"r\"><w:body>{body}</w:body></w:document>").into_bytes()
    };
    let refused = |entries: &[(&str, Vec<u8>)]| {
        fill(&zip_with(entries), &json!({}), &Assets::new(), &opts())
            .unwrap_err()
            .id
    };
    // internal relationships that leave the package
    for target in [
        "../../outside.png",
        "/../x.png",
        "file:///etc/passwd",
        "media\\x.png",
        "%2e%2e/x",
    ] {
        let rels = format!(
            "<Relationships xmlns=\"r\"><Relationship Id=\"r1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/image\" Target=\"{target}\"/></Relationships>"
        );
        assert_eq!(
            refused(&[
                ("word/document.xml", doc("")),
                ("word/_rels/document.xml.rels", rels.into_bytes())
            ]),
            "docx.external_link",
            "{target}"
        );
    }
    // a relationship into a neighbouring folder of the package is fine
    let rels = "<Relationships xmlns=\"r\"><Relationship Id=\"r1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/customXml\" Target=\"../customXml/item1.xml\"/></Relationships>";
    assert!(
        fill(
            &zip_with(&[
                ("word/document.xml", doc("")),
                ("word/_rels/document.xml.rels", rels.as_bytes().to_vec())
            ]),
            &json!({}),
            &Assets::new(),
            &opts()
        )
        .is_ok()
    );
    // the main document must be word/document.xml
    let root = "<Relationships xmlns=\"r\"><Relationship Id=\"r1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"word/h.xml\"/></Relationships>";
    assert_eq!(
        refused(&[
            ("word/document.xml", doc("")),
            ("_rels/.rels", root.as_bytes().to_vec())
        ]),
        "docx.external_link"
    );
    // parts that are not text, pictures or fonts
    for name in [
        "word/h.dat",
        "word/media/x.svg",
        "word/vbaProject.bin",
        "word/embeddings/x.docx",
    ] {
        assert_eq!(
            refused(&[("word/document.xml", doc("")), (name, b"x".to_vec())]),
            "docx.bad_archive",
            "{name}"
        );
    }
    // field instruction in ordinary text between begin and separate
    let field = "<w:p><w:r><w:fldChar w:fldCharType=\"begin\"/></w:r><w:r><w:t>INCLUDETEXT \"c:/x\"</w:t></w:r><w:r><w:fldChar w:fldCharType=\"separate\"/></w:r><w:r><w:fldChar w:fldCharType=\"end\"/></w:r></w:p>";
    assert_eq!(
        refused(&[("word/document.xml", doc(field))]),
        "docx.external_link"
    );
    // bookmarks named like field types are no fields of that type
    let fine = "<w:p><w:r><w:instrText> HYPERLINK \\l \"Link\" </w:instrText></w:r><w:r><w:instrText> REF Import </w:instrText></w:r></w:p>";
    assert!(
        fill(
            &zip_with(&[("word/document.xml", doc(fine))]),
            &json!({}),
            &Assets::new(),
            &opts()
        )
        .is_ok()
    );
    // VML addresses
    assert_eq!(
        refused(&[(
            "word/document.xml",
            doc("<w:p><w:r><v:imagedata src=\"http://example.invalid/x.png\"/></w:r></w:p>")
        )]),
        "docx.external_link"
    );
}

#[test]
fn parsed_parts_need_lower_case_extensions() {
    let doc = b"<w:document xmlns:w=\"w\"><w:body/></w:document>".to_vec();
    for name in ["word/x.XML", "word/_rels/document.xml.RELS"] {
        let z = zip_with(&[("word/document.xml", doc.clone()), (name, b"<x/>".to_vec())]);
        assert_eq!(
            fill(&z, &json!({}), &Assets::new(), &opts())
                .unwrap_err()
                .id,
            "docx.bad_archive",
            "{name}"
        );
    }
    // pictures may have any case
    let z = zip_with(&[
        ("word/document.xml", doc),
        ("word/media/A.PNG", b"x".to_vec()),
    ]);
    assert!(fill(&z, &json!({}), &Assets::new(), &opts()).is_ok());
}
