//! VNCCad: longitudinal profile and cross sections from a topographic plan (bình đồ).
//!
//! TRACTUYEN takes the centre line the engineer drew on the plan (a polyline, line or arc) and
//! the terrain objects (contours with elevation, 3D polylines, lines with Z, survey points or
//! blocks with Z, and, when the objects carry no Z, spot-height numbers written as text). It
//! builds a triangulated ground surface (TIN), sets out stakes along the line — Km and H
//! (every 100 m), detail stakes every `interval`, the start and end of each circular curve
//! (TĐ, P, TC) and terrain stakes where the ground breaks — then draws:
//!
//! - stake marks and names on the plan, and the cross-section lines;
//! - the natural longitudinal profile with its data band (TRACDOC layout);
//! - a cross section at every stake (TRACNGANG layout).
//!
//! Everything goes into one undo step, below the drawing's extents unless a point is given.
//! Drawing units are metres (survey coordinates such as VN-2000).

use cadcraft_doc::{Entity, EntityKind, HAlign, Handle, Prim, VAlign};
use cadcraft_geom::{Bounds2, Polyline, Segment, Tin, Vec2, Vec3, profile_level, simplify_profile};
use serde_json::{Value, json};

use super::flow::{Ans, Ask, Flow};
use super::road::{Gen, LayerDef, Section, Stake, add_layers, draw_profile, draw_sections, format_chainage, num};
use super::*;
use crate::{Result, Session};

const CMD: &str = "tractuyen";
const MAX_POINTS: usize = 400_000;
const MAX_STAKES: usize = 5_000;

/// Layers this command adds besides the VNLAYERS road set.
const TUYEN_LAYERS: [LayerDef; 2] =
    [("COC_TEN", 2, "Continuous", 18, "Tên cọc, lý trình trên bình đồ"), ("TUYEN_TRAC_NGANG", 8, "Continuous", 13, "Vị trí trắc ngang trên bình đồ")];

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new(CMD, "Profile & Cross Sections from Plan", run_tractuyen)
            .menu(&["Draw", "Road", "Profile & Sections from Plan"])
            .alias(&["cattuyen", "tdtn", "profilefromplan"])
            .params(
                "{alignment: handle (polyline, line, arc or 3D polyline: the centre line drawn on the plan; chainage runs from its first vertex) | alignmentLayer: name (longest curve on it), \
                 terrain?: [handles] (contours = polylines with elevation, 3D polylines, lines with Z; spot heights = points/blocks with Z or numeric texts; default: every object of the current space) | terrainLayers?: [names], \
                 interval?: 20 m (detail stakes), width?: 20 m (cross-section width each side) | left?, right?, startChainage?: 0, reverse?: false, \
                 curveStakes?: true (TĐ, P, TC), terrainStakes?: true, terrainTol?: 0.25 m, textElevations?: \"auto\" | true | false, \
                 pvi?: [[chainage, level, R?]…] (design line, see DUONGDO), rConvex?, rConcave?, profile?: true, sections?: true, marks?: true (stake marks on the plan), sectionLines?: true, \
                 hscale?: 1000, vscale?: 100, xscale?: 200 (cross sections), planScale?: 1000, columns?: 4, \
                 origin?: [x,y] (profile datum start; default below the drawing), sectionsOrigin?: [x,y], title?} \
                 → {stakes: [{name, chainage, ground, kind}], sections, surface: {points, triangles}, warnings, bounds}. Drawing unit: metre.",
            )
            .interactive(|_| Ok(Box::new(Flow::new(CMD, plan_tractuyen, flow_tractuyen)))),
    ]
}

// --- interactive ---------------------------------------------------------------------------------

fn plan_tractuyen(_s: &Session, a: &[Ans]) -> Option<Ask> {
    match a.len() {
        0 => Some(Ask::One("Chọn tim tuyến trên bình đồ (polyline, line hoặc cung)".into())),
        1 => Some(Ask::Select("Chọn đường đồng mức và điểm cao độ (gõ ALL để lấy cả bản vẽ)".into())),
        2 => Some(Ask::Num { msg: "Khoảng cách cọc chi tiết (m)".into(), default: Some(20.0) }),
        3 => Some(Ask::Num { msg: "Bề rộng trắc ngang mỗi bên tim (m)".into(), default: Some(20.0) }),
        4 => Some(Ask::PointOrEnter("Điểm đặt trắc dọc <Enter = tự đặt dưới bản vẽ>".into())),
        _ => None,
    }
}

fn flow_tractuyen(s: &mut Session, a: &[Ans]) -> Result<Value> {
    let hex = |hs: &[Handle]| hs.iter().map(|h| h.hex()).collect::<Vec<_>>();
    let align = a.first().map(Ans::sel).and_then(|v| v.first().copied()).ok_or_else(|| bad(CMD, "chưa chọn tim tuyến"))?;
    let mut p = json!({
        "alignment": align.hex(),
        "terrain": hex(a.get(1).map(Ans::sel).unwrap_or_default()),
        "interval": a.get(2).and_then(Ans::num).unwrap_or(20.0),
        "width": a.get(3).and_then(Ans::num).unwrap_or(20.0),
    });
    if let Some(Ans::Point(o)) = a.get(4) {
        p["origin"] = json!([o.x, o.y]);
    }
    run_tractuyen(s, &p)
}

// --- alignment -----------------------------------------------------------------------------------

/// The centre line as a dense polyline, with the circular curves on it as (from, to) distances.
pub(crate) struct Alignment {
    pts: Vec<Vec2>,
    /// Cumulative distance at each point.
    dist: Vec<f64>,
    curves: Vec<(f64, f64)>,
}

impl Alignment {
    pub(crate) fn length(&self) -> f64 {
        self.dist.last().copied().unwrap_or(0.0)
    }

