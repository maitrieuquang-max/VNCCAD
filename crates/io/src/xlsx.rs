//! VNCCad: a small Excel (.xlsx, Office Open XML) writer for tables made by commands: text and
//! numbers, a bold header row, column widths, a frozen header. No formulas, no styles beyond
//! that; Excel, LibreOffice and Google Sheets open it.

/// One cell.
#[derive(Clone, Debug, PartialEq)]
pub enum Cell {
    Empty,
    Text(String),
    Num(f64),
}

impl From<&str> for Cell {
    fn from(s: &str) -> Self {
        Cell::Text(s.to_string())
    }
}
impl From<String> for Cell {
    fn from(s: String) -> Self {
        if s.is_empty() { Cell::Empty } else { Cell::Text(s) }
    }
}
impl From<f64> for Cell {
    fn from(v: f64) -> Self {
        if v.is_finite() { Cell::Num(v) } else { Cell::Empty }
    }
}

/// A worksheet: its name, rows (the first `header_rows` bold and frozen), column widths in
/// characters (missing ones are sized to the content).
#[derive(Clone, Debug, Default)]
pub struct Sheet {
    pub name: String,
    pub rows: Vec<Vec<Cell>>,
    pub header_rows: usize,
    pub widths: Vec<f64>,
}

fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            // Control characters are not allowed in XML 1.0.
            c if (c as u32) < 0x20 && !matches!(c, '\t' | '\n' | '\r') => {}
            c => o.push(c),
        }
    }
    o
}

/// "A", "B", …, "Z", "AA", … for a 0-based column.
fn col_name(mut i: usize) -> String {
    let mut s = Vec::new();
    loop {
        s.push(b'A' + (i % 26) as u8);
        if i < 26 {
            break;
        }
        i = i / 26 - 1;
    }
    s.reverse();
    String::from_utf8(s).unwrap_or_default()
}

/// Sheet names: at most 31 characters, none of `[]:*?/\`, unique.
fn sheet_names(sheets: &[Sheet]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for (i, s) in sheets.iter().enumerate() {
        let mut n: String = s.name.chars().filter(|c| !matches!(c, '[' | ']' | ':' | '*' | '?' | '/' | '\\')).take(28).collect();
        if n.trim().is_empty() {
            n = format!("Sheet{}", i + 1);
        }
        let base = n.clone();
        let mut k = 2;
        while out.iter().any(|o| o.eq_ignore_ascii_case(&n)) {
            n = format!("{base}{k}");
            k += 1;
        }
        out.push(n);
    }
    out
}

