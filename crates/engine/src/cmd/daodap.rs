//! VNCCad: cut and fill along a route from its typical cross section (áp mặt cắt ngang).
//!
//! APMCN takes a profile that has a design line (TRACTUYEN, then DUONGDO), the centre line and
//! the terrain of the plan. At every stake of the profile it samples the ground across the line,
//! puts the typical section (the MCNDH parameters: carriageway, paved shoulder, verge, crossfalls,
//! side slopes, side ditch in cutting, pavement layers) on the design level of the centre line,
//! runs the side slopes out until they meet the ground, and measures the cut and fill between the
//! ground and the formation (the bottom of the pavement under the paved width, the finished
//! surface elsewhere). The cross sections are redrawn with the design line and the pavement
//! bottom, and the quantity table (average end area) is put under them.
//!
//! Cross sections drawn by TRACTUYEN/APMCN are recorded in a GROUP `VNCCAD_TN<n>` whose
//! description gives their origin, scale, columns and the profile they belong to, so a new run
//! replaces them in place.

use cadcraft_doc::{Group, Handle};
use cadcraft_geom::{Vec2, profile_level};
use serde_json::{Value, json};

use super::duongdo::{design_of, group_bounds, parse_info, stakes_of};
use super::flow::{Ans, Ask, Flow};
use super::road::{Gen, Section, cut_fill, draw_sections, quantity_table};
use super::sinh::{Xs, pavement_layers};
use super::tuyen::{Ground, prepare, section_ground, thin_band};
use super::*;
use crate::{Result, Session};

const CMD: &str = "apmcn";
const TAG: &str = "VNCCAD-TRACNGANG";

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new(CMD, "Cut & Fill from Typical Section", run_apmcn)
            .menu(&["Draw", "Road", "Cut & Fill from Typical Section"])
            .alias(&["aptk", "daodaptuyen", "earthworkfromplan"])
            .params(
                "{alignment | alignmentLayer, terrain? | terrainLayers?, textElevations? (as TRACTUYEN), profile?: group VNCCAD_TD<n> with a design line (default: the last one), \
                 carriageway?: 7.0, shoulder?: 0.5, verge?: 0.5, crossfall?: 2 %, vergeSlope?: 4 %, fillSlope?: 1.5, cutSlope?: 1.0, ditch?: {depth: 0.4, bottom: 0.4}, \
                 layers?: [[name, thickness m]…] (as MCNDH), width?: 40 m (ground sampled each side), xscale?: 200, columns?: 4, sectionsOrigin?: [x,y], table?: true} \
                 → {sections: [{name, chainage, cut, fill, kind, left, right}], cutVolume, fillVolume, warnings}. Drawing unit: metre.",
            )
            .interactive(|_| Ok(Box::new(Flow::new(CMD, plan_apmcn, flow_apmcn)))),
    ]
}

fn plan_apmcn(_s: &Session, a: &[Ans]) -> Option<Ask> {
    let num = |msg: &str, d: f64| Some(Ask::Num { msg: msg.into(), default: Some(d) });
    match a.len() {
        0 => Some(Ask::One("Chọn tim tuyến trên bình đồ (tuyến đã vẽ trắc dọc có đường đỏ)".into())),
        1 => Some(Ask::Select("Chọn đường đồng mức và điểm cao độ (gõ ALL để lấy cả bản vẽ)".into())),
        2 => num("Bề rộng mặt đường xe chạy (m)", 7.0),
        3 => num("Lề gia cố mỗi bên (m)", 0.5),
        4 => num("Lề đất mỗi bên (m)", 0.5),
        5 => num("Mái đắp 1:m, m =", 1.5),
        6 => num("Mái đào 1:m, m =", 1.0),
        _ => None,
    }
}

fn flow_apmcn(s: &mut Session, a: &[Ans]) -> Result<Value> {
    let align = a.first().map(Ans::sel).and_then(|v| v.first().copied()).ok_or_else(|| bad(CMD, "chưa chọn tim tuyến"))?;
    let n = |i: usize, d: f64| a.get(i).and_then(Ans::num).unwrap_or(d);
    run_apmcn(
        s,
        &json!({
            "alignment": align.hex(),
            "terrain": a.get(1).map(Ans::sel).unwrap_or_default().iter().map(|h| h.hex()).collect::<Vec<_>>(),
            "carriageway": n(2, 7.0), "shoulder": n(3, 0.5), "verge": n(4, 0.5), "fillSlope": n(5, 1.5), "cutSlope": n(6, 1.0),
        }),
    )
}

