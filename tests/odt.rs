use std::io::{Cursor, Read, Write};

use i3cm_templates::odt::{body_text, check, fill};
use i3cm_templates::{Assets, Options};
use serde_json::json;

fn opts() -> Options {
    Options {
        today: "2026-11-29".into(),
        ..Options::default()
    }
}

const NS: &str = "xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\" xmlns:text=\"urn:oasis:names:tc:opendocument:xmlns:text:1.0\" xmlns:table=\"urn:oasis:names:tc:opendocument:xmlns:table:1.0\" xmlns:style=\"urn:oasis:names:tc:opendocument:xmlns:style:1.0\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" xmlns:draw=\"urn:oasis:names:tc:opendocument:xmlns:drawing:1.0\"";

/// A minimal ODT: `body` is the content of `office:text`, `header` that of the master page's header.
fn odt(body: &str, header: &str) -> Vec<u8> {
    let content = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><office:document-content {NS} office:version=\"1.3\"><office:body><office:text>{body}</office:text></office:body></office:document-content>"
    );
    let styles = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><office:document-styles {NS} office:version=\"1.3\"><office:master-styles><style:master-page style:name=\"Standard\"><style:header>{header}</style:header></style:master-page></office:master-styles></office:document-styles>"
    );
    let manifest = "<?xml version=\"1.0\" encoding=\"UTF-8\"?><manifest:manifest xmlns:manifest=\"urn:oasis:names:tc:opendocument:xmlns:manifest:1.0\" manifest:version=\"1.3\"><manifest:file-entry manifest:full-path=\"/\" manifest:media-type=\"application/vnd.oasis.opendocument.text\"/><manifest:file-entry manifest:full-path=\"content.xml\" manifest:media-type=\"text/xml\"/><manifest:file-entry manifest:full-path=\"styles.xml\" manifest:media-type=\"text/xml\"/></manifest:manifest>";
    let mut buf = Cursor::new(Vec::new());
    {
        let mut z = zip::ZipWriter::new(&mut buf);
        let stored = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        let deflated = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        z.start_file("mimetype", stored).unwrap();
        z.write_all(b"application/vnd.oasis.opendocument.text")
            .unwrap();
        for (n, t) in [
            ("content.xml", content.as_str()),
            ("styles.xml", styles.as_str()),
            ("META-INF/manifest.xml", manifest),
        ] {
            z.start_file(n, deflated).unwrap();
            z.write_all(t.as_bytes()).unwrap();
        }
        z.finish().unwrap();
    }
    buf.into_inner()
}

fn part(odt: &[u8], name: &str) -> String {
    let mut z = zip::ZipArchive::new(Cursor::new(odt)).unwrap();
    let mut s = String::new();
    z.by_name(name).unwrap().read_to_string(&mut s).unwrap();
    s
}

#[test]
fn placeholders_split_spans_escaping_and_spaces() {
    let t = odt(
        "<text:p>Hallo {{ na<text:span text:style-name=\"b\">me</text:span> }}!</text:p><text:p>{{ x }}</text:p>",
        "",
    );
    let out = fill(
        &t,
        &json!({ "name": "Müller & <Söhne>", "x": "a  b\nc\td" }),
        &Assets::new(),
        &opts(),
    )
    .unwrap();
    let text = body_text(&out).unwrap();
    assert!(text.contains("Hallo Müller & <Söhne>!"), "{text}");
    assert!(text.contains("a  b\nc\td"), "{text:?}");
    let content = part(&out, "content.xml");
    assert!(content.contains("Müller &amp; &lt;Söhne&gt;"), "{content}");
    assert!(
        content.contains("a <text:s/>b")
            && content.contains("<text:line-break/>")
            && content.contains("<text:tab/>")
    );
}

