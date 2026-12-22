//! VNCCad: the design line (đường đỏ) of a longitudinal profile.
//!
//! - The vertical alignment is a list of grade points (đỉnh đổi dốc, PVI): chainage, design
//!   level and the radius of the vertical curve at that point (0 = sharp break). Curves are the
//!   usual parabolas: tangent length T = R·|i₂ − i₁| / 2, middle ordinate P = T² / 2R, level
//!   inside the curve z = z_TĐ + i₁·x ± x² / 2R (+ sag / lõm, − crest / lồi).
//! - TRACDOC and TRACTUYEN take it as `pvi` and draw the design line, the curve marks
//!   (R, T, P), the design levels, cut/fill depths and the grade band.
//! - DUONGDO: draw a polyline over a profile made by TRACDOC/TRACTUYEN (click the grade points
//!   like on paper), run DUONGDO, pick the polyline: the profile is redrawn with that design
//!   line, exact levels and vertical curves of the radii given. Programmatically:
//!   `{profile?: group name, pvi: [[chainage, level, R?]…]}`.
//!
//! A profile remembers what DUONGDO needs in a GROUP named `VNCCAD_TD<n>` holding its entities,
//! whose description carries the profile's origin, first chainage, datum and scales.

use cadcraft_doc::{EntityKind, Group, HAlign, Handle, VAlign};
use cadcraft_geom::{Bounds2, Polyline, Vec2};
use serde_json::{Value, json};

use super::flow::{Ans, Ask, Flow};
use super::road::{Gen, Stake, chainage, draw_profile, format_chainage, num, parse_rows};
use super::*;
use crate::{Result, Session};

const CMD: &str = "duongdo";
const TAG: &str = "VNCCAD-TRACDOC";
const MAX_PVI: usize = 2_000;

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new(CMD, "Profile Design Line", run_duongdo)
            .menu(&["Draw", "Road", "Profile Design Line"])
            .alias(&["kedd", "duongthietke", "redline"])
            .params(
                "{handle?: polyline drawn over a profile made by TRACDOC/TRACTUYEN (its vertices are the grade points) | pvi: [[chainage, level, R?]…] or text rows (Lý trình; Cao độ; R), \
                 profile?: group name VNCCAD_TD<n> (default: the profile under the polyline, or the only/last one), rConvex?: 4000 m (đường cong đứng lồi), rConcave?: 1500 m (lõm), \
                 keepSketch?: false} → redraws that profile with the design line, design levels, cut/fill depths, grades and vertical curves (R, T, P). Drawing unit: metre.",
            )
            .interactive(|_| Ok(Box::new(Flow::new(CMD, plan_duongdo, flow_duongdo)))),
    ]
}

// --- vertical alignment ------------------------------------------------------------------------

/// A grade point: chainage, design level, vertical curve radius (0 = none).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Pvi {
    pub ch: f64,
    pub z: f64,
    pub r: f64,
}

/// A vertical curve at an interior grade point.
#[derive(Clone, Copy, Debug)]
pub(crate) struct VCurve {
    pub pvi: Pvi,
    pub i1: f64,
    pub t: f64,
    pub p: f64,
    pub start: f64,
    pub end: f64,
    /// Crest (lồi) when the grade decreases.
    pub crest: bool,
}

