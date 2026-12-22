//! VNCCad parametric drawing generators (shared pen, road typical cross section).
//!
//! - MCNDH: a typical road cross section (mặt cắt ngang điển hình) from the carriageway,
//!   shoulder and verge widths, crossfalls, embankment height or cutting depth, side slopes,
//!   the side ditch and the pavement layers. Widths are dimensioned with the `VN_1-<scale>_m`
//!   dimension style, pavement layers are hatched, slopes and crossfalls are labelled, and the
//!   area of the embankment or cutting per metre run is returned.
//!
//! The bridge general layout lives in `sinh_cau`, the rebar drawings and schedules in
//! `sinh_thep`. All of them draw through [`Pen`], which keeps the result one undo step, puts
//! every object on a TCVN layer from VNLAYERS and writes text in the `VN` style.

use cadcraft_doc::{Common, EntityKind, HAlign, Handle, Line, LwPolyline, Space, Text, VAlign};
use cadcraft_geom::{PolyVertex, Vec2, Vec3};
use serde_json::{Value, json};

use super::road::{BRIDGE_LAYERS, LayerDef, ROAD_LAYERS, add_layers, fmt2, origin};
use super::vnmau::{quietly, units_per_mm};
use super::*;
use crate::{Result, Session};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("mcndh", "Typical Road Cross Section", run_mcndh)
            .menu(&["Draw", "Road", "Typical Cross Section"])
            .alias(&["matcatngang", "typicalsection"])
            .params(
                "{carriageway?: 7.0 m (mặt đường xe chạy), shoulder?: 0.5 m (lề gia cố, each side), verge?: 0.5 m (lề đất, each side), crossfall?: 2 % (mặt đường và lề gia cố), vergeSlope?: 4 %, height?: 1.5 m (crown above natural ground; negative = cutting), fillSlope?: 1.5 (1:m), cutSlope?: 1.0 (1:m), ditch?: {depth: 0.4, bottom: 0.4} (cutting only), layers?: [[name, thickness m]…] (top down, default BTN C12.5 0.05 / BTN C19 0.07 / CPĐD loại I 0.15 / CPĐD loại II 0.18), scale?: 100, origin?: [x,y] (centre line at natural ground), title?} → {width, area, kind: fill|cut, layers, entities}. Drawing unit: metre.",
            ),
    ]
}

// --- pen -----------------------------------------------------------------------------------------

/// Draws into the active space, one undo step with the command that uses it.
///
/// `k` is drawing units per paper millimetre. Text heights and offsets are given in paper mm.
pub(crate) struct Pen {
    pub k: f64,
    space: Space,
    pub count: usize,
    prev_dimstyle: String,
    cmd: &'static str,
}

impl Pen {
    /// Set up layers, the `VN` text style and the dimension style for this scale and unit.
    pub fn begin(s: &mut Session, cmd: &'static str, scale: f64, unit: &str, sets: &[&[LayerDef]]) -> Result<Pen> {
        let prev_dimstyle = s.doc()?.header.str("DIMSTYLE", "Standard");
        quietly(s, "vnstyles", &json!({ "scales": [scale], "unit": unit, "current": scale }))?;
        let d = s.doc_mut()?;
        for set in sets {
            add_layers(d, set);
        }
        Ok(Pen { k: units_per_mm(scale, unit), space: s.space(), count: 0, prev_dimstyle, cmd })
    }

    /// Put the user's current dimension style back.
    pub fn finish(self, s: &mut Session) -> Result<usize> {
        s.doc_mut()?.header.set_str("DIMSTYLE", &self.prev_dimstyle);
        Ok(self.count)
    }

    pub fn add(&mut self, s: &mut Session, layer: &str, kind: EntityKind) -> Result<Handle> {
        let d = s.doc_mut()?;
        let h = d.add(&self.space, Common { layer: layer.into(), ..Common::default() }, kind).map_err(|e| bad(self.cmd, e.to_string()))?;
        self.count += 1;
        Ok(h)
    }

