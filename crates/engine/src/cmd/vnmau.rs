//! VNCCad drawing templates for Vietnamese engineering drawings.
//!
//! - VNSTYLES: the text style `VN` and dimension styles `VN_1-<scale>` sized so that, on paper,
//!   text and dimension figures are 2.5 mm high with 2.5 mm arrows (the usual sizes in
//!   TCVN 7284 / ISO 3098 lettering and ISO 129 dimensioning), one style per drawing scale.
//! - KHUNGTEN: a sheet (A0–A4, landscape or portrait) with its frame and a title block, as a
//!   block with attributes. Frame margins follow TCVN 7285:2003 (ISO 5457): 20 mm on the
//!   binding (left) edge and 10 mm elsewhere, all adjustable. The title block is 180 mm wide
//!   (ISO 7200) and its attribute tags (DU_AN, HANG_MUC, TEN_BAN_VE, SO_TO, TONG_SO_TO, TY_LE…)
//!   are the ones the sheet set manager fills in. The layout of the title block is a VNCCad
//!   design: companies can redefine the block with their own and keep the tags.
//!
//! Sizes are in paper millimetres and scaled to the drawing: in model space by the drawing
//! scale and unit (`scale` 100, `unit` "mm" → 1 paper mm = 100 drawing units), in a layout 1:1.

use std::sync::Arc;

use cadcraft_color::Color;
use cadcraft_doc::{Attrib, Block, Common, Entity, EntityKind, HAlign, Layer, Line, Lineweight, LwPolyline, Space, Text, VAlign};
use cadcraft_geom::{PolyVertex, Vec2, Vec3};
use serde_json::{Value, json};

use super::*;
use crate::{Result, Session};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("vnstyles", "Text & Dimension Styles (TCVN)", run_vnstyles)
            .menu(&["Format", "Text & Dimension Styles (TCVN)"])
            .alias(&["kieuchu", "vnstyle"])
            .params("{scales?: [100, …] (default [1, 10, 20, 50, 100, 200, 500, 1000]), unit?: \"mm\" | \"cm\" | \"m\" (drawing unit, default mm), font?: \"Arial\", current?: scale}"),
        CommandSpec::new("khungten", "Sheet Frame & Title Block (TCVN)", run_khungten)
            .menu(&["Insert", "Sheet Frame & Title Block (TCVN)"])
            .alias(&["khung", "titleblock"])
            .params(
                "{size?: \"A0\"…\"A4\" (default A3), orientation?: \"ngang\" | \"dung\" (default ngang; A4 dung), scale?: 100, unit?: \"mm\" | \"cm\" | \"m\", at?: [x,y] (lower-left corner of the sheet, default 0,0), margins?: [left, right, top, bottom] mm (default 20,10,10,10), fields?: {DU_AN, HANG_MUC, TEN_BAN_VE, SO_TO, TONG_SO_TO, TY_LE, NGAY, DON_VI, CHU_NHIEM, CHU_TRI, KIEM_TRA, THIET_KE, MA_DU_AN}} → {handle, block, sheet: [[x0,y0],[x1,y1]], area: [[x0,y0],[x1,y1]] (inside the frame, above the title block), paperUnit}",
            ),
    ]
}

/// Drawing units per paper millimetre for `scale` and `unit` (model space).
pub(crate) fn units_per_mm(scale: f64, unit: &str) -> f64 {
    match unit {
        "m" => scale / 1000.0,
        "cm" => scale / 10.0,
        _ => scale,
    }
}

fn unit_of(p: &Value) -> Result<&'static str> {
    match str_param(p, "unit").map(|u| u.trim().to_ascii_lowercase()).as_deref() {
        None | Some("mm") | Some("") => Ok("mm"),
        Some("cm") => Ok("cm"),
        Some("m") => Ok("m"),
        Some(o) => Err(bad("khungten", format!("đơn vị \"{o}\" không hợp lệ (mm, cm hoặc m)"))),
    }
}

/// Run another command as part of this one (one undo step for the whole template).
pub(crate) fn quietly(s: &mut Session, id: &str, p: &Value) -> Result<Value> {
    let n = s.state().map(|st| st.undo.len()).unwrap_or(0);
    let r = s.execute(id, p);
    if let Ok(st) = s.state_mut() {
        st.undo.truncate(n);
    }
    r
}

