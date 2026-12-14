//! Rebar drawings and the rebar schedule (bảng thống kê cốt thép).
//!
//! - BANGTHEP: a rebar schedule as a TABLE from a list of bars (mark, diameter, length of one
//!   bar, number of bars, shape): total length and mass per mark, subtotals for Ø ≤ 10 and
//!   Ø > 10, and the grand total. Mass per metre = 7850 kg/m³ × π d² / 4.
//! - THEPDAM: a rectangular beam: elevation with the bottom and top bars and the stirrups
//!   (closer near the supports), section 1-1, bar marks, dimensions and its schedule.
//! - THEPBE: a rectangular pile cap or footing: plan with the bottom mesh and the piles,
//!   section 1-1 with bottom and top bars, bar marks, dimensions and its schedule.
//!
//! Drawing unit: millimetre. Bar lengths are cut lengths along the bar centre line with the
//! hooks and legs drawn; bend allowances are not deducted.

use cadcraft_doc::{Common, EntityKind, HAlign, Table, TableCell, VAlign};
use cadcraft_geom::{Vec2, Vec3};
use serde_json::{Value, json};

use super::road::{BRIDGE_LAYERS, ROAD_LAYERS};
use super::sinh::{Pen, all_or_nothing, num_in, scale_of};
use super::*;
use crate::{Result, Session};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("bangthep", "Rebar Schedule", run_bangthep)
            .menu(&["Draw", "Rebar", "Rebar Schedule"])
            .alias(&["thongkethep", "rebarschedule"])
            .params("{bars: [{mark, dia (mm), length (mm, one bar), count, shape?}…] | data: text (Số hiệu; Ø; Chiều dài; Số thanh; Hình dạng), insert?: [x,y], scale?: 25 (drawing mm per paper mm), title?} → {handle, bars: [{mark, dia, length, count, totalLength m, mass kg}], massSmall (Ø≤10), massLarge, mass}"),
        CommandSpec::new("thepdam", "Beam Reinforcement", run_thepdam)
            .menu(&["Draw", "Rebar", "Beam Reinforcement"])
            .alias(&["ctdam", "beamrebar"])
            .params("{b?: 300, h?: 600, length?: 6000 (mm), cover?: 30, bottom?: {n: 3, dia: 20}, top?: {n: 2, dia: 16}, stirrup?: {dia: 8, spacing: 200, endSpacing: 100, endZone: length/4}, scale?: 25, origin?: [x,y] (lower-left of the beam), name?: \"DẦM D1\", schedule?: true} → {bars, mass, entities}"),
        CommandSpec::new("thepbe", "Pile Cap / Footing Reinforcement", run_thepbe)
            .menu(&["Draw", "Rebar", "Pile Cap Reinforcement"])
            .alias(&["ctbe", "pilecaprebar"])
            .params("{a?: 5000 (along x), b?: 5000 (along y), h?: 2000 (mm), cover?: 100, bottom?: {dia: 25, spacing: 150}, top?: {dia: 16, spacing: 200}, piles?: {diameter: 1000, rows: 2, cols: 2, edge: 750, embed: 100} | null, scale?: 50, origin?: [x,y] (lower-left of the plan), name?: \"BỆ TRỤ\", schedule?: true} → {bars, mass, entities}"),
    ]
}

// --- bars and schedule ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub(crate) struct Bar {
    mark: String,
    dia: f64,
    length: f64,
    count: u32,
    shape: String,
}

/// Mass of one metre of bar of diameter `d` mm, kg.
pub(crate) fn kg_per_m(d: f64) -> f64 {
    7850.0 * std::f64::consts::PI * d * d / 4.0 / 1.0e6
}

impl Bar {
    fn total_m(&self) -> f64 {
        self.length * f64::from(self.count) / 1000.0
    }
    fn mass(&self) -> f64 {
        self.total_m() * kg_per_m(self.dia)
    }
}

fn dec(x: f64, n: usize) -> String {
    format!("{x:.n$}").replace('.', ",")
}