    pub(crate) fn from_entity(e: &Entity, reverse: bool) -> Option<Alignment> {
        let segs: Vec<Segment> = match &e.kind {
            EntityKind::LwPolyline(p) => Polyline { vertices: p.vertices.clone(), closed: p.closed }.segments(),
            EntityKind::Line(_) | EntityKind::Arc(_) | EntityKind::Polyline3d(_) => {
                e.kind.prims().into_iter().filter_map(|p| if let Prim::Seg(s) = p { Some(s) } else { None }).collect()
            }
            EntityKind::Spline(sp) => {
                let pts = sp.tessellate(0.01);
                pts.windows(2).filter_map(|w| Some(Segment::Line(cadcraft_geom::Line::new(*w.first()?, *w.get(1)?)))).collect()
            }
            _ => return None,
        };
        let mut pts: Vec<Vec2> = Vec::new();
        let mut curves = Vec::new();
        let mut acc = 0.0;
        for sg in segs.iter().take(200_000) {
            let mut piece: Vec<Vec2> = Vec::new();
            match sg {
                Segment::Line(l) => {
                    piece.push(l.a);
                    piece.push(l.b);
                }
                Segment::Arc { arc, ccw } => {
                    let tol = (arc.radius * 1e-4).clamp(1e-4, 0.01);
                    arc.tessellate(tol, &mut piece);
                    if !ccw {
                        piece.reverse();
                    }
                    let len = sg.len();
                    if len.is_finite() && len > 0.0 {
                        curves.push((acc, acc + len));
                    }
                }
            }
            // Orient the piece to continue from the previous end.
            if let (Some(last), Some(f), Some(l)) = (pts.last(), piece.first(), piece.last())
                && last.dist(*l) < last.dist(*f)
            {
                piece.reverse();
            }
            for q in piece {
                if q.is_finite() && pts.last().is_none_or(|l| l.dist(q) > 1e-9) {
                    pts.push(q);
                }
            }
            acc += sg.len().max(0.0);
        }
        if pts.len() < 2 {
            return None;
        }
        if reverse {
            pts.reverse();
            let total: f64 = pts.windows(2).map(|w| w[0].dist(w[1])).sum();
            curves = curves.into_iter().map(|(a, b)| (total - b, total - a)).collect();
            curves.reverse();
        }
        let mut dist = Vec::with_capacity(pts.len());
        let mut d = 0.0;
        for (i, q) in pts.iter().enumerate() {
            if i > 0
                && let Some(prev) = pts.get(i - 1)
            {
                d += prev.dist(*q);
            }
            dist.push(d);
        }
        // Curve distances measured on the exact arcs; rescale to the tessellated length.
        let exact = acc.max(1e-12);
        let scale = d / exact;
        let curves = curves.into_iter().map(|(a, b)| (a * scale, b * scale)).collect();
        Some(Alignment { pts, dist, curves })
    }

    /// Point and unit tangent at distance `s`.
    pub(crate) fn at(&self, s: f64) -> Option<(Vec2, Vec2)> {
        let s = s.clamp(0.0, self.length());
        let i = self.dist.partition_point(|d| *d < s).max(1).min(self.pts.len().saturating_sub(1));
        let (a, b) = (*self.pts.get(i - 1)?, *self.pts.get(i)?);
        let (da, db) = (*self.dist.get(i - 1)?, *self.dist.get(i)?);
        let t = if db - da > 1e-12 { (s - da) / (db - da) } else { 0.0 };
        let mut dir = (b - a).normalized();
        // At a vertex, the bisector of the two directions.
        let tol = 1e-6;
        if (s - db).abs() < tol
            && let Some(c) = self.pts.get(i + 1)
        {
            dir = (dir + (*c - b).normalized()).normalized();
        } else if (s - da).abs() < tol
            && i >= 2
            && let Some(z) = self.pts.get(i - 2)
        {
            dir = ((a - *z).normalized() + dir).normalized();
        }
        dir.is_finite().then(|| (a.lerp(b, t), dir))
    }
}

// --- terrain -------------------------------------------------------------------------------------

#[derive(Default)]
pub(crate) struct TerrainStats {
    contours: usize,
    points: usize,
    texts: usize,
}

/// Numeric spot height from a text value ("12.35", "+12,35", "12.35m").
fn spot_value(s: &str) -> Option<f64> {
    let t = s.trim().trim_end_matches(['m', 'M']).trim_start_matches('+').trim();
    if t.is_empty() || t.len() > 12 || !t.chars().all(|c| c.is_ascii_digit() || c == '.' || c == ',' || c == '-') {
        return None;
    }
    num(t).filter(|v| v.abs() < 10_000.0)
}

fn push_line(out: &mut Vec<Vec3>, a: Vec3, b: Vec3, step: f64) {
    let len = a.xy().dist(b.xy());
    let n = if step > 0.0 && len.is_finite() { ((len / step).ceil() as usize).clamp(1, 10_000) } else { 1 };
    for k in 0..n {
        let t = k as f64 / n as f64;
        out.push(Vec3::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t, a.z + (b.z - a.z) * t));
    }
    out.push(b);
}