fn sheet_xml(s: &Sheet) -> String {
    let ncols = s.rows.iter().map(Vec::len).max().unwrap_or(0);
    let mut x = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">"#,
    );
    if s.header_rows > 0 && s.rows.len() > s.header_rows {
        x.push_str(&format!(
            r#"<sheetViews><sheetView workbookViewId="0"><pane ySplit="{0}" topLeftCell="A{1}" activePane="bottomLeft" state="frozen"/></sheetView></sheetViews>"#,
            s.header_rows,
            s.header_rows + 1
        ));
    }
    if ncols > 0 {
        x.push_str("<cols>");
        for c in 0..ncols {
            let w = s.widths.get(c).copied().filter(|w| w.is_finite() && *w > 0.0).unwrap_or_else(|| {
                let longest = s
                    .rows
                    .iter()
                    .filter_map(|r| match r.get(c) {
                        Some(Cell::Text(t)) => Some(t.chars().count() as f64),
                        Some(Cell::Num(_)) => Some(10.0),
                        _ => None,
                    })
                    .fold(6.0, f64::max);
                (longest + 2.0).min(60.0)
            });
            x.push_str(&format!(r#"<col min="{0}" max="{0}" width="{1:.1}" customWidth="1"/>"#, c + 1, w.min(255.0)));
        }
        x.push_str("</cols>");
    }
    x.push_str("<sheetData>");
    for (ri, row) in s.rows.iter().enumerate() {
        x.push_str(&format!(r#"<row r="{}">"#, ri + 1));
        let style = if ri < s.header_rows { r#" s="1""# } else { "" };
        for (ci, cell) in row.iter().enumerate() {
            let r = format!("{}{}", col_name(ci), ri + 1);
            match cell {
                Cell::Empty => {}
                Cell::Text(t) => x.push_str(&format!(r#"<c r="{r}"{style} t="inlineStr"><is><t xml:space="preserve">{}</t></is></c>"#, esc(t))),
                Cell::Num(v) if v.is_finite() => x.push_str(&format!(r#"<c r="{r}"{style}><v>{v}</v></c>"#)),
                Cell::Num(_) => {}
            }
        }
        x.push_str("</row>");
    }
    x.push_str("</sheetData></worksheet>");
    x
}

/// The .xlsx file of `sheets` (at least one sheet is written).
pub fn write(sheets: &[Sheet]) -> Vec<u8> {
    let empty = [Sheet { name: "Sheet1".into(), ..Sheet::default() }];
    let sheets = if sheets.is_empty() { &empty[..] } else { sheets };
    let names = sheet_names(sheets);
    let mut ct = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/>"#,
    );
    let mut wb = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets>"#,
    );
    let mut rels = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#,
    );
    let mut parts: Vec<(String, Vec<u8>)> = Vec::new();
    for (i, (s, n)) in sheets.iter().zip(&names).enumerate() {
        let k = i + 1;
        ct.push_str(&format!(r#"<Override PartName="/xl/worksheets/sheet{k}.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>"#));
        wb.push_str(&format!(r#"<sheet name="{}" sheetId="{k}" r:id="rId{k}"/>"#, esc(n)));
        rels.push_str(&format!(r#"<Relationship Id="rId{k}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet{k}.xml"/>"#));
        parts.push((format!("xl/worksheets/sheet{k}.xml"), sheet_xml(s).into_bytes()));
    }
    let style_id = sheets.len() + 1;
    rels.push_str(&format!(r#"<Relationship Id="rId{style_id}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>"#));
    ct.push_str("</Types>");
    wb.push_str("</sheets></workbook>");
    let root = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#;
    // Two cell formats: 0 plain, 1 bold with a light fill (headers).
    let styles = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><fonts count="2"><font><sz val="11"/><name val="Arial"/></font><font><b/><sz val="11"/><name val="Arial"/></font></fonts><fills count="3"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill><fill><patternFill patternType="solid"><fgColor rgb="FFDDEBF7"/></patternFill></fill></fills><borders count="1"><border/></borders><cellStyleXfs count="1"><xf/></cellStyleXfs><cellXfs count="2"><xf xfId="0"/><xf xfId="0" fontId="1" fillId="2" applyFont="1" applyFill="1"/></cellXfs><cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles></styleSheet>"#;
    let mut files: Vec<(&str, &[u8])> = vec![
        ("[Content_Types].xml", ct.as_bytes()),
        ("_rels/.rels", root.as_bytes()),
        ("xl/workbook.xml", wb.as_bytes()),
        ("xl/_rels/workbook.xml.rels", rels.as_bytes()),
        ("xl/styles.xml", styles.as_bytes()),
    ];
    for (n, b) in &parts {
        files.push((n.as_str(), b.as_slice()));
    }
    crate::kml::zip_files(&files)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_and_names() {
        assert_eq!(col_name(0), "A");
        assert_eq!(col_name(25), "Z");
        assert_eq!(col_name(26), "AA");
        assert_eq!(col_name(27 * 26), "AAA");
        let n = sheet_names(&[
            Sheet { name: "Bảng/cọc".into(), ..Sheet::default() },
            Sheet { name: "bảngcọc".into(), ..Sheet::default() },
            Sheet::default(),
        ]);
        assert_eq!(n, vec!["Bảngcọc".to_string(), "bảngcọc2".into(), "Sheet3".into()]);
    }

    #[test]
    fn writes_a_zip_with_the_parts() {
        let s = Sheet {
            name: "Cọc".into(),
            rows: vec![vec!["Tên".into(), "Z".into()], vec!["C1 <&>".into(), 10.5.into()], vec![Cell::Empty, f64::NAN.into()]],
            header_rows: 1,
            widths: vec![],
        };
        let z = write(&[s]);
        assert_eq!(z.get(..4), Some(&[0x50, 0x4b, 0x03, 0x04][..]));
        // Six files: content types, two rels, workbook, styles, one sheet.
        let count = z.windows(4).filter(|w| *w == [0x50, 0x4b, 0x01, 0x02]).count();
        assert_eq!(count, 6);
        let xml = sheet_xml(&Sheet { rows: vec![vec!["C1 <&>".into(), 10.5.into()]], ..Sheet::default() });
        assert!(xml.contains("C1 &lt;&amp;&gt;") && xml.contains("<v>10.5</v>"), "{xml}");
        // An empty workbook still opens.
        assert!(!write(&[]).is_empty());
    }
}