pub(crate) fn dimstyle_name(scale: f64, unit: &str) -> String {
    let sc = if scale.fract() == 0.0 { format!("{scale:.0}") } else { format!("{scale}") };
    if unit == "mm" { format!("VN_1-{sc}") } else { format!("VN_1-{sc}_{unit}") }
}

/// Make sure the `VN` text style exists (font `font`, height 0 = set per text).
pub(crate) fn ensure_text_style(s: &mut Session, font: &str) -> Result<()> {
    quietly(s, "style", &json!({ "name": "VN", "font": font, "height": 0.0, "widthFactor": 1.0 }))?;
    Ok(())
}

fn run_vnstyles(s: &mut Session, p: &Value) -> Result<Value> {
    let unit = unit_of(p)?;
    let font = str_param(p, "font").unwrap_or("Arial").to_string();
    let scales: Vec<f64> = match p.get("scales").and_then(Value::as_array) {
        Some(a) => a.iter().filter_map(Value::as_f64).filter(|x| x.is_finite() && *x > 0.0 && *x <= 1e6).collect(),
        None => vec![1.0, 10.0, 20.0, 50.0, 100.0, 200.0, 500.0, 1000.0],
    };
    if scales.is_empty() {
        return Err(bad("vnstyles", "cần ít nhất một tỷ lệ, ví dụ scales: [100]"));
    }
    ensure_text_style(s, &font)?;
    let decimals = match unit {
        "m" => 2,
        "cm" => 1,
        _ => 0,
    };
    let mut made = Vec::new();
    for sc in &scales {
        let name = dimstyle_name(*sc, unit);
        quietly(
            s,
            "dimstyle",
            &json!({
                "name": name,
                "DIMSCALE": units_per_mm(*sc, unit),
                "DIMTXT": 2.5, "DIMASZ": 2.5, "DIMEXE": 2.0, "DIMEXO": 1.0, "DIMGAP": 1.0, "DIMDLI": 7.0,
                "DIMCEN": 2.5, "DIMTAD": 1, "DIMLUNIT": 2, "DIMDEC": decimals, "DIMZIN": 8, "DIMDSEP": ",", "DIMTXSTY": "VN",
            }),
        )?;
        made.push(name);
    }
    let current = p.get("current").and_then(Value::as_f64).or_else(|| scales.first().copied()).map(|c| dimstyle_name(c, unit));
    if let Some(c) = &current
        && made.contains(c)
    {
        quietly(s, "dimstyle.current", &json!({ "name": c }))?;
    }
    s.echo(format!("Đã tạo kiểu chữ VN và {} kiểu kích thước: {}.", made.len(), made.join(", ")));
    Ok(json!({ "textStyle": "VN", "dimStyles": made, "current": current }))
}

// --- sheet and title block ----------------------------------------------------------------------

/// Sheet size in mm (landscape: width > height).
pub(crate) fn sheet_size(size: &str) -> Option<(f64, f64)> {
    match size.trim().to_ascii_uppercase().as_str() {
        "A0" => Some((1189.0, 841.0)),
        "A1" => Some((841.0, 594.0)),
        "A2" => Some((594.0, 420.0)),
        "A3" => Some((420.0, 297.0)),
        "A4" => Some((297.0, 210.0)),
        _ => None,
    }
}

/// Title block outline: 180 × 48 mm.
pub const TB_W: f64 = 180.0;
pub const TB_H: f64 = 48.0;

struct Builder {
    out: Vec<(EntityKind, u16)>,
}

