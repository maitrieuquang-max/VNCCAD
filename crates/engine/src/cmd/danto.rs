//! VNCCad: DANTO – lay a profile (TRACTUYEN / TRACDOC / DUONGDO) and its cross sections
//! (TRACTUYEN / APMCN) out on sheet layouts. Each sheet is a layout with the TCVN frame and title
//! block (KHUNGTEN) and locked viewports at the drawing's own scales, ready for PUBLISH.
//!
//! - Profile: cut along the chainage at stakes; every sheet repeats the band's label column.
//! - Cross sections: placed in stake order, a grid of whole sections per sheet.
//! - Earthwork table (APMCN): split between rows, the title and the header repeated.
//!
//! Nothing in model space moves; running it again replaces the sheets it made before.

use cadcraft_color::Color;
use cadcraft_doc::{Common, EntityKind, Group, Handle, Layer, Space, Table, Viewport};
use cadcraft_geom::{Bounds2, Vec2};
use serde_json::{Value, json};

use super::duongdo::{ProfileInfo, group_bounds, parse_info, stakes_of};
use super::flow::{Ans, Ask, Flow};
use super::*;
use crate::{Result, Session};

const CMD: &str = "danto";
const SIZES: [&str; 5] = ["A4", "A3", "A2", "A1", "A0"];
/// Viewport borders: a layer that does not print.
const VP_LAYER: &str = "KHUNG_NHIN";
const COMPANY: &str = "Công ty Cổ phần Xây dựng Việt Nguyên";
/// Paper gap (mm) between sections on a sheet.
const GAP: f64 = 6.0;

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new(CMD, "Profile & Sections on Sheets", run_danto)
            .menu(&["Draw", "Road", "Profile & Sections on Sheets"])
            .alias(&["xepto", "danbanve", "roadsheets"])
            .params(
                "{profile?: group VNCCAD_TD<n> (default: the last profile), size?: \"A3\" (A4…A0; a larger size is used when the drawing is too tall), \
                 parts?: [\"profile\", \"sections\", \"table\"] (default all), fields?: {DU_AN, HANG_MUC, DON_VI, CHU_NHIEM, CHU_TRI, KIEM_TRA, THIET_KE, NGAY, MA_DU_AN}, \
                 prefix?: layout name prefix (default \"TD<n>\")} → {sheets: [{layout, part, title, size}], warnings}. \
                 Makes one layout per sheet (frame, title block, locked viewports at the profile and section scales); PUBLISH prints them all.",
            )
            .interactive(|_| Ok(Box::new(Flow::new(CMD, plan_danto, flow_danto)))),
    ]
}

fn plan_danto(_s: &Session, a: &[Ans]) -> Option<Ask> {
    match a.len() {
        0 => Some(Ask::Kw { msg: "Khổ giấy".into(), kws: vec!["A3", "A2", "A1", "A0", "A4"], default: Some("A3") }),
        1 => Some(Ask::Text { msg: "Tên dự án (ghi vào khung tên, Enter để trống)".into(), default: Some(String::new()) }),
        2 => Some(Ask::Text { msg: "Hạng mục (Enter để trống)".into(), default: Some(String::new()) }),
        _ => None,
    }
}

fn flow_danto(s: &mut Session, a: &[Ans]) -> Result<Value> {
    let t = |i: usize| a.get(i).map(Ans::text).unwrap_or("").trim().to_string();
    let size = if t(0).is_empty() { "A3".to_string() } else { t(0) };
    run_danto(s, &json!({ "size": size, "fields": { "DU_AN": t(1), "HANG_MUC": t(2) } }))
}

// --- sheets ------------------------------------------------------------------------------------

/// Landscape sheet size (mm) and the drawing area inside the frame, above the title block.
fn sheet_area(size: &str) -> Option<Bounds2> {
    let (w, h) = super::vnmau::sheet_size(size)?;
    // KHUNGTEN's default margins: left 20, right 10, top 10, bottom 10 (mm).
    Some(Bounds2::new(Vec2::new(20.0, 10.0 + super::vnmau::TB_H), Vec2::new(w - 10.0, h - 10.0)))
}

