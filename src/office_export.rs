//! Local, macro-free Office Open XML exports. Fixed package parts, no external links.
use crate::{
    document_block_model::{BlockKind, Document, validate_document},
    formula_expression_model::{Expression, Operator, parse_expression},
    grid_cell_reference::{CellAddress, parse_cell_reference},
    presentation_export::zip,
    table_store::Table,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
};
const XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#;
const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const S: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
fn escape(s: &str) -> Result<String, String> {
    if s.chars().any(|c| {
        matches!(c, '\u{fffe}' | '\u{ffff}') || (c.is_control() && !matches!(c, '\n' | '\t' | '\r'))
    }) {
        return Err("Text contains invalid XML characters.".into());
    }
    Ok(s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;"))
}
fn relationships(items: &[(&str, &str, &str)]) -> String {
    let mut out = format!(
        "{XML}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">"
    );
    for (id, kind, target) in items {
        write!(
            out,
            r#"<Relationship Id="{id}" Type="{R}/{kind}" Target="{target}"/>"#
        )
        .unwrap();
    }
    out.push_str("</Relationships>");
    out
}
fn package(
    parts: Vec<(&str, String)>,
    overrides: &[(&str, &str)],
    root: &str,
) -> Result<Vec<u8>, String> {
    let mut types = format!(
        "{XML}<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/>"
    );
    for (path, mime) in overrides {
        write!(
            types,
            r#"<Override PartName="/{path}" ContentType="{mime}"/>"#
        )
        .unwrap();
    }
    types.push_str("</Types>");
    let rels = relationships(&[("rId1", "officeDocument", root)]);
    let mut entries = vec![
        ("[Content_Types].xml", types.as_bytes()),
        ("_rels/.rels", rels.as_bytes()),
    ];
    entries.extend(parts.iter().map(|(n, s)| (*n, s.as_bytes())));
    zip(&entries)
}
fn paragraph(text: &str, style: &str) -> Result<String, String> {
    let mut out = format!("<w:p><w:pPr><w:pStyle w:val=\"{style}\"/></w:pPr><w:r>");
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            out.push_str("<w:br/>");
        }
        for (j, part) in line.split('\t').enumerate() {
            if j > 0 {
                out.push_str("<w:tab/>");
            }
            write!(out, r#"<w:t xml:space="preserve">{}</w:t>"#, escape(part)?).unwrap();
        }
    }
    out.push_str("</w:r></w:p>");
    Ok(out)
}
fn word_package(body: &str) -> Result<Vec<u8>, String> {
    let doc = format!(
        "{XML}<w:document xmlns:w=\"{W}\"><w:body>{body}<w:sectPr><w:pgSz w:w=\"12240\" w:h=\"15840\"/><w:pgMar w:top=\"1080\" w:right=\"1080\" w:bottom=\"1080\" w:left=\"1080\"/></w:sectPr></w:body></w:document>"
    );
    let styles = format!(
        "{XML}<w:styles xmlns:w=\"{W}\"><w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"Normal\"><w:name w:val=\"Normal\"/><w:pPr><w:spacing w:after=\"120\"/></w:pPr><w:rPr><w:sz w:val=\"22\"/></w:rPr></w:style><w:style w:type=\"paragraph\" w:styleId=\"Title\"><w:name w:val=\"Title\"/><w:basedOn w:val=\"Normal\"/><w:rPr><w:b/><w:sz w:val=\"40\"/></w:rPr></w:style><w:style w:type=\"paragraph\" w:styleId=\"Heading1\"><w:name w:val=\"heading 1\"/><w:basedOn w:val=\"Normal\"/><w:pPr><w:keepNext/><w:outlineLvl w:val=\"0\"/></w:pPr><w:rPr><w:b/><w:sz w:val=\"30\"/></w:rPr></w:style></w:styles>"
    );
    package(
        vec![
            ("word/document.xml", doc),
            ("word/styles.xml", styles),
            (
                "word/_rels/document.xml.rels",
                relationships(&[("rId1", "styles", "styles.xml")]),
            ),
        ],
        &[
            (
                "word/document.xml",
                "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml",
            ),
            (
                "word/styles.xml",
                "application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml",
            ),
        ],
        "word/document.xml",
    )
}
pub fn docx(d: &Document) -> Result<Vec<u8>, String> {
    validate_document(d).map_err(str::to_owned)?;
    let mut body = paragraph(&d.title, "Title")?;
    for b in &d.blocks {
        let (text, style) = match b.kind {
            BlockKind::Heading => (b.text.clone(), "Heading1"),
            BlockKind::Paragraph => (b.text.clone(), "Normal"),
            BlockKind::Bullet => (format!("• {}", b.text), "Normal"),
        };
        body.push_str(&paragraph(&text, style)?);
    }
    word_package(&body)
}
pub fn table_report(t: &Table) -> Result<Vec<u8>, String> {
    t.data.validate()?;
    let mut body = paragraph(&t.title, "Title")?;
    body.push_str(&paragraph(
        &format!(
            "Local table #{} · revision {} · {} data rows",
            t.id,
            t.revision,
            t.data.rows.len()
        ),
        "Normal",
    )?);
    let width = 10080 / t.data.columns.len();
    body.push_str("<w:tbl><w:tblPr><w:tblW w:w=\"10080\" w:type=\"dxa\"/><w:tblBorders><w:top w:val=\"single\" w:sz=\"4\"/><w:left w:val=\"single\" w:sz=\"4\"/><w:bottom w:val=\"single\" w:sz=\"4\"/><w:right w:val=\"single\" w:sz=\"4\"/><w:insideH w:val=\"single\" w:sz=\"4\"/><w:insideV w:val=\"single\" w:sz=\"4\"/></w:tblBorders></w:tblPr><w:tblGrid>");
    for _ in &t.data.columns {
        write!(body, "<w:gridCol w:w=\"{width}\"/>").unwrap();
    }
    body.push_str("</w:tblGrid>");
    for (i, row) in std::iter::once(&t.data.columns)
        .chain(&t.data.rows)
        .enumerate()
    {
        body.push_str("<w:tr><w:trPr><w:cantSplit/>");
        if i == 0 {
            body.push_str("<w:tblHeader/>");
        }
        body.push_str("</w:trPr>");
        for cell in row {
            write!(
                body,
                "<w:tc><w:tcPr><w:tcW w:w=\"{width}\" w:type=\"dxa\"/></w:tcPr>{}</w:tc>",
                paragraph(&cell.replace('\r', "\n"), "Normal")?
            )
            .unwrap();
        }
        body.push_str("</w:tr>");
    }
    body.push_str("</w:tbl>");
    word_package(&body)
}
fn excel_cell(a: CellAddress) -> String {
    format!("{}{}", char::from(b'A' + a.column as u8), a.row + 2)
}
fn expression(e: &Expression, refs: &mut BTreeSet<(usize, usize)>) -> String {
    match e {
        Expression::Number(v) => v.to_string(),
        Expression::Cell(a) => {
            refs.insert((a.row, a.column));
            excel_cell(*a)
        }
        Expression::Negate(v) => format!("(-{})", expression(v, refs)),
        Expression::Binary { op, left, right } => format!(
            "({}{}{})",
            expression(left, refs),
            match op {
                Operator::Add => "+",
                Operator::Subtract => "-",
                Operator::Multiply => "*",
                Operator::Divide => "/",
            },
            expression(right, refs)
        ),
    }
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Definition {
    cell: String,
    expression: String,
}
pub fn xlsx(t: &Table) -> Result<Vec<u8>, String> {
    t.data.validate()?;
    let mut formulas = BTreeMap::new();
    let mut numeric = BTreeSet::new();
    if let Some(raw) = &t.formulas {
        let p = crate::table_formula::Preview::prepare(&t.data, raw)?;
        if p.apply(&t.data, raw)? != t.data {
            return Err("Saved formula values are inconsistent.".into());
        }
        for d in serde_json::from_str::<Vec<Definition>>(raw)
            .map_err(|_| "Invalid saved definitions.")?
        {
            let a = parse_cell_reference(&d.cell).map_err(|_| "Invalid formula address.")?;
            let e = parse_expression(&d.expression).map_err(str::to_owned)?;
            formulas.insert((a.row, a.column), expression(&e, &mut numeric));
        }
    }
    let mut sheet = format!("{XML}<worksheet xmlns=\"{S}\"><sheetData>");
    for (r, row) in std::iter::once(&t.data.columns)
        .chain(&t.data.rows)
        .enumerate()
    {
        write!(sheet, "<row r=\"{}\">", r + 1).unwrap();
        for (c, cell) in row.iter().enumerate() {
            let addr = format!("{}{}", char::from(b'A' + c as u8), r + 1);
            let key = r.checked_sub(1).map(|r| (r, c));
            if let Some(f) = key.and_then(|k| formulas.get(&k)) {
                let n = cell
                    .trim()
                    .parse::<f64>()
                    .ok()
                    .filter(|n| n.is_finite())
                    .ok_or("Invalid numeric formula result.")?;
                write!(sheet, "<c r=\"{addr}\"><f>{}</f><v>{n}</v></c>", escape(f)?).unwrap();
            } else if key.is_some_and(|k| numeric.contains(&k)) {
                let n = cell
                    .trim()
                    .parse::<f64>()
                    .ok()
                    .filter(|n| n.is_finite())
                    .ok_or("Invalid numeric dependency.")?;
                write!(sheet, "<c r=\"{addr}\"><v>{n}</v></c>").unwrap();
            } else {
                // User text is always inline string, including leading '=' and '@'.
                write!(
                    sheet,
                    r#"<c r="{addr}" t="inlineStr"><is><t xml:space="preserve">{}</t></is></c>"#,
                    escape(cell)?
                )
                .unwrap();
            }
        }
        sheet.push_str("</row>");
    }
    sheet.push_str("</sheetData></worksheet>");
    let book = format!(
        "{XML}<workbook xmlns=\"{S}\" xmlns:r=\"{R}\"><sheets><sheet name=\"Table\" sheetId=\"1\" r:id=\"rId1\"/></sheets><calcPr calcId=\"0\" fullCalcOnLoad=\"1\"/></workbook>"
    );
    package(
        vec![
            ("xl/workbook.xml", book),
            (
                "xl/_rels/workbook.xml.rels",
                relationships(&[("rId1", "worksheet", "worksheets/sheet1.xml")]),
            ),
            ("xl/worksheets/sheet1.xml", sheet),
        ],
        &[
            (
                "xl/workbook.xml",
                "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml",
            ),
            (
                "xl/worksheets/sheet1.xml",
                "application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml",
            ),
        ],
        "xl/workbook.xml",
    )
}
const P: &str = "http://schemas.openxmlformats.org/presentationml/2006/main";
const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const GROUP: &str = r#"<p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/><a:chOff x="0" y="0"/><a:chExt cx="0" cy="0"/></a:xfrm></p:grpSpPr>"#;
const COLOR_MAP: &str = r#"<p:clrMap accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" bg1="lt1" bg2="lt2" tx1="dk1" tx2="dk2" hlink="hlink" folHlink="folHlink"/>"#;
fn shape(
    id: u32,
    name: &str,
    y: u32,
    height: u32,
    size: u32,
    lines: &[String],
) -> Result<String, String> {
    let mut out = format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="{name}"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="685800" y="{y}"/><a:ext cx="10820400" cy="{height}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:noFill/><a:ln><a:noFill/></a:ln></p:spPr><p:txBody><a:bodyPr wrap="square" lIns="0" rIns="0" tIns="0" bIns="0" anchor="t"/><a:lstStyle/>"#
    );
    for line in lines {
        write!(out,r#"<a:p><a:r><a:rPr lang="en-US" sz="{size}"><a:solidFill><a:srgbClr val="202A36"/></a:solidFill><a:latin typeface="Arial"/></a:rPr><a:t>{}</a:t></a:r><a:endParaRPr lang="en-US" sz="{size}"/></a:p>"#,escape(line)?).unwrap();
    }
    if lines.is_empty() {
        out.push_str("<a:p/>");
    }
    out.push_str("</p:txBody></p:sp>");
    Ok(out)
}
fn theme() -> String {
    let mut t = format!(
        r#"{XML}<a:theme xmlns:a="{A}" name="TARA"><a:themeElements><a:clrScheme name="TARA">"#
    );
    for (name, color) in [
        ("dk1", "202A36"),
        ("lt1", "FFFFFF"),
        ("dk2", "344256"),
        ("lt2", "F0F2F5"),
        ("accent1", "2466AE"),
        ("accent2", "147D80"),
        ("accent3", "A95E23"),
        ("accent4", "68579B"),
        ("accent5", "49784C"),
        ("accent6", "AB4B60"),
        ("hlink", "0563C1"),
        ("folHlink", "954F72"),
    ] {
        write!(t, r#"<a:{name}><a:srgbClr val="{color}"/></a:{name}>"#).unwrap();
    }
    t.push_str(r#"</a:clrScheme><a:fontScheme name="TARA"><a:majorFont><a:latin typeface="Arial"/><a:ea typeface=""/><a:cs typeface=""/></a:majorFont><a:minorFont><a:latin typeface="Arial"/><a:ea typeface=""/><a:cs typeface=""/></a:minorFont></a:fontScheme><a:fmtScheme name="TARA"><a:fillStyleLst>"#);
    let fill = r#"<a:solidFill><a:schemeClr val="phClr"/></a:solidFill>"#;
    t.push_str(&fill.repeat(3));
    t.push_str("</a:fillStyleLst><a:lnStyleLst>");
    for width in [9525, 25400, 38100] {
        write!(t,r#"<a:ln w="{width}" cap="flat" cmpd="sng" algn="ctr">{fill}<a:prstDash val="solid"/></a:ln>"#).unwrap();
    }
    t.push_str("</a:lnStyleLst><a:effectStyleLst>");
    t.push_str(&"<a:effectStyle><a:effectLst/></a:effectStyle>".repeat(3));
    t.push_str("</a:effectStyleLst><a:bgFillStyleLst>");
    t.push_str(&fill.repeat(3));
    t.push_str("</a:bgFillStyleLst></a:fmtScheme></a:themeElements></a:theme>");
    t
}
pub fn pptx(deck: &crate::presentation_slide_model::SlideDeck) -> Result<Vec<u8>, String> {
    crate::presentation_slide_model::validate_deck(deck).map_err(str::to_owned)?;
    // Conservative explicit text budgets; reject overfull content rather than omit it.
    // Speaker notes are intentionally not included in this slides-only format.
    let mut parts: Vec<(String, String)> = Vec::new();
    let mut types: Vec<(String, &str)> = vec![
        (
            "ppt/presentation.xml".into(),
            "application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml",
        ),
        (
            "ppt/slideMasters/slideMaster1.xml".into(),
            "application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml",
        ),
        (
            "ppt/slideLayouts/slideLayout1.xml".into(),
            "application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml",
        ),
        (
            "ppt/theme/theme1.xml".into(),
            "application/vnd.openxmlformats-officedocument.theme+xml",
        ),
    ];
    let ns = format!(r#"xmlns:p="{P}" xmlns:a="{A}" xmlns:r="{R}""#);
    let master = format!(
        r#"{XML}<p:sldMaster {ns}><p:cSld name="Master"><p:spTree>{GROUP}</p:spTree></p:cSld>{COLOR_MAP}<p:sldLayoutIdLst><p:sldLayoutId id="2147483649" r:id="rId1"/></p:sldLayoutIdLst><p:txStyles><p:titleStyle/><p:bodyStyle/><p:otherStyle/></p:txStyles></p:sldMaster>"#
    );
    let layout = format!(
        r#"{XML}<p:sldLayout {ns} type="blank" preserve="1"><p:cSld name="Blank"><p:spTree>{GROUP}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sldLayout>"#
    );
    parts.extend([
        ("ppt/slideMasters/slideMaster1.xml".into(), master),
        (
            "ppt/slideMasters/_rels/slideMaster1.xml.rels".into(),
            relationships(&[
                ("rId1", "slideLayout", "../slideLayouts/slideLayout1.xml"),
                ("rId2", "theme", "../theme/theme1.xml"),
            ]),
        ),
        ("ppt/slideLayouts/slideLayout1.xml".into(), layout),
        (
            "ppt/slideLayouts/_rels/slideLayout1.xml.rels".into(),
            relationships(&[("rId1", "slideMaster", "../slideMasters/slideMaster1.xml")]),
        ),
        ("ppt/theme/theme1.xml".into(), theme()),
    ]);
    let mut pres = format!(
        r#"{XML}<p:presentation {ns}><p:sldMasterIdLst><p:sldMasterId id="2147483648" r:id="rId1"/></p:sldMasterIdLst><p:sldIdLst>"#
    );
    let mut rels = vec![(
        "rId1".to_owned(),
        "slideMaster",
        "slideMasters/slideMaster1.xml".to_owned(),
    )];
    // Estimate conservative line widths; no silent overflow/truncation.
    let units = |s: &str| {
        s.chars()
            .map(|c| if c.is_ascii() { 1usize } else { 2 })
            .sum::<usize>()
    };
    for (i, s) in deck.slides.iter().enumerate() {
        if units(&s.title) > 100
            || s.bullets
                .iter()
                .map(|b| (units(b) + 2).div_ceil(65).max(1))
                .sum::<usize>()
                > 10
        {
            return Err(format!(
                "Slide {} exceeds basic PPTX text layout; shorten content or use ODP.",
                i + 1
            ));
        }
        let title = shape(
            2,
            "Title",
            457200,
            1371600,
            3200,
            std::slice::from_ref(&s.title),
        )?;
        let body = shape(
            3,
            "Body",
            2057400,
            4114800,
            2200,
            &s.bullets
                .iter()
                .map(|b| format!("• {b}"))
                .collect::<Vec<_>>(),
        )?;
        let slide = format!(
            r#"{XML}<p:sld {ns}><p:cSld><p:spTree>{GROUP}{title}{body}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>"#
        );
        let n = i + 1;
        let path = format!("ppt/slides/slide{n}.xml");
        types.push((
            path.clone(),
            "application/vnd.openxmlformats-officedocument.presentationml.slide+xml",
        ));
        parts.push((path, slide));
        parts.push((
            format!("ppt/slides/_rels/slide{n}.xml.rels"),
            relationships(&[("rId1", "slideLayout", "../slideLayouts/slideLayout1.xml")]),
        ));
        let rid = format!("rId{}", i + 2);
        write!(pres, r#"<p:sldId id="{}" r:id="{rid}"/>"#, 256 + i).unwrap();
        rels.push((rid, "slide", format!("slides/slide{n}.xml")));
    }
    pres.push_str(r#"</p:sldIdLst><p:sldSz cx="12192000" cy="6858000" type="screen16x9"/><p:notesSz cx="6858000" cy="9144000"/></p:presentation>"#);
    parts.push(("ppt/presentation.xml".into(), pres));
    parts.push((
        "ppt/_rels/presentation.xml.rels".into(),
        relationships(
            &rels
                .iter()
                .map(|(id, kind, target)| (id.as_str(), *kind, target.as_str()))
                .collect::<Vec<_>>(),
        ),
    ));
    let overrides = types
        .iter()
        .map(|(n, m)| (n.as_str(), *m))
        .collect::<Vec<_>>();
    // Build borrowed names separately so no user-controlled ZIP paths are possible.
    let named = parts.iter().map(|(n, s)| (n.as_str(), s.clone())).collect();
    package(named, &overrides, "ppt/presentation.xml")
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_office_exports_preserve_literal_text_and_formula_coordinates() {
        let d = Document {
            title: "Résumé 日本語".into(),
            blocks: vec![crate::document_block_model::DocumentBlock {
                id: 1,
                kind: BlockKind::Paragraph,
                text: "A < B & C\nNext".into(),
            }],
        };
        let doc = docx(&d).unwrap();
        let t = Table {
            id: 1,
            bot: 0,
            revision: 1,
            title: "Synthetic table".into(),
            data: crate::artifact_table::ArtifactTable::new(
                vec!["Input".into(), "Output".into(), "Literal".into()],
                vec![vec!["2".into(), "6".into(), "=HYPERLINK(\"x\")".into()]],
            )
            .unwrap(),
            formulas: Some(r#"[{"cell":"B1","expression":"A1*3"}]"#.into()),
        };
        let deck = crate::presentation_slide_model::SlideDeck {
            title: "Synthetic deck".into(),
            slides: vec![crate::presentation_slide_model::Slide {
                id: 1,
                title: "Résumé 日本語".into(),
                bullets: vec!["A < B & C".into()],
                speaker_notes: None,
            }],
        };
        let presentation = pptx(&deck).unwrap();
        let workbook = xlsx(&t).unwrap();
        let report = table_report(&t).unwrap();
        let contains = |b: &[u8], s: &str| b.windows(s.len()).any(|w| w == s.as_bytes());
        assert!(contains(&doc, "Résumé 日本語"));
        assert!(contains(&presentation, "Résumé 日本語"));
        assert!(contains(&presentation, "A &lt; B &amp; C"));
        assert!(contains(&doc, "A &lt; B &amp; C"));
        assert!(contains(&workbook, "<f>(A2*3)</f><v>6</v>"));
        assert!(contains(
            &workbook,
            "t=\"inlineStr\"><is><t xml:space=\"preserve\">=HYPERLINK"
        ));
        assert!(contains(&report, "<w:tblHeader/>"));
        let mut bad = t.clone();
        bad.data.rows[0][1] = "99".into();
        assert!(xlsx(&bad).is_err());
        if let Some(dir) = std::env::var_os("TARA_OFFICE_FIXTURE_DIR") {
            let dir = std::path::PathBuf::from(dir);
            std::fs::write(dir.join("synthetic.docx"), doc).unwrap();
            std::fs::write(dir.join("synthetic.pptx"), presentation).unwrap();
            std::fs::write(dir.join("synthetic.xlsx"), workbook).unwrap();
            std::fs::write(dir.join("table-report.docx"), report).unwrap();
        }
    }
}
