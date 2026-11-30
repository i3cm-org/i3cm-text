//! LaTeX templates: filling and escaping (TeX itself runs in the worker's tool).

use i3cm_templates::{Assets, Options, latex};
use serde_json::{Value, json};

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

fn data(name: &str) -> Value {
    serde_json::from_str(&std::fs::read_to_string(format!("examples/data/{name}.json")).unwrap())
        .unwrap()
}

fn fill(t: &str, d: &Value) -> Result<String, String> {
    latex::fill(t.as_bytes(), d, &logo(), &opts()).map_err(|e| e.id.to_string())
}

const DOC: &str = "\\documentclass{article}\\begin{document}";

#[test]
fn the_examples_fill() {
    let letter = latex::fill(
        include_bytes!("../examples/latex/letter.tex"),
        &data("letter"),
        &logo(),
        &opts(),
    )
    .unwrap();
    assert!(letter.contains("Muster \\& Partner GmbH") && letter.contains("29. November 2026"));
    assert!(letter.contains("\\includegraphics[width=45.00mm]{logo.png}"));
    assert!(letter.contains("Max Muster\\newline{}Geschäftsführer"));
    let invoice = latex::fill(
        include_bytes!("../examples/latex/invoice.tex"),
        &data("invoice"),
        &logo(),
        &opts(),
    )
    .unwrap();
    assert!(
        invoice.contains("1.447,04~€")
            && invoice.contains("Austausch Filtersatz F7\\newline{}(Material und Einbau)")
    );
    assert!(!invoice.contains("\\VAR{") && !invoice.contains("\\BLOCK{"));
}

#[test]
fn values_never_become_commands() {
    let hostile = json!({ "x": "\\input{/etc/passwd} \\immediate\\write18{id} $x^2$ 100% #1 a_b ~ {} <> | \" \\VAR{y} \u{0007}end\nnext" });
    let out = fill(&format!("{DOC}\\VAR{{x}}\\end{{document}}"), &hostile).unwrap();
    let body = out.split("\\begin{document}").nth(1).unwrap();
    for bad in ["\\input{", "\\immediate", "\\write18", "100%"] {
        assert!(!body.contains(bad), "{bad} in {body}");
    }
    assert!(
        body.contains("\\textbackslash{}input\\{/etc/passwd\\}")
            && body.contains("100\\%")
            && body.contains("\\$x\\textasciicircum{}2\\$")
            && body.contains("\\textbackslash{}VAR\\{y\\}")
    );
    assert!(body.contains("end\\newline{}next") && !body.contains('\u{0007}'));
    // |safe and |escape are not there to bypass the escaping
    assert_eq!(
        fill(
            &format!("{DOC}\\VAR{{x | safe}}\\end{{document}}"),
            &hostile
        )
        .unwrap_err(),
        "latex.render_failed"
    );
}

#[test]
fn the_pdf_standard_comes_from_the_options() {
    let t = format!("{DOC}x\\end{{document}}");
    let mut o = opts();
    o.pdf_standard = Some("a-2b".into());
    let out = latex::fill(t.as_bytes(), &json!({}), &Assets::new(), &o).unwrap();
    assert!(out.starts_with("\\DocumentMetadata{pdfstandard=a-2b, lang=de}\n\\documentclass"));
    o.pdf_standard = Some("ua-1".into());
    assert_eq!(
        latex::fill(t.as_bytes(), &json!({}), &Assets::new(), &o)
            .unwrap_err()
            .id,
        "template.bad_option"
    );
    // a template may not set it itself
    let own = format!("\\DocumentMetadata{{pdfstandard=a-1b}}\n{DOC}x\\end{{document}}");
    assert_eq!(fill(&own, &json!({})).unwrap_err(), "latex.bad_template");
    // no e-invoice in LaTeX
    let mut o = opts();
    o.e_invoice = Some("factur-x-en16931".into());
    assert_eq!(
        latex::fill(t.as_bytes(), &json!({}), &Assets::new(), &o)
            .unwrap_err()
            .id,
        "template.bad_option"
    );
}

#[test]
fn templates_are_checked() {
    assert_eq!(
        fill("no class here", &json!({})).unwrap_err(),
        "latex.bad_template"
    );
    assert_eq!(
        latex::fill(b"\xff\\documentclass", &json!({}), &Assets::new(), &opts())
            .unwrap_err()
            .id,
        "latex.bad_template"
    );
    assert_eq!(
        fill(
            &format!("{DOC}\\VAR{{missing.field}}\\end{{document}}"),
            &json!({})
        )
        .unwrap_err(),
        "latex.render_failed"
    );
    // images: only assets, plain names, picture types pdfLaTeX reads
    for bad in [
        "\\VAR{image(\"nope.png\")}",
        "\\VAR{image(\"../x.png\")}",
        "\\VAR{image(\"logo.svg\")}",
        "\\VAR{image(\"logo.png\", width_mm=-1)}",
    ] {
        assert_eq!(
            fill(&format!("{DOC}{bad}\\end{{document}}"), &json!({})).unwrap_err(),
            "latex.render_failed",
            "{bad}"
        );
    }
    // loops are bounded by fuel, output by size
    let big =
        format!("{DOC}\\BLOCK{{ for i in range(100000000) }}x\\BLOCK{{ endfor }}\\end{{document}}");
    assert!(fill(&big, &json!({})).is_err());
}

#[test]
fn comments_are_template_comments() {
    let out = fill(
        &format!("{DOC}a\\COMMENT{{ not in the output }}b\\end{{document}}"),
        &json!({}),
    )
    .unwrap();
    assert!(out.contains("ab"));
}

#[test]
fn escape_edge_cases() {
    let e = latex::escape;
    // a value never becomes an argument of the command before it
    assert_eq!(e("[10cm] x"), "{}{[}10cm{]} x");
    assert_eq!(e("*x"), "{}*x");
    // line ends: none at the edges, one \newline inside, of any kind
    assert_eq!(e("\na\r\nb\u{2028}c\n\n"), "{}a\\newline{}b\\newline{}c");
    assert_eq!(e("a\tb"), "{}a b");
    // invisible characters go, the narrow space becomes a thin space
    assert_eq!(
        e("a\u{200b}b\u{feff}\u{ad}c\u{202f}d\u{a0}e"),
        "{}abc\\,d~e"
    );
    assert_eq!(e(""), "");
    assert_eq!(e("\n"), "");
    assert_eq!(e("\u{200b}\u{7}"), "");
    // a template cannot assemble \DocumentMetadata from tags either
    let t = "\\Document\\VAR{ 'Metadata' }{pdfstandard=a-1b}\\documentclass{article}\\begin{document}x\\end{document}";
    let out = fill(t, &json!({})).unwrap();
    assert!(out.contains("\\Document{}Metadata") && !out.contains("DocumentMetadata{"));
}
