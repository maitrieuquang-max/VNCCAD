//! VNCCAU: bridge general layout, elevation (bố trí chung cầu – mặt chính).
//!
//! From the span arrangement, the deck level, the superstructure depth, the natural ground (a
//! level or a list of points), and the pier, abutment and pile sizes, it draws the girders, the
//! abutments with backwalls, the piers (cap, column, footing), the bored piles, the ground and
//! water levels, the support axes with their names (M0, T1…, Mn), span and overall dimensions,
//! level marks, and a data band with chainage, ground level, footing bottom and pile tip for
//! every support. Drawing unit: metre. It is a schematic general layout to start the drawing
//! from; structural sizes come from the design.

use cadcraft_doc::{HAlign, VAlign};
use cadcraft_geom::Vec2;
use serde_json::{Value, json};

use super::road::{BRIDGE_LAYERS, ROAD_LAYERS, chainage, fmt2, format_chainage, origin};
use super::sinh::{Pen, all_or_nothing, num_in, scale_of};
use super::*;
use crate::{Result, Session};

const CMD: &str = "vncau";

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new(CMD, "Bridge General Layout", run_vncau)
            .menu(&["Draw", "Bridge", "General Layout (Elevation)"])
            .alias(&["botricau", "bridgelayout"])
            .params(
                "{spans?: [33, 33, 33] m (between support axes), deckLevel?: 10.0 (road surface on the bridge), depth?: 1.65 m (deck top to girder bottom), bearing?: 0.3 m, ground?: number (level) | [[x, z]…] (x from the axis of M0), water?: {mncn?, mntt?, mntn?}, pier?: {capHeight: 1.5, capWidth: 2.0, column: 1.2, footingWidth: 5.0, footingHeight: 2.0, embed: 1.0}, abutment?: {footingWidth: 6.0, footingHeight: 2.0, embed: 1.0}, piles?: {diameter: 1.0, length: 30, count: 3 (seen in elevation)}, startChainage?: \"Km0+000\", scale?: 200, origin?: [x,y] (axis of M0 at deck level), title?} → {length, supports: [{name, x, chainage, ground, capTop, footingBottom, pileTip}], entities}",
            ),
    ]
}

struct Pier {
    cap_h: f64,
    cap_w: f64,
    col: f64,
    fw: f64,
    fh: f64,
    embed: f64,
}

/// Abutment shape along the bridge, in metres from the bearing axis towards the span.
const SEAT_FRONT: f64 = 0.75;
const GIRDER_BACK: f64 = 0.35;
const WALL_FRONT: f64 = 0.40;
const WALL_BACK: f64 = 0.90;

fn ground_fn(p: &Value, deck: f64) -> Result<Box<dyn Fn(f64) -> f64>> {
    match p.get("ground") {
        None | Some(Value::Null) => Ok(Box::new(move |_| deck - 8.0)),
        Some(Value::Number(n)) => {
            let z = n.as_f64().filter(|z| z.is_finite()).ok_or_else(|| bad(CMD, "`ground` không hợp lệ"))?;
            Ok(Box::new(move |_| z))
        }
        Some(Value::Array(a)) => {
            let mut pts: Vec<(f64, f64)> = a
                .iter()
                .filter_map(|q| {
                    let q = q.as_array()?;
                    Some((q.first()?.as_f64()?, q.get(1)?.as_f64()?))
                })
                .filter(|(x, z)| x.is_finite() && z.is_finite())
                .collect();
            if pts.is_empty() {
                return Err(bad(CMD, "`ground` là cao độ hoặc danh sách [[x, z]…]"));
            }
            pts.sort_by(|a, b| a.0.total_cmp(&b.0));
            Ok(Box::new(move |x| {
                let (first, last) = (pts[0], pts[pts.len() - 1]);
                if x <= first.0 {
                    return first.1;
                }
                if x >= last.0 {
                    return last.1;
                }
                for w in pts.windows(2) {
                    let (a, b) = (w[0], w[1]);
                    if x >= a.0 && x <= b.0 {
                        let t = if b.0 > a.0 { (x - a.0) / (b.0 - a.0) } else { 0.0 };
                        return a.1 + t * (b.1 - a.1);
                    }
                }
                last.1
            }))
        }
        _ => Err(bad(CMD, "`ground` là cao độ hoặc danh sách [[x, z]…]")),
    }
}