#[test]
fn loops_over_rows_and_paragraphs() {
    let row = |s: &str| {
        format!(
            "<table:table-row><table:table-cell><text:p>{s}</text:p></table:table-cell></table:table-row>"
        )
    };
    let body = format!(
        "<table:table>{}{}{}{}</table:table><text:p>{{% for p in paras %}}</text:p><text:p>{{{{ p }}}}</text:p><text:p>{{% endfor %}}</text:p>",
        row("Kopf"),
        row("{%tr for i in items %}"),
        row("{{ i.name }}: {{ i.sum|money }}"),
        row("{%tr endfor %}")
    );
    let t = odt(&body, "");
    let data = json!({ "items": [{"name": "A", "sum": 1.5}, {"name": "B", "sum": 1000}], "paras": ["eins", "zwei"] });
    let out = fill(&t, &data, &Assets::new(), &opts()).unwrap();
    let content = part(&out, "content.xml");
    assert_eq!(content.matches("<table:table-row>").count(), 3, "{content}");
    let text = body_text(&out).unwrap();
    assert!(
        text.contains("A: 1,50\u{a0}€")
            && text.contains("B: 1.000,00\u{a0}€")
            && text.contains("eins\nzwei"),
        "{text}"
    );
}

#[test]
fn header_in_styles_and_conditions() {
    let t = odt(
        "<text:p>{% if vip %}VIP{% else %}normal{% endif %}</text:p>",
        "<text:p>Firma {{ firm }}</text:p>",
    );
    let out = fill(
        &t,
        &json!({ "vip": false, "firm": "X" }),
        &Assets::new(),
        &opts(),
    )
    .unwrap();
    assert!(body_text(&out).unwrap().contains("normal"));
    assert!(part(&out, "styles.xml").contains("Firma X"));
    assert_eq!(
        check(&t, &opts()).unwrap(),
        vec!["content.xml", "styles.xml"]
    );
}

#[test]
fn images_go_to_pictures_and_the_manifest() {
    let t = odt(
        "<text:p>{{ image(\"logo.png\", width_mm=40) }}</text:p>",
        "",
    );
    let mut assets = Assets::new();
    assets.insert(
        "logo.png".into(),
        std::fs::read("examples/assets/logo.png").unwrap(),
    );
    let out = fill(&t, &json!({}), &assets, &opts()).unwrap();
    let content = part(&out, "content.xml");
    assert!(
        content.contains("xlink:href=\"Pictures/i3cm-image-1.png\"")
            && content.contains("svg:width=\"40.00mm\" svg:height=\"12.00mm\""),
        "{content}"
    );
    assert!(part(&out, "META-INF/manifest.xml").contains(
        "manifest:full-path=\"Pictures/i3cm-image-1.png\" manifest:media-type=\"image/png\""
    ));
    let mut z = zip::ZipArchive::new(Cursor::new(&out)).unwrap();
    assert!(z.by_name("Pictures/i3cm-image-1.png").is_ok());
    // mimetype first and stored
    let first = z.by_index(0).unwrap();
    assert_eq!(first.name().unwrap(), "mimetype");
    assert_eq!(first.compression(), zip::CompressionMethod::Stored);
}

#[test]
fn outside_links_are_refused_hyperlinks_allowed() {
    let linked = odt(
        "<text:p><draw:frame><draw:image xlink:href=\"http://example.invalid/x.png\"/></draw:frame></text:p>",
        "",
    );
    assert_eq!(
        fill(&linked, &json!({}), &Assets::new(), &opts())
            .unwrap_err()
            .id,
        "docx.external_link"
    );
    let link = odt(
        "<text:p><text:a xlink:href=\"https://example.invalid\">Web</text:a></text:p>",
        "",
    );
    assert!(fill(&link, &json!({}), &Assets::new(), &opts()).is_ok());
}

#[test]
fn values_and_tags_outside_text_stay_literal() {
    let t = odt("<text:p text:style-name=\"{{ x }}\">{{ x }}</text:p>", "");
    let out = fill(&t, &json!({ "x": "a\"b" }), &Assets::new(), &opts()).unwrap();
    let content = part(&out, "content.xml");
    assert!(
        content.contains("text:style-name=\"{{ x }}\"") && content.contains("a&quot;b"),
        "{content}"
    );
}

