//! VNCCad: XUATCOC – the stake table of a profile (TRACTUYEN / TRACDOC / DUONGDO) to Excel:
//! names, chainages, distances, plan coordinates on the centre line, ground and design levels,
//! cut / fill depths, and the cut / fill areas and volumes of APMCN.

use cadcraft_doc::{EntityKind, Group, Handle};
use cadcraft_io::xlsx::{Cell, Sheet};
use serde_json::{Value, json};

use super::duongdo::{ProfileInfo, design_of, parse_info, stakes_of};
use super::flow::{Ans, Ask, Flow};
use super::tuyen::Alignment;
use super::*;
use crate::{Result, Session};

const CMD: &str = "xuatcoc";

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new(CMD, "Stake Table to Excel", run_xuatcoc)
            .menu(&["Draw", "Road", "Stake Table to Excel..."])
            .alias(&["bangcoc", "stakestoexcel", "xuatexcel"])
            .params(
                "{profile?: group VNCCAD_TD<n> (default: the last profile), alignment? | alignmentLayer? (default layer TIM_TUYEN, for X/Y of the stakes), \
                 path?: OUT.xlsx (else returns base64 `data` and `name`)} → {stakes, sheets, message}",
            )
            .interactive(|_| Ok(Box::new(Flow::new(CMD, plan_xuatcoc, flow_xuatcoc)))),
    ]
}

fn plan_xuatcoc(s: &Session, a: &[Ans]) -> Option<Ask> {
    // Ask for the centre line only when there is no TIM_TUYEN layer to take it from.
    let has_layer = s.doc().ok().is_some_and(|d| d.layers.iter().any(|l| l.name.eq_ignore_ascii_case("TIM_TUYEN")));
    (a.is_empty() && !has_layer).then(|| Ask::Select("Chọn tim tuyến để ghi tọa độ X, Y của cọc (Enter để bỏ qua)".into()))
}

fn flow_xuatcoc(s: &mut Session, a: &[Ans]) -> Result<Value> {
    let mut p = json!({});
    if let Some(h) = a.first().map(Ans::sel).and_then(|v| v.first().copied())
        && let Some(o) = p.as_object_mut()
    {
        o.insert("alignment".into(), json!(h.hex()));
    }
    let r = run_xuatcoc(s, &p)?;
    // Interactive: the UI saves the file (download on the web, a save dialog on the desktop).
    s.ui_requests.push(("ui.savebytes".into(), json!({ "name": r["name"], "data": r["data"], "message": r["message"] })));
    Ok(json!({ "stakes": r["stakes"], "bytes": r["bytes"] }))
}

/// Text of a table cell as a number ("12,50" and "12.50" alike), if it is one.
fn number(t: &str) -> Option<f64> {
    let t = t.trim();
    if t.is_empty() || t.starts_with("Km") {
        return None;
    }
    t.replace(',', ".").parse::<f64>().ok().filter(|v| v.is_finite())
}

/// The centre line: `alignment`, `alignmentLayer` or the longest curve on TIM_TUYEN.
fn alignment(s: &Session, p: &Value) -> Option<Alignment> {
    let d = s.doc().ok()?;
    let by_handle = p.get("alignment").and_then(|v| v.as_str().and_then(Handle::parse_hex).or_else(|| v.as_u64().map(Handle)));
    if let Some(h) = by_handle {
        return d.entity(h).and_then(|e| Alignment::from_entity(e, bool_or(p, "reverse", false)));
    }
    let layer = str_param(p, "alignmentLayer").unwrap_or("TIM_TUYEN");
    d.space(&cadcraft_doc::Space::Model)?
        .iter()
        .filter(|e| e.common.layer.eq_ignore_ascii_case(layer))
        .filter_map(|e| Alignment::from_entity(e, bool_or(p, "reverse", false)))
        .max_by(|a, b| a.length().total_cmp(&b.length()))
}