// --- template ----------------------------------------------------------------------------------

/// One side of a section put on the ground, in outward offsets u ≥ 0.
struct Side {
    /// Finished surface from the centre line to the toe or the top of the cutting.
    surface: Vec<(f64, f64)>,
    fill: bool,
    /// The side slope met the ground inside the sampled width.
    met: bool,
}

/// Ground level at outward offset `u` (linear; `None` outside).
fn g_at(g: &[(f64, f64)], u: f64) -> Option<f64> {
    profile_level(g, u)
}

/// Where the line z = za + slope·(u − ua) first crosses the ground beyond `ua`.
fn meet(g: &[(f64, f64)], ua: f64, za: f64, slope: f64) -> Option<(f64, f64)> {
    let f = |u: f64| g_at(g, u).map(|z| za + slope * (u - ua) - z);
    let f0 = f(ua)?;
    if f0.abs() < 1e-9 {
        return Some((ua, za));
    }
    let mut prev = (ua, f0);
    for &(u, _) in g.iter().filter(|q| q.0 > ua + 1e-9) {
        let Some(fu) = f(u) else { continue };
        if fu == 0.0 || (fu > 0.0) != (prev.1 > 0.0) {
            let t = prev.1 / (prev.1 - fu);
            let um = prev.0 + (u - prev.0) * t;
            return Some((um, za + slope * (um - ua)));
        }
        prev = (u, fu);
    }
    None
}

fn side(x: &Xs, z0: f64, g: &[(f64, f64)]) -> Side {
    let (b1, b2, b3) = x.edges();
    let y2 = z0 - b2 * x.i;
    let y3 = y2 - x.verge * x.iv;
    let mut surface = vec![(0.0, z0), (b1, z0 - b1 * x.i), (b2, y2), (b3, y3)];
    let Some(ge) = g_at(g, b3) else { return Side { surface, fill: true, met: false } };
    if y3 >= ge {
        // Embankment: slope 1:m down to the toe.
        match meet(g, b3, y3, -1.0 / x.m_fill) {
            Some(p) => {
                surface.push(p);
                Side { surface, fill: true, met: true }
            }
            None => {
                let last = g.last().map_or(b3, |q| q.0).max(b3);
                surface.push((last, y3 - (last - b3) / x.m_fill));
                Side { surface, fill: true, met: false }
            }
        }
    } else {
        // Cutting: side ditch (inner slope 1:1), then slope 1:m up to the top.
        let bottom = y3 - x.ditch_depth;
        let xa = b3 + x.ditch_depth;
        let xb = xa + x.ditch_bottom;
        surface.push((xa, bottom));
        surface.push((xb, bottom));
        match meet(g, xb, bottom, 1.0 / x.m_cut) {
            Some(p) => {
                surface.push(p);
                Side { surface, fill: false, met: true }
            }
            None => {
                let last = g.last().map_or(xb, |q| q.0).max(xb);
                surface.push((last, bottom + (last - xb) / x.m_cut));
                Side { surface, fill: false, met: false }
            }
        }
    }
}

/// A full design section: surface, pavement bottom, formation (for the earthwork), sides.
pub(crate) struct Design {
    pub surface: Vec<(f64, f64)>,
    pub subgrade: Vec<(f64, f64)>,
    pub formation: Vec<(f64, f64)>,
    pub left_fill: bool,
    pub right_fill: bool,
    pub met: bool,
}

