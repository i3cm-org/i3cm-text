//! Writes the example DOCX templates `examples/docx/letter.docx` and `invoice.docx`.
//! Real templates come from Word or LibreOffice; these are built in code so that they stay
//! reproducible. Some tags are split over several runs on purpose, as Word does.
//!
//! cargo run --example build_docx_templates

use i3cm_templates::minidocx::{Block, Doc, b, p, p_right, pt, r};

fn letter() -> Doc {
    Doc {
        header: vec![p_right(vec![r("{{ image(\"logo.png\", width_mm=45) }}")])],
        footer: vec![p(vec![r(
            "{{ sender.name }} · {{ sender.street }} · {{ sender.city }} · IBAN {{ sender.iban }}",
        )])],
        body: vec![
            p(vec![Run6(
                "{{ sender.name }} · {{ sender.street }} · {{ sender.city }}",
            )]),
            pt("{{ recipient.company }}"),
            pt("{{ recipient.name }}"),
            pt("{{ recipient.street }}"),
            pt("{{ recipient.city }}"),
            pt(""),
            p_right(vec![r("Hamburg, "), r("{{ date|"), r("date(\"long\") }}")]),
            pt("{% if reference %}{{ reference }}{% endif %}"),
            p(vec![b("{{ subject }}")]),
            pt("{{ salutation }}"),
            pt("{% for para in paragraphs %}"),
            pt("{{ para }}"),
            pt("{% endfor %}"),
            pt("{{ closing }}"),
            pt(""),
            pt("{{ signer }}"),
            pt("{% if enclosures %}"),
            p(vec![b("Anlagen")]),
            pt("{% for e in enclosures %}"),
            pt("{{ e }}"),
            pt("{% endfor %}"),
            pt("{% endif %}"),
        ],
        font: None,
    }
}

#[allow(non_snake_case)]
fn Run6(text: &str) -> i3cm_templates::minidocx::Run {
    i3cm_templates::minidocx::Run {
        text: text.into(),
        size_pt: Some(7),
        ..Default::default()
    }
}

fn invoice() -> Doc {
    let head = vec![
        vec![b("Pos.")],
        vec![b("Leistung")],
        vec![b("Menge")],
        vec![b("Einheit")],
        vec![b("Einzelpreis")],
        vec![b("Betrag")],
    ];
    let loop_row = vec![
        vec![r("{% for it in items %}")],
        vec![],
        vec![],
        vec![],
        vec![],
        vec![],
    ];
    let item_row = vec![
        vec![r("{{ it.pos }}")],
        vec![r("{{ it."), r("text }}")],
        vec![r("{{ it.quantity|number(0) }}")],
        vec![r("{{ it.unit }}")],
        vec![r("{{ it.unit_price|money(invoice.currency) }}")],
        vec![r("{{ it.total|money(invoice.currency) }}")],
    ];
    let end_row = vec![
        vec![r("{%tr endfor %}")],
        vec![],
        vec![],
        vec![],
        vec![],
        vec![],
    ];
    let sum = |label: &str, value: &str| {
        vec![
            vec![],
            vec![r(label)],
            vec![],
            vec![],
            vec![],
            vec![r(value)],
        ]
    };
    let tax_open = vec![
        vec![r("{%tr for t in taxes %}")],
        vec![],
        vec![],
        vec![],
        vec![],
        vec![],
    ];
    let tax_row = sum(
        "zzgl. {{ t.rate }} % USt. auf {{ t.base|money(invoice.currency) }}",
        "{{ t.amount|money(invoice.currency) }}",
    );
    let tax_close = vec![
        vec![r("{% endfor %}")],
        vec![],
        vec![],
        vec![],
        vec![],
        vec![],
    ];
    let mut gross = sum("", "");
    gross[1] = vec![b("Rechnungsbetrag")];
    gross[5] = vec![b("{{ gross|money(invoice.currency) }}")];
    Doc {
        header: vec![p_right(vec![r("{{ image(\"logo.png\", width_mm=45) }}")])],
        footer: vec![pt(
            "{{ sender.name }} · USt-IdNr. {{ sender.vat_id }} · {{ sender.register }} · IBAN {{ sender.iban }} · BIC {{ sender.bic }}",
        )],
        body: vec![
            p(vec![Run6(
                "{{ sender.name }} · {{ sender.street }} · {{ sender.city }}",
            )]),
            pt("{{ customer.company }}"),
            pt("{{ customer.name }}"),
            pt("{{ customer.street }}"),
            pt("{{ customer.city }}"),
            pt(""),
            p(vec![i3cm_templates::minidocx::Run {
                text: "Rechnung {{ invoice.number }}".into(),
                bold: true,
                size_pt: Some(16),
            }]),
            pt(
                "Rechnungsdatum: {{ invoice.date|date }} · Kundennummer: {{ customer.number }} · Leistungszeitraum: {{ invoice.service_period }}",
            ),
            Block::Table {
                rows: vec![
                    head,
                    loop_row,
                    item_row,
                    end_row,
                    sum("Nettobetrag", "{{ net|money(invoice.currency) }}"),
                    tax_open,
                    tax_row,
                    tax_close,
                    gross,
                ],
                widths: vec![600, 3800, 800, 1000, 1400, 1500],
                header: true,
            },
            pt(""),
            pt(
                "Zahlbar bis {{ invoice.due_date|date }} ohne Abzug.{% if discount %} Bei Zahlung bis {{ discount.until|date }} gewähren wir {{ discount.percent }} % Skonto ({{ discount.amount|money(invoice.currency) }}).{% endif %}",
            ),
            pt("{% if note %}{{ note }}{% endif %}"),
        ],
        font: None,
    }
}

fn main() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/docx");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("letter.docx"), letter().to_bytes()).unwrap();
    std::fs::write(dir.join("invoice.docx"), invoice().to_bytes()).unwrap();
    println!("wrote {}", dir.display());
}
