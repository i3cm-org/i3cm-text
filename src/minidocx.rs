//! Writes small DOCX files from paragraphs and tables. Used by the tests and to build the
//! example templates; a real template comes from Word, LibreOffice or an online office.
//!
//! Text given as several [`Run`]s ends up in separate `w:r` elements, the way Word splits
//! text when formatting or spell checking changes, so tests can cover tags torn apart.

use std::io::{Cursor, Write};

/// A piece of text with one formatting.
#[derive(Debug, Clone, Default)]
pub struct Run {
    pub text: String,
    pub bold: bool,
    pub size_pt: Option<u32>,
}

/// A run of plain text.
pub fn r(text: &str) -> Run {
    Run {
        text: text.into(),
        ..Run::default()
    }
}

/// A run of bold text.
pub fn b(text: &str) -> Run {
    Run {
        text: text.into(),
        bold: true,
        ..Run::default()
    }
}

/// A block of the body.
#[derive(Debug, Clone)]
pub enum Block {
    /// A paragraph; `align` is `left`, `right`, `center` or `both`.
    P {
        runs: Vec<Run>,
        align: Option<&'static str>,
        space_after_pt: Option<u32>,
    },
    /// A table: rows of cells, each cell one paragraph of runs; `widths` in twentieths of
    /// a point; `header` repeats the first row on every page.
    Table {
        rows: Vec<Vec<Vec<Run>>>,
        widths: Vec<u32>,
        header: bool,
    },
}

/// A paragraph of runs.
pub fn p(runs: Vec<Run>) -> Block {
    Block::P {
        runs,
        align: None,
        space_after_pt: None,
    }
}

/// A paragraph of one plain run.
pub fn pt(text: &str) -> Block {
    p(vec![r(text)])
}

/// A right-aligned paragraph.
pub fn p_right(runs: Vec<Run>) -> Block {
    Block::P {
        runs,
        align: Some("right"),
        space_after_pt: None,
    }
}