/// The first size from `want` up whose drawing area takes `need` (mm), else the largest.
fn pick_size(want: &str, need: Vec2) -> (String, bool) {
    let start = SIZES.iter().position(|z| z.eq_ignore_ascii_case(want)).unwrap_or(1);
    for z in SIZES.iter().skip(start) {
        if let Some(a) = sheet_area(z)
            && a.width() >= need.x
            && a.height() >= need.y
        {
            return ((*z).to_string(), true);
        }
    }
    ("A0".to_string(), false)
}

struct Sheet {
    layout: String,
    part: &'static str,
    title: String,
    size: String,
    scale: String,
    /// Viewports: (paper rectangle, model window).
    views: Vec<(Bounds2, Bounds2)>,
}

/// A viewport window in model space of paper size `paper` at `k` model units per mm, whose
/// lower-left corner is `at`.
fn window(at: Vec2, paper: Vec2, k: f64) -> Bounds2 {
    Bounds2::new(at, at + paper * k)
}

// --- profile -----------------------------------------------------------------------------------

fn profile_sheets(s: &Session, g: &Group, info: &ProfileInfo, want: &str, prefix: &str, warnings: &mut Vec<String>) -> Result<Vec<Sheet>> {
    let b = group_bounds(s, g);
    if b.is_empty() || !b.min.is_finite() || !b.max.is_finite() {
        return Err(bad(CMD, "trắc dọc không có đối tượng nào để xếp"));
    }
    let k = info.hscale / 1000.0;
    let x_data = info.origin.x.clamp(b.min.x, b.max.x);
    let head_w = (x_data - b.min.x) / k;
    let h_mm = b.height() / k + 8.0;
    let (size, fits) = pick_size(want, Vec2::new(head_w + 80.0, h_mm));
    if !fits {
        warnings.push(format!("Trắc dọc cao {h_mm:.0} mm ở tỷ lệ 1:{}, khổ A0 vẫn không đủ: phần trên dưới bị cắt.", info.hscale));
    } else if !size.eq_ignore_ascii_case(want) {
        warnings.push(format!("Trắc dọc cao {h_mm:.0} mm ở tỷ lệ 1:{}, không vừa khổ {want}: dùng khổ {size}.", info.hscale));
    }
    let area = sheet_area(&size).ok_or_else(|| bad(CMD, "khổ giấy không hợp lệ"))?;
    let data_w = (area.width() - head_w).max(40.0);
    let span = data_w * k;
    let h_mm = h_mm.min(area.height());
    let y0 = area.min.y + (area.height() - h_mm) / 2.0;
    let wy0 = b.center().y - h_mm * k / 2.0;

    // Cut at stakes, so that no stake's numbers are split; the cut stake starts the next sheet.
    let stakes: Vec<f64> = stakes_of(s, info, &g.members)
        .map(|v| v.iter().map(|st| info.origin.x + (st.ch - info.ch0)).filter(|x| x.is_finite()).collect())
        .unwrap_or_default();
    let mut cuts: Vec<(f64, f64)> = Vec::new();
    let mut begin = x_data;
    while begin < b.max.x - 1e-6 && cuts.len() < 500 {
        let limit = begin + span;
        if limit >= b.max.x {
            cuts.push((begin, b.max.x));
            break;
        }
        let at = stakes.iter().copied().filter(|x| *x > begin + 0.4 * span && *x + 2.0 * k <= limit).fold(f64::NAN, f64::max);
        let (end, next) = if at.is_finite() { (at + 2.0 * k, at - 2.0 * k) } else { (limit, limit) };
        cuts.push((begin, end));
        begin = if next > begin + 1e-6 { next } else { end };
    }
    let n = cuts.len();
    let mut out = Vec::new();
    for (i, (x0, x1)) in cuts.into_iter().enumerate() {
        let ch = |x: f64| super::road::format_chainage(info.ch0 + (x - info.origin.x).max(0.0));
        // Name the sheet by the first and last stakes on it.
        let inside: Vec<f64> = stakes.iter().copied().filter(|x| *x >= x0 - 1e-6 && *x <= x1 + 1e-6).collect();
        let (a, z) = (inside.iter().copied().fold(f64::INFINITY, f64::min), inside.iter().copied().fold(f64::NEG_INFINITY, f64::max));
        let (a, z) = if a <= z { (a, z) } else { (x0.max(x_data), x1.min(b.max.x)) };
        let title = format!("TRẮC DỌC TUYẾN {} ÷ {}", ch(a), ch(z));
        let mut views = Vec::new();
        let ax = area.min.x + ((area.width() - head_w - (x1 - x0) / k) / 2.0).max(0.0);
        if head_w > 0.5 {
            // Header: the label column, cut just short of the first stake's text on later sheets.
            let right = if i == 0 { x_data } else { x_data - 4.0 * k };
            let w = ((right - b.min.x) / k).max(1.0);
            let r = Bounds2::new(Vec2::new(ax, y0), Vec2::new(ax + w, y0 + h_mm));
            views.push((r, window(Vec2::new(b.min.x, wy0), Vec2::new(r.width(), r.height()), k)));
        }
        let px = ax + if i == 0 { head_w } else { ((x_data - 4.0 * k - b.min.x) / k).max(0.0) };
        let r = Bounds2::new(Vec2::new(px, y0), Vec2::new(px + (x1 - x0) / k, y0 + h_mm));
        views.push((r, window(Vec2::new(x0, wy0), Vec2::new(r.width(), r.height()), k)));
        out.push(Sheet {
            layout: format!("{prefix}-TD{:02}", i + 1),
            part: "profile",
            title: if n > 1 { title } else { "TRẮC DỌC TUYẾN".into() },
            size: size.clone(),
            scale: format!("1:{:.0}/1:{:.0}", info.hscale, info.vscale),
            views,
        });
    }
    Ok(out)
}