fn bars_from(p: &Value) -> Result<Vec<Bar>> {
    let rows: Vec<Vec<Value>> = if let Some(a) = p.get("bars").and_then(Value::as_array) {
        a.iter()
            .map(|b| match b {
                Value::Object(o) => ["mark", "dia", "length", "count", "shape"].iter().map(|k| o.get(*k).cloned().unwrap_or(Value::Null)).collect(),
                Value::Array(a) => a.clone(),
                _ => Vec::new(),
            })
            .collect()
    } else if let Some(t) = str_param(p, "data") {
        super::road::parse_rows(t).into_iter().map(|r| r.into_iter().map(Value::String).collect()).collect()
    } else {
        return Err(bad("bangthep", "cần `bars` hoặc `data`"));
    };
    let numv = |v: Option<&Value>| -> Option<f64> {
        match v? {
            Value::Number(n) => n.as_f64(),
            Value::String(t) => super::road::num(t.trim().trim_start_matches(['Ø', 'ø', 'D', 'd', 'Φ', 'φ'])),
            _ => None,
        }
    };
    let mut out = Vec::new();
    for r in rows {
        let mark = match r.first() {
            Some(Value::String(t)) => t.trim().to_string(),
            Some(Value::Number(n)) => n.to_string(),
            _ => continue,
        };
        let (Some(dia), Some(length), Some(count)) = (numv(r.get(1)), numv(r.get(2)), numv(r.get(3))) else {
            continue; // header or blank line
        };
        if !(4.0..=60.0).contains(&dia) || !(10.0..=200_000.0).contains(&length) || !(1.0..=1.0e6).contains(&count) {
            return Err(bad("bangthep", format!("thanh `{mark}`: Ø 4–60 mm, chiều dài 10–200000 mm, số thanh ≥ 1")));
        }
        let shape = r.get(4).and_then(Value::as_str).unwrap_or("").to_string();
        out.push(Bar { mark, dia, length, count: count.round() as u32, shape });
    }
    if out.is_empty() {
        return Err(bad("bangthep", "không có dòng thanh thép nào: Số hiệu, Ø, Chiều dài (mm), Số thanh"));
    }
    Ok(out)
}

/// Add the schedule TABLE at `at` (top-left) and return its handle and the totals.
fn schedule(s: &mut Session, bars: &[Bar], at: Vec2, k: f64, title: &str) -> Result<Value> {
    let cell = |t: String| TableCell { text: t, merged: None };
    let mut cells: Vec<Vec<TableCell>> = vec![vec![cell(title.to_string())]];
    cells.push(
        ["Số hiệu", "Hình dạng", "Ø (mm)", "Dài 1 thanh (mm)", "Số thanh", "Tổng dài (m)", "Khối lượng (kg)"]
            .iter()
            .map(|h| cell((*h).to_string()))
            .collect(),
    );
    let (mut small, mut large) = (0.0, 0.0);
    let mut out = Vec::new();
    for b in bars {
        let m = b.mass();
        if b.dia <= 10.0 {
            small += m
        } else {
            large += m
        }
        cells.push(vec![
            cell(b.mark.clone()),
            cell(b.shape.clone()),
            cell(format!("Ø{}", dec(b.dia, 0))),
            cell(dec(b.length, 0)),
            cell(b.count.to_string()),
            cell(dec(b.total_m(), 2)),
            cell(dec(m, 2)),
        ]);
        out.push(json!({ "mark": b.mark, "dia": b.dia, "length": b.length, "count": b.count, "totalLength": b.total_m(), "mass": m }));
    }
    let row = |label: &str, v: f64| {
        let mut r = vec![cell(label.to_string())];
        r.extend((0..5).map(|_| cell(String::new())));
        r.push(cell(dec(v, 2)));
        r
    };
    cells.push(row("Cộng Ø ≤ 10", small));
    cells.push(row("Cộng Ø > 10", large));
    cells.push(row("Tổng cộng", small + large));
    if let Some(first) = cells.first_mut() {
        first.resize(7, cell(String::new()));
        if let Some(c) = first.first_mut() {
            c.merged = Some((1, 7));
        }
    }
    // Each column fits its longest text (the title row is left out): ≈ 0.93 × height per
    // character plus 2 mm of padding each side.
    let col_widths: Vec<f64> = (0..7)
        .map(|j| {
            let chars = cells.iter().skip(1).filter_map(|r| r.get(j)).map(|c| c.text.chars().count()).max().unwrap_or(0);
            (chars as f64 * 2.5 * 0.93 + 4.0).max(14.0) * k
        })
        .collect();
    let table = Table {
        insert: Vec3::new(at.x, at.y, 0.0),
        col_widths,
        row_heights: vec![8.0 * k; cells.len()],
        cells,
        style: "Standard".into(),
        text_height: 2.5 * k,
        title: true,
        header: true,
    };
    let space = s.space();
    let d = s.doc_mut()?;
    super::road::add_layers(d, &ROAD_LAYERS);
    let h = d
        .add(&space, Common { layer: "BANG_SO_LIEU".into(), ..Common::default() }, EntityKind::Table(table))
        .map_err(|e| bad("bangthep", e.to_string()))?;
    Ok(json!({ "handle": h.hex(), "bars": out, "massSmall": small, "massLarge": large, "mass": small + large }))
}