/// A document: body, optional header and footer.
#[derive(Debug, Clone, Default)]
pub struct Doc {
    pub body: Vec<Block>,
    pub header: Vec<Block>,
    pub footer: Vec<Block>,
    /// Font of the document's default style.
    pub font: Option<String>,
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn run_xml(run: &Run, out: &mut String) {
    out.push_str("<w:r>");
    if run.bold || run.size_pt.is_some() {
        out.push_str("<w:rPr>");
        if run.bold {
            out.push_str("<w:b/>");
        }
        if let Some(s) = run.size_pt {
            out.push_str(&format!("<w:sz w:val=\"{}\"/>", s * 2));
        }
        out.push_str("</w:rPr>");
    }
    out.push_str(&format!(
        "<w:t xml:space=\"preserve\">{}</w:t></w:r>",
        esc(&run.text)
    ));
    // What spell checking leaves between runs.
    out.push_str("<w:proofErr w:type=\"spellEnd\"/>");
}

fn para_xml(runs: &[Run], align: Option<&str>, space_after: Option<u32>, out: &mut String) {
    out.push_str("<w:p>");
    if align.is_some() || space_after.is_some() {
        out.push_str("<w:pPr>");
        if let Some(s) = space_after {
            out.push_str(&format!("<w:spacing w:after=\"{}\"/>", s * 20));
        }
        if let Some(a) = align {
            out.push_str(&format!("<w:jc w:val=\"{a}\"/>"));
        }
        out.push_str("</w:pPr>");
    }
    for run in runs {
        run_xml(run, out);
    }
    out.push_str("</w:p>");
}

fn blocks_xml(blocks: &[Block], out: &mut String) {
    for block in blocks {
        match block {
            Block::P {
                runs,
                align,
                space_after_pt,
            } => para_xml(runs, *align, *space_after_pt, out),
            Block::Table {
                rows,
                widths,
                header,
            } => {
                out.push_str("<w:tbl><w:tblPr><w:tblW w:w=\"0\" w:type=\"auto\"/><w:tblBorders>");
                for side in ["top", "bottom", "insideH"] {
                    out.push_str(&format!(
                        "<w:{side} w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"999999\"/>"
                    ));
                }
                out.push_str("</w:tblBorders></w:tblPr><w:tblGrid>");
                for w in widths {
                    out.push_str(&format!("<w:gridCol w:w=\"{w}\"/>"));
                }
                out.push_str("</w:tblGrid>");
                for (i, row) in rows.iter().enumerate() {
                    out.push_str("<w:tr>");
                    if i == 0 && *header {
                        out.push_str("<w:trPr><w:tblHeader/></w:trPr>");
                    }
                    for (j, cell) in row.iter().enumerate() {
                        let w = widths.get(j).copied().unwrap_or(2000);
                        out.push_str(&format!(
                            "<w:tc><w:tcPr><w:tcW w:w=\"{w}\" w:type=\"dxa\"/></w:tcPr>"
                        ));
                        para_xml(cell, None, Some(0), out);
                        out.push_str("</w:tc>");
                    }
                    out.push_str("</w:tr>");
                }
                out.push_str("</w:tbl>");
            }
        }
    }
}

const NS: &str = "xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"";

impl Doc {
    /// The DOCX archive.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut body = String::new();
        blocks_xml(&self.body, &mut body);
        let mut sect = String::from("<w:sectPr>");
        if !self.header.is_empty() {
            sect.push_str("<w:headerReference w:type=\"default\" r:id=\"rIdHeader\"/>");
        }
        if !self.footer.is_empty() {
            sect.push_str("<w:footerReference w:type=\"default\" r:id=\"rIdFooter\"/>");
        }
        sect.push_str("<w:pgSz w:w=\"11906\" w:h=\"16838\"/><w:pgMar w:top=\"1700\" w:right=\"1134\" w:bottom=\"1134\" w:left=\"1418\" w:header=\"709\" w:footer=\"567\" w:gutter=\"0\"/></w:sectPr>");
        let document = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:document {NS}><w:body>{body}{sect}</w:body></w:document>"
        );
        let font = self.font.as_deref().unwrap_or("Liberation Sans");
        let styles = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:styles {NS}><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii=\"{font}\" w:hAnsi=\"{font}\" w:cs=\"{font}\"/><w:sz w:val=\"21\"/><w:lang w:val=\"de-DE\"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after=\"120\"/></w:pPr></w:pPrDefault></w:docDefaults></w:styles>"
        );
        let mut files: Vec<(String, String)> = vec![];
        let mut rels = String::from(
            "<Relationship Id=\"rIdStyles\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/>",
        );
        let mut overrides = String::new();
        for (kind, blocks, id) in [
            ("header", &self.header, "rIdHeader"),
            ("footer", &self.footer, "rIdFooter"),
        ] {
            if blocks.is_empty() {
                continue;
            }
            let mut x = String::new();
            blocks_xml(blocks, &mut x);
            let tag = if kind == "header" { "hdr" } else { "ftr" };
            files.push((format!("word/{kind}1.xml"), format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:{tag} {NS}>{x}</w:{tag}>")));
            rels.push_str(&format!("<Relationship Id=\"{id}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/{kind}\" Target=\"{kind}1.xml\"/>"));
            overrides.push_str(&format!("<Override PartName=\"/word/{kind}1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.{kind}+xml\"/>"));
        }
        let content_types = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Override PartName=\"/word/document.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml\"/><Override PartName=\"/word/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml\"/>{overrides}</Types>"
        );
        let root_rels = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"word/document.xml\"/></Relationships>";
        let doc_rels = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">{rels}</Relationships>"
        );

        let mut all = vec![
            ("[Content_Types].xml".to_string(), content_types),
            ("_rels/.rels".to_string(), root_rels.to_string()),
            ("word/document.xml".to_string(), document),
            ("word/styles.xml".to_string(), styles),
            ("word/_rels/document.xml.rels".to_string(), doc_rels),
        ];
        all.extend(files);
        let mut buf = Cursor::new(Vec::new());
        {
            let mut zw = zip::ZipWriter::new(&mut buf);
            let opts = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated)
                .last_modified_time(zip::DateTime::default());
            for (name, text) in &all {
                zw.start_file(name.as_str(), opts).expect("in memory");
                zw.write_all(text.as_bytes()).expect("in memory");
            }
            zw.finish().expect("in memory");
        }
        buf.into_inner()
    }
}