/// Grade points from `pvi`: an array of [chainage, level, R?] or {chainage, level, r}, or text
/// rows "Lý trình; Cao độ; R". Missing radii take `rConvex` / `rConcave` by the curve's sense.
pub(crate) fn parse_pvi(p: &Value) -> Vec<Pvi> {
    let raw: Vec<(f64, f64, Option<f64>)> = match p.get("pvi") {
        Some(Value::String(t)) => parse_rows(t)
            .iter()
            .filter_map(|r| Some((chainage(r.first()?)?, num(r.get(1)?)?, r.get(2).and_then(|c| num(c.trim_start_matches(['R', 'r', '=']))))))
            .collect(),
        Some(Value::Array(a)) => a
            .iter()
            .filter_map(|v| {
                let ch = |x: &Value| x.as_f64().or_else(|| x.as_str().and_then(chainage));
                if let Some(r) = v.as_array() {
                    Some((ch(r.first()?)?, r.get(1)?.as_f64()?, r.get(2).and_then(Value::as_f64)))
                } else {
                    Some((
                        ch(v.get("chainage")?)?,
                        v.get("level").or_else(|| v.get("z"))?.as_f64()?,
                        v.get("r").or_else(|| v.get("R")).and_then(Value::as_f64),
                    ))
                }
            })
            .collect(),
        _ => Vec::new(),
    };
    let mut v: Vec<(f64, f64, Option<f64>)> =
        raw.into_iter().filter(|(c, z, _)| c.is_finite() && z.is_finite() && c.abs() < 1e8 && z.abs() < 1e6).take(MAX_PVI).collect();
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    v.dedup_by(|a, b| (a.0 - b.0).abs() < 1e-6);
    let r_convex = f64_or(p, "rConvex", 0.0).clamp(0.0, 1e6);
    let r_concave = f64_or(p, "rConcave", 0.0).clamp(0.0, 1e6);
    let n = v.len();
    (0..n)
        .filter_map(|i| {
            let (ch, z, r) = *v.get(i)?;
            let r = match r {
                Some(r) => r.clamp(0.0, 1e6),
                None if i == 0 || i + 1 == n => 0.0,
                None => {
                    let (a, b) = (v.get(i - 1)?, v.get(i + 1)?);
                    let (i1, i2) = ((z - a.1) / (ch - a.0), (b.1 - z) / (b.0 - ch));
                    if i2 < i1 { r_convex } else { r_concave }
                }
            };
            Some(Pvi { ch, z, r })
        })
        .collect()
}

/// The vertical curves of a design line.
pub(crate) fn vcurves(pv: &[Pvi]) -> Vec<VCurve> {
    pv.windows(3)
        .filter_map(|w| {
            let (a, b, c) = (w.first()?, w.get(1)?, w.get(2)?);
            let i1 = (b.z - a.z) / (b.ch - a.ch);
            let i2 = (c.z - b.z) / (c.ch - b.ch);
            let w = i2 - i1;
            if b.r <= 0.0 || w.abs() < 1e-9 || !w.is_finite() {
                return None;
            }
            let t = b.r * w.abs() / 2.0;
            Some(VCurve { pvi: *b, i1, t, p: t * t / (2.0 * b.r), start: b.ch - t, end: b.ch + t, crest: w < 0.0 })
        })
        .collect()
}

/// Design level at chainage `ch` (`None` outside the design line).
pub(crate) fn design_level(pv: &[Pvi], curves: &[VCurve], ch: f64) -> Option<f64> {
    let (f, l) = (pv.first()?, pv.last()?);
    if pv.len() < 2 || ch < f.ch - 1e-6 || ch > l.ch + 1e-6 {
        return None;
    }
    if let Some(c) = curves.iter().find(|c| ch >= c.start && ch <= c.end) {
        let x = ch - c.start;
        let z0 = c.pvi.z - c.i1 * c.t;
        let sign = if c.crest { -1.0 } else { 1.0 };
        return Some(z0 + c.i1 * x + sign * x * x / (2.0 * c.pvi.r));
    }
    let i = pv.partition_point(|q| q.ch < ch).clamp(1, pv.len() - 1);
    let (a, b) = (pv.get(i - 1)?, pv.get(i)?);
    if (b.ch - a.ch).abs() < 1e-12 {
        return Some(b.z);
    }
    Some(a.z + (b.z - a.z) * (ch - a.ch) / (b.ch - a.ch))
}

/// Points of the design line for drawing: tangents straight, curves in short chords.
pub(crate) fn design_points(pv: &[Pvi], curves: &[VCurve]) -> Vec<(f64, f64)> {
    let mut chs: Vec<f64> = pv.iter().map(|q| q.ch).filter(|c| !curves.iter().any(|v| (v.pvi.ch - c).abs() < 1e-9)).collect();
    for c in curves {
        for k in 0..=32 {
            chs.push(c.start + (c.end - c.start) * f64::from(k) / 32.0);
        }
    }
    chs.sort_by(f64::total_cmp);
    chs.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
    chs.into_iter().filter_map(|c| design_level(pv, curves, c).map(|z| (c, z))).collect()
}