fn run_bangthep(s: &mut Session, p: &Value) -> Result<Value> {
    all_or_nothing(s, |s| {
        let bars = bars_from(p)?;
        let k = scale_of("bangthep", p, 25.0)?;
        let at = super::road::origin(p, s);
        let title = str_param(p, "title").unwrap_or("BẢNG THỐNG KÊ CỐT THÉP");
        let mut r = schedule(s, &bars, at, k, title)?;
        let msg = format!("Bảng thống kê cốt thép: {} số hiệu, tổng {} kg.", bars.len(), dec(r["mass"].as_f64().unwrap_or(0.0), 2));
        if let Some(o) = r.as_object_mut() {
            o.insert("message".into(), json!(msg));
        }
        Ok(r)
    })
}

// --- shared drawing bits ---------------------------------------------------------------------------

/// A bar mark: a leader from the bar to a numbered circle.
fn mark(pen: &mut Pen, s: &mut Session, on_bar: Vec2, circle_at: Vec2, label: &str) -> Result<()> {
    let r = 3.5 * pen.k;
    let dirv = (on_bar - circle_at).normalized();
    pen.line(s, "CHU", on_bar, circle_at + dirv * r)?;
    pen.add(s, "CHU", helpers::circle(circle_at, r))?;
    pen.text(s, "CHU", circle_at, 3.0, label, 0.0, HAlign::Center, VAlign::Middle)?;
    Ok(())
}

fn bar_spec(cmd: &str, p: &Value, key: &str, dia: f64, extra: (&str, f64, f64, f64)) -> Result<(f64, f64)> {
    let v = p.get(key).cloned().unwrap_or(Value::Null);
    let d = num_in(cmd, &v, "dia", dia, 4.0, 60.0)?;
    let x = num_in(cmd, &v, extra.0, extra.1, extra.2, extra.3)?;
    Ok((d, x))
}

/// Hook (or leg) length of a bar: 10 d, at least 100 mm.
fn hook(d: f64) -> f64 {
    (10.0 * d).max(100.0)
}

/// Evenly spaced positions from `a` to `b` at no more than `step`.
fn spaced(a: f64, b: f64, step: f64) -> Vec<f64> {
    let n = ((b - a) / step).ceil().max(1.0) as usize;
    (0..=n).map(|i| a + (b - a) * i as f64 / n as f64).collect()
}

// --- beam ------------------------------------------------------------------------------------------

const DAM: &str = "thepdam";

fn run_thepdam(s: &mut Session, p: &Value) -> Result<Value> {
    all_or_nothing(s, |s| thepdam(s, p))
}