/// Collect surface points from terrain objects.
fn terrain_points(ents: &[&Entity], text_mode: &str, step: f64) -> (Vec<Vec3>, TerrainStats) {
    let mut out: Vec<Vec3> = Vec::new();
    let mut st = TerrainStats::default();
    // Spot heights written as text, and the plain markers they may label.
    let mut texts: Vec<(Vec2, f64, f64)> = Vec::new();
    let mut markers: Vec<Vec2> = Vec::new();
    for e in ents {
        if out.len() > MAX_POINTS * 4 {
            break;
        }
        match &e.kind {
            EntityKind::LwPolyline(p) => {
                let z = p.elevation;
                let pts = Polyline { vertices: p.vertices.clone(), closed: p.closed }.tessellate(0.05);
                if z != 0.0 && pts.len() >= 2 {
                    for w in pts.windows(2) {
                        push_line(&mut out, w[0].to3(z), w[1].to3(z), step);
                    }
                    st.contours += 1;
                }
            }
            EntityKind::Polyline3d(p) => {
                if p.points.iter().any(|q| q.z != 0.0) {
                    for w in p.points.windows(2) {
                        push_line(&mut out, w[0], w[1], step);
                    }
                    if p.closed
                        && let (Some(a), Some(b)) = (p.points.last(), p.points.first())
                    {
                        push_line(&mut out, *a, *b, step);
                    }
                    st.contours += 1;
                }
            }
            EntityKind::Line(l) => {
                if l.a.z != 0.0 || l.b.z != 0.0 {
                    push_line(&mut out, l.a, l.b, step);
                    st.contours += 1;
                }
            }
            EntityKind::Point(p) => {
                if p.p.z != 0.0 {
                    out.push(p.p);
                    st.points += 1;
                } else {
                    markers.push(p.p.xy());
                }
            }
            EntityKind::Insert(i) => {
                // A survey point block: its Z, or an elevation attribute.
                let attr = i.attribs.iter().find_map(|a| {
                    let tag = a.tag.to_ascii_uppercase();
                    let named = ["Z", "H", "ELEV", "ELEVATION", "LEVEL", "CAO", "CAODO", "CAO_DO", "CD"].iter().any(|k| tag == *k)
                        || tag.contains("ELEV")
                        || tag.contains("CAO");
                    if named { spot_value(&a.text.value) } else { None }
                });
                if i.insert.z != 0.0 {
                    out.push(i.insert);
                    st.points += 1;
                } else if let Some(z) = attr {
                    out.push(i.insert.xy().to3(z));
                    st.points += 1;
                } else {
                    markers.push(i.insert.xy());
                }
            }
            EntityKind::Text(t) => {
                if let Some(v) = spot_value(&t.value) {
                    let at = t.align_pt.unwrap_or(t.insert).xy();
                    texts.push((at, v, t.height.abs().max(0.1)));
                }
            }
            EntityKind::MText(t) => {
                if let Some(v) = spot_value(&t.contents) {
                    texts.push((t.insert.xy(), v, t.height.abs().max(0.1)));
                }
            }
            _ => {}
        }
    }
    let use_text = match text_mode {
        "true" | "yes" | "co" => true,
        "false" | "no" | "khong" => false,
        // Auto: only when the objects themselves carry too little elevation.
        _ => out.len() < 3,
    };
    if use_text && !texts.is_empty() {
        // A label sits next to its point: use the nearest marker within 3 text heights.
        let cell = texts.iter().map(|t| t.2 * 3.0).fold(0.5_f64, f64::max).min(100.0);
        let key = |p: Vec2| (((p.x / cell).floor()) as i64, ((p.y / cell).floor()) as i64);
        let mut grid: std::collections::HashMap<(i64, i64), Vec<Vec2>> = std::collections::HashMap::new();
        for m in markers.iter().take(MAX_POINTS) {
            if m.is_finite() {
                grid.entry(key(*m)).or_default().push(*m);
            }
        }
        for (at, z, h) in texts.into_iter().take(MAX_POINTS) {
            if !at.is_finite() {
                continue;
            }
            let (kx, ky) = key(at);
            let mut best: Option<(f64, Vec2)> = None;
            for dy in -1..=1 {
                for dx in -1..=1 {
                    for m in grid.get(&(kx + dx, ky + dy)).map_or(&[][..], Vec::as_slice) {
                        let d = m.dist(at);
                        if d <= h * 3.0 && best.is_none_or(|b| d < b.0) {
                            best = Some((d, *m));
                        }
                    }
                }
            }
            out.push(best.map_or(at, |b| b.1).to3(z));
            st.texts += 1;
        }
    }
    (out, st)
}

// --- stakes --------------------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct Sk {
    s: f64,
    kind: &'static str,
    prio: u8,
    name: String,
}

fn set_out(al: &Alignment, c0: f64, interval: f64, curves: bool, near: f64) -> Vec<Sk> {
    let len = al.length();
    let mut v: Vec<Sk> = Vec::new();
    let mut add = |s: f64, kind: &'static str, prio: u8, name: String| {
        if v.len() < MAX_STAKES * 2 && s >= -1e-9 && s <= len + 1e-9 {
            v.push(Sk { s: s.clamp(0.0, len), kind, prio, name });
        }
    };
    add(0.0, "dau", 1, String::new());
    add(len, "cuoi", 1, String::new());
    // Km and H stakes, then detail stakes on round chainages.
    let first_h = (c0 / 100.0).floor() as i64 + 1;
    let last_h = ((c0 + len) / 100.0).floor() as i64;
    let start_h = if (c0 / 100.0).fract().abs() < 1e-9 { first_h - 1 } else { first_h };
    for h in start_h..=last_h.min(start_h + MAX_STAKES as i64) {
        let ch = h as f64 * 100.0;
        if h % 10 == 0 {
            add(ch - c0, "km", 5, format!("Km{}", h / 10));
        } else {
            add(ch - c0, "h", 4, format!("H{}", h.rem_euclid(10)));
        }
    }
    if interval > 0.0 {
        let k0 = (c0 / interval).ceil() as i64;
        let k1 = ((c0 + len) / interval).floor() as i64;
        for k in k0..=k1.min(k0 + MAX_STAKES as i64) {
            add(k as f64 * interval - c0, "chi_tiet", 0, String::new());
        }
    }
    if curves {
        for (i, (a, b)) in al.curves.iter().enumerate() {
            let n = i + 1;
            add(*a, "td", 3, format!("TĐ{n}"));
            add((a + b) / 2.0, "p", 3, format!("P{n}"));
            add(*b, "tc", 3, format!("TC{n}"));
        }
    }
    let v = merge(v);
    // A detail stake right next to a Km, H or curve stake only crowds the band: drop it.
    let keep: Vec<bool> = v
        .iter()
        .map(|k| k.kind != "chi_tiet" || !v.iter().any(|o| o.prio > k.prio && o.kind != "dau" && o.kind != "cuoi" && (o.s - k.s).abs() < near))
        .collect();
    v.into_iter().zip(keep).filter(|(_, k)| *k).map(|(s, _)| s).collect()
}