/// Warnings for a design line: curves that overlap or run past the ends.
pub(crate) fn check(pv: &[Pvi], curves: &[VCurve]) -> Vec<String> {
    let mut w = Vec::new();
    for c in curves.windows(2) {
        let (Some(a), Some(b)) = (c.first(), c.get(1)) else { continue };
        if a.end > b.start + 1e-6 {
            w.push(format!(
                "đường cong đứng tại {} và {} chồng lên nhau ({:.2} m); giảm bán kính hoặc dời đỉnh",
                format_chainage(a.pvi.ch),
                format_chainage(b.pvi.ch),
                a.end - b.start
            ));
        }
    }
    if let (Some(f), Some(l)) = (pv.first(), pv.last()) {
        for c in curves {
            if c.start < f.ch - 1e-6 || c.end > l.ch + 1e-6 {
                w.push(format!("đường cong đứng tại {} vượt ra ngoài đầu tuyến", format_chainage(c.pvi.ch)));
            }
        }
    }
    w
}

/// Draw the design line and its curve marks into a profile laid out by `draw_profile`.
/// `x`, `y` map chainage and level to the drawing; `k` is drawing units per paper mm.
pub(crate) fn draw_design(
    g: &mut Gen,
    pv: &[Pvi],
    curves: &[VCurve],
    ground_max: &dyn Fn(f64, f64) -> f64,
    x: &dyn Fn(f64) -> f64,
    y: &dyn Fn(f64) -> f64,
    k: f64,
) {
    let pts: Vec<Vec2> = design_points(pv, curves).into_iter().map(|(c, z)| Vec2::new(x(c), y(z))).collect();
    g.pline("TRAC_DOC_TK", &pts, false);
    let th = 2.5 * k;
    for c in curves {
        let (xa, xb, xm) = (x(c.start), x(c.end), x(c.pvi.ch));
        // Bracket above the curve, clear of the ground and the design line.
        let top_z = ground_max(c.start, c.end).max(c.pvi.z);
        let yb = y(top_z) + 8.0 * k;
        for (xx, ch) in [(xa, c.start), (xb, c.end)] {
            let zd = design_level(pv, curves, ch).unwrap_or(c.pvi.z);
            g.line("KICH_THUOC", Vec2::new(xx, y(zd)), Vec2::new(xx, yb));
        }
        g.line("KICH_THUOC", Vec2::new(xa, yb), Vec2::new(xb, yb));
        g.line("KICH_THUOC", Vec2::new(xm, yb), Vec2::new(xm, y(c.pvi.z)));
        let kind = if c.crest { "Lồi" } else { "Lõm" };
        let l1 = format!("{kind} R = {:.0}", c.pvi.r);
        let l2 = format!("T = {}   P = {}", fmt_vn(c.t), fmt_vn(c.p));
        g.text("CHU", Vec2::new(xm, yb + 1.0 * k + th * 1.5), th, &l1, 0.0, HAlign::Center, VAlign::Bottom);
        g.text("CHU", Vec2::new(xm, yb + 1.0 * k), th, &l2, 0.0, HAlign::Center, VAlign::Bottom);
    }
    // Grade points without a curve: a small tick.
    for q in pv {
        if !curves.iter().any(|c| (c.pvi.ch - q.ch).abs() < 1e-9) {
            g.line("TRAC_DOC_TK", Vec2::new(x(q.ch), y(q.z) - 1.5 * k), Vec2::new(x(q.ch), y(q.z) + 1.5 * k));
        }
    }
}

fn fmt_vn(v: f64) -> String {
    format!("{v:.2}").replace('.', ",")
}

// --- profile registry --------------------------------------------------------------------------

/// What a profile group remembers.
#[derive(Clone, Debug)]
pub(crate) struct ProfileInfo {
    pub origin: Vec2,
    pub ch0: f64,
    pub datum: f64,
    pub hscale: f64,
    pub vscale: f64,
    pub title: String,
}