fn thepdam(s: &mut Session, p: &Value) -> Result<Value> {
    let b = num_in(DAM, p, "b", 300.0, 100.0, 3000.0)?;
    let h = num_in(DAM, p, "h", 600.0, 150.0, 5000.0)?;
    let l = num_in(DAM, p, "length", 6000.0, 500.0, 60000.0)?;
    let c = num_in(DAM, p, "cover", 30.0, 15.0, 100.0)?;
    let (db, nb) = bar_spec(DAM, p, "bottom", 20.0, ("n", 3.0, 2.0, 20.0))?;
    let (dt, nt) = bar_spec(DAM, p, "top", 16.0, ("n", 2.0, 2.0, 20.0))?;
    let sv = p.get("stirrup").cloned().unwrap_or(Value::Null);
    let ds = num_in(DAM, &sv, "dia", 8.0, 6.0, 16.0)?;
    let sp = num_in(DAM, &sv, "spacing", 200.0, 50.0, 500.0)?;
    let sp_end = num_in(DAM, &sv, "endSpacing", 100.0, 50.0, 500.0)?;
    let zone = num_in(DAM, &sv, "endZone", l / 4.0, 0.0, l / 2.0)?;
    let (nb, nt) = (nb.round() as usize, nt.round() as usize);
    let inner = b - 2.0 * c - 2.0 * ds;
    if inner < db * nb as f64 + 25.0 * (nb as f64 - 1.0) || inner < dt * nt as f64 + 25.0 * (nt as f64 - 1.0) {
        return Err(bad(DAM, "bề rộng dầm không đủ để đặt số thanh này (khe hở tối thiểu 25 mm)"));
    }
    let scale = scale_of(DAM, p, 25.0)?;
    let o = super::road::origin(p, s);
    let at = |x: f64, y: f64| Vec2::new(o.x + x, o.y + y);
    let name = str_param(p, "name").unwrap_or("DẦM D1").to_string();

    let mut pen = Pen::begin(s, DAM, scale, "mm", &[&ROAD_LAYERS, &BRIDGE_LAYERS])?;
    let k = pen.k;

    // Elevation.
    pen.rect(s, "KC_BETONG", at(0.0, 0.0), at(l, h))?;
    let yb = c + ds + db / 2.0;
    let yt = h - c - ds - dt / 2.0;
    let (hb, ht) = (hook(db), hook(dt));
    let (x0, x1) = (c, l - c);
    pen.pline(s, "KC_COT_THEP", &[at(x0, yb + hb), at(x0, yb), at(x1, yb), at(x1, yb + hb)], false)?;
    pen.pline(s, "KC_COT_THEP", &[at(x0, yt - ht), at(x0, yt), at(x1, yt), at(x1, yt - ht)], false)?;
    // Stirrups: close spacing in the end zones, wider in the middle.
    let mut xs = Vec::new();
    let a = 50.0;
    if zone > a {
        xs.extend(spaced(a, zone, sp_end));
        xs.extend(spaced(zone, l - zone, sp).into_iter().skip(1));
        let mut end = spaced(l - zone, l - a, sp_end);
        end.remove(0);
        xs.extend(end);
    } else {
        xs.extend(spaced(a, l - a, sp));
    }
    xs.dedup_by(|p, q| (*p - *q).abs() < 1.0);
    for x in &xs {
        pen.line(s, "KC_COT_THEP", at(*x, c), at(*x, h - c))?;
    }
    // Dimensions and zone notes.
    pen.dim(s, at(0.0, 0.0), at(l, 0.0), at(l / 2.0, -18.0 * k), 0.0, "")?;
    if zone > a {
        pen.dim_chain(s, &[o.x, o.x + zone, o.x + l - zone, o.x + l], |_| o.y, o.y - 10.0 * k)?;
    }
    pen.dim(s, at(0.0, 0.0), at(0.0, h), at(-10.0 * k, h / 2.0), 90.0, "")?;
    let note_y = h + 4.0 * k;
    if zone > a {
        let t = format!("Đai Ø{} a{}", dec(ds, 0), dec(sp_end, 0));
        pen.text(s, "CHU", at(zone / 2.0, note_y), 2.5, &t, 0.0, HAlign::Center, VAlign::Bottom)?;
        pen.text(s, "CHU", at(l - zone / 2.0, note_y), 2.5, &t, 0.0, HAlign::Center, VAlign::Bottom)?;
    }
    pen.text(s, "CHU", at(l / 2.0, note_y), 2.5, &format!("Đai Ø{} a{}", dec(ds, 0), dec(sp, 0)), 0.0, HAlign::Center, VAlign::Bottom)?;
    // Section mark 1-1 at mid-span.
    for y in [-6.0 * k, h + 12.0 * k] {
        pen.line(s, "MAT_CAT", at(l / 2.0 + 8.0 * k, y), at(l / 2.0 + 8.0 * k, y + if y < 0.0 { 4.0 * k } else { -4.0 * k }))?;
        pen.text(s, "CHU", at(l / 2.0 + 10.0 * k, y), 3.0, "1", 0.0, HAlign::Left, VAlign::Middle)?;
    }
    // Marks in elevation.
    mark(&mut pen, s, at(l * 0.3, yb), at(l * 0.3 + 8.0 * k, -26.0 * k), "1")?;
    mark(&mut pen, s, at(l * 0.7, yt), at(l * 0.7 + 8.0 * k, h + 18.0 * k), "2")?;
    if let Some(x) = xs.get(xs.len() / 2 + 1) {
        mark(&mut pen, s, at(*x, h * 0.5), at(*x + 14.0 * k, h + 18.0 * k), "3")?;
    }
    pen.text(s, "CHU", at(l / 2.0, -40.0 * k), 5.0, &format!("CỐT THÉP {name}"), 0.0, HAlign::Center, VAlign::Baseline)?;
    pen.text(s, "CHU", at(l / 2.0, -46.0 * k), 3.0, &format!("TỶ LỆ 1:{scale:.0}"), 0.0, HAlign::Center, VAlign::Baseline)?;

    // Section 1-1 to the right.
    let sx = l + 40.0 * k;
    let sat = |x: f64, y: f64| at(sx + x, y);
    pen.rect(s, "KC_BETONG", sat(0.0, 0.0), sat(b, h))?;
    let hs = c + ds / 2.0;
    pen.pline(s, "KC_COT_THEP", &[sat(hs, hs), sat(b - hs, hs), sat(b - hs, h - hs), sat(hs, h - hs)], true)?;
    let row = |n: usize, d: f64| -> Vec<f64> {
        let (a, z) = (c + ds + d / 2.0, b - c - ds - d / 2.0);
        if n == 1 { vec![(a + z) / 2.0] } else { (0..n).map(|i| a + (z - a) * i as f64 / (n - 1) as f64).collect() }
    };
    for x in row(nb, db) {
        pen.dot(s, "KC_COT_THEP", sat(x, yb), db)?;
    }
    for x in row(nt, dt) {
        pen.dot(s, "KC_COT_THEP", sat(x, yt), dt)?;
    }
    pen.dim(s, sat(0.0, 0.0), sat(b, 0.0), sat(b / 2.0, -10.0 * k), 0.0, "")?;
    pen.dim(s, sat(b, 0.0), sat(b, h), sat(b + 16.0 * k, h / 2.0), 90.0, "")?;
    mark(&mut pen, s, sat(b / 2.0, yb), sat(b / 2.0 - 14.0 * k, -22.0 * k), "1")?;
    mark(&mut pen, s, sat(b / 2.0, yt), sat(b / 2.0 - 14.0 * k, h + 12.0 * k), "2")?;
    mark(&mut pen, s, sat(b - hs, h * 0.4), sat(b + 30.0 * k, h * 0.3), "3")?;
    pen.text(s, "CHU", sat(b / 2.0, -40.0 * k), 4.0, "MẶT CẮT 1-1", 0.0, HAlign::Center, VAlign::Baseline)?;

    // Schedule.
    let bars = vec![
        Bar { mark: "1".into(), dia: db, length: (x1 - x0) + 2.0 * hb, count: nb as u32, shape: "Thép dưới, móc 2 đầu".into() },
        Bar { mark: "2".into(), dia: dt, length: (x1 - x0) + 2.0 * ht, count: nt as u32, shape: "Thép trên, móc 2 đầu".into() },
        Bar {
            mark: "3".into(),
            dia: ds,
            length: 2.0 * ((b - 2.0 * c - ds) + (h - 2.0 * c - ds)) + 2.0 * hook(ds),
            count: xs.len() as u32,
            shape: "Đai kín, móc 135°".into(),
        },
    ];
    let sched = if p.get("schedule").and_then(Value::as_bool).unwrap_or(true) {
        Some(schedule(s, &bars, at(sx + b + 50.0 * k, h + 20.0 * k), k, &format!("BẢNG THỐNG KÊ CỐT THÉP {name}"))?)
    } else {
        None
    };
    finish(s, pen, &bars, sched, &name)
}