    pub fn line(&mut self, s: &mut Session, layer: &str, a: Vec2, b: Vec2) -> Result<Handle> {
        self.add(s, layer, EntityKind::Line(Line { a: Vec3::new(a.x, a.y, 0.0), b: Vec3::new(b.x, b.y, 0.0) }))
    }

    pub fn pline(&mut self, s: &mut Session, layer: &str, pts: &[Vec2], closed: bool) -> Result<Option<Handle>> {
        if pts.len() < 2 {
            return Ok(None);
        }
        let kind = EntityKind::LwPolyline(LwPolyline {
            vertices: pts.iter().map(|p| PolyVertex::new(*p)).collect(),
            closed,
            const_width: 0.0,
            elevation: 0.0,
            plinegen: false,
        });
        self.add(s, layer, kind).map(Some)
    }

    pub fn rect(&mut self, s: &mut Session, layer: &str, a: Vec2, b: Vec2) -> Result<Option<Handle>> {
        self.pline(s, layer, &[a, Vec2::new(b.x, a.y), b, Vec2::new(a.x, b.y)], true)
    }

    /// A filled dot (a bar in section), drawn like DONUT: a closed wide polyline.
    pub fn dot(&mut self, s: &mut Session, layer: &str, c: Vec2, dia: f64) -> Result<Handle> {
        let r = dia / 4.0;
        let mut a = PolyVertex::new(Vec2::new(c.x - r, c.y));
        a.bulge = 1.0;
        let mut b = PolyVertex::new(Vec2::new(c.x + r, c.y));
        b.bulge = 1.0;
        let kind = EntityKind::LwPolyline(LwPolyline { vertices: vec![a, b], closed: true, const_width: dia / 2.0, elevation: 0.0, plinegen: false });
        self.add(s, layer, kind)
    }

    /// Single-line text in the `VN` style; `h` in paper mm.
    #[allow(clippy::too_many_arguments)]
    pub fn text(&mut self, s: &mut Session, layer: &str, at: Vec2, h: f64, value: &str, rot_deg: f64, ha: HAlign, va: VAlign) -> Result<Handle> {
        let p = Vec3::new(at.x, at.y, 0.0);
        let aligned = !(ha == HAlign::Left && va == VAlign::Baseline);
        self.add(
            s,
            layer,
            EntityKind::Text(Text {
                insert: p,
                align_pt: aligned.then_some(p),
                height: h * self.k,
                value: value.to_string(),
                rotation: rot_deg.to_radians(),
                width_factor: 1.0,
                oblique: 0.0,
                style: "VN".into(),
                halign: ha,
                valign: va,
            }),
        )
    }

    fn set_layer(&self, s: &mut Session, h: Handle, layer: &str) -> Result<()> {
        let d = s.doc_mut()?;
        d.modify_entity(h, |e| e.common.layer = layer.to_string()).map_err(|e| bad(self.cmd, e.to_string()))
    }

    fn handle_of(&self, r: &Value) -> Result<Handle> {
        r.get("handle").and_then(Value::as_str).and_then(Handle::parse_hex).ok_or_else(|| bad(self.cmd, "no handle returned"))
    }

    /// Hatch a closed boundary; `spacing` is the pattern spacing on paper in mm.
    pub fn hatch(&mut self, s: &mut Session, boundary: Handle, pattern: &str, spacing: f64, angle: f64) -> Result<Handle> {
        let base = match pattern {
            "AR-SAND" => 0.1,
            "AR-CONC" => 0.3,
            "DOTS" => 0.0625,
            "EARTH" => 0.25,
            "SOLID" => 1.0,
            _ => 0.125,
        };
        let scale = spacing * self.k / base;
        let r = quietly(s, "hatch", &json!({ "handles": [boundary.hex()], "pattern": pattern, "scale": scale, "angle": angle }))?;
        let h = self.handle_of(&r)?;
        self.set_layer(s, h, "VAT_LIEU")?;
        self.count += 1;
        Ok(h)
    }