impl Builder {
    fn line(&mut self, a: (f64, f64), b: (f64, f64), lw: u16) {
        self.out.push((EntityKind::Line(Line { a: Vec3::new(a.0, a.1, 0.0), b: Vec3::new(b.0, b.1, 0.0) }), lw));
    }
    fn rect(&mut self, x0: f64, y0: f64, x1: f64, y1: f64, lw: u16) {
        let v = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)].iter().map(|(x, y)| PolyVertex::new(Vec2::new(*x, *y))).collect();
        self.out.push((EntityKind::LwPolyline(LwPolyline { vertices: v, closed: true, const_width: 0.0, elevation: 0.0, plinegen: false }), lw));
    }
    fn text_kind(at: (f64, f64), h: f64, s: &str, ha: HAlign, va: VAlign) -> Text {
        let p = Vec3::new(at.0, at.1, 0.0);
        let aligned = !(ha == HAlign::Left && va == VAlign::Baseline);
        Text {
            insert: p,
            align_pt: aligned.then_some(p),
            height: h,
            value: s.to_string(),
            rotation: 0.0,
            width_factor: 1.0,
            oblique: 0.0,
            style: "VN".into(),
            halign: ha,
            valign: va,
        }
    }
    fn label(&mut self, at: (f64, f64), h: f64, s: &str) {
        self.out.push((EntityKind::Text(Self::text_kind(at, h, s, HAlign::Left, VAlign::Middle)), 18));
    }
    fn attr(&mut self, tag: &str, prompt: &str, at: (f64, f64), h: f64, default: &str, ha: HAlign) {
        self.out.push((
            EntityKind::AttDef(Attrib {
                tag: tag.into(),
                text: Self::text_kind(at, h, default, ha, VAlign::Middle),
                invisible: false,
                constant: false,
                prompt: prompt.into(),
            }),
            18,
        ));
    }
}

/// The sheet (edge, frame, title block) in paper mm, lower-left corner of the sheet at 0,0.
fn sheet_entities(w: f64, h: f64, m: [f64; 4]) -> Vec<(EntityKind, u16)> {
    let [ml, mr, mt, mb] = m;
    let mut b = Builder { out: Vec::new() };
    // Sheet edge (thin) and frame (thick).
    b.rect(0.0, 0.0, w, h, 13);
    b.rect(ml, mb, w - mr, h - mt, 50);
    // Title block, bottom right inside the frame.
    let (x0, y0) = (w - mr - TB_W, mb);
    let (x1, y1) = (w - mr, mb + TB_H);
    b.rect(x0, y0, x1, y1, 50);
    let xs = x0 + 70.0; // left part: unit and signatures; right part: project and title
    b.line((xs, y0), (xs, y1), 50);
    // Left part: unit name (32..48), then four signature rows of 8 mm.
    b.line((x0, y0 + 32.0), (xs, y0 + 32.0), 25);
    for k in 1..4 {
        let y = y0 + 8.0 * f64::from(k);
        b.line((x0, y), (xs, y), 18);
    }
    b.line((x0 + 20.0, y0), (x0 + 20.0, y0 + 32.0), 18);
    b.line((x0 + 52.0, y0), (x0 + 52.0, y0 + 32.0), 18);
    b.attr("DON_VI", "Đơn vị thiết kế", (x0 + 35.0, y0 + 40.0), 3.0, "ĐƠN VỊ THIẾT KẾ", HAlign::Center);
    for (k, (label, tag)) in
        [("Thiết kế", "THIET_KE"), ("Kiểm tra", "KIEM_TRA"), ("Chủ trì", "CHU_TRI"), ("Chủ nhiệm", "CHU_NHIEM")].iter().enumerate()
    {
        let yc = y0 + 4.0 + 8.0 * k as f64;
        b.label((x0 + 1.5, yc), 2.0, label);
        b.attr(tag, label, (x0 + 21.5, yc), 2.5, "", HAlign::Left);
    }
    // Right part: project (40..48), item (32..40), title (8..32), scale / date / sheet (0..8).
    b.line((xs, y0 + 40.0), (x1, y0 + 40.0), 18);
    b.line((xs, y0 + 32.0), (x1, y0 + 32.0), 25);
    b.line((xs, y0 + 8.0), (x1, y0 + 8.0), 25);
    b.label((xs + 1.5, y0 + 44.0), 2.0, "Dự án:");
    b.attr("DU_AN", "Dự án", (xs + 14.0, y0 + 44.0), 2.5, "", HAlign::Left);
    b.label((xs + 1.5, y0 + 36.0), 2.0, "Hạng mục:");
    b.attr("HANG_MUC", "Hạng mục", (xs + 18.0, y0 + 36.0), 2.5, "", HAlign::Left);
    b.attr("TEN_BAN_VE", "Tên bản vẽ", (xs + 55.0, y0 + 20.0), 5.0, "TÊN BẢN VẼ", HAlign::Center);
    b.attr("MA_DU_AN", "Mã hiệu bản vẽ", (x1 - 1.5, y0 + 11.0), 2.0, "", HAlign::Right);
    for xv in [xs + 36.0, xs + 72.0] {
        b.line((xv, y0), (xv, y0 + 8.0), 18);
    }
    b.label((xs + 1.5, y0 + 4.0), 2.0, "Tỷ lệ");
    b.attr("TY_LE", "Tỷ lệ", (xs + 12.0, y0 + 4.0), 2.5, "", HAlign::Left);
    b.label((xs + 37.5, y0 + 4.0), 2.0, "Ngày");
    b.attr("NGAY", "Ngày", (xs + 47.0, y0 + 4.0), 2.5, "", HAlign::Left);
    b.label((xs + 73.5, y0 + 4.0), 2.0, "Tờ");
    b.attr("SO_TO", "Số tờ", (xs + 80.0, y0 + 4.0), 2.5, "", HAlign::Left);
    b.label((xs + 93.0, y0 + 4.0), 2.0, "/");
    b.attr("TONG_SO_TO", "Tổng số tờ", (xs + 96.0, y0 + 4.0), 2.5, "", HAlign::Left);
    b.out
}