/// The earthwork table of APMCN for this profile: its rows as text.
fn quantity_rows(s: &Session, profile: &str) -> Vec<Vec<String>> {
    let Some((g, ..)) = super::daodap::sections_of(s, profile) else { return Vec::new() };
    let Ok(d) = s.doc() else { return Vec::new() };
    g.members
        .iter()
        .filter_map(|h| d.entity(*h))
        .find_map(|e| {
            if let EntityKind::Table(t) = &e.kind { Some(t.cells.iter().map(|r| r.iter().map(|c| c.text.clone()).collect()).collect()) } else { None }
        })
        .unwrap_or_default()
}

fn stake_sheet(s: &Session, g: &Group, info: &ProfileInfo, al: Option<&Alignment>, q: &[Vec<String>], warnings: &mut Vec<String>) -> Result<Sheet> {
    let stakes = stakes_of(s, info, &g.members)?;
    let design = design_of(s, info, &g.members);
    // F đào / F đắp by stake name from the earthwork table (Tên cọc, Lý trình, K/c, F đào, F đắp, …).
    let area = |name: &str| {
        q.iter().find(|r| r.first().is_some_and(|n| n == name)).map(|r| (r.get(3).and_then(|t| number(t)), r.get(4).and_then(|t| number(t))))
    };
    let has_q = !q.is_empty();
    let mut head: Vec<Cell> = ["STT", "Tên cọc", "Lý trình", "Lý trình (m)", "Khoảng cách lẻ (m)", "Cự ly cộng dồn (m)"].map(Cell::from).to_vec();
    if al.is_some() {
        head.extend(["X (m)", "Y (m)"].map(Cell::from));
    }
    head.extend(["Cao độ tự nhiên (m)", "Cao độ thiết kế (m)", "Đắp(+) / Đào(−) (m)"].map(Cell::from));
    if has_q {
        head.extend(["F đào (m²)", "F đắp (m²)"].map(Cell::from));
    }
    let mut rows = vec![head];
    let mut off_line = 0;
    let first = stakes.first().map_or(info.ch0, |x| x.ch);
    let mut prev: Option<f64> = None;
    for (i, st) in stakes.iter().enumerate() {
        let r3 = |v: f64| (v * 1000.0).round() / 1000.0;
        // Chainages are read back from the drawing: to the centimetre, as on the profile.
        let r2 = |v: f64| (v * 100.0).round() / 100.0;
        let mut row: Vec<Cell> = vec![
            ((i + 1) as f64).into(),
            st.name.clone().into(),
            super::road::format_chainage(st.ch).into(),
            r2(st.ch).into(),
            prev.map_or(Cell::Empty, |p| r2(r2(st.ch) - r2(p)).into()),
            r2(r2(st.ch) - r2(first)).into(),
        ];
        if let Some(al) = al {
            match al.at(st.ch - info.ch0) {
                Some((pt, _)) => row.extend([r3(pt.x).into(), r3(pt.y).into()]),
                None => {
                    off_line += 1;
                    row.extend([Cell::Empty, Cell::Empty]);
                }
            }
        }
        // A stake within 5 cm of an end of the red line takes the end level (drawing rounding).
        let ch = match (design.first(), design.last()) {
            (Some(f), _) if st.ch < f.0 && st.ch >= f.0 - 0.05 => f.0,
            (_, Some(l)) if st.ch > l.0 && st.ch <= l.0 + 0.05 => l.0,
            _ => st.ch,
        };
        let z = cadcraft_geom::profile_level(&design, ch);
        row.push(r3(st.ground).into());
        row.push(z.map_or(Cell::Empty, |z| r3(z).into()));
        row.push(z.map_or(Cell::Empty, |z| r3(z - st.ground).into()));
        if has_q {
            let (c, f) = area(&st.name).unwrap_or((None, None));
            row.push(c.map_or(Cell::Empty, Cell::Num));
            row.push(f.map_or(Cell::Empty, Cell::Num));
        }
        rows.push(row);
        prev = Some(st.ch);
    }
    if off_line > 0 {
        warnings.push(format!("{off_line} cọc nằm ngoài chiều dài tim tuyến đã chọn: không ghi tọa độ X, Y."));
    }
    if let Some(al) = al {
        let span = stakes.last().map_or(0.0, |x| x.ch) - info.ch0;
        if (al.length() - span).abs() > 0.5 {
            warnings.push(format!("Tim tuyến dài {:.2} m, trắc dọc dài {span:.2} m: kiểm tra lại đã chọn đúng tim tuyến chưa.", al.length()));
        }
    }
    Ok(Sheet { name: "Bảng cọc".into(), rows, header_rows: 1, widths: vec![6.0, 10.0, 14.0] })
}