    /// A linear dimension in the current VN dimension style, on layer KICH_THUOC.
    pub fn dim(&mut self, s: &mut Session, p1: Vec2, p2: Vec2, at: Vec2, rot_deg: f64, text: &str) -> Result<Handle> {
        let r = quietly(s, "dimlinear", &json!({ "p1": [p1.x, p1.y], "p2": [p2.x, p2.y], "at": [at.x, at.y], "rotation": rot_deg, "text": text }))?;
        let h = self.handle_of(&r)?;
        self.set_layer(s, h, "KICH_THUOC")?;
        self.count += 1;
        Ok(h)
    }

    /// A chain of horizontal dimensions through `xs` (zero-length pieces are skipped).
    pub fn dim_chain(&mut self, s: &mut Session, xs: &[f64], y_of: impl Fn(f64) -> f64, line_y: f64) -> Result<()> {
        let last = xs.len().saturating_sub(2);
        let k = self.k;
        for (i, w) in xs.windows(2).enumerate() {
            if let [a, b] = w
                && (b - a).abs() > 1e-9
            {
                let h = self.dim(s, Vec2::new(*a, y_of(*a)), Vec2::new(*b, y_of(*b)), Vec2::new((a + b) / 2.0, line_y), 0.0, "")?;
                // A piece too narrow for its figure: the end pieces put it outside the chain.
                let narrow = (b - a).abs() < 9.0 * self.k;
                let x = if narrow && i == 0 {
                    Some(a.min(*b) - 4.5 * self.k)
                } else if narrow && i == last {
                    Some(a.max(*b) + 13.0 * self.k) // clear of the neighbour's figure, which the renderer puts outside to the right
                } else {
                    None
                };
                if let Some(x) = x {
                    let d = s.doc_mut()?;
                    d.modify_entity(h, |e| {
                        if let EntityKind::Dimension(dm) = &mut e.kind {
                            // Text above the dimension line (DIMTAD 1, DIMGAP 1, 2.5 mm text).
                            dm.text_mid.x = x;
                            dm.text_mid.y = line_y + 2.25 * k;
                            dm.user_text_pos = true;
                        }
                    })
                    .map_err(|e| bad(self.cmd, e.to_string()))?;
                }
            }
        }
        Ok(())
    }

    /// A level mark: a small triangle pointing down at `at`, with the level written beside it.
    pub fn level(&mut self, s: &mut Session, at: Vec2, label: &str, left: bool) -> Result<()> {
        let k = self.k;
        let t = 2.0 * k;
        self.pline(s, "KICH_THUOC", &[at, Vec2::new(at.x - t * 0.6, at.y + t), Vec2::new(at.x + t * 0.6, at.y + t)], true)?;
        let (x2, ha) = if left { (at.x - 10.0 * k, HAlign::Left) } else { (at.x + 10.0 * k, HAlign::Right) };
        self.line(s, "KICH_THUOC", Vec2::new(at.x, at.y + t), Vec2::new(x2, at.y + t))?;
        self.text(s, "CHU", Vec2::new(x2, at.y + t + 0.8 * k), 2.5, label, 0.0, ha, VAlign::Bottom)?;
        Ok(())
    }
}

/// Run a generator so that it adds everything or, on an error, nothing.
pub(crate) fn all_or_nothing(s: &mut Session, f: impl FnOnce(&mut Session) -> Result<Value>) -> Result<Value> {
    let before = s.state().ok().map(|st| st.doc.clone());
    let r = f(s);
    if r.is_err()
        && let Some(d) = before
        && let Ok(st) = s.state_mut()
    {
        st.doc = d;
    }
    r
}

// --- parameters ----------------------------------------------------------------------------------

/// A number parameter within `[lo, hi]` (default `dflt`).
pub(crate) fn num_in(cmd: &str, p: &Value, key: &str, dflt: f64, lo: f64, hi: f64) -> Result<f64> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(dflt),
        Some(v) => {
            let x = v.as_f64().or_else(|| v.as_str().and_then(|t| t.trim().replace(',', ".").parse().ok()));
            match x {
                Some(x) if x.is_finite() && (lo..=hi).contains(&x) => Ok(x),
                _ => Err(bad(cmd, format!("`{key}` phải là số trong khoảng {lo} – {hi}"))),
            }
        }
    }
}