/// Record the entities of a profile drawn by `draw_profile` as a group. `r` is its result.
pub(crate) fn register_profile(s: &mut Session, handles: Vec<Handle>, r: &Value) -> Result<String> {
    let o = r.get("origin").and_then(point_value).unwrap_or(Vec2::ZERO);
    let f = |k: &str| r.get(k).and_then(Value::as_f64).unwrap_or(0.0);
    let title = r.get("title").and_then(Value::as_str).unwrap_or("").replace(['\n', '\r'], " ");
    let d = s.doc_mut()?;
    let mut n = 1;
    while d.groups.iter().any(|g| g.name.eq_ignore_ascii_case(&format!("VNCCAD_TD{n}"))) && n < 100_000 {
        n += 1;
    }
    let name = format!("VNCCAD_TD{n}");
    let description = format!("{TAG};{};{};{};{};{};{};{title}", o.x, o.y, f("ch0"), f("datum"), f("hscale"), f("vscale"));
    d.groups.push(Group { name: name.clone(), description, selectable: false, members: handles });
    Ok(name)
}

pub(crate) fn parse_info(g: &Group) -> Option<ProfileInfo> {
    let mut it = g.description.splitn(8, ';');
    if it.next()? != TAG {
        return None;
    }
    let mut n = || -> Option<f64> { it.next()?.trim().parse::<f64>().ok().filter(|v| v.is_finite()) };
    let (x, y, ch0, datum, hscale, vscale) = (n()?, n()?, n()?, n()?, n()?, n()?);
    let title = it.next().unwrap_or("").to_string();
    (hscale > 0.0 && vscale > 0.0).then(|| ProfileInfo { origin: Vec2::new(x, y), ch0, datum, hscale, vscale, title })
}

/// Stakes of a recorded profile, read back from its ground line and stake names.
pub(crate) fn stakes_of(s: &Session, info: &ProfileInfo, members: &[Handle]) -> Result<Vec<Stake>> {
    let d = s.doc()?;
    let k = info.hscale / 1000.0;
    let ex = info.hscale / info.vscale;
    let to_ch = |x: f64| info.ch0 + (x - info.origin.x);
    let to_z = |y: f64| info.datum + (y - info.origin.y) / ex;
    let mut ground: Vec<Vec2> = Vec::new();
    let mut names: Vec<(f64, String)> = Vec::new();
    for h in members {
        let Some(e) = d.entity(*h) else { continue };
        match &e.kind {
            EntityKind::LwPolyline(p) if e.common.layer.eq_ignore_ascii_case("TRAC_DOC_TN") => {
                ground = Polyline { vertices: p.vertices.clone(), closed: false }.vertices.iter().map(|v| v.p).collect();
            }
            EntityKind::Text(t) if e.common.layer.eq_ignore_ascii_case("CHU") => {
                // Stake names: first band row (14 mm under the datum line), written upwards.
                let at = t.align_pt.unwrap_or(t.insert);
                let in_row = at.y <= info.origin.y + 1e-6 && at.y >= info.origin.y - 14.0 * k - 1e-6;
                if in_row && (t.rotation.to_degrees() - 90.0).abs() < 1.0 {
                    names.push((at.x + 0.8 * k, t.value.clone()));
                }
            }
            _ => {}
        }
    }
    if ground.len() < 2 {
        return Err(bad(CMD, "không đọc được đường tự nhiên của trắc dọc (lớp TRAC_DOC_TN)"));
    }
    let tol = 1.5 * k;
    Ok(ground
        .iter()
        .enumerate()
        .map(|(i, q)| {
            let name = names.iter().filter(|(x, _)| (x - q.x).abs() < tol).min_by(|a, b| (a.0 - q.x).abs().total_cmp(&(b.0 - q.x).abs()));
            Stake { name: name.map_or_else(|| format!("C{}", i + 1), |n| n.1.clone()), ch: to_ch(q.x), ground: to_z(q.y), design: None }
        })
        .collect())
}

/// The design line of a recorded profile as (chainage, level), from its red polyline.
pub(crate) fn design_of(s: &Session, info: &ProfileInfo, members: &[Handle]) -> Vec<(f64, f64)> {
    let Ok(d) = s.doc() else { return Vec::new() };
    let ex = info.hscale / info.vscale;
    let best = members
        .iter()
        .filter_map(|h| d.entity(*h))
        .filter(|e| e.common.layer.eq_ignore_ascii_case("TRAC_DOC_TK"))
        .filter_map(|e| if let EntityKind::LwPolyline(p) = &e.kind { Some(p.vertices.iter().map(|v| v.p).collect::<Vec<_>>()) } else { None })
        .max_by_key(Vec::len)
        .unwrap_or_default();
    let mut v: Vec<(f64, f64)> = best
        .iter()
        .map(|q| (info.ch0 + (q.x - info.origin.x), info.datum + (q.y - info.origin.y) / ex))
        .filter(|q| q.0.is_finite() && q.1.is_finite())
        .collect();
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    if v.len() >= 2 { v } else { Vec::new() }
}