// --- cross sections ----------------------------------------------------------------------------

/// Merge 1-D intervals that overlap (or nearly touch, within `tol`).
fn merge(mut iv: Vec<(f64, f64)>, tol: f64) -> Vec<(f64, f64)> {
    iv.retain(|(a, b)| a.is_finite() && b.is_finite() && b >= a);
    iv.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<(f64, f64)> = Vec::new();
    for (a, b) in iv {
        match out.last_mut() {
            Some(l) if a <= l.1 + tol => l.1 = l.1.max(b),
            _ => out.push((a, b)),
        }
    }
    out
}

/// The cells of a section grid (model windows), in stake order (rows top down, columns left to
/// right), and the earthwork tables in it.
fn section_cells(s: &Session, g: &Group, tol: f64) -> Result<(Vec<Bounds2>, Vec<Table>)> {
    let d = s.doc()?;
    let mut boxes = Vec::new();
    let mut tables = Vec::new();
    for h in g.members.iter().take(500_000) {
        let Some(e) = d.entity(*h) else { continue };
        if let EntityKind::Table(t) = &e.kind {
            tables.push(t.clone());
            continue;
        }
        let bb = cadcraft_doc::entity_bounds(d, e, 0);
        if !bb.is_empty() && bb.min.is_finite() && bb.max.is_finite() {
            boxes.push(bb);
        }
    }
    // A section's title sits a little above its drawing: join gaps under `tol`.
    let cols = merge(boxes.iter().map(|b| (b.min.x, b.max.x)).collect(), tol);
    let mut rows = merge(boxes.iter().map(|b| (b.min.y, b.max.y)).collect(), tol);
    rows.reverse();
    let mut cells = Vec::new();
    for r in &rows {
        for c in &cols {
            // The section's own extent inside its grid cell (the last row may be short).
            let mut cell = Bounds2::EMPTY;
            for b in boxes.iter().filter(|b| b.min.x >= c.0 - 1e-6 && b.max.x <= c.1 + 1e-6 && b.min.y >= r.0 - 1e-6 && b.max.y <= r.1 + 1e-6) {
                cell = cell.union(b);
            }
            if !cell.is_empty() {
                cells.push(cell);
            }
        }
    }
    Ok((cells, tables))
}