fn run_xuatcoc(s: &mut Session, p: &Value) -> Result<Value> {
    let profiles: Vec<(Group, ProfileInfo)> = s.doc()?.groups.iter().filter_map(|g| parse_info(g).map(|i| (g.clone(), i))).collect();
    let (g, info) = match str_param(p, "profile") {
        Some(name) => profiles.into_iter().find(|(g, _)| g.name.eq_ignore_ascii_case(name.trim())),
        None => profiles.into_iter().next_back(),
    }
    .ok_or_else(|| bad(CMD, "chưa có trắc dọc: vẽ bằng TRACTUYEN hoặc TRACDOC trước"))?;
    let al = alignment(s, p);
    let q = quantity_rows(s, &g.name);
    let mut warnings = Vec::new();
    let stakes = stake_sheet(s, &g, &info, al.as_ref(), &q, &mut warnings)?;
    let n = stakes.rows.len().saturating_sub(1);
    let mut sheets = vec![stakes];
    if q.len() > 2 {
        // The earthwork table as drawn: title, header, rows, total; numbers as numbers.
        let rows: Vec<Vec<Cell>> =
            q.iter().skip(1).map(|r| r.iter().map(|t| number(t).map_or_else(|| Cell::from(t.clone()), Cell::Num)).collect()).collect();
        let mut rows2 = vec![q.first().map(|r| r.iter().take(1).map(|t| Cell::Text(t.clone())).collect()).unwrap_or_default()];
        rows2.extend(rows);
        sheets.push(Sheet { name: "Khối lượng đào đắp".into(), rows: rows2, header_rows: 2, widths: vec![10.0, 14.0] });
    }
    let bytes = cadcraft_io::xlsx::write(&sheets);
    let title = s.state().map(|st| st.title.clone()).unwrap_or_else(|_| "Drawing".into());
    let stem = title.rsplit_once('.').map_or(title.as_str(), |(a, _)| a);
    let name = format!("{stem}_bang-coc.xlsx");
    let mut msg = format!(
        "Đã xuất bảng {n} cọc của {}{}{} ra Excel ({} KB).",
        g.name,
        if al.is_some() { ", có tọa độ X, Y" } else { "" },
        if q.is_empty() { "" } else { ", kèm diện tích và khối lượng đào đắp" },
        bytes.len().div_ceil(1024)
    );
    if !warnings.is_empty() {
        msg.push_str(" Lưu ý: ");
        msg.push_str(&warnings.join(" "));
    }
    let sheet_names: Vec<&str> = sheets.iter().map(|x| x.name.as_str()).collect();
    if let Some(_path) = str_param(p, "path") {
        #[cfg(not(target_arch = "wasm32"))]
        {
            std::fs::write(_path, &bytes).map_err(|e| bad(CMD, format!("{_path}: {e}")))?;
            s.echo(msg.clone());
            return Ok(json!({ "path": _path, "bytes": bytes.len(), "stakes": n, "sheets": sheet_names, "warnings": warnings, "message": msg }));
        }
    }
    s.echo(msg.clone());
    Ok(
        json!({ "name": name, "data": super::file::base64_encode(&bytes), "bytes": bytes.len(), "stakes": n, "sheets": sheet_names, "warnings": warnings, "message": msg }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_from_table_text() {
        assert_eq!(number("12,50"), Some(12.5));
        assert_eq!(number(" 3.25 "), Some(3.25));
        assert_eq!(number("Km0+020.00"), None);
        assert_eq!(number("C1"), None);
        assert_eq!(number(""), None);
        assert_eq!(number("NaN"), None);
    }

    #[test]
    fn stake_table_with_coordinates_and_areas() {
        let mut s = Session::new();
        let h = super::super::tuyen::tests::hill(&mut s);
        s.execute("tractuyen", &json!({ "alignment": h.hex(), "interval": 20, "width": 15 })).unwrap();
        // Before a design line: ground only, no areas.
        let r0 = s.execute(CMD, &json!({ "alignment": h.hex() })).unwrap();
        assert_eq!(r0["sheets"].as_array().unwrap().len(), 1);
        s.execute("duongdo", &json!({ "pvi": [[0, 10.0], [150, 14.0], [300, 12.0]] })).unwrap();
        s.execute("apmcn", &json!({ "alignment": h.hex(), "width": 30 })).unwrap();
        let r = s.execute(CMD, &json!({ "alignment": h.hex() })).unwrap();
        assert!(r["stakes"].as_u64().unwrap() > 5, "{r}");
        assert_eq!(r["sheets"], json!(["Bảng cọc", "Khối lượng đào đắp"]));
        let bytes = super::super::file::base64_decode(r["data"].as_str().unwrap()).unwrap();
        assert_eq!(bytes.get(..2), Some(&b"PK"[..]));
        assert!(r["name"].as_str().unwrap().ends_with(".xlsx"));
        // The rows themselves.
        let g = s.doc().unwrap().groups.iter().rev().find_map(|g| parse_info(g).map(|i| (g.clone(), i))).unwrap();
        let al = alignment(&s, &json!({ "alignment": h.hex() }));
        let q = quantity_rows(&s, &g.0.name);
        let mut w = Vec::new();
        let sh = stake_sheet(&s, &g.0, &g.1, al.as_ref(), &q, &mut w).unwrap();
        assert_eq!(sh.rows[0].len(), 13);
        let first = &sh.rows[1];
        assert_eq!(first[1], Cell::Text("Km0".into()));
        // X, Y of the first stake: the start of the centre line.
        let (p0, _) = al.as_ref().unwrap().at(0.0).unwrap();
        assert_eq!(first[6], Cell::Num((p0.x * 1000.0).round() / 1000.0));
        // Some stake has a cut or fill area.
        assert!(
            sh.rows
                .iter()
                .skip(1)
                .any(|r| matches!(r.get(11), Some(Cell::Num(v)) if *v > 0.0) || matches!(r.get(12), Some(Cell::Num(v)) if *v > 0.0))
        );
        // Interactive run asks the UI to save the file.
        s.ui_requests.clear();
        let _ = flow_xuatcoc(&mut s, &[]).unwrap();
        assert!(s.ui_requests.iter().any(|(id, p)| id == "ui.savebytes" && p["name"].as_str().is_some_and(|n| n.ends_with(".xlsx"))));
    }

    #[test]
    fn errors_and_hostile_params() {
        let mut s = Session::new();
        assert!(s.execute(CMD, &json!({})).is_err());
        let h = super::super::tuyen::tests::hill(&mut s);
        s.execute("tractuyen", &json!({ "alignment": h.hex(), "interval": 50, "width": 10 })).unwrap();
        assert!(s.execute(CMD, &json!({ "profile": "nope" })).is_err());
        for p in [json!({ "alignment": "zzz" }), json!({ "alignment": 1u64 << 60 }), json!({ "alignmentLayer": 5 }), json!({ "path": 7 })] {
            let _ = s.execute(CMD, &p);
        }
    }
}