#[test]
fn not_an_odt() {
    assert_eq!(
        fill(b"x", &json!({}), &Assets::new(), &opts())
            .unwrap_err()
            .id,
        "docx.bad_archive"
    );
    let docx = i3cm_templates::minidocx::Doc::default().to_bytes();
    assert_eq!(
        fill(&docx, &json!({}), &Assets::new(), &opts())
            .unwrap_err()
            .id,
        "docx.bad_archive"
    );
}

#[test]
fn outside_links_by_traversal_and_in_other_parts() {
    for href in [
        "foo/../../secret.png",
        "./../x.png",
        "/etc/passwd",
        "file:x",
        "Pictures//x.png",
    ] {
        let t = odt(
            &format!(
                "<text:p><draw:frame><draw:image xlink:href=\"{href}\"/></draw:frame></text:p>"
            ),
            "",
        );
        assert_eq!(
            fill(&t, &json!({}), &Assets::new(), &opts())
                .unwrap_err()
                .id,
            "docx.external_link",
            "{href}"
        );
    }
    // paths to entries of the package are fine
    for href in ["Pictures/x.png", "./Pictures/x.png", "./Object 1"] {
        let t = odt(
            &format!(
                "<text:p><draw:frame><draw:image xlink:href=\"{href}\"/></draw:frame></text:p>"
            ),
            "",
        );
        let t = with_entries(
            &t,
            &[
                ("Pictures/x.png", b"png"),
                ("Object 1/content.xml", b"<x/>"),
            ],
        );
        assert!(
            fill(&t, &json!({}), &Assets::new(), &opts()).is_ok(),
            "{href}"
        );
    }
    // a path to a missing entry, an entity-encoded traversal, another prefix, a value inside another attribute
    for el in [
        "<draw:image xlink:href=\"Pictures/missing.png\"/>",
        "<draw:image xlink:href=\"&#46;&#46;/x.png\"/>",
        "<draw:image xmlns:z=\"http://www.w3.org/1999/xlink\" z:href=\"http://example.invalid/x\"/>",
        "<draw:image draw:name=\"xlink:href='Pictures/x.png'\" xlink:href=\"http://example.invalid/x\"/>",
    ] {
        let t = odt(
            &format!("<text:p><draw:frame>{el}</draw:frame></text:p>"),
            "",
        );
        let t = with_entries(&t, &[("Pictures/x.png", b"png")]);
        assert_eq!(
            fill(&t, &json!({}), &Assets::new(), &opts())
                .unwrap_err()
                .id,
            "docx.external_link",
            "{el}"
        );
    }
    // other parts count too
    let t = with_entries(
        &odt("<text:p>x</text:p>", ""),
        &[(
            "settings.xml",
            b"<s xmlns:xlink=\"x\"><a xlink:href=\"http://example.invalid\"/></s>",
        )],
    );
    assert_eq!(
        fill(&t, &json!({}), &Assets::new(), &opts())
            .unwrap_err()
            .id,
        "docx.external_link"
    );
}

/// The ODT with further entries added.
fn with_entries(odt: &[u8], extra: &[(&str, &[u8])]) -> Vec<u8> {
    let mut z = zip::ZipArchive::new(Cursor::new(odt)).unwrap();
    let mut buf = Cursor::new(Vec::new());
    {
        let mut w = zip::ZipWriter::new(&mut buf);
        for i in 0..z.len() {
            let mut f = z.by_index(i).unwrap();
            let mut b = vec![];
            f.read_to_end(&mut b).unwrap();
            let o = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored);
            w.start_file(f.name().unwrap().to_string(), o).unwrap();
            w.write_all(&b).unwrap();
        }
        for (n, b) in extra {
            w.start_file(*n, zip::write::SimpleFileOptions::default())
                .unwrap();
            w.write_all(b).unwrap();
        }
        w.finish().unwrap();
    }
    buf.into_inner()
}