pub(crate) fn scale_of(cmd: &str, p: &Value, dflt: f64) -> Result<f64> {
    num_in(cmd, p, "scale", dflt, 1.0, 100_000.0)
}

/// Shoelace area of a closed polygon (absolute).
pub(crate) fn area(pts: &[Vec2]) -> f64 {
    let n = pts.len();
    let mut a = 0.0;
    for i in 0..n {
        let (p, q) = (pts[i], pts[(i + 1) % n]);
        a += p.x * q.y - q.x * p.y;
    }
    (a / 2.0).abs()
}

// --- typical cross section -----------------------------------------------------------------------

const MCNDH: &str = "mcndh";

pub(crate) fn pavement_layers(p: &Value) -> Result<Vec<(String, f64)>> {
    let Some(v) = p.get("layers") else {
        return Ok(vec![
            ("Bê tông nhựa chặt C12,5".into(), 0.05),
            ("Bê tông nhựa chặt C19".into(), 0.07),
            ("Cấp phối đá dăm loại I".into(), 0.15),
            ("Cấp phối đá dăm loại II".into(), 0.18),
        ]);
    };
    let arr = v.as_array().ok_or_else(|| bad(MCNDH, "`layers` là danh sách [[tên, chiều dày m]…]"))?;
    let mut out = Vec::new();
    for item in arr {
        let (name, t) = match item {
            Value::Array(a) => (a.first().and_then(Value::as_str).unwrap_or("").to_string(), a.get(1).and_then(Value::as_f64)),
            Value::Object(o) => (o.get("name").and_then(Value::as_str).unwrap_or("").to_string(), o.get("thickness").and_then(Value::as_f64)),
            _ => (String::new(), None),
        };
        match t {
            Some(t) if t.is_finite() && t > 0.0 && t <= 2.0 => out.push((name, t)),
            _ => return Err(bad(MCNDH, "mỗi lớp áo đường cần chiều dày (m) từ 0 đến 2")),
        }
    }
    if out.len() > 12 {
        return Err(bad(MCNDH, "tối đa 12 lớp áo đường"));
    }
    Ok(out)
}

/// Right half of the design line from the crown outwards, ending on natural ground (y = 0).
/// Returns the points and whether the section is in fill.
fn right_half(c: &Xs) -> (Vec<Vec2>, bool) {
    let (b1, b2, b3) = c.edges();
    let y1 = c.h - b1 * c.i;
    let y2 = c.h - b2 * c.i;
    let y3 = y2 - c.verge * c.iv;
    let mut v = vec![Vec2::new(0.0, c.h), Vec2::new(b1, y1), Vec2::new(b2, y2), Vec2::new(b3, y3)];
    if y3 >= 0.0 {
        v.push(Vec2::new(b3 + y3 * c.m_fill, 0.0));
        (v, true)
    } else {
        let bottom = y3 - c.ditch_depth;
        let xa = b3 + c.ditch_depth; // inner ditch slope 1:1
        let xb = xa + c.ditch_bottom;
        v.push(Vec2::new(xa, bottom));
        v.push(Vec2::new(xb, bottom));
        v.push(Vec2::new(xb + (-bottom) * c.m_cut, 0.0));
        (v, false)
    }
}

pub(crate) struct Xs {
    pub(crate) carriageway: f64,
    pub(crate) shoulder: f64,
    pub(crate) verge: f64,
    pub(crate) i: f64,
    pub(crate) iv: f64,
    h: f64,
    pub(crate) m_fill: f64,
    pub(crate) m_cut: f64,
    pub(crate) ditch_depth: f64,
    pub(crate) ditch_bottom: f64,
}