pub(crate) fn group_bounds(s: &Session, g: &Group) -> Bounds2 {
    let Ok(d) = s.doc() else { return Bounds2::EMPTY };
    let mut b = Bounds2::EMPTY;
    for h in g.members.iter().take(200_000) {
        if let Some(e) = d.entity(*h) {
            b = b.union(&cadcraft_doc::entity_bounds(d, e, 0));
        }
    }
    b
}

// --- the command --------------------------------------------------------------------------------

fn plan_duongdo(_s: &Session, a: &[Ans]) -> Option<Ask> {
    match a.len() {
        0 => Some(Ask::One("Chọn đường đỏ (polyline kẻ qua các đỉnh đổi dốc trên trắc dọc)".into())),
        1 => Some(Ask::Num { msg: "Bán kính đường cong đứng lồi (m), 0 = không bố trí".into(), default: Some(4000.0) }),
        2 => Some(Ask::Num { msg: "Bán kính đường cong đứng lõm (m), 0 = không bố trí".into(), default: Some(1500.0) }),
        _ => None,
    }
}

fn flow_duongdo(s: &mut Session, a: &[Ans]) -> Result<Value> {
    let h = a.first().map(Ans::sel).and_then(|v| v.first().copied()).ok_or_else(|| bad(CMD, "chưa chọn đường đỏ"))?;
    run_duongdo(
        s,
        &json!({ "handle": h.hex(), "rConvex": a.get(1).and_then(Ans::num).unwrap_or(4000.0), "rConcave": a.get(2).and_then(Ans::num).unwrap_or(1500.0) }),
    )
}