fn section_sheets(s: &Session, g: &Group, xscale: f64, want: &str, prefix: &str, warnings: &mut Vec<String>) -> Result<(Vec<Sheet>, Vec<Table>)> {
    let k = xscale / 1000.0;
    let (cells, tables) = section_cells(s, g, 6.0 * k)?;
    let mut out = Vec::new();
    if cells.is_empty() {
        return Ok((out, tables));
    }
    // Paper sizes of the sections, with a margin for text the bounds do not quite reach.
    let pad = 2.0;
    let dims: Vec<Vec2> = cells.iter().map(|c| Vec2::new(c.width() / k + 2.0 * pad, c.height() / k + 2.0 * pad)).collect();
    let need = dims.iter().fold(Vec2::ZERO, |m, d| Vec2::new(m.x.max(d.x), m.y.max(d.y)));
    let (size, fits) = pick_size(want, need);
    if !fits {
        warnings
            .push(format!("Trắc ngang rộng {:.0} mm, cao {:.0} mm ở tỷ lệ 1:{xscale:.0}: khổ A0 vẫn không đủ, trắc ngang bị cắt.", need.x, need.y));
    } else if !size.eq_ignore_ascii_case(want) {
        warnings
            .push(format!("Trắc ngang rộng {:.0} mm, cao {:.0} mm ở tỷ lệ 1:{xscale:.0}, không vừa khổ {want}: dùng khổ {size}.", need.x, need.y));
    }
    let area = sheet_area(&size).ok_or_else(|| bad(CMD, "khổ giấy không hợp lệ"))?;
    // Shelf packing in stake order: left to right, then the next row, then the next sheet.
    let mut pages: Vec<Vec<(usize, Bounds2)>> = Vec::new();
    let mut page: Vec<(usize, Bounds2)> = Vec::new();
    let (mut x, mut y_top, mut row_h) = (area.min.x, area.max.y, 0.0_f64);
    for (i, d) in dims.iter().enumerate() {
        let (w, h) = (d.x.min(area.width()), d.y.min(area.height()));
        if x + w > area.max.x + 1e-9 && x > area.min.x {
            x = area.min.x;
            y_top -= row_h + GAP;
            row_h = 0.0;
        }
        if y_top - h < area.min.y - 1e-9 && !page.is_empty() {
            pages.push(std::mem::take(&mut page));
            x = area.min.x;
            y_top = area.max.y;
            row_h = 0.0;
        }
        page.push((i, Bounds2::new(Vec2::new(x, y_top - h), Vec2::new(x + w, y_top))));
        x += w + GAP;
        row_h = row_h.max(h);
    }
    if !page.is_empty() {
        pages.push(page);
    }
    let n = pages.len();
    for (pi, page) in pages.into_iter().enumerate() {
        // Centre the used block horizontally.
        let used = page.iter().fold(Bounds2::EMPTY, |b, (_, r)| b.union(r));
        let dx = ((area.max.x - used.max.x) / 2.0).max(0.0);
        let mut views = Vec::new();
        for (i, r) in &page {
            let Some(c) = cells.get(*i) else { continue };
            let r = Bounds2::new(r.min + Vec2::new(dx, 0.0), r.max + Vec2::new(dx, 0.0));
            let at = Vec2::new(c.center().x - r.width() * k / 2.0, c.max.y + pad * k - r.height() * k);
            views.push((r, window(at, Vec2::new(r.width(), r.height()), k)));
        }
        let first = page.first().map_or(0, |p| p.0 + 1);
        let last = page.last().map_or(0, |p| p.0 + 1);
        out.push(Sheet {
            layout: format!("{prefix}-TN{:02}", pi + 1),
            part: "sections",
            title: if n > 1 { format!("TRẮC NGANG TUYẾN (MẶT CẮT {first} ÷ {last})") } else { "TRẮC NGANG TUYẾN".into() },
            size: size.clone(),
            scale: format!("1:{xscale:.0}"),
            views,
        });
    }
    Ok((out, tables))
}