impl Xs {
    pub(crate) fn edges(&self) -> (f64, f64, f64) {
        let b1 = self.carriageway / 2.0;
        let b2 = b1 + self.shoulder;
        (b1, b2, b2 + self.verge)
    }
    pub(crate) fn from(p: &Value) -> Result<Xs> {
        let ditch = p.get("ditch").cloned().unwrap_or(Value::Null);
        Ok(Xs {
            carriageway: num_in(MCNDH, p, "carriageway", 7.0, 1.0, 60.0)?,
            shoulder: num_in(MCNDH, p, "shoulder", 0.5, 0.0, 10.0)?,
            verge: num_in(MCNDH, p, "verge", 0.5, 0.0, 10.0)?,
            i: num_in(MCNDH, p, "crossfall", 2.0, 0.0, 10.0)? / 100.0,
            iv: num_in(MCNDH, p, "vergeSlope", 4.0, 0.0, 20.0)? / 100.0,
            h: num_in(MCNDH, p, "height", 1.5, -30.0, 30.0)?,
            m_fill: num_in(MCNDH, p, "fillSlope", 1.5, 0.1, 10.0)?,
            m_cut: num_in(MCNDH, p, "cutSlope", 1.0, 0.1, 10.0)?,
            ditch_depth: num_in(MCNDH, &ditch, "depth", 0.4, 0.1, 3.0)?,
            ditch_bottom: num_in(MCNDH, &ditch, "bottom", 0.4, 0.0, 5.0)?,
        })
    }
}

fn mirror(v: &[Vec2]) -> Vec<Vec2> {
    v.iter().rev().map(|q| Vec2::new(-q.x, q.y)).collect()
}

fn slope_label(m: f64) -> String {
    let t = if (m - m.round()).abs() < 1e-9 { format!("{m:.0}") } else { format!("{m}") };
    format!("1:{}", t.replace('.', ","))
}

fn pct(x: f64) -> String {
    let v = x * 100.0;
    let t = if (v - v.round()).abs() < 1e-9 { format!("{v:.0}") } else { format!("{v:.1}") };
    format!("i = {}%", t.replace('.', ","))
}

fn run_mcndh(s: &mut Session, p: &Value) -> Result<Value> {
    all_or_nothing(s, |s| mcndh(s, p))
}