pub(crate) fn design_section(x: &Xs, t: f64, z0: f64, ground: &[(f64, f64)]) -> Design {
    // Each half starts at the centre line.
    let centre = profile_level(ground, 0.0);
    let mut right_g: Vec<(f64, f64)> = ground.iter().copied().filter(|q| q.0 > 1e-9).collect();
    let mut left_g: Vec<(f64, f64)> = ground.iter().filter(|q| q.0 < -1e-9).map(|q| (-q.0, q.1)).collect();
    if let Some(zc) = centre {
        right_g.push((0.0, zc));
        left_g.push((0.0, zc));
    }
    right_g.sort_by(|a, b| a.0.total_cmp(&b.0));
    left_g.sort_by(|a, b| a.0.total_cmp(&b.0));
    let r = side(x, z0, &right_g);
    let l = side(x, z0, &left_g);
    let surface: Vec<(f64, f64)> = l.surface.iter().rev().map(|q| (-q.0, q.1)).chain(r.surface.iter().skip(1).copied()).collect();
    let (_, b2, _) = x.edges();
    let at_b2 = z0 - b2 * x.i;
    let subgrade = if t > 0.0 { vec![(-b2, at_b2 - t), (0.0, z0 - t), (b2, at_b2 - t)] } else { Vec::new() };
    // Formation: the surface outside the paved width, the pavement bottom inside it (a 0.1 mm
    // step keeps the line a function of the offset).
    let e = 1e-4;
    let mut formation: Vec<(f64, f64)> = surface.iter().copied().filter(|q| q.0 < -b2 - e).collect();
    if t > 0.0 {
        formation.push((-b2 - e, at_b2));
        formation.extend(subgrade.iter().copied());
        formation.push((b2 + e, at_b2));
    } else {
        formation.extend(surface.iter().copied().filter(|q| q.0.abs() <= b2 + e));
    }
    formation.extend(surface.iter().copied().filter(|q| q.0 > b2 + e));
    Design { surface, subgrade, formation, left_fill: l.fill, right_fill: r.fill, met: l.met && r.met }
}

/// The part of a ground line between offsets `lo` and `hi`, cut exactly at both ends.
fn clip(g: &[(f64, f64)], lo: f64, hi: f64) -> Vec<(f64, f64)> {
    let mut out: Vec<(f64, f64)> = Vec::with_capacity(g.len() + 2);
    if let Some(z) = profile_level(g, lo) {
        out.push((lo, z));
    }
    out.extend(g.iter().copied().filter(|q| q.0 > lo + 1e-9 && q.0 < hi - 1e-9));
    if let Some(z) = profile_level(g, hi) {
        out.push((hi, z));
    }
    if out.len() >= 2 { out } else { g.to_vec() }
}

// --- sections registry ---------------------------------------------------------------------------

/// Record cross sections as a group tied to their profile.
pub(crate) fn register_sections(s: &mut Session, handles: Vec<Handle>, origin: Vec2, scale: f64, cols: u64, profile: &str) {
    let Ok(d) = s.doc_mut() else { return };
    let mut n = 1;
    while d.groups.iter().any(|g| g.name.eq_ignore_ascii_case(&format!("VNCCAD_TN{n}"))) && n < 100_000 {
        n += 1;
    }
    let description = format!("{TAG};{};{};{scale};{cols};{profile}", origin.x, origin.y);
    d.groups.push(Group { name: format!("VNCCAD_TN{n}"), description, selectable: false, members: handles });
}

/// (group, origin, scale, columns) of the sections recorded for `profile`.
pub(crate) fn sections_of(s: &Session, profile: &str) -> Option<(Group, Vec2, f64, u64)> {
    let d = s.doc().ok()?;
    d.groups.iter().rev().find_map(|g| {
        let mut it = g.description.splitn(6, ';');
        if it.next()? != TAG {
            return None;
        }
        let x = it.next()?.parse::<f64>().ok()?;
        let y = it.next()?.parse::<f64>().ok()?;
        let sc = it.next()?.parse::<f64>().ok().filter(|v| *v > 0.0)?;
        let cols = it.next()?.parse::<u64>().ok()?;
        (it.next()? == profile && x.is_finite() && y.is_finite()).then(|| (g.clone(), Vec2::new(x, y), sc, cols))
    })
}

// --- the command ---------------------------------------------------------------------------------