#[test]
fn spaces_at_the_edges_of_values_survive() {
    let t = odt("<text:p>[{{ x }}]</text:p>", "");
    let out = fill(&t, &json!({ "x": " a " }), &Assets::new(), &opts()).unwrap();
    assert!(part(&out, "content.xml").contains("[<text:s/>a<text:s/>]"));
}

#[test]
fn only_text_documents_are_odt_templates() {
    let t = odt("<text:p>x</text:p>", "");
    let mut z = zip::ZipArchive::new(Cursor::new(&t)).unwrap();
    let mut buf = Cursor::new(Vec::new());
    {
        let mut w = zip::ZipWriter::new(&mut buf);
        for i in 0..z.len() {
            let mut f = z.by_index(i).unwrap();
            let mut b = vec![];
            f.read_to_end(&mut b).unwrap();
            let name = f.name().unwrap().to_string();
            if name == "mimetype" {
                b = b"application/vnd.oasis.opendocument.spreadsheet".to_vec();
            }
            w.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            w.write_all(&b).unwrap();
        }
        w.finish().unwrap();
    }
    assert_eq!(
        fill(&buf.into_inner(), &json!({}), &Assets::new(), &opts())
            .unwrap_err()
            .id,
        "docx.bad_archive"
    );
}

#[test]
fn mimetype_stays_first_whatever_the_input_order() {
    let t = odt("<text:p>x</text:p>", "");
    // rebuild with mimetype last
    let mut z = zip::ZipArchive::new(Cursor::new(&t)).unwrap();
    let mut entries = vec![];
    for i in 0..z.len() {
        let mut f = z.by_index(i).unwrap();
        let mut b = vec![];
        f.read_to_end(&mut b).unwrap();
        entries.push((f.name().unwrap().to_string(), b));
    }
    entries.rotate_left(1);
    let mut buf = Cursor::new(Vec::new());
    {
        let mut w = zip::ZipWriter::new(&mut buf);
        for (n, b) in &entries {
            w.start_file(n.as_str(), zip::write::SimpleFileOptions::default())
                .unwrap();
            w.write_all(b).unwrap();
        }
        w.finish().unwrap();
    }
    let out = fill(&buf.into_inner(), &json!({}), &Assets::new(), &opts()).unwrap();
    let mut z = zip::ZipArchive::new(Cursor::new(&out)).unwrap();
    assert_eq!(z.by_index(0).unwrap().name().unwrap(), "mimetype");
}

#[test]
fn odf_exemptions_follow_the_namespace_and_more_link_attributes_count() {
    // `text:a` whose prefix is bound to another namespace is no hyperlink
    let t = odt(
        "<text:p><x:a xmlns:x=\"urn:oasis:names:tc:opendocument:xmlns:drawing:1.0\" xlink:href=\"https://example.invalid\">ok</x:a></text:p>",
        "",
    );
    assert!(fill(&t, &json!({}), &Assets::new(), &opts()).is_ok());
    let t = odt(
        "<text:p><text:a xmlns:text=\"urn:example:other\" xlink:href=\"http://example.invalid/x\"/></text:p>",
        "",
    );
    assert_eq!(
        fill(&t, &json!({}), &Assets::new(), &opts())
            .unwrap_err()
            .id,
        "docx.external_link"
    );
    // form images and data sources
    for el in [
        "<form:button xmlns:form=\"f\" form:image-data=\"http://example.invalid/x.png\"/>",
        "<form:form xmlns:form=\"f\" form:datasource=\"file:///x.odb\"/>",
        "<draw:image xlink:href=\"sibling.png\"/>",
    ] {
        let t = with_entries(
            &odt(&format!("<text:p>{el}</text:p>"), ""),
            &[("sibling.png", b"x")],
        );
        assert_eq!(
            fill(&t, &json!({}), &Assets::new(), &opts())
                .unwrap_err()
                .id,
            "docx.external_link",
            "{el}"
        );
    }
}

