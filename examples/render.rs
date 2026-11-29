//! Renders a template with data and prints the time it took.
//!
//! cargo run --release --example render -- <template.typ|template.docx> <data.json> <out> [asset…]
//!
//! Assets are files the template may use (logo, fonts), passed by path; the template sees
//! them by file name. A `.docx` output can be turned into PDF with the feature `docx-pdf`:
//! give an output ending in `.pdf`.

use std::time::Instant;

use i3cm_templates::{Assets, Options, docx, typst_engine};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 3 {
        eprintln!("usage: render <template> <data.json> <out> [asset…]");
        std::process::exit(2);
    }
    let data: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&args[1]).unwrap()).unwrap();
    let mut assets = Assets::new();
    for path in &args[3..] {
        let name = std::path::Path::new(path)
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        assets.insert(name, std::fs::read(path).unwrap());
    }
    let options = Options {
        today: "2026-11-29".into(),
        ..Options::default()
    };
    let template = std::fs::read(&args[0]).unwrap();
    let start = Instant::now();
    let out = if args[0].ends_with(".typ") {
        let r = typst_engine::render(
            std::str::from_utf8(&template).unwrap(),
            &data,
            &assets,
            &options,
        )
        .unwrap_or_else(|e| panic!("{e}\n{}", e.hint.clone().unwrap_or_default()));
        eprintln!("{} pages", r.pages);
        r.pdf
    } else {
        let filled = docx::fill(&template, &data, &assets, &options)
            .unwrap_or_else(|e| panic!("{e}\n{}", e.hint.clone().unwrap_or_default()));
        if args[2].ends_with(".pdf") {
            #[cfg(feature = "docx-pdf")]
            {
                let t = Instant::now();
                let pdf = docx::to_pdf(&filled, &[], false).unwrap();
                eprintln!("docx→pdf {:?}", t.elapsed());
                pdf
            }
            #[cfg(not(feature = "docx-pdf"))]
            panic!("PDF from DOCX needs --features docx-pdf")
        } else {
            filled
        }
    };
    eprintln!("rendered in {:?}", start.elapsed());
    std::fs::write(&args[2], out).unwrap();
}