fn run_vncau(s: &mut Session, p: &Value) -> Result<Value> {
    all_or_nothing(s, |s| vncau(s, p))
}

fn vncau(s: &mut Session, p: &Value) -> Result<Value> {
    let spans: Vec<f64> = match p.get("spans") {
        None => vec![33.0, 33.0, 33.0],
        Some(v) => v
            .as_array()
            .ok_or_else(|| bad(CMD, "`spans` là danh sách chiều dài nhịp (m)"))?
            .iter()
            .map(|x| x.as_f64().filter(|x| x.is_finite() && (5.0..=300.0).contains(x)))
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| bad(CMD, "mỗi nhịp dài từ 5 đến 300 m"))?,
    };
    if spans.is_empty() || spans.len() > 30 {
        return Err(bad(CMD, "cầu có từ 1 đến 30 nhịp"));
    }
    let deck = num_in(CMD, p, "deckLevel", 10.0, -500.0, 5000.0)?;
    let depth = num_in(CMD, p, "depth", 1.65, 0.3, 15.0)?;
    let bearing = num_in(CMD, p, "bearing", 0.3, 0.0, 3.0)?;
    let pv = p.get("pier").cloned().unwrap_or(Value::Null);
    let pier = Pier {
        cap_h: num_in(CMD, &pv, "capHeight", 1.5, 0.3, 6.0)?,
        cap_w: num_in(CMD, &pv, "capWidth", 2.0, 0.5, 10.0)?,
        col: num_in(CMD, &pv, "column", 1.2, 0.3, 10.0)?,
        fw: num_in(CMD, &pv, "footingWidth", 5.0, 1.0, 40.0)?,
        fh: num_in(CMD, &pv, "footingHeight", 2.0, 0.5, 8.0)?,
        embed: num_in(CMD, &pv, "embed", 1.0, 0.0, 20.0)?,
    };
    let av = p.get("abutment").cloned().unwrap_or(Value::Null);
    let (afw, afh, aembed) = (
        num_in(CMD, &av, "footingWidth", 6.0, 2.0, 40.0)?,
        num_in(CMD, &av, "footingHeight", 2.0, 0.5, 8.0)?,
        num_in(CMD, &av, "embed", 1.0, 0.0, 20.0)?,
    );
    let cv = p.get("piles").cloned().unwrap_or(Value::Null);
    let (pd, pl) = (num_in(CMD, &cv, "diameter", 1.0, 0.2, 4.0)?, num_in(CMD, &cv, "length", 30.0, 2.0, 150.0)?);
    let pn = num_in(CMD, &cv, "count", 3.0, 1.0, 12.0)?.round() as usize;
    let ch0 = match p.get("startChainage") {
        None | Some(Value::Null) => None,
        Some(Value::Number(n)) => n.as_f64(),
        Some(Value::String(t)) => Some(chainage(t).ok_or_else(|| bad(CMD, "`startChainage` dạng Km0+000"))?),
        Some(_) => return Err(bad(CMD, "`startChainage` dạng Km0+000")),
    };
    let ground = ground_fn(p, deck)?;
    let scale = scale_of(CMD, p, 200.0)?;
    let o = origin(p, s);
    // Drawing coordinates: x from the axis of M0, y from the deck level.
    let at = |x: f64, z: f64| Vec2::new(o.x + x, o.y + (z - deck));

    let mut xs = vec![0.0];
    for sp in &spans {
        let last = xs.last().copied().unwrap_or(0.0);
        xs.push(last + sp);
    }
    let n = xs.len();
    let total = xs[n - 1];
    let zb = deck - depth;
    let zc = zb - bearing;
    // Check every pier before drawing anything.
    for (i, x) in xs.iter().enumerate().take(n - 1).skip(1) {
        let zf = ground(*x) - pier.embed;
        if zc - pier.cap_h - zf < 0.5 {
            return Err(bad(CMD, format!("trụ T{i}: đỉnh bệ ({zf:.2}) quá gần đáy xà mũ; hạ bệ hoặc nâng cao độ mặt cầu")));
        }
    }
    for x in [0.0, total] {
        if zc - (ground(x) - aembed) < 0.5 {
            return Err(bad(CMD, "mố: đỉnh bệ quá gần cao độ đỉnh xà mũ; hạ bệ hoặc nâng cao độ mặt cầu"));
        }
    }

    let mut pen = Pen::begin(s, CMD, scale, "m", &[&ROAD_LAYERS, &BRIDGE_LAYERS])?;
    let k = pen.k;

    // Superstructure: one girder per span (5 cm gaps over the piers) and the deck slab line.
    for i in 0..n - 1 {
        let a = if i == 0 { -GIRDER_BACK } else { xs[i] + 0.025 };
        let b = if i == n - 2 { total + GIRDER_BACK } else { xs[i + 1] - 0.025 };
        pen.rect(s, "KC_BETONG", at(a, zb), at(b, deck))?;
        pen.line(s, "KC_BETONG", at(a, deck - 0.2), at(b, deck - 0.2))?;
    }

    let mut supports = Vec::new();
    let mut tips = Vec::new();
    for (i, x) in xs.iter().copied().enumerate() {
        let end = i == 0 || i == n - 1;
        let name = if i == 0 {
            "M0".to_string()
        } else if i == n - 1 {
            format!("M{}", n - 1)
        } else {
            format!("T{i}")
        };
        let zg = ground(x);
        let (fw, fh, zf, fx) = if end {
            let dir = if i == 0 { 1.0 } else { -1.0 };
            let u = |v: f64| x + dir * v;
            // Body and backwall as one outline; footing centred under the body.
            let zf = zg - aembed;
            let outline = [
                at(u(-WALL_BACK), deck),
                at(u(-WALL_FRONT), deck),
                at(u(-WALL_FRONT), zc),
                at(u(SEAT_FRONT), zc),
                at(u(SEAT_FRONT), zf),
                at(u(-WALL_BACK), zf),
            ];
            pen.pline(s, "KC_BETONG", &outline, true)?;
            // Approach road behind the abutment.
            pen.line(s, "MEP_DUONG", at(u(-WALL_BACK), deck), at(u(-WALL_BACK - 12.0), deck))?;
            let fx = u((SEAT_FRONT - WALL_BACK) / 2.0);
            (afw, afh, zf, fx)
        } else {
            let zf = zg - pier.embed;
            pen.rect(s, "KC_BETONG", at(x - pier.cap_w / 2.0, zc - pier.cap_h), at(x + pier.cap_w / 2.0, zc))?;
            pen.rect(s, "KC_BETONG", at(x - pier.col / 2.0, zf), at(x + pier.col / 2.0, zc - pier.cap_h))?;
            (pier.fw, pier.fh, zf, x)
        };
        // Bearings.
        pen.rect(s, "KC_BETONG", at(x - 0.3, zc), at(x + 0.3, zb))?;
        // Footing and piles.
        pen.rect(s, "KC_BETONG", at(fx - fw / 2.0, zf - fh), at(fx + fw / 2.0, zf))?;
        let zfb = zf - fh;
        let tip = zfb - pl;
        let edge = (pd / 2.0 + 0.25).min(fw / 2.0);
        for j in 0..pn {
            let px = if pn == 1 { fx } else { fx - fw / 2.0 + edge + (fw - 2.0 * edge) * j as f64 / (pn - 1) as f64 };
            pen.rect(s, "COC_KHOAN", at(px - pd / 2.0, tip), at(px + pd / 2.0, zfb))?;
        }
        // Axis and its name.
        let top = deck + 32.0 * k;
        pen.line(s, "TRUC", at(x, tip - 2.0 * k), at(x, top))?;
        let r = 4.0 * k;
        pen.add(s, "CHU", helpers::circle(at(x, top + r), r))?;
        pen.text(s, "CHU", at(x, top + r), 3.0, &name, 0.0, HAlign::Center, VAlign::Middle)?;
        pen.level(s, at(fx + fw / 2.0, zfb), &fmt2(zfb).replace('.', ","), false)?;
        pen.level(s, at(x + pd / 2.0, tip), &fmt2(tip).replace('.', ","), false)?;
        tips.push(tip);
        supports.push(json!({
            "name": name, "x": x, "chainage": ch0.map(|c| c + x), "ground": zg,
            "capTop": zc, "footingBottom": zfb, "pileTip": tip,
        }));
    }

    // Ground and water.
    let (gx0, gx1) = (-WALL_BACK - 12.0, total + WALL_BACK + 12.0);
    let steps = 200usize;
    let gpts: Vec<Vec2> = (0..=steps)
        .map(|i| {
            let x = gx0 + (gx1 - gx0) * i as f64 / steps as f64;
            at(x, ground(x))
        })
        .collect();
    pen.pline(s, "DIA_HINH", &gpts, false)?;
    if let Some(w) = p.get("water") {
        for (key, label) in [("mncn", "MNCN"), ("mntt", "MNTT"), ("mntn", "MNTN")] {
            if let Some(z) = w.get(key).and_then(Value::as_f64).filter(|z| z.is_finite()) {
                pen.line(s, "KC_KHUAT", at(0.0, z), at(total, z))?;
                pen.text(
                    s,
                    "CHU",
                    at(spans[0] / 2.0, z + 0.8 * k),
                    2.5,
                    &format!("{label} = {}", fmt2(z).replace('.', ",")),
                    0.0,
                    HAlign::Center,
                    VAlign::Bottom,
                )?;
            }
        }
    }

    // Dimensions: span chain, then the overall length to the back of the abutment walls.
    let yd = deck + 12.0 * k;
    pen.dim_chain(s, &xs.iter().map(|x| o.x + x).collect::<Vec<_>>(), |_| o.y, o.y + (yd - deck))?;
    let length = total + 2.0 * WALL_BACK;
    pen.dim(s, at(-WALL_BACK, deck), at(total + WALL_BACK, deck), at(total / 2.0, yd + 8.0 * k), 0.0, "")?;
    pen.level(s, at(total / 2.0, deck), &fmt2(deck).replace('.', ","), true)?;

    // Data band under the lowest pile tip.
    let low = tips.iter().copied().fold(f64::MAX, f64::min);
    let rows = ["Tên mố, trụ", "Lý trình", "Cao độ tự nhiên (m)", "Cao độ đáy bệ (m)", "Cao độ mũi cọc (m)"];
    let row_h = 9.0 * k;
    let label_w = 50.0 * k;
    let (bx0, bx1) = (-WALL_BACK - 12.0 - label_w, total + WALL_BACK + 12.0);
    let ytop = low - 15.0 * k;
    for r in 0..=rows.len() {
        let y = ytop - r as f64 * row_h;
        pen.line(s, "BANG_SO_LIEU", at(bx0, y), at(bx1, y))?;
    }
    let ybot = ytop - rows.len() as f64 * row_h;
    for x in [bx0, bx0 + label_w, bx1] {
        pen.line(s, "BANG_SO_LIEU", at(x, ytop), at(x, ybot))?;
    }
    for (r, label) in rows.iter().enumerate() {
        let y = ytop - (r as f64 + 0.5) * row_h;
        pen.text(s, "CHU", at(bx0 + 2.0 * k, y), 2.5, label, 0.0, HAlign::Left, VAlign::Middle)?;
    }
    for sp in &supports {
        let x = sp["x"].as_f64().unwrap_or(0.0);
        let cells = [
            sp["name"].as_str().unwrap_or("").to_string(),
            sp["chainage"].as_f64().map(format_chainage).unwrap_or_default(),
            fmt2(sp["ground"].as_f64().unwrap_or(0.0)).replace('.', ","),
            fmt2(sp["footingBottom"].as_f64().unwrap_or(0.0)).replace('.', ","),
            fmt2(sp["pileTip"].as_f64().unwrap_or(0.0)).replace('.', ","),
        ];
        for (r, c) in cells.iter().enumerate() {
            let y = ytop - (r as f64 + 0.5) * row_h;
            pen.text(s, "CHU", at(x, y), 2.5, c, 0.0, HAlign::Center, VAlign::Middle)?;
        }
    }
    let title = str_param(p, "title").unwrap_or("BỐ TRÍ CHUNG CẦU - MẶT CHÍNH");
    pen.text(s, "CHU", at(total / 2.0, ybot - 14.0 * k), 5.0, title, 0.0, HAlign::Center, VAlign::Baseline)?;
    let scheme = spans.iter().map(|x| fmt2(*x).trim_end_matches('0').trim_end_matches('.').replace('.', ",")).collect::<Vec<_>>().join(" + ");
    pen.text(
        s,
        "CHU",
        at(total / 2.0, ybot - 20.0 * k),
        3.0,
        &format!("Sơ đồ nhịp: {scheme} m - TỶ LỆ 1:{scale:.0}"),
        0.0,
        HAlign::Center,
        VAlign::Baseline,
    )?;

    let entities = pen.finish(s)?;
    let msg = format!("Đã vẽ bố trí chung cầu {} nhịp, chiều dài toàn cầu {} m.", spans.len(), fmt2(length).replace('.', ","));
    Ok(json!({ "length": length, "supports": supports, "entities": entities, "message": msg }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_doc::EntityKind;

    fn texts(s: &Session) -> Vec<String> {
        s.doc()
            .unwrap()
            .model
            .iter()
            .filter_map(|e| match &e.kind {
                EntityKind::Text(t) => Some(t.value.clone()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn three_spans_on_sloping_ground() {
        let mut s = Session::new();
        let undo0 = s.state().map(|st| st.undo.len()).unwrap_or(0);
        let r = s
            .execute(
                "vncau",
                &json!({ "spans": [24, 33, 24], "deckLevel": 12.5, "ground": [[0, 8], [40, 2], [81, 7]], "startChainage": "Km1+200", "water": { "mncn": 6.2 }, "origin": [0, 0] }),
            )
            .unwrap();
        assert_eq!(s.state().map(|st| st.undo.len()).unwrap_or(0), undo0 + 1);
        assert!((r["length"].as_f64().unwrap() - (81.0 + 1.8)).abs() < 1e-9);
        let sup = r["supports"].as_array().unwrap();
        assert_eq!(sup.len(), 4);
        assert_eq!(sup[0]["name"], json!("M0"));
        assert_eq!(sup[1]["name"], json!("T1"));
        assert_eq!(sup[3]["name"], json!("M3"));
        assert!((sup[2]["chainage"].as_f64().unwrap() - 1257.0).abs() < 1e-9);
        // Footing 1 m into the ground, 2 m deep, 30 m piles.
        let g = sup[1]["ground"].as_f64().unwrap();
        assert!((sup[1]["pileTip"].as_f64().unwrap() - (g - 1.0 - 2.0 - 30.0)).abs() < 1e-9);
        let t = texts(&s);
        assert!(t.iter().any(|x| x == "MNCN = 6,20"));
        assert!(t.iter().any(|x| x == "Km1+257.00" || x.starts_with("Km1+257")), "{t:?}");
        assert!(t.iter().any(|x| x.contains("24 + 33 + 24")), "{t:?}");
        // Three span dimensions and the overall one.
        let dims = s.doc().unwrap().model.iter().filter(|e| matches!(e.kind, EntityKind::Dimension(_))).count();
        assert_eq!(dims, 4);
    }

    #[test]
    fn piers_that_do_not_fit_are_refused() {
        let mut s = Session::new();
        let before = s.doc().unwrap().model.iter().count();
        let e = s.execute("vncau", &json!({ "deckLevel": 5.0, "ground": 4.0 })).unwrap_err().to_string();
        assert!(e.contains("T1"), "{e}");
        assert_eq!(s.doc().unwrap().model.iter().count(), before);
        assert!(s.execute("vncau", &json!({ "spans": [2] })).is_err());
    }
}