// --- earthwork table ---------------------------------------------------------------------------

fn table_sheets(tables: &[Table], xscale: f64, want: &str, prefix: &str) -> Vec<Sheet> {
    let k = xscale / 1000.0;
    let mut out = Vec::new();
    for (ti, t) in tables.iter().enumerate() {
        let w: f64 = t.col_widths.iter().sum();
        if !(w.is_finite() && w > 0.0) || t.row_heights.is_empty() {
            continue;
        }
        let o = t.insert.xy();
        let head_rows = if t.title { 2 } else { 1 }.min(t.row_heights.len());
        let head_h: f64 = t.row_heights.iter().take(head_rows).sum();
        let (size, _) = pick_size(want, Vec2::new(w / k, (head_h + t.row_heights.iter().skip(head_rows).copied().fold(0.0, f64::max)) / k));
        let Some(area) = sheet_area(&size) else { continue };
        // Split the body between rows.
        let room = area.height() * k - head_h;
        let mut pages: Vec<(f64, f64)> = Vec::new();
        let mut y = head_h;
        let mut start = head_h;
        for rh in t.row_heights.iter().skip(head_rows) {
            if y + rh - start > room && y > start {
                pages.push((start, y));
                start = y;
            }
            y += rh;
        }
        if y > start {
            pages.push((start, y));
        }
        let n = pages.len();
        let wmm = (w / k).min(area.width());
        let x = area.min.x + (area.width() - wmm) / 2.0;
        for (i, (a, b)) in pages.into_iter().enumerate() {
            let top = area.max.y;
            let head = Bounds2::new(Vec2::new(x, top - head_h / k), Vec2::new(x + wmm, top));
            let body = Bounds2::new(Vec2::new(x, top - (head_h + b - a) / k), Vec2::new(x + wmm, top - head_h / k));
            let views = vec![
                (head, Bounds2::new(o + Vec2::new(0.0, -head_h), o + Vec2::new(wmm * k, 0.0))),
                (body, Bounds2::new(o + Vec2::new(0.0, -b), o + Vec2::new(wmm * k, -a))),
            ];
            out.push(Sheet {
                layout: format!("{prefix}-KL{:02}", out.len() + 1),
                part: "table",
                title: if n > 1 {
                    format!("BẢNG TỔNG HỢP KHỐI LƯỢNG ĐÀO ĐẮP (TỜ {}/{n})", i + 1)
                } else {
                    "BẢNG TỔNG HỢP KHỐI LƯỢNG ĐÀO ĐẮP".into()
                },
                size: size.clone(),
                scale: format!("1:{xscale:.0}"),
                views,
            });
        }
        let _ = ti;
    }
    out
}

// --- the command -------------------------------------------------------------------------------