#[test]
fn the_template_note_is_removed_from_meta() {
    let meta = b"<office:document-meta xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\" xmlns:meta=\"urn:oasis:names:tc:opendocument:xmlns:meta:1.0\" xmlns:xlink=\"http://www.w3.org/1999/xlink\"><office:meta><meta:template xlink:href=\"../../templates/x.ott\"/><meta:generator>x</meta:generator></office:meta></office:document-meta>";
    let t = with_entries(&odt("<text:p>x</text:p>", ""), &[("meta.xml", meta)]);
    let out = fill(&t, &json!({}), &Assets::new(), &opts()).unwrap();
    let m = part(&out, "meta.xml");
    assert!(
        !m.contains("meta:template") && m.contains("meta:generator"),
        "{m}"
    );
}

#[test]
fn odf_prefixes_dde_meta_template_and_entries() {
    // a prefix starting with xmlns bound to xlink
    let t = odt(
        "<text:p><draw:image xmlns:xmlnsx=\"http://www.w3.org/1999/xlink\" xmlnsx:href=\"file:///etc/passwd\"/></text:p>",
        "",
    );
    assert_eq!(
        fill(&t, &json!({}), &Assets::new(), &opts())
            .unwrap_err()
            .id,
        "docx.external_link"
    );
    // dynamic data exchange
    let t = odt(
        "<text:p><text:dde-connection-decl text:name=\"x\"/></text:p>",
        "",
    );
    assert_eq!(
        fill(&t, &json!({}), &Assets::new(), &opts())
            .unwrap_err()
            .id,
        "docx.external_link"
    );
    // meta:template only in meta.xml
    let t = odt(
        "<text:p><meta:template xmlns:meta=\"urn:oasis:names:tc:opendocument:xmlns:meta:1.0\" xlink:href=\"../x.ott\"/></text:p>",
        "",
    );
    assert_eq!(
        fill(&t, &json!({}), &Assets::new(), &opts())
            .unwrap_err()
            .id,
        "docx.external_link"
    );
    // a rebound prefix in meta.xml is still stripped, also in an embedded object
    let meta = b"<office:document-meta xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\" xmlns:xlink=\"http://www.w3.org/1999/xlink\"><office:meta><m:template xmlns:m=\"urn:oasis:names:tc:opendocument:xmlns:meta:1.0\" xlink:href=\"../../x.ott\"/></office:meta></office:document-meta>";
    let t = with_entries(
        &odt("<text:p>x</text:p>", ""),
        &[("meta.xml", meta), ("Object 1/meta.xml", meta)],
    );
    let out = fill(&t, &json!({}), &Assets::new(), &opts()).unwrap();
    assert!(
        !part(&out, "meta.xml").contains("template")
            && !part(&out, "Object 1/meta.xml").contains("template")
    );
    // parts that are not text, pictures or fonts
    for name in [
        "Pictures/x.svg",
        "Object 2",
        "Basic/Standard/Module1.xba",
        "x.bin",
    ] {
        let t = with_entries(&odt("<text:p>x</text:p>", ""), &[(name, b"x")]);
        assert_eq!(
            fill(&t, &json!({}), &Assets::new(), &opts())
                .unwrap_err()
                .id,
            "docx.bad_archive",
            "{name}"
        );
    }
}

#[test]
fn meta_template_outside_meta_xml_is_refused_even_without_a_link() {
    let t = odt(
        "<text:p><meta:template xmlns:meta=\"urn:oasis:names:tc:opendocument:xmlns:meta:1.0\"/></text:p>",
        "",
    );
    assert_eq!(
        fill(&t, &json!({}), &Assets::new(), &opts())
            .unwrap_err()
            .id,
        "docx.external_link"
    );
}