/// Room (paper mm) for each title block field, inside its cell.
fn field_room(tag: &str) -> Option<f64> {
    Some(match tag {
        "DON_VI" => 66.0,
        "TEN_BAN_VE" => 106.0,
        "DU_AN" => 94.0,
        "HANG_MUC" => 90.0,
        "THIET_KE" | "KIEM_TRA" | "CHU_TRI" | "CHU_NHIEM" => 29.0,
        "TY_LE" => 23.0,
        "NGAY" => 24.0,
        "MA_DU_AN" => 60.0,
        _ => return None,
    })
}

/// Narrow, then shrink, a field's text so that it stays inside its cell (`k` drawing units per
/// paper mm): long company names and sheet titles no longer run over the frame.
pub(crate) fn fit_attribs(attribs: &mut [Attrib], k: f64) {
    for a in attribs.iter_mut() {
        let Some(room) = field_room(&a.tag).map(|r| r * k) else { continue };
        let t = &mut a.text;
        let w = cadcraft_fonts::line_width(&t.value, t.height, t.width_factor);
        if !(w.is_finite() && w > room && room > 0.0 && t.width_factor > 0.0) {
            continue;
        }
        let wf = (t.width_factor * room / w).max(0.7);
        let w2 = cadcraft_fonts::line_width(&t.value, t.height, wf);
        if w2 > room && w2 > 0.0 {
            t.height *= room / w2;
        }
        t.width_factor = wf;
    }
}