fn run_danto(s: &mut Session, p: &Value) -> Result<Value> {
    let profiles: Vec<(Group, ProfileInfo)> = s.doc()?.groups.iter().filter_map(|g| parse_info(g).map(|i| (g.clone(), i))).collect();
    let (pg, info) = match str_param(p, "profile") {
        Some(name) => profiles.into_iter().find(|(g, _)| g.name.eq_ignore_ascii_case(name.trim())),
        None => profiles.into_iter().next_back(),
    }
    .ok_or_else(|| bad(CMD, "chưa có trắc dọc: vẽ bằng TRACTUYEN hoặc TRACDOC trước"))?;
    let want = str_param(p, "size").unwrap_or("A3").trim().to_ascii_uppercase();
    if super::vnmau::sheet_size(&want).is_none() {
        return Err(bad(CMD, format!("khổ giấy \"{want}\" không có (A4, A3, A2, A1, A0)")));
    }
    let parts: Vec<String> = match p.get("parts").and_then(Value::as_array) {
        Some(a) => a.iter().filter_map(Value::as_str).map(|x| x.trim().to_ascii_lowercase()).collect(),
        None => vec!["profile".into(), "sections".into(), "table".into()],
    };
    let has = |x: &str| parts.iter().any(|q| q == x);
    let num = pg.name.trim_start_matches(|c: char| !c.is_ascii_digit()).to_string();
    let prefix: String = str_param(p, "prefix")
        .map(|x| x.trim().chars().filter(|c| c.is_alphanumeric() || matches!(c, '-' | '_')).take(20).collect())
        .filter(|x: &String| !x.is_empty())
        .unwrap_or_else(|| format!("TD{num}"));

    let mut warnings = Vec::new();
    let mut sheets = Vec::new();
    if has("profile") {
        sheets.extend(profile_sheets(s, &pg, &info, &want, &prefix, &mut warnings)?);
    }
    if has("sections") || has("table") {
        match super::daodap::sections_of(s, &pg.name) {
            Some((sg, _, xscale, _)) => {
                let (secs, tables) = section_sheets(s, &sg, xscale, &want, &prefix, &mut warnings)?;
                if has("sections") {
                    sheets.extend(secs);
                }
                if has("table") {
                    sheets.extend(table_sheets(&tables, xscale, &want, &prefix));
                }
            }
            None => warnings.push(format!("Trắc dọc {} chưa có trắc ngang (vẽ bằng TRACTUYEN hoặc APMCN).", pg.name)),
        }
    }
    if sheets.is_empty() {
        return Err(bad(CMD, "không có gì để xếp vào khung"));
    }
    if sheets.len() > 300 {
        return Err(bad(CMD, format!("{} tờ là quá nhiều; chọn khổ giấy lớn hơn", sheets.len())));
    }

    // Title block fields: the user's, the company by default.
    let mut fields = serde_json::Map::new();
    if let Some(f) = p.get("fields").and_then(Value::as_object) {
        for (key, v) in f {
            let key = key.trim().to_ascii_uppercase();
            if matches!(key.as_str(), "TEN_BAN_VE" | "SO_TO" | "TONG_SO_TO" | "TY_LE") {
                continue;
            }
            let v = v.as_str().map_or_else(|| v.to_string(), str::to_string);
            if !v.trim().is_empty() {
                fields.insert(key, json!(v));
            }
        }
    }
    fields.entry("DON_VI").or_insert(json!(COMPANY));

    // Paper space in millimetres.
    let back = s.layout_space();
    {
        let d = s.doc_mut()?;
        if d.header.i64("MEASUREMENT", 0) != 1 {
            d.header.set_i64("MEASUREMENT", 1);
        }
        if !d.layers.iter().any(|l| l.name.eq_ignore_ascii_case(VP_LAYER)) {
            d.layers.push(Layer {
                name: VP_LAYER.into(),
                color: Color::Index(8),
                plot: false,
                description: "Khung nhìn (không in)".into(),
                ..Layer::default()
            });
        }
    }
    // Replace the sheets of an earlier run.
    let old: Vec<String> = {
        let d = s.doc()?;
        let tags = [format!("{prefix}-TD"), format!("{prefix}-TN"), format!("{prefix}-KL")];
        d.layouts.iter().filter(|l| tags.iter().any(|t| l.name.starts_with(t.as_str()))).map(|l| l.name.clone()).collect()
    };
    let total = sheets.len();
    let mut made = Vec::new();
    for (i, sh) in sheets.iter().enumerate() {
        // Delete the old layout of the same name first, keep the others until the end (a drawing
        // must keep one layout).
        if old.contains(&sh.layout) {
            s.doc_mut()?.layouts.retain(|l| l.name != sh.layout);
        }
        super::vnmau::quietly(s, "layout.new", &json!({ "name": sh.layout, "viewport": false }))?;
        let Some((w, h)) = super::vnmau::sheet_size(&sh.size) else { continue };
        if let Some(l) = s.doc_mut()?.layouts.iter_mut().find(|l| l.name == sh.layout) {
            l.page.paper = sh.size.clone();
            l.page.width_mm = h;
            l.page.height_mm = w;
            l.page.landscape = true;
            l.page.plot_area = "layout".into();
            l.page.scale_to_fit = false;
            l.page.scale = 1.0;
        }
        super::vnmau::quietly(s, "layout.set", &json!({ "name": sh.layout }))?;
        let mut f = fields.clone();
        f.insert("TEN_BAN_VE".into(), json!(sh.title));
        f.insert("SO_TO".into(), json!((i + 1).to_string()));
        f.insert("TONG_SO_TO".into(), json!(total.to_string()));
        f.insert("TY_LE".into(), json!(sh.scale));
        super::vnmau::quietly(s, "khungten", &json!({ "size": sh.size, "orientation": "ngang", "fields": f }))?;
        let space = Space::Paper(sh.layout.clone());
        for (r, v) in &sh.views {
            add_view(s, &space, *r, *v)?;
        }
        made.push(json!({ "layout": sh.layout, "part": sh.part, "title": sh.title, "size": sh.size }));
    }
    let keep: Vec<&str> = sheets.iter().map(|x| x.layout.as_str()).collect();
    s.doc_mut()?.layouts.retain(|l| !old.contains(&l.name) || keep.contains(&l.name.as_str()));
    let st = s.state_mut()?;
    st.space = match back {
        Space::Paper(n) if st.doc.layout(&n).is_some() => Space::Paper(n),
        _ => Space::Model,
    };
    st.mspace = None;

    let count = |part: &str| sheets.iter().filter(|x| x.part == part).count();
    let mut msg = format!(
        "Đã xếp trắc dọc {} vào {total} tờ ({} tờ trắc dọc, {} tờ trắc ngang, {} tờ bảng khối lượng), mỗi tờ một layout {prefix}-…; in tất cả bằng PUBLISH.",
        pg.name,
        count("profile"),
        count("sections"),
        count("table")
    );
    if !warnings.is_empty() {
        msg.push_str(" Lưu ý: ");
        msg.push_str(&warnings.join(" "));
    }
    s.echo(msg.clone());
    Ok(json!({ "sheets": made, "warnings": warnings, "message": msg }))
}