fn finish(s: &mut Session, pen: Pen, bars: &[Bar], sched: Option<Value>, name: &str) -> Result<Value> {
    let n = pen.finish(s)? + usize::from(sched.is_some());
    let mass: f64 = bars.iter().map(Bar::mass).sum();
    let list: Vec<Value> = bars
        .iter()
        .map(|b| json!({ "mark": b.mark, "dia": b.dia, "length": b.length, "count": b.count, "totalLength": b.total_m(), "mass": b.mass(), "shape": b.shape }))
        .collect();
    let msg = format!("Đã vẽ cốt thép {name}: {} số hiệu thép, tổng {} kg.", bars.len(), dec(mass, 2));
    Ok(json!({ "bars": list, "mass": mass, "entities": n, "schedule": sched.and_then(|v| v.get("handle").cloned()), "message": msg }))
}

// --- pile cap --------------------------------------------------------------------------------------

const BE: &str = "thepbe";

fn run_thepbe(s: &mut Session, p: &Value) -> Result<Value> {
    all_or_nothing(s, |s| thepbe(s, p))
}

fn count_at(len: f64, step: f64) -> u32 {
    ((len / step).floor() as u32) + 1
}

fn thepbe(s: &mut Session, p: &Value) -> Result<Value> {
    let a = num_in(BE, p, "a", 5000.0, 500.0, 60000.0)?;
    let b = num_in(BE, p, "b", 5000.0, 500.0, 60000.0)?;
    let h = num_in(BE, p, "h", 2000.0, 300.0, 6000.0)?;
    let c = num_in(BE, p, "cover", 100.0, 25.0, 200.0)?;
    let (d1, s1) = bar_spec(BE, p, "bottom", 25.0, ("spacing", 150.0, 75.0, 500.0))?;
    let (d2, s2) = bar_spec(BE, p, "top", 16.0, ("spacing", 200.0, 75.0, 500.0))?;
    let piles = match p.get("piles") {
        Some(Value::Null) => None,
        v => {
            let v = v.cloned().unwrap_or(Value::Null);
            Some((
                num_in(BE, &v, "diameter", 1000.0, 200.0, 4000.0)?,
                num_in(BE, &v, "rows", 2.0, 1.0, 20.0)?.round() as usize,
                num_in(BE, &v, "cols", 2.0, 1.0, 20.0)?.round() as usize,
                num_in(BE, &v, "edge", 750.0, 100.0, 5000.0)?,
                num_in(BE, &v, "embed", 100.0, 0.0, 2000.0)?,
            ))
        }
    };
    if let Some((pd, _, _, edge, embed)) = piles
        && (edge * 2.0 >= a.min(b) + 1e-9 || edge < pd / 2.0 || embed >= h - c)
    {
        return Err(bad(BE, "cọc không nằm gọn trong bệ (kiểm tra edge, đường kính, chiều sâu ngàm)"));
    }
    let scale = scale_of(BE, p, 50.0)?;
    let o = super::road::origin(p, s);
    let at = |x: f64, y: f64| Vec2::new(o.x + x, o.y + y);
    let name = str_param(p, "name").unwrap_or("BỆ TRỤ").to_string();
    let mut pen = Pen::begin(s, BE, scale, "mm", &[&ROAD_LAYERS, &BRIDGE_LAYERS])?;
    let k = pen.k;

    // Plan: outline, bottom mesh (bars along x at spacing s1 in y, and along y), piles.
    pen.rect(s, "KC_BETONG", at(0.0, 0.0), at(a, b))?;
    let ys = spaced(c, b - c, s1);
    let xs = spaced(c, a - c, s1);
    let n1 = ys.len() as u32; // bars along x
    let n2 = xs.len() as u32; // bars along y
    for y in &ys {
        pen.line(s, "KC_COT_THEP", at(c, *y), at(a - c, *y))?;
    }
    for x in &xs {
        pen.line(s, "KC_COT_THEP", at(*x, c), at(*x, b - c))?;
    }
    let mut pile_count = 0;
    if let Some((pd, rows, cols, edge, _)) = piles {
        let px = |i: usize, n: usize, len: f64| if n == 1 { len / 2.0 } else { edge + (len - 2.0 * edge) * i as f64 / (n - 1) as f64 };
        for i in 0..cols {
            for j in 0..rows {
                pen.add(s, "KC_KHUAT", helpers::circle(at(px(i, cols, a), px(j, rows, b)), pd / 2.0))?;
                pile_count += 1;
            }
        }
    }
    pen.dim(s, at(0.0, 0.0), at(a, 0.0), at(a / 2.0, -12.0 * k), 0.0, "")?;
    pen.dim(s, at(0.0, 0.0), at(0.0, b), at(-12.0 * k, b / 2.0), 90.0, "")?;
    mark(&mut pen, s, at(a * 0.35, ys.get(ys.len() / 2).copied().unwrap_or(b / 2.0)), at(a + 14.0 * k, b * 0.6), "1")?;
    mark(&mut pen, s, at(xs.get(xs.len() / 3).copied().unwrap_or(a / 3.0), b * 0.8), at(a * 0.3, b + 14.0 * k), "2")?;
    pen.text(
        s,
        "CHU",
        at(a / 2.0, b + 22.0 * k),
        2.5,
        &format!("Lưới đáy Ø{} a{} hai phương", dec(d1, 0), dec(s1, 0)),
        0.0,
        HAlign::Center,
        VAlign::Bottom,
    )?;
    for y in [-6.0 * k, b + 6.0 * k] {
        pen.line(s, "MAT_CAT", at(a / 2.0 - 10.0 * k, y), at(a / 2.0 - 10.0 * k, y + if y < 0.0 { 4.0 * k } else { -4.0 * k }))?;
        pen.text(s, "CHU", at(a / 2.0 - 8.0 * k, y), 3.0, "1", 0.0, HAlign::Left, VAlign::Middle)?;
    }
    pen.text(s, "CHU", at(a / 2.0, -30.0 * k), 4.0, &format!("MẶT BẰNG CỐT THÉP {name}"), 0.0, HAlign::Center, VAlign::Baseline)?;

    // Section 1-1 (cut across y, looking along y: bars along x drawn as lines) to the right.
    let sx = a + 50.0 * k;
    let sat = |x: f64, y: f64| at(sx + x, y);
    pen.rect(s, "KC_BETONG", sat(0.0, 0.0), sat(a, h))?;
    let leg1 = hook(d1).max(((h - 2.0 * c) / 2.0).min(15.0 * d1)).min(h - 2.0 * c);
    let leg2 = hook(d2).min(h - 2.0 * c);
    let yb = c + d1 / 2.0;
    let yt = h - c - d2 / 2.0;
    pen.pline(s, "KC_COT_THEP", &[sat(c, yb + leg1), sat(c, yb), sat(a - c, yb), sat(a - c, yb + leg1)], false)?;
    pen.pline(s, "KC_COT_THEP", &[sat(c, yt - leg2), sat(c, yt), sat(a - c, yt), sat(a - c, yt - leg2)], false)?;
    // Bars of the other direction, in section as dots (just above the first layer).
    for x in xs.iter().skip(1).take(xs.len().saturating_sub(2)) {
        pen.dot(s, "KC_COT_THEP", sat(*x, yb + d1), d1)?;
    }
    let xt = spaced(c, a - c, s2);
    for x in xt.iter().skip(1).take(xt.len().saturating_sub(2)) {
        pen.dot(s, "KC_COT_THEP", sat(*x, yt - d2), d2)?;
    }
    if let Some((pd, _, cols, edge, embed)) = piles {
        let stub = (2.0 * pd).min(3000.0);
        for i in 0..cols {
            let x = if cols == 1 { a / 2.0 } else { edge + (a - 2.0 * edge) * i as f64 / (cols - 1) as f64 };
            pen.pline(
                s,
                "COC_KHOAN",
                &[sat(x - pd / 2.0, -stub), sat(x - pd / 2.0, embed), sat(x + pd / 2.0, embed), sat(x + pd / 2.0, -stub)],
                false,
            )?;
            pen.line(s, "TRUC", sat(x, -stub - 5.0 * k), sat(x, h + 5.0 * k))?;
        }
    }
    pen.dim(s, sat(0.0, 0.0), sat(a, 0.0), sat(a / 2.0, -12.0 * k), 0.0, "")?;
    pen.dim(s, sat(a, 0.0), sat(a, h), sat(a + 12.0 * k, h / 2.0), 90.0, "")?;
    mark(&mut pen, s, sat(a * 0.4, yb), sat(a * 0.4 + 10.0 * k, h + 14.0 * k), "1")?;
    mark(&mut pen, s, sat(a * 0.7, yt), sat(a * 0.7 + 10.0 * k, h + 14.0 * k), "3")?;
    pen.text(s, "CHU", sat(a / 2.0, -30.0 * k), 4.0, "MẶT CẮT 1-1", 0.0, HAlign::Center, VAlign::Baseline)?;
    pen.text(s, "CHU", sat(a / 2.0, -36.0 * k), 3.0, &format!("TỶ LỆ 1:{scale:.0}"), 0.0, HAlign::Center, VAlign::Baseline)?;

    let bars = vec![
        Bar { mark: "1".into(), dia: d1, length: (a - 2.0 * c) + 2.0 * leg1, count: n1, shape: "Lưới đáy, phương a".into() },
        Bar { mark: "2".into(), dia: d1, length: (b - 2.0 * c) + 2.0 * leg1, count: n2, shape: "Lưới đáy, phương b".into() },
        Bar {
            mark: "3".into(), dia: d2, length: (a - 2.0 * c) + 2.0 * leg2, count: count_at(b - 2.0 * c, s2), shape: "Lưới trên, phương a".into()
        },
        Bar {
            mark: "4".into(), dia: d2, length: (b - 2.0 * c) + 2.0 * leg2, count: count_at(a - 2.0 * c, s2), shape: "Lưới trên, phương b".into()
        },
    ];
    let sched = if p.get("schedule").and_then(Value::as_bool).unwrap_or(true) {
        Some(schedule(s, &bars, at(sx + a + 50.0 * k, h.max(b)), k, &format!("BẢNG THỐNG KÊ CỐT THÉP {name}"))?)
    } else {
        None
    };
    let mut r = finish(s, pen, &bars, sched, &name)?;
    if let Some(o) = r.as_object_mut() {
        o.insert("piles".into(), json!(pile_count));
    }
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(s: &Session) -> Table {
        s.doc()
            .unwrap()
            .model
            .iter()
            .find_map(|e| match &e.kind {
                EntityKind::Table(t) => Some(t.clone()),
                _ => None,
            })
            .unwrap()
    }

    #[test]
    fn mass_per_metre_matches_tables() {
        // Ø10 ≈ 0.617 kg/m, Ø20 ≈ 2.466 kg/m, Ø25 ≈ 3.853 kg/m.
        assert!((kg_per_m(10.0) - 0.6165).abs() < 1e-3);
        assert!((kg_per_m(20.0) - 2.466).abs() < 1e-3);
        assert!((kg_per_m(25.0) - 3.853).abs() < 1e-3);
    }

    #[test]
    fn schedule_from_text_with_subtotals() {
        let mut s = Session::new();
        let r = s
            .execute("bangthep", &json!({ "data": "Số hiệu;Ø;Chiều dài;Số thanh;Hình dạng\n1;Ø20;6340;3;Thẳng\n2;8;1640;31;Đai", "insert": [0, 0] }))
            .unwrap();
        let bars = r["bars"].as_array().unwrap();
        assert_eq!(bars.len(), 2);
        assert!((bars[0]["totalLength"].as_f64().unwrap() - 19.02).abs() < 1e-9);
        let small = r["massSmall"].as_f64().unwrap();
        let large = r["massLarge"].as_f64().unwrap();
        assert!((large - 19.02 * kg_per_m(20.0)).abs() < 1e-9);
        assert!((small - 1.64 * 31.0 * kg_per_m(8.0)).abs() < 1e-9);
        let t = table(&s);
        assert_eq!(t.cells.len(), 2 + 2 + 3);
        assert_eq!(t.cells.last().unwrap()[0].text, "Tổng cộng");
        assert!(s.execute("bangthep", &json!({ "bars": [{ "mark": "1", "dia": 100, "length": 1000, "count": 1 }] })).is_err());
    }

    #[test]
    fn beam_bars_and_stirrups() {
        let mut s = Session::new();
        let undo0 = s.state().map(|st| st.undo.len()).unwrap_or(0);
        let r = s.execute("thepdam", &json!({ "origin": [0, 0] })).unwrap();
        assert_eq!(s.state().map(|st| st.undo.len()).unwrap_or(0), undo0 + 1);
        let bars = r["bars"].as_array().unwrap();
        // Bottom: 6000 − 2×30 + 2 hooks of 200 = 6340.
        assert_eq!(bars[0]["length"].as_f64().unwrap(), 6340.0);
        assert_eq!(bars[0]["count"], json!(3));
        // Stirrups: 16 in each 1500 mm end zone at ≤ 100 (from 50 mm), 14 more in the middle at 200.
        let n = bars[2]["count"].as_u64().unwrap();
        assert_eq!(n, 16 + 14 + 16, "{n}");
        assert!(r["schedule"].is_string());
        assert!(s.execute("thepdam", &json!({ "b": 150, "bottom": { "n": 6, "dia": 25 } })).is_err());
    }

    #[test]
    fn pile_cap_mesh_counts() {
        let mut s = Session::new();
        let r = s.execute("thepbe", &json!({ "a": 4000, "b": 3000, "origin": [0, 0] })).unwrap();
        assert_eq!(r["piles"], json!(4));
        let bars = r["bars"].as_array().unwrap();
        // 2800 / 150 → 19 spaces → 20 bars along a; 3800 / 150 → 26 spaces → 27 bars along b.
        assert_eq!(bars[0]["count"], json!(20));
        assert_eq!(bars[1]["count"], json!(27));
        assert!(r["mass"].as_f64().unwrap() > 0.0);
        let before = s.doc().unwrap().model.iter().count();
        assert!(s.execute("thepbe", &json!({ "a": 1000, "piles": { "edge": 600 } })).is_err());
        assert_eq!(s.doc().unwrap().model.iter().count(), before);
        assert!(s.execute("thepbe", &json!({ "piles": null })).is_ok());
    }
}