/// Sort and merge stakes closer than 5 cm, keeping the most significant.
fn merge(mut v: Vec<Sk>) -> Vec<Sk> {
    v.sort_by(|a, b| a.s.total_cmp(&b.s));
    let mut out: Vec<Sk> = Vec::with_capacity(v.len());
    for k in v {
        match out.last_mut() {
            Some(l) if (k.s - l.s).abs() < 0.05 => {
                if k.prio > l.prio {
                    *l = k;
                }
            }
            _ => out.push(k),
        }
    }
    out
}

/// Name the ordinary stakes C1, C2… in order.
fn name_stakes(v: &mut [Sk]) {
    let mut i = 0;
    for k in v.iter_mut() {
        if k.name.is_empty() {
            i += 1;
            k.name = format!("C{i}");
        }
    }
}

// --- cross-section ground --------------------------------------------------------------------------

/// The ground across the centre line at distance `s`: (offset, level), left negative, simplified
/// to 2 cm, with a point on the centre line. `None` when the centre is off the surface.
pub(crate) fn section_ground(tin: &Tin, al: &Alignment, s: f64, left: f64, right: f64, z_centre: f64) -> Option<Vec<(f64, f64)>> {
    let (c, dir) = al.at(s)?;
    let nl = dir.perp();
    let rs = tin.profile(&[c + nl * left, c - nl * right]);
    let run = rs.iter().find(|r| profile_level(r, left).is_some())?;
    let mut g: Vec<(f64, f64)> = simplify_profile(run, 0.02).into_iter().map(|(d, z)| (d - left, z)).collect();
    if !g.iter().any(|q| q.0.abs() < 1e-6) {
        g.push((0.0, profile_level(run, left).unwrap_or(z_centre)));
        g.sort_by(|x, y| x.0.total_cmp(&y.0));
    }
    Some(g)
}

/// Keep a cross-section band readable: drop points closer than `min_dx`, keeping the ends and
/// the centre line.
pub(crate) fn thin_band(g: Vec<(f64, f64)>, min_dx: f64) -> Vec<(f64, f64)> {
    let (first, last) = (g.first().map_or(0.0, |q| q.0), g.last().map_or(0.0, |q| q.0));
    let mut kept: Vec<(f64, f64)> = Vec::with_capacity(g.len());
    for q in g {
        let fixed = q.0.abs() < 1e-6 || (q.0 - first).abs() < 1e-9 || (q.0 - last).abs() < 1e-9;
        match kept.last() {
            Some(l) if !fixed && q.0 - l.0 < min_dx => {}
            Some(l) if fixed && q.0 - l.0 < min_dx && l.0.abs() > 1e-6 && (l.0 - first).abs() > 1e-9 => {
                kept.pop();
                kept.push(q);
            }
            _ => kept.push(q),
        }
    }
    kept
}

// --- the command ---------------------------------------------------------------------------------

fn handles_in(p: &Value, key: &str) -> Option<Vec<Handle>> {
    p.get(key)
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|v| v.as_str().and_then(Handle::parse_hex).or_else(|| v.as_u64().map(Handle))).collect())
}

/// The centre line and the ground surface a road command works on.
pub(crate) struct Ground {
    pub(crate) al: Alignment,
    pub(crate) tin: Tin,
    pub(crate) stats: TerrainStats,
    pub(crate) ext: Bounds2,
}