/// A locked viewport showing `view` (model) in `rect` (paper).
fn add_view(s: &mut Session, space: &Space, rect: Bounds2, view: Bounds2) -> Result<Handle> {
    if rect.width() < 1e-6 || rect.height() < 1e-6 || view.height() < 1e-9 || !view.min.is_finite() || !view.max.is_finite() {
        return Err(bad(CMD, "khung nhìn không có diện tích"));
    }
    let d = s.doc_mut()?;
    let id = d
        .layouts
        .iter()
        .flat_map(|l| l.entities.iter())
        .filter_map(|e| if let EntityKind::Viewport(v) = &e.kind { Some(v.id) } else { None })
        .max()
        .unwrap_or(1)
        .max(1)
        .saturating_add(1);
    let vp = Viewport {
        center: rect.center().to3(0.0),
        width: rect.width(),
        height: rect.height(),
        view_center: view.center(),
        view_height: view.height(),
        id,
        locked: true,
        frozen_layers: Vec::new(),
        layer_colors: Vec::new(),
        clip: None,
    };
    Ok(d.add(space, Common { layer: VP_LAYER.into(), ..Common::default() }, EntityKind::Viewport(vp))?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn road(s: &mut Session) {
        let h = super::super::tuyen::tests::hill(s);
        s.execute("tractuyen", &json!({ "alignment": h.hex(), "interval": 20, "width": 15 })).unwrap();
        s.execute("duongdo", &json!({ "pvi": [[0, 10.0], [150, 14.0], [300, 12.0]] })).unwrap();
        s.execute("apmcn", &json!({ "alignment": h.hex(), "width": 30 })).unwrap();
    }

    fn viewports(s: &Session, layout: &str) -> Vec<Viewport> {
        let d = s.doc().unwrap();
        d.layout(layout).unwrap().entities.iter().filter_map(|e| if let EntityKind::Viewport(v) = &e.kind { Some(v.clone()) } else { None }).collect()
    }

    #[test]
    fn merge_intervals() {
        assert_eq!(merge(vec![(3.0, 4.0), (0.0, 1.0), (0.5, 2.0), (f64::NAN, 1.0)], 0.0), vec![(0.0, 2.0), (3.0, 4.0)]);
    }

    #[test]
    fn sheets_for_profile_sections_and_table() {
        let mut s = Session::new();
        road(&mut s);
        let model_before = s.doc().unwrap().model.len();
        let r = s.execute(CMD, &json!({ "size": "A3", "fields": { "DU_AN": "Đường thử" } })).unwrap();
        let sheets = r["sheets"].as_array().unwrap();
        let part = |p: &str| sheets.iter().filter(|x| x["part"] == p).count();
        assert!(part("profile") >= 1 && part("sections") >= 1 && part("table") >= 1, "{r}");
        // Model space is untouched; the view is back where it was.
        assert_eq!(s.doc().unwrap().model.len(), model_before);
        assert_eq!(s.layout_space(), Space::Model);
        // A profile sheet: label column and data viewports at 1:1000 (1 mm = 1 m).
        let first = sheets[0]["layout"].as_str().unwrap().to_string();
        let vps = viewports(&s, &first);
        assert_eq!(vps.len(), 2, "{vps:?}");
        for v in &vps {
            assert!((v.view_height / v.height - 1.0).abs() < 1e-9, "{v:?}");
            assert!(v.locked);
        }
        // The title block names the company and numbers the sheets.
        let d = s.doc().unwrap();
        let ins =
            d.layout(&first).unwrap().entities.iter().find_map(|e| if let EntityKind::Insert(i) = &e.kind { Some(i.clone()) } else { None }).unwrap();
        let att = |t: &str| ins.attribs.iter().find(|a| a.tag == t).map(|a| a.text.value.clone()).unwrap_or_default();
        assert_eq!(att("DON_VI"), COMPANY);
        assert_eq!(att("DU_AN"), "Đường thử");
        assert_eq!(att("SO_TO"), "1");
        assert_eq!(att("TONG_SO_TO"), sheets.len().to_string());
        // Cross sections at 1:200 (1 mm = 0.2 m).
        let tn = sheets.iter().find(|x| x["part"] == "sections").unwrap()["layout"].as_str().unwrap().to_string();
        for v in viewports(&s, &tn) {
            assert!((v.view_height / v.height - 0.2).abs() < 1e-9, "{v:?}");
        }
    }

    #[test]
    fn rerun_replaces_and_undo_restores() {
        let mut s = Session::new();
        road(&mut s);
        let layouts0 = s.doc().unwrap().layouts.len();
        let r1 = s.execute(CMD, &json!({})).unwrap();
        let n1 = s.doc().unwrap().layouts.len();
        assert_eq!(n1, layouts0 + r1["sheets"].as_array().unwrap().len());
        // A bigger sheet: fewer sheets, old ones gone.
        let r2 = s.execute(CMD, &json!({ "size": "A1" })).unwrap();
        let n2 = s.doc().unwrap().layouts.len();
        assert_eq!(n2, layouts0 + r2["sheets"].as_array().unwrap().len());
        assert!(r2["sheets"].as_array().unwrap().len() <= r1["sheets"].as_array().unwrap().len());
        s.execute("undo", &json!({})).unwrap();
        assert_eq!(s.doc().unwrap().layouts.len(), n1);
        s.execute("undo", &json!({})).unwrap();
        assert_eq!(s.doc().unwrap().layouts.len(), layouts0);
    }

    #[test]
    fn errors_and_hostile_params() {
        let mut s = Session::new();
        assert!(s.execute(CMD, &json!({})).is_err());
        road(&mut s);
        assert!(s.execute(CMD, &json!({ "size": "B5" })).is_err());
        assert!(s.execute(CMD, &json!({ "profile": "nope" })).is_err());
        for p in [
            json!({ "parts": ["profile"], "prefix": "../..//" }),
            json!({ "parts": [], "size": "a4" }),
            json!({ "parts": ["table"], "fields": { "DU_AN": 5, "TEN_BAN_VE": "x" } }),
            json!({ "size": "A0", "prefix": "x".repeat(500) }),
        ] {
            let _ = s.execute(CMD, &p);
        }
    }
}