fn run_apmcn(s: &mut Session, p: &Value) -> Result<Value> {
    // The profile with its design line.
    let groups: Vec<(Group, super::duongdo::ProfileInfo)> = s.doc()?.groups.iter().filter_map(|g| parse_info(g).map(|i| (g.clone(), i))).collect();
    let (pg, info) = match str_param(p, "profile") {
        Some(name) => groups.into_iter().find(|(g, _)| g.name.eq_ignore_ascii_case(name)),
        None => groups.into_iter().rev().find(|(g, i)| design_of(s, i, &g.members).len() >= 2),
    }
    .ok_or_else(|| bad(CMD, "chưa có trắc dọc có đường đỏ: vẽ trắc dọc bằng TRACTUYEN rồi kẻ đường đỏ bằng DUONGDO"))?;
    let design = design_of(s, &info, &pg.members);
    if design.len() < 2 {
        return Err(bad(CMD, "trắc dọc chưa có đường đỏ; chạy DUONGDO trước"));
    }
    let stakes = stakes_of(s, &info, &pg.members)?;
    let x = Xs::from(p).map_err(|e| bad(CMD, e.to_string()))?;
    let layers = pavement_layers(p).map_err(|e| bad(CMD, e.to_string()))?;
    let t: f64 = layers.iter().map(|l| l.1).sum();
    let width = f64_or(p, "width", 40.0).clamp(5.0, 2_000.0);
    let Ground { al, tin, .. } = prepare(s, p, CMD)?;

    // A design section at every stake.
    let old = sections_of(s, &pg.name);
    let xscale = f64_or(p, "xscale", old.as_ref().map_or(200.0, |o| o.2)).clamp(1.0, 100_000.0);
    let cols = p.get("columns").and_then(Value::as_u64).unwrap_or(old.as_ref().map_or(4, |o| o.3)).clamp(1, 50);
    let kx = xscale / 1000.0;
    let mut warnings: Vec<String> = Vec::new();
    let mut secs: Vec<Section> = Vec::new();
    let mut info_out: Vec<Value> = Vec::new();
    let (mut skipped, mut short) = (Vec::new(), Vec::new());
    for st in &stakes {
        // The red line is read back from the drawing, so its ends can miss the end stakes by
        // rounding; a stake within 5 cm of either end takes the end level.
        let ch = match (design.first(), design.last()) {
            (Some(f), _) if st.ch < f.0 && st.ch >= f.0 - 0.05 => f.0,
            (_, Some(l)) if st.ch > l.0 && st.ch <= l.0 + 0.05 => l.0,
            _ => st.ch,
        };
        let Some(z0) = profile_level(&design, ch) else {
            skipped.push(st.name.clone());
            continue;
        };
        let sd = st.ch - info.ch0;
        let Some(g) = section_ground(&tin, &al, sd, width, width, st.ground) else {
            skipped.push(st.name.clone());
            continue;
        };
        let dsg = design_section(&x, t, z0, &g);
        if !dsg.met {
            short.push(st.name.clone());
        }
        let (cut, fill) = cut_fill(&g, &dsg.formation);
        // Show the ground a little beyond the toes.
        let lo = dsg.surface.first().map_or(-width, |q| q.0) - 3.0;
        let hi = dsg.surface.last().map_or(width, |q| q.0) + 3.0;
        let shown = clip(&g, lo, hi);
        let kind = match (dsg.left_fill, dsg.right_fill) {
            (true, true) => "dap",
            (false, false) => "dao",
            _ => "nua_dao_nua_dap",
        };
        info_out.push(json!({
            "name": st.name, "chainage": st.ch, "design": z0, "ground": st.ground, "cut": cut, "fill": fill, "kind": kind,
            "left": dsg.surface.first().map(|q| q.0), "right": dsg.surface.last().map(|q| q.0), "pavementArea": t * (x.edges().1 * 2.0),
        }));
        secs.push(Section {
            name: st.name.clone(),
            ch: st.ch,
            ground: thin_band(shown, (3.5 * kx).max(0.05)),
            design: dsg.surface,
            subgrade: dsg.subgrade,
            areas: Some((cut, fill)),
        });
    }
    if secs.is_empty() {
        return Err(bad(CMD, "không cọc nào có cả đường đỏ và mặt đất trên trắc ngang"));
    }
    if !skipped.is_empty() {
        warnings.push(format!("{} cọc không có đường đỏ hoặc mặt đất, bỏ qua: {}", skipped.len(), skipped.join(", ")));
    }
    if !short.is_empty() {
        warnings.push(format!(
            "ở {} cọc mái ta luy chưa chạm đất trong {width:.0} m mỗi bên ({}); tăng `width` để tính đủ",
            short.len(),
            short.join(", ")
        ));
    }

    // Place: where the old sections were, else under the profile.
    let origin = point_param(p, "sectionsOrigin").or_else(|| old.as_ref().map(|o| o.1)).unwrap_or_else(|| {
        let b = group_bounds(s, &pg);
        let dz = secs
            .iter()
            .map(|sc| {
                let (lo, hi) = sc.ground.iter().chain(&sc.design).fold((f64::MAX, f64::MIN), |(a, b), q| (a.min(q.1), b.max(q.1)));
                hi - lo
            })
            .fold(0.0, f64::max);
        Vec2::new(b.min.x, b.min.y - 30.0 * info.hscale / 1000.0 - (dz + 2.0 + 20.0 * kx))
    });
    if let Some((og, ..)) = &old {
        let d = s.doc_mut()?;
        for h in &og.members {
            let _ = d.remove_entity(*h);
        }
        d.groups.retain(|g| !g.name.eq_ignore_ascii_case(&og.name));
    }
    let mut g = Gen::default();
    let (_, layout) = draw_sections(&mut g, s, &secs, &json!({ "scale": xscale, "columns": cols, "origin": [origin.x, origin.y] }));
    let mut hs = g.commit_handles(s)?;
    let n = hs.len();
    let mut table = Value::Null;
    if bool_or(p, "table", true) {
        let rows: Vec<Vec<String>> = info_out
            .iter()
            .map(|r| {
                let f = |k: &str| r.get(k).and_then(Value::as_f64).unwrap_or(0.0).to_string();
                vec![r["name"].as_str().unwrap_or("").to_string(), f("chainage"), f("cut"), f("fill")]
            })
            .collect();
        let at = Vec2::new(layout.below.x, layout.below.y - 10.0 * kx);
        table = quantity_table(s, &rows, at, xscale.min(100.0))?;
        if let Some(h) = table.get("handle").and_then(Value::as_str).and_then(Handle::parse_hex) {
            hs.push(h);
        }
    }
    register_sections(s, hs, origin, xscale, cols, &pg.name);
    let (cv, fv) = (table.get("cutVolume").and_then(Value::as_f64), table.get("fillVolume").and_then(Value::as_f64));
    let mut msg = format!(
        "Đã áp mặt cắt điển hình (mặt đường {:.2} m, nền {:.2} m, mái đắp 1:{}, mái đào 1:{}) lên {} trắc ngang theo trắc dọc {}",
        x.carriageway,
        x.edges().2 * 2.0,
        x.m_fill,
        x.m_cut,
        secs.len(),
        pg.name
    );
    if let (Some(c), Some(f)) = (cv, fv) {
        msg.push_str(&format!("; tổng đào {c:.1} m³, đắp {f:.1} m³ (diện tích trung bình, tính đến đáy áo đường dày {t:.2} m)"));
    }
    msg.push('.');
    for w in &warnings {
        msg.push_str(&format!(" Lưu ý: {w}."));
    }
    Ok(json!({
        "entities": n, "sections": info_out, "cutVolume": cv, "fillVolume": fv, "pavementThickness": t,
        "table": table, "origin": [origin.x, origin.y], "warnings": warnings, "message": msg,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn xs() -> Xs {
        Xs::from(&json!({})).unwrap()
    }

    #[test]
    fn fill_and_cut_templates_on_flat_ground() {
        // Flat ground at 10. Crown at 12: embankment; with 0.45 m pavement over 8 m.
        let g = vec![(-30.0, 10.0), (30.0, 10.0)];
        let d = design_section(&xs(), 0.45, 12.0, &g);
        assert!(d.left_fill && d.right_fill && d.met);
        // Edge of verge: 12 - 4·0.02 - 0.5·0.04 = 11.90; toe 1.9 × 1.5 = 2.85 m further out.
        let toe = d.surface.last().unwrap();
        assert!((toe.0 - (4.5 + 2.85)).abs() < 1e-9 && (toe.1 - 10.0).abs() < 1e-9, "{toe:?}");
        let (cut, fill) = cut_fill(&g, &d.formation);
        assert!(cut < 1e-9);
        // Fill = trapezoid area of the embankment minus the pavement box (8 m × 0.45 m).
        let (surf_cut, surf_fill) = cut_fill(&g, &d.surface);
        assert!(surf_cut < 1e-9);
        assert!((surf_fill - fill - 0.45 * 8.0).abs() < 1e-3, "{surf_fill} {fill}");
        // Crown at 8: cutting with ditches; cut includes the pavement box.
        let d = design_section(&xs(), 0.45, 8.0, &g);
        assert!(!d.left_fill && !d.right_fill && d.met);
        let (cut, fill) = cut_fill(&g, &d.formation);
        assert!(fill < 1e-9 && cut > 8.0 * 2.0, "{cut}");
        let top = d.surface.last().unwrap();
        assert!((top.1 - 10.0).abs() < 1e-9);
    }

    #[test]
    fn apmcn_after_tractuyen_and_duongdo() {
        let mut s = Session::new();
        let h = super::super::tuyen::tests::hill(&mut s);
        s.execute("tractuyen", &json!({ "alignment": h.hex(), "interval": 50, "width": 15 })).unwrap();
        s.execute("duongdo", &json!({ "pvi": [[0, 8.0], [250, 22.0], [500, 12.0]], "rConvex": 3000 })).unwrap();
        let groups_before = s.doc().unwrap().groups.len();
        let r = s.execute(CMD, &json!({ "alignment": h.hex(), "width": 40 })).unwrap();
        let secs = r["sections"].as_array().unwrap();
        assert!(secs.len() > 5, "{}", r["message"]);
        // Somewhere it cuts into the hill, somewhere it fills.
        assert!(secs.iter().any(|x| x["cut"].as_f64().unwrap() > 1.0));
        assert!(secs.iter().any(|x| x["fill"].as_f64().unwrap() > 1.0));
        assert!(r["cutVolume"].as_f64().unwrap() > 0.0 && r["fillVolume"].as_f64().unwrap() > 0.0);
        // The natural sections were replaced, not added to.
        assert_eq!(s.doc().unwrap().groups.len(), groups_before);
        let texts: Vec<String> = s
            .doc()
            .unwrap()
            .model
            .iter()
            .filter_map(|e| if let cadcraft_doc::EntityKind::Text(t) = &e.kind { Some(t.value.clone()) } else { None })
            .collect();
        assert!(texts.iter().any(|t| t == "Cao độ TK (m)"));
        assert!(texts.iter().any(|t| t.starts_with("F đào = ")));
        // Again with a wider road: still one set of sections; one undo goes back.
        let n1 = s.doc().unwrap().model.len();
        s.execute(CMD, &json!({ "alignment": h.hex(), "carriageway": 10.5 })).unwrap();
        assert_eq!(s.doc().unwrap().groups.len(), groups_before);
        s.execute("undo", &json!({})).unwrap();
        assert_eq!(s.doc().unwrap().model.len(), n1);
    }

    #[test]
    fn errors_and_hostile_params() {
        let mut s = Session::new();
        assert!(s.execute(CMD, &json!({})).is_err());
        let h = super::super::tuyen::tests::hill(&mut s);
        s.execute("tractuyen", &json!({ "alignment": h.hex(), "interval": 100, "width": 10 })).unwrap();
        // A natural profile only: asks for DUONGDO first.
        let e = s.execute(CMD, &json!({ "alignment": h.hex() })).unwrap_err().to_string();
        assert!(e.contains("DUONGDO"), "{e}");
        s.execute("duongdo", &json!({ "pvi": [[0, 8.0], [500, 12.0]] })).unwrap();
        for p in [
            json!({ "alignment": h.hex(), "carriageway": -1 }),
            json!({ "alignment": h.hex(), "fillSlope": 0, "width": 1e300 }),
            json!({ "alignment": h.hex(), "layers": [["x", 5.0]] }),
            json!({ "alignment": h.hex(), "profile": "nope" }),
            json!({ "alignment": h.hex(), "xscale": -5, "columns": 0, "sectionsOrigin": [1e300, 1] }),
        ] {
            let _ = s.execute(CMD, &p);
        }
    }
}