/// Resolve the centre line (`alignment`, `alignmentLayer` or the selection) and build the
/// surface from the terrain objects (`terrain`, `terrainLayers` or the whole space).
pub(crate) fn prepare(s: &Session, p: &Value, cmd: &'static str) -> Result<Ground> {
    let by_layer = || -> Option<Handle> {
        // The longest curve on `alignmentLayer`.
        let layer = str_param(p, "alignmentLayer")?;
        let space = s.space();
        let d = s.doc().ok()?;
        d.space(&space)?
            .iter()
            .filter(|e| e.common.layer.eq_ignore_ascii_case(layer))
            .filter_map(|e| Alignment::from_entity(e, false).map(|a| (a.length(), e.handle)))
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .map(|x| x.1)
    };
    let align_h = p
        .get("alignment")
        .and_then(|v| v.as_str().and_then(Handle::parse_hex).or_else(|| v.as_u64().map(Handle)))
        .or_else(by_layer)
        .or_else(|| s.selection().first().copied())
        .ok_or_else(|| bad(cmd, "cần `alignment`: tim tuyến (polyline, line hoặc cung) vẽ trên bình đồ, hoặc `alignmentLayer`"))?;
    let reverse = bool_or(p, "reverse", false);
    let text_mode = match p.get("textElevations") {
        Some(Value::Bool(true)) => "true".to_string(),
        Some(Value::Bool(false)) => "false".to_string(),
        Some(Value::String(t)) => t.to_ascii_lowercase(),
        _ => "auto".to_string(),
    };

    // Alignment and terrain objects.
    let (al, terrain, ext) = {
        let space = s.space();
        let d = s.doc()?;
        let e = d.entity(align_h).ok_or_else(|| bad(cmd, "không tìm thấy tim tuyến đã chọn"))?;
        let al = Alignment::from_entity(e, reverse).ok_or_else(|| bad(cmd, "tim tuyến phải là polyline, line, cung hoặc 3D polyline dài hơn 0"))?;
        let layers: Option<Vec<String>> =
            p.get("terrainLayers").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).map(str::to_ascii_uppercase).collect());
        // What VNCCad drew itself (profiles, sections, stake marks) is never terrain.
        let ours: std::collections::HashSet<Handle> =
            d.groups.iter().filter(|g| g.name.to_ascii_uppercase().starts_with("VNCCAD_T")).flat_map(|g| g.members.iter().copied()).collect();
        let own =
            |e: &Entity| ours.contains(&e.handle) || ["COC", "COC_TEN", "TUYEN_TRAC_NGANG"].iter().any(|l| e.common.layer.eq_ignore_ascii_case(l));
        let ents: Vec<&Entity> = match handles_in(p, "terrain").filter(|v| !v.is_empty()) {
            Some(hs) => hs.iter().filter(|h| **h != align_h).filter_map(|h| d.entity(*h).map(|a| a.as_ref())).filter(|e| !own(e)).collect(),
            None => d
                .space(&space)
                .map(|st| {
                    st.iter()
                        .filter(|e| e.handle != align_h && d.is_visible(e) && !own(e))
                        .filter(|e| layers.as_ref().is_none_or(|ls| ls.contains(&e.common.layer.to_ascii_uppercase())))
                        .map(|a| a.as_ref())
                        .collect()
                })
                .unwrap_or_default(),
        };
        let b = Bounds2::from_points(ents.iter().flat_map(|e| e.kind.prims()).flat_map(|pr| match pr {
            Prim::Seg(sg) => vec![sg.start(), sg.end()],
            Prim::Point(q) => vec![q],
            _ => vec![],
        }));
        let size = if b.is_empty() { 100.0 } else { b.width().max(b.max.y - b.min.y) };
        let step = (size / 2000.0).clamp(0.5, 20.0);
        let (pts, stats) = terrain_points(&ents, &text_mode, step);
        (al, (pts, stats), d.extents(&space))
    };
    let (pts, stats) = terrain;
    let zs = pts.iter().map(|q| q.z);
    let (zlo, zhi) = zs.fold((f64::MAX, f64::MIN), |(a, b), z| (a.min(z), b.max(z)));
    if pts.len() < 3 || zhi - zlo < 1e-9 {
        return Err(bad(
            CMD,
            "không có cao độ: chọn đường đồng mức có cao độ (Elevation/Z khác 0), điểm hoặc block có Z, hoặc chữ số cao độ (textElevations: true)",
        ));
    }
    let tin = Tin::build(&pts, MAX_POINTS).map_err(|e| bad(cmd, e.to_string()))?;
    Ok(Ground { al, tin, stats, ext })
}