fn mcndh(s: &mut Session, p: &Value) -> Result<Value> {
    let c = Xs::from(p)?;
    let layers = pavement_layers(p)?;
    let scale = scale_of(MCNDH, p, 100.0)?;
    let o = origin(p, s);
    let at = |q: Vec2| Vec2::new(o.x + q.x, o.y + q.y);
    let (b1, b2, b3) = c.edges();
    let (half, fill) = right_half(&c);
    let left = mirror(&half);
    let outline: Vec<Vec2> = left.iter().chain(half.iter().skip(1)).copied().collect();
    let total_t: f64 = layers.iter().map(|l| l.1).sum();
    if fill && total_t >= c.h + 30.0 {
        return Err(bad(MCNDH, "kết cấu áo đường quá dày"));
    }

    let mut pen = Pen::begin(s, MCNDH, scale, "m", &[&ROAD_LAYERS, &BRIDGE_LAYERS])?;
    let k = pen.k;
    let xe = outline.last().map_or(b3, |q| q.x);
    let ylow = outline.iter().map(|q| q.y).fold(0.0, f64::min);

    // Natural ground and the design line: surface and verge/slope sides.
    pen.line(s, "DIA_HINH", at(Vec2::new(-xe - 15.0 * k, 0.0)), at(Vec2::new(xe + 15.0 * k, 0.0)))?;
    let sides: [Vec<Vec2>; 2] =
        [left.iter().take_while(|q| q.x <= -b2 + 1e-9).map(|q| at(*q)).collect(), half.iter().filter(|q| q.x >= b2 - 1e-9).map(|q| at(*q)).collect()];
    for sd in &sides {
        pen.pline(s, "TALUY", sd, false)?;
    }

    // Pavement layers, top down, over the carriageway and paved shoulders.
    let surf = |x: f64| c.h - x.abs().min(b2) * c.i;
    let patterns = ["AR-SAND", "DOTS", "AR-CONC", "ANSI31", "ANSI37", "EARTH"];
    let mut depth = 0.0;
    let mut out_layers = Vec::new();
    for (j, (name, t)) in layers.iter().enumerate() {
        let top = depth;
        depth += t;
        let poly: Vec<Vec2> = [
            Vec2::new(-b2, surf(-b2) - top),
            Vec2::new(0.0, surf(0.0) - top),
            Vec2::new(b2, surf(b2) - top),
            Vec2::new(b2, surf(b2) - depth),
            Vec2::new(0.0, surf(0.0) - depth),
            Vec2::new(-b2, surf(-b2) - depth),
        ]
        .iter()
        .map(|q| at(*q))
        .collect();
        if let Some(h) = pen.pline(s, "MEP_DUONG", &poly, true)? {
            let pat = patterns.get(j % patterns.len()).copied().unwrap_or("ANSI31");
            pen.hatch(s, h, pat, 1.2, 0.0)?;
        }
        out_layers.push(json!({ "name": name, "thickness": t, "area": t * 2.0 * b2 }));
    }
    // Subgrade under the pavement, out to the side slope (fill) or the ditch (cut), when they meet.
    if total_t > 0.0 {
        let ys = surf(b2) - total_t;
        let y3 = half.get(3).map_or(0.0, |q| q.y);
        let m = if fill { c.m_fill } else { 1.0 };
        let den = 1.0 / m - c.i;
        if den > 1e-9 {
            let x = (y3 - ys + b3 / m - c.i * b2) / den;
            if x > b2 && x < b3 + 20.0 {
                let y = ys - c.i * (x - b2);
                pen.line(s, "LE_DUONG", at(Vec2::new(b2, ys)), at(Vec2::new(x, y)))?;
                pen.line(s, "LE_DUONG", at(Vec2::new(-b2, ys)), at(Vec2::new(-x, y)))?;
            }
        }
    }

    // Centre line.
    let top = c.h.max(0.0) + 34.0 * k;
    pen.line(s, "TIM_TUYEN", at(Vec2::new(0.0, ylow - 8.0 * k)), at(Vec2::new(0.0, top)))?;
    pen.text(s, "CHU", at(Vec2::new(0.0, top + 1.0 * k)), 2.5, "Tim tuyến", 0.0, HAlign::Center, VAlign::Bottom)?;

    // Widths: a chain over every part, then the overall width.
    let xs: Vec<f64> = [-b3, -b2, -b1, 0.0, b1, b2, b3].to_vec();
    let edge_y = |x: f64| -> f64 {
        let ax = x.abs();
        if ax <= b2 + 1e-9 { c.h - ax * c.i } else { c.h - b2 * c.i - (ax - b2) * c.iv }
    };
    let y_chain = c.h.max(0.0) + 14.0 * k;
    pen.dim_chain(s, &xs.iter().map(|x| x + o.x).collect::<Vec<_>>(), |x| o.y + edge_y(x - o.x), o.y + y_chain)?;
    pen.dim(s, at(Vec2::new(-b3, edge_y(b3))), at(Vec2::new(b3, edge_y(b3))), at(Vec2::new(0.0, y_chain + 8.0 * k)), 0.0, "")?;
    for (x, txt) in [(-(b1 + b2) / 2.0, "Lề gia cố"), ((b1 + b2) / 2.0, "Lề gia cố"), (-(b2 + b3) / 2.0, "Lề đất"), ((b2 + b3) / 2.0, "Lề đất")]
    {
        let w = if txt == "Lề đất" { c.verge } else { c.shoulder };
        if w / k >= 9.0 {
            pen.text(s, "CHU", at(Vec2::new(x, y_chain - 5.5 * k)), 2.0, txt, 0.0, HAlign::Center, VAlign::Bottom)?;
        }
    }
    pen.text(s, "CHU", at(Vec2::new(-b1 / 2.0, y_chain - 5.5 * k)), 2.5, "Mặt đường", 0.0, HAlign::Center, VAlign::Bottom)?;
    pen.text(s, "CHU", at(Vec2::new(b1 / 2.0, y_chain - 5.5 * k)), 2.5, "Mặt đường", 0.0, HAlign::Center, VAlign::Bottom)?;

    // Crossfalls along the surface, slopes along the sides.
    let ang_pav = c.i.atan().to_degrees();
    for sg in [-1.0, 1.0] {
        let x = sg * b1 * 0.65;
        pen.text(s, "CHU", at(Vec2::new(x, edge_y(x) + 2.0 * k)), 2.5, &pct(c.i), -sg * ang_pav, HAlign::Center, VAlign::Bottom)?;
        if c.verge / k >= 12.0 {
            let x = sg * (b2 + b3) / 2.0;
            pen.text(
                s,
                "CHU",
                at(Vec2::new(x, edge_y(x) + 1.5 * k)),
                2.0,
                &pct(c.iv),
                -sg * c.iv.atan().to_degrees(),
                HAlign::Center,
                VAlign::Bottom,
            )?;
        }
    }
    // The slope label sits on the last segment of each side (fill slope or back slope of the cut).
    let n = half.len();
    if let (Some(a), Some(b)) = (half.get(n.saturating_sub(2)), half.last()) {
        let m = if fill { c.m_fill } else { c.m_cut };
        let ang = (b.y - a.y).atan2(b.x - a.x).to_degrees();
        let mid = (*a + *b) * 0.5;
        let nrm = Vec2::new(-(b.y - a.y), b.x - a.x).normalized() * (1.5 * k);
        pen.text(s, "CHU", at(mid + nrm), 2.5, &slope_label(m), ang, HAlign::Center, VAlign::Bottom)?;
        let ml = Vec2::new(-mid.x, mid.y);
        let nl = Vec2::new(-nrm.x, nrm.y);
        pen.text(s, "CHU", at(ml + nl), 2.5, &slope_label(m), -ang, HAlign::Center, VAlign::Bottom)?;
    }
    if !fill && let Some(q) = half.get(4) {
        let x = q.x + c.ditch_bottom / 2.0;
        pen.text(s, "CHU", at(Vec2::new(x, q.y - 4.0 * k)), 2.0, "Rãnh dọc", 0.0, HAlign::Center, VAlign::Top)?;
        pen.text(s, "CHU", at(Vec2::new(-x, q.y - 4.0 * k)), 2.0, "Rãnh dọc", 0.0, HAlign::Center, VAlign::Top)?;
    }
    pen.level(s, at(Vec2::new(0.0, c.h)), &format!("{:+.2}", c.h).replace('.', ","), true)?;

    // Pavement structure list and title, under the section.
    let mut y = ylow - 18.0 * k;
    pen.text(s, "CHU", at(Vec2::new(-b3, y)), 3.0, "KẾT CẤU ÁO ĐƯỜNG (từ trên xuống):", 0.0, HAlign::Left, VAlign::Baseline)?;
    for (name, t) in &layers {
        y -= 5.0 * k;
        let cm = t * 100.0;
        let cm = if (cm - cm.round()).abs() < 1e-6 { format!("{cm:.0}") } else { format!("{cm:.1}").replace('.', ",") };
        pen.text(s, "CHU", at(Vec2::new(-b3 + 3.0 * k, y)), 2.5, &format!("- {name} dày {cm} cm"), 0.0, HAlign::Left, VAlign::Baseline)?;
    }
    y -= 14.0 * k;
    let title = str_param(p, "title").unwrap_or("MẶT CẮT NGANG ĐIỂN HÌNH");
    pen.text(s, "CHU", at(Vec2::new(0.0, y)), 5.0, title, 0.0, HAlign::Center, VAlign::Baseline)?;
    pen.text(s, "CHU", at(Vec2::new(0.0, y - 6.0 * k)), 3.0, &format!("TỶ LỆ 1:{scale:.0}"), 0.0, HAlign::Center, VAlign::Baseline)?;

    let n = pen.finish(s)?;
    let body = area(&outline);
    let width = 2.0 * b3;
    let kind = if fill { "fill" } else { "cut" };
    let msg = format!(
        "Đã vẽ mặt cắt ngang điển hình: B nền = {} m, {} {} m²/m dài.",
        fmt2(width).replace('.', ","),
        if fill { "diện tích đắp" } else { "diện tích đào" },
        fmt2(body).replace('.', ",")
    );
    Ok(json!({ "width": width, "area": body, "kind": kind, "layers": out_layers, "entities": n, "message": msg }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Session;
    use serde_json::json;

    fn count_on(s: &Session, layer: &str) -> usize {
        s.doc().map(|d| d.model.iter().filter(|e| e.common.layer == layer).count()).unwrap_or(0)
    }

    #[test]
    fn typical_section_in_fill_is_one_undo_step() {
        let mut s = Session::new();
        let undo0 = s.state().map(|st| st.undo.len()).unwrap_or(0);
        let r = s.execute("mcndh", &json!({ "origin": [0, 0] })).unwrap();
        assert_eq!(r["kind"], json!("fill"));
        // 7 + 2×0.5 + 2×0.5 = 9 m formation width.
        assert!((r["width"].as_f64().unwrap() - 9.0).abs() < 1e-9);
        // Embankment area is positive and a sensible size for 1.5 m high, 9 m wide, 1:1.5.
        let a = r["area"].as_f64().unwrap();
        assert!(a > 12.0 && a < 20.0, "area {a}");
        assert_eq!(s.state().map(|st| st.undo.len()).unwrap_or(0), undo0 + 1);
        assert_eq!(count_on(&s, "MEP_DUONG"), 4);
        assert!(count_on(&s, "VAT_LIEU") == 4);
        assert!(count_on(&s, "KICH_THUOC") >= 7);
        // The user's current dimension style is left as it was.
        assert_eq!(s.doc().unwrap().header.str("DIMSTYLE", "Standard"), "Standard");
        // Dimensions use the metre style for 1:100.
        let dims: Vec<String> = s
            .doc()
            .unwrap()
            .model
            .iter()
            .filter_map(|e| match &e.kind {
                EntityKind::Dimension(d) => Some(d.style.clone()),
                _ => None,
            })
            .collect();
        assert!(!dims.is_empty() && dims.iter().all(|d| d == "VN_1-100_m"), "{dims:?}");
        s.execute("undo", &json!({})).unwrap();
        assert_eq!(s.doc().unwrap().model.iter().count(), 0);
    }

    #[test]
    fn cutting_gets_ditches_and_rejects_bad_input() {
        let mut s = Session::new();
        let r = s.execute("mcndh", &json!({ "height": -2.0, "carriageway": 10.5, "origin": [100, 0] })).unwrap();
        assert_eq!(r["kind"], json!("cut"));
        assert!(r["area"].as_f64().unwrap() > 10.0);
        let texts: Vec<String> = s
            .doc()
            .unwrap()
            .model
            .iter()
            .filter_map(|e| match &e.kind {
                EntityKind::Text(t) => Some(t.value.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(texts.iter().filter(|t| *t == "Rãnh dọc").count(), 2);
        assert!(texts.iter().any(|t| t == "i = 2%"));
        assert!(texts.iter().any(|t| t == "1:1"));
        assert!(s.execute("mcndh", &json!({ "carriageway": -1 })).is_err());
        assert!(s.execute("mcndh", &json!({ "layers": [["BTN", 0]] })).is_err());
    }

    #[test]
    fn layer_areas_follow_the_widths() {
        let mut s = Session::new();
        let r = s.execute("mcndh", &json!({ "carriageway": 6.0, "shoulder": 1.0, "layers": [["BTN", 0.1]] })).unwrap();
        let a = r["layers"][0]["area"].as_f64().unwrap();
        assert!((a - 0.8).abs() < 1e-9);
    }
}