fn run_duongdo(s: &mut Session, p: &Value) -> Result<Value> {
    let sketch = p.get("handle").and_then(|v| v.as_str().and_then(Handle::parse_hex).or_else(|| v.as_u64().map(Handle)));
    let sketch_pts: Option<Vec<Vec2>> = match sketch {
        Some(h) => {
            let d = s.doc()?;
            let e = d.entity(h).ok_or_else(|| bad(CMD, "không tìm thấy đường đã chọn"))?;
            let pts: Vec<Vec2> = match &e.kind {
                EntityKind::LwPolyline(pl) => pl.vertices.iter().map(|v| v.p).collect(),
                EntityKind::Line(l) => vec![l.a.xy(), l.b.xy()],
                EntityKind::Polyline3d(pl) => pl.points.iter().map(|q| q.xy()).collect(),
                _ => return Err(bad(CMD, "đường đỏ phải là polyline hoặc line")),
            };
            Some(pts.into_iter().filter(|q| q.is_finite()).take(MAX_PVI).collect())
        }
        None => None,
    };
    // Which profile: named, under the sketch, or the last one.
    let groups: Vec<(Group, ProfileInfo)> = s.doc()?.groups.iter().filter_map(|g| parse_info(g).map(|i| (g.clone(), i))).collect();
    if groups.is_empty() {
        return Err(bad(CMD, "bản vẽ chưa có trắc dọc vẽ bằng TRACDOC hoặc TRACTUYEN"));
    }
    let chosen = if let Some(name) = str_param(p, "profile") {
        groups.iter().find(|(g, _)| g.name.eq_ignore_ascii_case(name)).cloned()
    } else if let Some(pts) = &sketch_pts {
        let mid = pts.first().copied().unwrap_or(Vec2::ZERO).lerp(pts.last().copied().unwrap_or(Vec2::ZERO), 0.5);
        groups
            .iter()
            .rev()
            .find(|(g, _)| {
                let b = group_bounds(s, g);
                !b.is_empty() && mid.x >= b.min.x && mid.x <= b.max.x && mid.y >= b.min.y - 1e-6 && mid.y <= b.max.y + (b.max.y - b.min.y)
            })
            .cloned()
    } else {
        groups.last().cloned()
    };
    let (group, info) = chosen.ok_or_else(|| bad(CMD, "đường đỏ không nằm trên trắc dọc nào; kẻ polyline ngay trên hình trắc dọc"))?;
    let stakes = stakes_of(s, &info, &group.members)?;

    // Grade points: from the sketch (drawing → chainage, level) or given.
    let ex = info.hscale / info.vscale;
    let mut pp = p.clone();
    if let Some(pts) = &sketch_pts {
        let rows: Vec<Value> = pts.iter().map(|q| json!([info.ch0 + (q.x - info.origin.x), info.datum + (q.y - info.origin.y) / ex])).collect();
        pp["pvi"] = Value::Array(rows);
    }
    if !pp.get("rConvex").is_some_and(Value::is_number) {
        pp["rConvex"] = json!(4000.0);
    }
    if !pp.get("rConcave").is_some_and(Value::is_number) {
        pp["rConcave"] = json!(1500.0);
    }
    let pv = parse_pvi(&pp);
    if pv.len() < 2 {
        return Err(bad(CMD, "đường đỏ cần ít nhất 2 đỉnh"));
    }
    // Redraw the profile in place with the design line.
    let zmin = pv.iter().map(|q| q.z).chain(stakes.iter().map(|q| q.ground)).fold(f64::MAX, f64::min);
    let datum = info.datum.min((zmin - 1.0).floor());
    let dp = json!({
        "hscale": info.hscale, "vscale": info.vscale, "datum": datum, "origin": [info.origin.x, info.origin.y],
        "title": if info.title.is_empty() || info.title == "TRẮC DỌC TỰ NHIÊN" { "TRẮC DỌC THIẾT KẾ" } else { info.title.as_str() },
        "pvi": pp["pvi"], "rConvex": pp["rConvex"], "rConcave": pp["rConcave"],
    });
    let mut g = Gen::default();
    let r = draw_profile(&mut g, s, &stakes, &dp);
    {
        let d = s.doc_mut()?;
        for h in &group.members {
            let _ = d.remove_entity(*h);
        }
        if let Some(h) = sketch.filter(|_| !bool_or(p, "keepSketch", false)) {
            let _ = d.remove_entity(h);
        }
        d.groups.retain(|x| !x.name.eq_ignore_ascii_case(&group.name));
    }
    let hs = g.commit_handles(s)?;
    let n = hs.len();
    let name = register_profile(s, hs, &r)?;
    let mut out = r;
    out["entities"] = json!(n);
    out["profile"] = json!(name);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vertical_curve_math() {
        // +2 % then -1 % at Km0+200, crest R = 4000: T = 4000 × 0.03 / 2 = 60, P = 0.45.
        let pv = parse_pvi(&json!({ "pvi": [[0, 10.0], ["Km0+200", 14.0, 4000], [400, 12.0]] }));
        let c = vcurves(&pv);
        assert_eq!(c.len(), 1);
        assert!(c[0].crest);
        assert!((c[0].t - 60.0).abs() < 1e-9 && (c[0].p - 0.45).abs() < 1e-9);
        // At the PVI the curve is P below the grade point; at the tangent points it meets the grades.
        assert!((design_level(&pv, &c, 200.0).unwrap() - 13.55).abs() < 1e-9);
        assert!((design_level(&pv, &c, 140.0).unwrap() - 12.8).abs() < 1e-9);
        assert!((design_level(&pv, &c, 260.0).unwrap() - 13.4).abs() < 1e-9);
        assert!((design_level(&pv, &c, 50.0).unwrap() - 11.0).abs() < 1e-9);
        assert_eq!(design_level(&pv, &c, 401.0), None);
        // Text rows; default radii by sense: sag takes rConcave.
        let pv = parse_pvi(&json!({ "pvi": "Km0+000;10\nKm0+100;9\nKm0+300;12", "rConcave": 1500 }));
        assert_eq!(pv[1].r, 1500.0);
        let c = vcurves(&pv);
        assert!(!c[0].crest);
        // Overlapping curves are reported.
        let pv = parse_pvi(&json!({ "pvi": [[0, 10], [50, 12, 10000], [100, 10, 10000], [150, 12]] }));
        assert!(!check(&pv, &vcurves(&pv)).is_empty());
    }

    #[test]
    fn duongdo_redraws_profile_with_design_line() {
        let mut s = Session::new();
        let data = "C0;Km0+000;10,0\nC1;Km0+100;12,0\nC2;Km0+200;15,0\nC3;Km0+300;13,0\nC4;Km0+400;11,0";
        let r = s.execute("tracdoc", &json!({ "data": data, "origin": [0, 0] })).unwrap();
        let name = r["profile"].as_str().unwrap().to_string();
        assert_eq!(name, "VNCCAD_TD1");
        let before = s.doc().unwrap().model.len();
        // Sketch over the profile: 1:1000 / 1:100 → 10× vertically, datum 8 at y = 0.
        // Grade points (0, 11), (200, 15), (400, 11).
        let r = s.execute("pline", &json!({ "points": [[0, 30], [200, 70], [400, 30]] })).unwrap();
        let h = r["handle"].as_str().or(r["handles"][0].as_str()).unwrap().to_string();
        let r = s.execute(CMD, &json!({ "handle": h, "rConvex": 3000 })).unwrap();
        // Crest at 200: grades +2 % / -2 %, T = 3000 × 0.04 / 2 = 60, P = 0.6.
        let st = r["designLevels"].as_array().unwrap();
        let at = |ch: f64| st.iter().find(|x| (x["chainage"].as_f64().unwrap() - ch).abs() < 1e-6).unwrap().clone();
        assert!((at(200.0)["design"].as_f64().unwrap() - 14.4).abs() < 1e-6, "{st:?}");
        assert!((at(100.0)["design"].as_f64().unwrap() - 13.0).abs() < 1e-6);
        assert_eq!(at(100.0)["name"], "C1");
        assert!((at(100.0)["fill"].as_f64().unwrap() - 1.0).abs() < 1e-6);
        let curves = r["curves"].as_array().unwrap();
        assert_eq!(curves.len(), 1);
        assert!((curves[0]["T"].as_f64().unwrap() - 60.0).abs() < 1e-9);
        // The old profile is gone, the sketch too; one group remains.
        let d = s.doc().unwrap();
        assert_eq!(d.groups.iter().filter(|g| g.name.starts_with("VNCCAD_TD")).count(), 1);
        assert!(d.model.len() > before / 2);
        let texts: Vec<String> =
            d.model.iter().filter_map(|e| if let EntityKind::Text(t) = &e.kind { Some(t.value.clone()) } else { None }).collect();
        assert!(texts.iter().any(|t| t == "Cao độ thiết kế (m)"));
        assert!(texts.iter().any(|t| t == "Lồi R = 3000"));
        assert!(texts.iter().any(|t| t == "TRẮC DỌC THIẾT KẾ"));
        // Again, with a new line: still works (the redrawn profile is registered).
        let r = s.execute(CMD, &json!({ "pvi": [[0, 10.5], [400, 12.5]] })).unwrap();
        assert!((r["designLevels"][2]["design"].as_f64().unwrap() - 11.5).abs() < 1e-6);
        // One undo puts the previous design back.
        s.execute("undo", &json!({})).unwrap();
        assert!(s.doc().unwrap().model.iter().any(|e| matches!(&e.kind, EntityKind::Text(t) if t.value == "Lồi R = 3000")));
    }

    #[test]
    fn hostile_params_do_not_panic() {
        let mut s = Session::new();
        let _ = s.execute(CMD, &json!({}));
        s.execute("tracdoc", &json!({ "data": "A;0;1\nB;100;2", "origin": [0, 0] })).unwrap();
        for p in [
            json!({}),
            json!({ "pvi": "x" }),
            json!({ "pvi": [[0, 1e300], [1e300, 2]] }),
            json!({ "pvi": [[0, 1], [50, 5, -3], [100, 1, 1e12]], "rConvex": "a" }),
            json!({ "handle": "FFFF" }),
            json!({ "profile": "nope", "pvi": [[0, 1], [100, 2]] }),
        ] {
            let _ = s.execute(CMD, &p);
        }
    }
}