fn run_tractuyen(s: &mut Session, p: &Value) -> Result<Value> {
    let interval = f64_or(p, "interval", 20.0).clamp(0.0, 10_000.0);
    let width = f64_or(p, "width", 20.0).clamp(0.5, 5_000.0);
    let left = f64_or(p, "left", width).clamp(0.0, 5_000.0);
    let right = f64_or(p, "right", width).clamp(0.0, 5_000.0);
    let c0 = f64_or(p, "startChainage", 0.0).clamp(-1e7, 1e7);
    let hscale = f64_or(p, "hscale", 1000.0).clamp(1.0, 100_000.0);
    let vscale = f64_or(p, "vscale", 100.0).clamp(1.0, 100_000.0);
    let xscale = f64_or(p, "xscale", 200.0).clamp(1.0, 100_000.0);
    let plan_scale = f64_or(p, "planScale", 1000.0).clamp(1.0, 100_000.0);
    let terrain_tol = f64_or(p, "terrainTol", 0.25).clamp(0.01, 100.0);
    let want_profile = bool_or(p, "profile", true);
    let want_sections = bool_or(p, "sections", true);
    let Ground { al, tin, stats, ext } = prepare(s, p, CMD)?;
    let mut warnings: Vec<String> = Vec::new();

    // Stakes along the line, with ground levels from the surface.
    let len = al.length();
    let runs = tin.profile(&al.pts);
    if runs.is_empty() {
        return Err(bad(CMD, "tim tuyến nằm ngoài vùng có số liệu cao độ"));
    }
    let ground_at = |s: f64| runs.iter().find_map(|r| profile_level(r, s));
    let near = (5.0 * hscale / 1000.0).max(1.0).min(interval / 2.0);
    let mut sks = set_out(&al, c0, interval, bool_or(p, "curveStakes", true), near);
    if bool_or(p, "terrainStakes", true) {
        let kp = hscale / 1000.0;
        let min_gap = (interval / 4.0).max(8.0 * kp).max(2.0);
        let mut extra = Vec::new();
        for r in &runs {
            for (d, _) in simplify_profile(r, terrain_tol).iter().skip(1) {
                let near = sks.iter().chain(extra.iter()).any(|k: &Sk| (k.s - d).abs() < min_gap);
                if !near && *d < len - min_gap {
                    extra.push(Sk { s: *d, kind: "dia_hinh", prio: 0, name: String::new() });
                }
            }
        }
        sks.extend(extra);
        sks = merge(sks);
    }
    if sks.len() > MAX_STAKES {
        return Err(bad(CMD, format!("quá nhiều cọc ({}); tăng khoảng cách cọc", sks.len())));
    }
    name_stakes(&mut sks);
    let mut stakes: Vec<(Sk, f64)> = Vec::new();
    let mut outside = 0;
    for k in sks {
        match ground_at(k.s) {
            Some(z) => stakes.push((k, z)),
            None => outside += 1,
        }
    }
    if outside > 0 {
        warnings.push(format!("{outside} cọc nằm ngoài vùng có cao độ, không vẽ"));
    }
    if stakes.len() < 2 {
        return Err(bad(CMD, "tim tuyến chỉ có dưới 2 cọc nằm trong vùng có cao độ"));
    }

    // Cross sections at every stake.
    let kx = xscale / 1000.0;
    let mut sections: Vec<Section> = Vec::new();
    if want_sections {
        let min_dx = (3.5 * kx).max(0.05);
        for (k, z0) in &stakes {
            let Some(g) = section_ground(&tin, &al, k.s, left, right, *z0) else {
                warnings.push(format!("cọc {}: tim nằm ngoài vùng có cao độ, bỏ trắc ngang", k.name));
                continue;
            };
            let kept = thin_band(g, min_dx);
            if kept.len() >= 2 {
                sections.push(Section { name: k.name.clone(), ch: c0 + k.s, ground: kept, ..Section::default() });
            }
        }
    }

    // Placement: below everything already drawn, profile first, then the sections.
    let kp = hscale / 1000.0;
    let ex = hscale / vscale;
    let gmin = stakes.iter().map(|x| x.1).fold(f64::MAX, f64::min);
    let gmax = stakes.iter().map(|x| x.1).fold(f64::MIN, f64::max);
    let datum = p.get("datum").and_then(Value::as_f64).filter(|v| v.is_finite()).unwrap_or_else(|| (gmin - 2.0).floor());
    let label_w = 62.0 * kp;
    let base = if ext.is_empty() { Bounds2::new(Vec2::ZERO, Vec2::ZERO) } else { ext };
    let margin = 30.0 * kp;
    let prof_origin =
        point_param(p, "origin").unwrap_or_else(|| Vec2::new(base.min.x + label_w, base.min.y - margin - ((gmax - datum) * ex + 20.0 * kp)));

    let mut g = Gen::default();
    let mut profile_entities = 0;
    let mut profile_name = String::new();
    let mut out_bounds = Bounds2::EMPTY;
    let mut profile_info = Value::Null;
    let mut below = prof_origin.y;
    if want_profile {
        let st: Vec<Stake> = stakes.iter().map(|(k, z)| Stake { name: k.name.clone(), ch: c0 + k.s, ground: *z, design: None }).collect();
        let has_pvi = p.get("pvi").is_some_and(|v| !v.is_null());
        let mut pp = json!({
            "hscale": hscale, "vscale": vscale, "datum": datum, "origin": [prof_origin.x, prof_origin.y],
            "title": str_param(p, "title").unwrap_or(if has_pvi { "TRẮC DỌC THIẾT KẾ" } else { "TRẮC DỌC TỰ NHIÊN" }),
        });
        for key in ["pvi", "rConvex", "rConcave"] {
            if let Some(v) = p.get(key) {
                pp[key] = v.clone();
            }
        }
        let mut pg = Gen::default();
        let r = draw_profile(&mut pg, s, &st, &pp);
        let hs = pg.commit_handles(s)?;
        profile_entities = hs.len();
        profile_name = super::duongdo::register_profile(s, hs, &r)?;
        let profile_group = json!(profile_name);
        let profile_design = json!({ "designLevels": r["designLevels"], "curves": r["curves"], "warnings": r["warnings"] });
        if let Some(b) = r.get("bounds").and_then(Value::as_array) {
            for q in b {
                if let Some(v) = point_value(q) {
                    out_bounds.add(v);
                }
            }
        }
        below = out_bounds.min.y.min(prof_origin.y);
        // Keep room for the design rows DUONGDO adds to the band later (Cao độ thiết kế,
        // Đắp/Đào, Độ dốc dọc: 18 + 16 + 14 mm), so the redrawn band does not run into the
        // cross sections.
        if r["designLevels"].as_array().is_none_or(Vec::is_empty) {
            below -= 48.0 * kp;
        }
        profile_info = json!({ "origin": [prof_origin.x, prof_origin.y], "datum": datum, "length": r["length"], "group": profile_group, "design": profile_design });
    }
    let mut sections_info = Value::Null;
    if !sections.is_empty() {
        let dz = sections
            .iter()
            .map(|sc| {
                let (lo, hi) = sc.ground.iter().fold((f64::MAX, f64::MIN), |(a, b), q| (a.min(q.1), b.max(q.1)));
                hi - lo
            })
            .fold(0.0, f64::max);
        let so = point_param(p, "sectionsOrigin").unwrap_or_else(|| Vec2::new(prof_origin.x - label_w, below - margin - (dz + 2.0 + 20.0 * kx)));
        let cols = p.get("columns").and_then(Value::as_u64).unwrap_or(4).clamp(1, 50);
        let sp = json!({ "scale": xscale, "columns": cols, "origin": [so.x, so.y] });
        let mut sg = Gen::default();
        let (_, layout) = draw_sections(&mut sg, s, &sections, &sp);
        let hs = sg.commit_handles(s)?;
        profile_entities += hs.len();
        super::daodap::register_sections(s, hs, so, xscale, cols, &profile_name);
        out_bounds = out_bounds.union(&layout.bounds);
        sections_info = json!({ "origin": [so.x, so.y], "count": sections.len(), "scale": xscale });
    }

    // Plan marks: a tick and the name at each stake, Km/H chainages, cross-section lines.
    if bool_or(p, "marks", true) {
        let k = plan_scale / 1000.0;
        let lines = bool_or(p, "sectionLines", true) && want_sections;
        for (sk, _) in &stakes {
            let Some((c, dir)) = al.at(sk.s) else { continue };
            let nl = dir.perp();
            let big = matches!(sk.kind, "km" | "h");
            let tick = if big { 4.0 * k } else { 2.5 * k };
            g.line("COC", c + nl * tick, c - nl * tick);
            if lines {
                g.line("TUYEN_TRAC_NGANG", c + nl * left, c - nl * right);
            }
            let ang = nl.angle().to_degrees();
            let (rot, ha) = if (90.0..270.0).contains(&ang.rem_euclid(360.0)) { (ang + 180.0, HAlign::Right) } else { (ang, HAlign::Left) };
            // The name reads along the stake line, just beside it (chainages are in the profile).
            let up = Vec2::from_angle(rot.to_radians()).perp();
            let at = c + nl * (tick + 1.0 * k) + up * (0.6 * k);
            let h = if big { 3.0 * k } else { 2.0 * k };
            g.text("COC_TEN", at, h, &sk.name, rot, ha, VAlign::Bottom);
        }
    }

    // Commit in one go: VNLAYERS road set plus this command's layers.
    add_layers(s.doc_mut()?, &TUYEN_LAYERS);
    let n = g.commit(s)? + profile_entities;

    let list: Vec<Value> = stakes
        .iter()
        .map(|(k, z)| json!({ "name": k.name, "chainage": c0 + k.s, "station": format_chainage(c0 + k.s), "ground": z, "kind": k.kind }))
        .collect();
    let mut msg = format!(
        "Đã dựng mặt địa hình {} điểm, {} tam giác (từ {} đường đồng mức/đường 3D, {} điểm, {} chữ cao độ). Tuyến dài {:.2} m, {} cọc",
        tin.point_count(),
        tin.triangle_count(),
        stats.contours,
        stats.points,
        stats.texts,
        len,
        stakes.len(),
    );
    if want_profile {
        msg.push_str(&format!("; trắc dọc tự nhiên đặt tại ({:.1}, {:.1})", prof_origin.x, prof_origin.y));
    }
    if !sections.is_empty() {
        msg.push_str(&format!("; {} trắc ngang tỷ lệ 1/{xscale:.0}", sections.len()));
    }
    msg.push('.');
    for w in &warnings {
        msg.push_str(&format!(" Lưu ý: {w}."));
    }
    let bounds =
        if out_bounds.is_empty() { Value::Null } else { json!([[out_bounds.min.x, out_bounds.min.y], [out_bounds.max.x, out_bounds.max.y]]) };
    Ok(json!({
        "entities": n,
        "length": len,
        "stakes": list,
        "surface": { "points": tin.point_count(), "triangles": tin.triangle_count(), "contours": stats.contours, "spotPoints": stats.points, "spotTexts": stats.texts },
        "profile": profile_info,
        "sections": sections_info,
        "bounds": bounds,
        "warnings": warnings,
        "message": msg,
    }))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use cadcraft_doc::{Common, LwPolyline, Point, Space, Text};
    use cadcraft_geom::PolyVertex;

    /// A hill z = 30 - r/10 around (500, 300), drawn as contours every 1 m, plus a straight
    /// alignment with one circular curve.
    pub(crate) fn hill(s: &mut Session) -> Handle {
        let d = s.doc_mut().unwrap();
        for z in 1..=29 {
            let r = (30.0 - f64::from(z)) * 10.0;
            let vs: Vec<PolyVertex> = (0..72)
                .map(|i| {
                    let a = f64::from(i) * 5f64.to_radians();
                    PolyVertex::new(Vec2::new(500.0 + r * a.cos(), 300.0 + r * a.sin()))
                })
                .collect();
            let kind = EntityKind::LwPolyline(LwPolyline { vertices: vs, closed: true, const_width: 0.0, elevation: f64::from(z), plinegen: false });
            d.add(&Space::Model, Common { layer: "DUONG_DONG_MUC".into(), ..Common::default() }, kind).unwrap();
        }
        // Centre line from west to east, bending north with a bulge in the middle.
        let mut v1 = PolyVertex::new(Vec2::new(420.0, 300.0));
        v1.bulge = 0.2;
        let kind = EntityKind::LwPolyline(LwPolyline {
            vertices: vec![
                PolyVertex::new(Vec2::new(250.0, 290.0)),
                v1,
                PolyVertex::new(Vec2::new(560.0, 340.0)),
                PolyVertex::new(Vec2::new(700.0, 350.0)),
            ],
            closed: false,
            const_width: 0.0,
            elevation: 0.0,
            plinegen: false,
        });
        d.add(&Space::Model, Common { layer: "TIM_TUYEN".into(), ..Common::default() }, kind).unwrap()
    }

    #[test]
    fn profile_and_sections_from_contours() {
        let mut s = Session::new();
        let h = hill(&mut s);
        let r = s.execute(CMD, &json!({ "alignment": h.hex(), "interval": 20, "width": 15 })).unwrap();
        let st = r["stakes"].as_array().unwrap();
        let names: Vec<&str> = st.iter().map(|k| k["name"].as_str().unwrap()).collect();
        assert_eq!(names.first(), Some(&"Km0"), "{names:?}");
        assert!(names.contains(&"H1") && names.contains(&"H2") && names.contains(&"H3"), "{names:?}");
        assert!(names.contains(&"TĐ1") && names.contains(&"P1") && names.contains(&"TC1"), "{names:?}");
        // Chainages increase and ground levels follow the hill: z = 30 - r/10 between contours.
        let mut prev = -1.0;
        for k in st {
            let ch = k["chainage"].as_f64().unwrap();
            assert!(ch > prev);
            prev = ch;
        }
        // Stake at the start (250, 290): r ≈ 250.2 → ground ≈ 4.98, linear between contours 4 and 5.
        let z0 = st[0]["ground"].as_f64().unwrap();
        assert!((z0 - (30.0 - Vec2::new(250.0, 290.0).dist(Vec2::new(500.0, 300.0)) / 10.0)).abs() < 0.1, "{z0}");
        // Peak near the hill top: the highest stake is above 25 m.
        let top = st.iter().map(|k| k["ground"].as_f64().unwrap()).fold(f64::MIN, f64::max);
        assert!(top > 25.0, "{top}");
        assert_eq!(r["sections"]["count"].as_u64().unwrap() as usize, st.len());
        assert!(r["surface"]["triangles"].as_u64().unwrap() > 1000);
        assert_eq!(r["surface"]["contours"], 29);
        // Drawn below the existing drawing: the output's top is under the contours' bottom (0).
        let b = &r["bounds"];
        assert!(b[1][1].as_f64().unwrap() < 0.0, "{b}");
        // Layers.
        let d = s.doc().unwrap();
        for l in ["TRAC_DOC_TN", "TRAC_NGANG_TN", "COC", "COC_TEN", "TUYEN_TRAC_NGANG", "BANG_SO_LIEU"] {
            assert!(d.layer(l).is_some(), "{l}");
        }
        let texts: Vec<String> =
            d.model.iter().filter_map(|e| if let EntityKind::Text(t) = &e.kind { Some(t.value.clone()) } else { None }).collect();
        assert!(texts.iter().any(|t| t == "TRẮC DỌC TỰ NHIÊN"));
        assert!(texts.iter().any(|t| t == "Cự ly cộng dồn (m)"));
        assert!(texts.iter().any(|t| t.starts_with("CỌC Km0")));
        // One undo step removes everything.
        let before = s.doc().unwrap().model.len();
        s.execute("undo", &json!({})).unwrap();
        assert!(s.doc().unwrap().model.len() < before);
        assert_eq!(s.doc().unwrap().model.len(), 30);
    }

    #[test]
    fn spot_heights_from_text_and_points() {
        let mut s = Session::new();
        // A tilted plane z = 5 + x/100 measured as 2D points with numeric labels beside them.
        {
            let d = s.doc_mut().unwrap();
            for i in 0..=10 {
                for j in 0..=6 {
                    let (x, y) = (f64::from(i) * 20.0, f64::from(j) * 10.0 - 30.0);
                    d.add(&Space::Model, Common::default(), EntityKind::Point(Point { p: Vec3::new(x, y, 0.0), angle: 0.0 })).unwrap();
                    let t = Text {
                        insert: Vec3::new(x + 0.8, y + 0.3, 0.0),
                        align_pt: None,
                        height: 1.0,
                        value: format!("{:.2}", 5.0 + x / 100.0).replace('.', ","),
                        rotation: 0.0,
                        width_factor: 1.0,
                        oblique: 0.0,
                        style: "Standard".into(),
                        halign: HAlign::Left,
                        valign: VAlign::Baseline,
                    };
                    d.add(&Space::Model, Common::default(), EntityKind::Text(t)).unwrap();
                }
            }
        }
        let r = s.execute("line", &json!({ "points": [[10, 0], [190, 0]] })).unwrap();
        let h = r["handle"].as_str().or(r["handles"][0].as_str()).unwrap().to_string();
        let r = s.execute(CMD, &json!({ "alignment": h, "interval": 50, "width": 10, "startChainage": 1000 })).unwrap();
        assert_eq!(r["surface"]["spotTexts"], 77, "{}", r["message"]);
        let st = r["stakes"].as_array().unwrap();
        assert_eq!(st[0]["name"], "Km1");
        assert_eq!(st[0]["station"], "Km1+000.00");
        for k in st {
            let x = 10.0 + k["chainage"].as_f64().unwrap() - 1000.0;
            assert!((k["ground"].as_f64().unwrap() - (5.0 + x / 100.0)).abs() < 1e-6, "{k}");
        }
        // Without numbers or Z there is nothing to build on.
        let mut s2 = Session::new();
        let r = s2.execute("line", &json!({ "points": [[0, 0], [100, 0]] })).unwrap();
        let h = r["handle"].as_str().or(r["handles"][0].as_str()).unwrap().to_string();
        s2.execute("circle", &json!({ "center": [50, 0], "radius": 10 })).unwrap();
        assert!(s2.execute(CMD, &json!({ "alignment": h })).is_err());
    }

    #[test]
    fn hostile_params_do_not_panic() {
        let mut s = Session::new();
        let h = hill(&mut s);
        for p in [
            json!({}),
            json!({ "alignment": "ZZZ" }),
            json!({ "alignment": h.hex(), "interval": -5, "width": 1e308, "hscale": 0, "vscale": "x" }),
            json!({ "alignment": h.hex(), "interval": 1e-9, "terrainTol": -1 }),
            json!({ "alignment": h.hex(), "terrain": ["nope", 12345678] }),
            json!({ "alignment": h.hex(), "origin": [1e300, -1e300], "columns": 0, "startChainage": 1e300 }),
            json!({ "alignment": h.hex(), "reverse": true, "profile": false, "sections": false }),
        ] {
            let _ = s.execute(CMD, &p);
        }
    }

    #[test]
    fn stakes_and_helpers() {
        assert_eq!(spot_value("12,35"), Some(12.35));
        assert_eq!(spot_value("+3.5m"), Some(3.5));
        assert_eq!(spot_value("C12"), None);
        assert_eq!(spot_value("1:500"), None);
        let al = Alignment { pts: vec![Vec2::new(0.0, 0.0), Vec2::new(250.0, 0.0)], dist: vec![0.0, 250.0], curves: vec![] };
        let mut v = set_out(&al, 950.0, 20.0, true, 0.0);
        name_stakes(&mut v);
        let n: Vec<String> = v.iter().map(|k| format!("{}@{}", k.name, k.s)).collect();
        assert_eq!(n.first().map(String::as_str), Some("C1@0"));
        assert!(n.contains(&"Km1@50".to_string()), "{n:?}");
        assert!(n.contains(&"H1@150".to_string()) && n.contains(&"H2@250".to_string()), "{n:?}");
        // 960, 980, 1020… are detail stakes: 20 m apart on round chainages.
        assert!(n.contains(&"C2@10".to_string()), "{n:?}");
        let (c, dir) = al.at(100.0).unwrap();
        assert_eq!(c, Vec2::new(100.0, 0.0));
        assert_eq!(dir, Vec2::new(1.0, 0.0));
    }
}