fn run_khungten(s: &mut Session, p: &Value) -> Result<Value> {
    let size = str_param(p, "size").unwrap_or("A3").trim().to_ascii_uppercase();
    let (lw, lh) = sheet_size(&size).ok_or_else(|| bad("khungten", format!("khổ giấy \"{size}\" không có (A0, A1, A2, A3, A4)")))?;
    let portrait = match str_param(p, "orientation").map(|o| o.trim().to_ascii_lowercase()).as_deref() {
        Some("dung" | "đứng" | "portrait" | "doc" | "dọc") => true,
        Some("ngang" | "landscape") => false,
        None => size == "A4",
        Some(o) => return Err(bad("khungten", format!("hướng giấy \"{o}\" không hợp lệ (ngang hoặc dung)"))),
    };
    let (w, h) = if portrait { (lh, lw) } else { (lw, lh) };
    let mut m = [20.0, 10.0, 10.0, 10.0];
    if let Some(a) = p.get("margins").and_then(Value::as_array) {
        for (i, v) in a.iter().take(4).enumerate() {
            if let (Some(x), Some(slot)) = (v.as_f64().filter(|x| x.is_finite() && *x >= 0.0 && *x < 100.0), m.get_mut(i)) {
                *slot = x;
            }
        }
    }
    if w - m[0] - m[1] < TB_W || h - m[2] - m[3] < TB_H + 20.0 {
        return Err(bad("khungten", "lề quá rộng so với khổ giấy"));
    }
    let unit = unit_of(p)?;
    let scale = f64_or(p, "scale", 100.0);
    if !(scale.is_finite() && scale > 0.0 && scale <= 1e6) {
        return Err(bad("khungten", "tỷ lệ phải là số dương, ví dụ 100 cho 1:100"));
    }
    let paper = matches!(s.layout_space(), Space::Paper(_));
    let k = if paper { 1.0 } else { units_per_mm(scale, unit) };
    let at = point_param(p, "at").unwrap_or(Vec2::ZERO);
    let font = str_param(p, "font").unwrap_or("Arial").to_string();
    ensure_text_style(s, &font)?;

    // The block is defined in paper millimetres; the insert carries the scale.
    let name = format!(
        "VN_KHUNG_{size}_{}{}",
        if portrait { "DUNG" } else { "NGANG" },
        if m == [20.0, 10.0, 10.0, 10.0] { String::new() } else { format!("_{}_{}_{}_{}", m[0], m[1], m[2], m[3]) }
    );
    let name = name.replace('.', "-");
    let d = s.doc_mut()?;
    if !d.layers.iter().any(|l| l.name.eq_ignore_ascii_case("KHUNG_TEN")) {
        d.layers.push(Layer {
            name: "KHUNG_TEN".into(),
            color: Color::Index(7),
            lineweight: Lineweight::Mm100(50),
            description: "Khung tên".into(),
            ..Layer::default()
        });
    }
    let mut blk = Block::new(&name);
    for (kind, lw) in sheet_entities(w, h, m) {
        let mut e = Entity::new(d.new_handle(), kind);
        e.common = Common { layer: "0".into(), lineweight: Lineweight::Mm100(lw), color: Color::ByBlock, ..Common::default() };
        blk.entities.push(e);
    }
    d.blocks.insert(name.clone(), Arc::new(blk));

    let mut vals = p.get("fields").and_then(Value::as_object).cloned().unwrap_or_default();
    let upper: serde_json::Map<String, Value> = vals.iter().map(|(t, v)| (t.to_ascii_uppercase(), v.clone())).collect();
    vals = upper;
    if !vals.contains_key("TY_LE") {
        let sc = if paper {
            "1:1".to_string()
        } else if scale.fract() == 0.0 {
            format!("1:{scale:.0}")
        } else {
            format!("1:{scale}")
        };
        vals.insert("TY_LE".into(), json!(sc));
    }
    // Non-text values (numbers) are written as text.
    for v in vals.values_mut() {
        if !v.is_string() {
            *v = json!(v.to_string());
        }
    }
    let handle = super::blocks::insert(s, &name, at, k, 0.0, &vals)?;
    let d = s.doc_mut()?;
    d.modify_entity(handle, |e| {
        e.common.layer = "KHUNG_TEN".into();
        if let EntityKind::Insert(ins) = &mut e.kind {
            fit_attribs(&mut ins.attribs, k);
        }
    })?;
    let sheet = [[at.x, at.y], [at.x + w * k, at.y + h * k]];
    let area = [[at.x + m[0] * k, at.y + (m[3] + TB_H) * k], [at.x + (w - m[1]) * k, at.y + (h - m[2]) * k]];
    s.echo(format!("Đã chèn khung bản vẽ {size} {} tỷ lệ 1:{scale} (block {name}).", if portrait { "đứng" } else { "ngang" }));
    Ok(json!({ "handle": handle.hex(), "block": name, "sheet": sheet, "area": area, "paperUnit": k }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn metric() -> Session {
        let mut s = Session::new();
        s.execute("new", &json!({ "metric": true })).unwrap();
        s
    }

    #[test]
    fn styles_for_each_scale() {
        let mut s = metric();
        let r = s.execute("vnstyles", &json!({ "scales": [100, 200], "unit": "mm" })).unwrap();
        assert_eq!(r["dimStyles"], json!(["VN_1-100", "VN_1-200"]));
        let st = s.execute("dimstyle.list", &json!({ "name": "VN_1-200" })).unwrap();
        assert_eq!(st["variables"]["DIMSCALE"], json!(200.0));
        assert_eq!(st["variables"]["DIMTXT"], json!(2.5));
        assert_eq!(st["variables"]["DIMTXSTY"], json!("VN"));
        assert_eq!(st["current"], json!("VN_1-100"));
        // Metres: 1:1000 → 1 paper mm = 1 m.
        let r = s.execute("vnstyles", &json!({ "scales": [1000], "unit": "m" })).unwrap();
        assert_eq!(r["dimStyles"], json!(["VN_1-1000_m"]));
        let st = s.execute("dimstyle.list", &json!({ "name": "VN_1-1000_m" })).unwrap();
        assert_eq!(st["variables"]["DIMSCALE"], json!(1.0));
        assert!(s.execute("vnstyles", &json!({ "scales": [] })).is_err());
    }

    #[test]
    fn sheet_with_title_block_is_one_undo_step() {
        let mut s = metric();
        let undo0 = s.state().unwrap().undo.len();
        let r = s
            .execute(
                "khungten",
                &json!({ "size": "A1", "scale": 50, "fields": { "du_an": "Cầu Ngã Ba", "TEN_BAN_VE": "BỐ TRÍ CHUNG", "SO_TO": 1, "TONG_SO_TO": "12" } }),
            )
            .unwrap();
        assert_eq!(s.state().unwrap().undo.len(), undo0 + 1);
        assert_eq!(r["block"], "VN_KHUNG_A1_NGANG");
        assert_eq!(r["sheet"], json!([[0.0, 0.0], [841.0 * 50.0, 594.0 * 50.0]]));
        assert_eq!(r["area"][0], json!([1000.0, (10.0 + TB_H) * 50.0]));
        let d = s.doc().unwrap();
        let h = cadcraft_doc::Handle::parse_hex(r["handle"].as_str().unwrap()).unwrap();
        let EntityKind::Insert(ins) = &d.entity(h).unwrap().kind else { panic!("not an insert") };
        let val = |t: &str| ins.attribs.iter().find(|a| a.tag == t).map(|a| a.text.value.clone()).unwrap_or_default();
        assert_eq!(val("DU_AN"), "Cầu Ngã Ba");
        assert_eq!(val("SO_TO"), "1");
        assert_eq!(val("TY_LE"), "1:50");
        assert_eq!(ins.scale.x, 50.0);
        assert_eq!(d.entity(h).unwrap().common.layer, "KHUNG_TEN");
        // One undo removes it all.
        s.execute("undo", &json!({})).unwrap();
        assert!(s.doc().unwrap().entity(h).is_none());
    }

    #[test]
    fn every_size_and_orientation_fits() {
        for size in ["A0", "A1", "A2", "A3", "A4"] {
            for o in ["ngang", "dung"] {
                let mut s = metric();
                let r = s.execute("khungten", &json!({ "size": size, "orientation": o, "scale": 1 })).unwrap();
                let a = &r["area"];
                let (x0, y0, x1, y1) = (a[0][0].as_f64().unwrap(), a[0][1].as_f64().unwrap(), a[1][0].as_f64().unwrap(), a[1][1].as_f64().unwrap());
                assert!(x1 > x0 && y1 > y0, "{size} {o}: {a}");
            }
        }
        let mut s = metric();
        assert!(s.execute("khungten", &json!({ "size": "B5" })).is_err());
        assert!(s.execute("khungten", &json!({ "unit": "inch" })).is_err());
        assert!(s.execute("khungten", &json!({ "scale": -1 })).is_err());
        assert!(s.execute("khungten", &json!({ "size": "A4", "orientation": "ngang", "margins": [60, 60, 10, 10] })).is_err());
    }

    #[test]
    fn sheet_set_fills_the_title_block() {
        // The tags are the ones SHEETSET's fill uses.
        let ents = sheet_entities(420.0, 297.0, [20.0, 10.0, 10.0, 10.0]);
        let tags: Vec<String> = ents.iter().filter_map(|(k, _)| if let EntityKind::AttDef(a) = k { Some(a.tag.clone()) } else { None }).collect();
        for t in ["SO_TO", "TEN_BAN_VE", "TONG_SO_TO", "DU_AN", "MA_DU_AN"] {
            assert!(tags.iter().any(|x| x == t), "missing {t}");
        }
    }
}
