//! DXF → Drawing.

use std::collections::HashMap;

use cadcraft_color::{Color, Rgb};
use cadcraft_doc::*;
use cadcraft_dxf::{Tag, into_records, into_sections, records};
use cadcraft_geom::{PolyVertex, Spline, Vec2, Vec3};

use crate::{IoError, Result};

/// Value lookup helpers over an entity's tags.
struct T<'a>(&'a [Tag]);

impl T<'_> {
    fn f(&self, code: i32) -> Option<f64> {
        self.0.iter().find(|t| t.code == code).map(Tag::f64)
    }
    fn fd(&self, code: i32, d: f64) -> f64 {
        self.f(code).unwrap_or(d)
    }
    fn i(&self, code: i32) -> Option<i64> {
        self.0.iter().find(|t| t.code == code).map(Tag::i64)
    }
    fn s(&self, code: i32) -> Option<String> {
        self.0.iter().find(|t| t.code == code).map(Tag::str)
    }
    fn p(&self, code: i32) -> Vec3 {
        Vec3::new(self.fd(code, 0.0), self.fd(code + 10, 0.0), self.fd(code + 20, 0.0))
    }
    fn all_f(&self, code: i32) -> Vec<f64> {
        self.0.iter().filter(|t| t.code == code).map(Tag::f64).collect()
    }
    fn pts(&self, code: i32) -> Vec<Vec2> {
        let xs = self.all_f(code);
        let ys = self.all_f(code + 10);
        xs.into_iter().zip(ys).map(|(x, y)| Vec2::new(x, y)).collect()
    }
}

fn common(t: &T) -> Common {
    let mut c = Common { layer: t.s(8).unwrap_or_else(|| "0".into()), linetype: t.s(6).unwrap_or_else(|| "ByLayer".into()), ..Common::default() };
    if let Some(v) = t.i(62) {
        c.color = Color::from_aci(v as i16);
        if v < 0 {
            c.color = Color::ByLayer;
            c.visible = true;
        }
    }
    if let Some(tc) = t.i(420) {
        c.color = Color::True(Rgb::from_u32(tc as u32));
    }
    if let Some(lw) = t.i(370) {
        c.lineweight = Lineweight::from_dxf(lw as i16);
    }
    if let Some(s) = t.f(48) {
        c.ltscale = if s > 0.0 { s } else { 1.0 };
    }
    if t.i(60) == Some(1) {
        c.visible = false;
    }
    c.thickness = t.fd(39, 0.0);
    c.extrusion = Vec3::new(t.fd(210, 0.0), t.fd(220, 0.0), t.fd(230, 1.0));
    c
}

/// Apply the OCS → WCS transform for 2D entities with a non-default extrusion.
fn ocs(c: &Common, p: Vec3) -> Vec3 {
    if (c.extrusion.z - 1.0).abs() < 1e-12 && c.extrusion.x.abs() < 1e-12 && c.extrusion.y.abs() < 1e-12 {
        p
    } else {
        cadcraft_geom::Mat4::ocs(c.extrusion).apply(p)
    }
}

/// `attrib`: ATTRIB / ATTDEF, whose vertical alignment is code 74 (their code 73 is the field
/// length, which AutoCAD and acadrust write as 0); TEXT keeps it in 73.
fn text_from(t: &T, attrib: bool) -> Text {
    let h = match t.i(72).unwrap_or(0) {
        1 => HAlign::Center,
        2 => HAlign::Right,
        3 => HAlign::Aligned,
        4 => HAlign::Middle,
        5 => HAlign::Fit,
        _ => HAlign::Left,
    };
    let v = match if attrib { t.i(74) } else { t.i(73).or_else(|| t.i(74)) }.unwrap_or(0) {
        1 => VAlign::Bottom,
        2 => VAlign::Middle,
        3 => VAlign::Top,
        _ => VAlign::Baseline,
    };
    let align = if t.f(11).is_some() { Some(t.p(11)) } else { None };
    Text {
        insert: t.p(10),
        align_pt: if h == HAlign::Left && v == VAlign::Baseline { None } else { align },
        height: t.fd(40, 0.2).max(1e-9),
        value: t.s(1).unwrap_or_default(),
        rotation: t.fd(50, 0.0).to_radians(),
        width_factor: t.fd(41, 1.0),
        oblique: t.fd(51, 0.0).to_radians(),
        style: t.s(7).unwrap_or_else(|| "Standard".into()),
        halign: h,
        valign: v,
    }
}

/// Parse one entity record. POLYLINE/INSERT followers are handled by the caller.
fn entity(kind: &str, tags: &[Tag]) -> Option<(Common, EntityKind)> {
    let t = T(tags);
    let c = common(&t);
    let k = match kind {
        "LINE" => EntityKind::Line(Line { a: t.p(10), b: t.p(11) }),
        "POINT" => EntityKind::Point(Point { p: t.p(10), angle: t.fd(50, 0.0).to_radians() }),
        "CIRCLE" => EntityKind::Circle(Circle { center: ocs(&c, t.p(10)), radius: t.fd(40, 1.0).abs() }),
        "ARC" => {
            let mut a =
                Arc { center: ocs(&c, t.p(10)), radius: t.fd(40, 1.0).abs(), start: t.fd(50, 0.0).to_radians(), end: t.fd(51, 360.0).to_radians() };
            if c.extrusion.z < 0.0 {
                // Mirrored OCS: angles run the other way.
                let (s, e) = (std::f64::consts::PI - a.end, std::f64::consts::PI - a.start);
                a.start = cadcraft_geom::norm_angle(s);
                a.end = cadcraft_geom::norm_angle(e);
            }
            EntityKind::Arc(a)
        }
        "ELLIPSE" => EntityKind::Ellipse(Ellipse {
            center: t.p(10),
            major: t.p(11),
            ratio: t.fd(40, 1.0).clamp(1e-9, 1.0),
            start: t.fd(41, 0.0),
            end: t.fd(42, std::f64::consts::TAU),
        }),
        "LWPOLYLINE" => {
            let mut verts = Vec::new();
            let mut cur: Option<PolyVertex> = None;
            for tg in tags {
                match tg.code {
                    10 => {
                        if let Some(v) = cur.take() {
                            verts.push(v);
                        }
                        cur = Some(PolyVertex { p: Vec2::new(tg.f64(), 0.0), ..Default::default() });
                    }
                    20 => {
                        if let Some(v) = cur.as_mut() {
                            v.p.y = tg.f64();
                        }
                    }
                    40 => {
                        if let Some(v) = cur.as_mut() {
                            v.start_width = tg.f64();
                        }
                    }
                    41 => {
                        if let Some(v) = cur.as_mut() {
                            v.end_width = tg.f64();
                        }
                    }
                    42 => {
                        if let Some(v) = cur.as_mut() {
                            v.bulge = tg.f64();
                        }
                    }
                    _ => {}
                }
            }
            verts.extend(cur);
            let flags = t.i(70).unwrap_or(0);
            if c.extrusion.z < 0.0 {
                for v in &mut verts {
                    v.p.x = -v.p.x;
                    v.bulge = -v.bulge;
                }
            }
            EntityKind::LwPolyline(LwPolyline {
                vertices: verts,
                closed: flags & 1 != 0,
                const_width: t.fd(43, 0.0),
                elevation: t.fd(38, 0.0),
                plinegen: flags & 128 != 0,
            })
        }
        "SPLINE" => {
            let degree = t.i(71).unwrap_or(3).clamp(1, 10) as usize;
            let knots = t.all_f(40);
            let control = t.pts(10);
            let weights = t.all_f(41);
            let fit = t.pts(11);
            let mut sp = Spline { degree, knots, control, weights, fit: fit.clone(), closed: t.i(70).unwrap_or(0) & 1 != 0 };
            if !sp.is_valid() && fit.len() >= 2 {
                sp = Spline::from_fit_points(&fit);
            } else if !sp.is_valid() && sp.control.len() >= 2 {
                sp = Spline::from_control(sp.control.clone(), degree);
            }
            EntityKind::Spline(sp)
        }
        "RAY" => EntityKind::Ray(RayLine { base: t.p(10), dir: t.p(11) }),
        "XLINE" => EntityKind::XLine(RayLine { base: t.p(10), dir: t.p(11) }),
        "TEXT" => EntityKind::Text(text_from(&t, false)),
        "MTEXT" => {
            // Contents: code 3 chunks followed by code 1.
            let mut contents = String::new();
            for tg in tags.iter().filter(|x| x.code == 3) {
                contents.push_str(&tg.str());
            }
            contents.push_str(&t.s(1).unwrap_or_default());
            let rotation = match (t.f(11), t.f(21)) {
                (Some(x), Some(y)) if x != 0.0 || y != 0.0 => Vec2::new(x, y).angle(),
                _ => t.fd(50, 0.0).to_radians(),
            };
            EntityKind::MText(MText {
                insert: t.p(10),
                height: t.fd(40, 0.2).max(1e-9),
                width: t.fd(41, 0.0).max(0.0),
                attach: t.i(71).unwrap_or(1).clamp(1, 9) as u8,
                rotation,
                style: t.s(7).unwrap_or_else(|| "Standard".into()),
                contents,
                line_spacing: t.fd(44, 1.0),
                mask: match t.i(90).unwrap_or(0) {
                    f if f & 1 != 0 => Some(cadcraft_doc::TextMask {
                        scale: t.fd(45, 1.5),
                        color: if f & 2 != 0 {
                            None
                        } else if let Some(v) = t.i(421) {
                            Some(cadcraft_doc::color::Color::True(cadcraft_doc::color::Rgb(
                                ((v >> 16) & 0xFF) as u8,
                                ((v >> 8) & 0xFF) as u8,
                                (v & 0xFF) as u8,
                            )))
                        } else {
                            Some(cadcraft_doc::color::Color::Index(u8::try_from(t.i(63).unwrap_or(7)).unwrap_or(7).max(1)))
                        },
                    }),
                    _ => None,
                },
            })
        }
        "ATTDEF" => EntityKind::AttDef(Attrib {
            tag: t.s(2).unwrap_or_default(),
            text: text_from(&t, true),
            invisible: t.i(70).unwrap_or(0) & 1 != 0,
            constant: t.i(70).unwrap_or(0) & 2 != 0,
            prompt: t.s(3).unwrap_or_default(),
        }),
        "INSERT" => EntityKind::Insert(Insert {
            block: t.s(2).unwrap_or_default(),
            insert: t.p(10),
            scale: Vec3::new(t.fd(41, 1.0), t.fd(42, 1.0), t.fd(43, 1.0)),
            rotation: t.fd(50, 0.0).to_radians(),
            attribs: Vec::new(),
            cols: t.i(70).unwrap_or(1).clamp(1, 10_000) as u32,
            rows: t.i(71).unwrap_or(1).clamp(1, 10_000) as u32,
            col_spacing: t.fd(44, 0.0),
            row_spacing: t.fd(45, 0.0),
            clip: None,
        }),
        "DIMENSION" => {
            let ty = t.i(70).unwrap_or(0) & 0x0f;
            let kind = match ty {
                0 => DimKind::Linear { rotation: t.fd(50, 0.0).to_radians() },
                1 => DimKind::Aligned,
                2 => DimKind::Angular,
                3 => DimKind::Diameter,
                4 => DimKind::Radius,
                5 => DimKind::Angular3P,
                6 => DimKind::Ordinate { x_type: t.i(70).unwrap_or(0) & 64 != 0 },
                _ => DimKind::Aligned,
            };
            EntityKind::Dimension(Dimension {
                kind,
                defpt: t.p(10),
                text_mid: t.p(11),
                p13: t.p(13),
                p14: t.p(14),
                p15: t.p(15),
                p16: t.p(16),
                text: t.s(1).unwrap_or_default(),
                style: t.s(3).unwrap_or_else(|| "Standard".into()),
                measurement: t.fd(42, 0.0),
                text_rotation: t.fd(53, 0.0).to_radians(),
                user_text_pos: t.i(70).unwrap_or(0) & 128 != 0,
                block: t.s(2).filter(|s| !s.is_empty()),
                overrides: Default::default(),
                assoc: Vec::new(),
            })
        }
        "LEADER" => EntityKind::Leader(Leader {
            vertices: t.pts(10).into_iter().map(|p| p.to3(0.0)).collect(),
            arrow: t.i(71).unwrap_or(1) != 0,
            spline: t.i(72).unwrap_or(0) != 0,
            style: t.s(3).unwrap_or_else(|| "Standard".into()),
        }),
        "SOLID" | "TRACE" => {
            let corners = [t.p(10), t.p(11), t.p(12), if t.f(13).is_some() { t.p(13) } else { t.p(12) }];
            let corners = corners.map(|p| ocs(&c, p));
            if kind == "SOLID" { EntityKind::Solid(Solid { corners }) } else { EntityKind::Trace(Solid { corners }) }
        }
        "3DFACE" => EntityKind::Face3d(Face3d { corners: [t.p(10), t.p(11), t.p(12), t.p(13)], hidden_edges: t.i(70).unwrap_or(0) as u8 }),
        "HATCH" => hatch(tags, &t)?,
        "ACAD_TABLE" => EntityKind::Table(acad_table(tags)),
        "MLINE" => EntityKind::MLine(mline(tags, &t)),
        "TOLERANCE" => {
            let dir = Vec2::new(t.fd(11, 1.0), t.fd(21, 0.0)).normalized();
            EntityKind::Tolerance(cadcraft_doc::Tolerance {
                insert: ocs(&c, t.p(10)),
                dir: if dir.len() > 0.5 { dir } else { Vec2::X },
                text: t.s(1).unwrap_or_default(),
                style: t.s(3).unwrap_or_else(|| "Standard".into()),
            })
        }
        "VIEWPORT" => EntityKind::Viewport(Viewport {
            center: t.p(10),
            width: t.fd(40, 1.0),
            height: t.fd(41, 1.0),
            view_center: Vec2::new(t.fd(12, 0.0), t.fd(22, 0.0)),
            view_height: t.fd(45, 1.0),
            id: t.i(69).unwrap_or(0) as u32,
            locked: t.i(90).unwrap_or(0) & 16384 != 0,
            frozen_layers: Vec::new(),
            layer_colors: Vec::new(),
            clip: None,
        }),
        "WIPEOUT" => {
            let o = t.p(10);
            let u = t.p(11);
            let v = t.p(12);
            // VNCCad: clip coordinates run from the top-left corner, y down (as AutoCAD writes
            // them); a rectangular boundary is given by two corners.
            let size = Vec2::new(t.fd(13, 1.0), t.fd(23, 1.0));
            let size = Vec2::new(if size.x.abs() > 1e-12 { size.x } else { 1.0 }, if size.y.abs() > 1e-12 { size.y } else { 1.0 });
            let at = |q: Vec2| o.xy() + u.xy() * (q.x + size.x * 0.5) + v.xy() * (size.y * 0.5 - q.y);
            let mut raw = t.pts(14);
            if raw.len() == 2 {
                let (a, b) = (raw[0], raw[1]);
                raw = vec![a, Vec2::new(b.x, a.y), b, Vec2::new(a.x, b.y)];
            }
            if raw.len() > 3 && raw.first() == raw.last() {
                raw.pop();
            }
            let pts: Vec<Vec2> = raw.into_iter().map(at).collect();
            EntityKind::Wipeout(Wipeout { boundary: pts })
        }
        "PDFUNDERLAY" => {
            // Underlay units are inches of the page; the page size comes with its definition.
            let scale = t.fd(41, 1.0);
            let px = if scale.is_finite() && scale > 0.0 { scale / crate::raster::PDF_DPI } else { 1.0 / crate::raster::PDF_DPI };
            let rot = t.fd(50, 0.0).to_radians();
            EntityKind::Image(Image {
                insert: t.p(10),
                u: Vec3::new(rot.cos() * px, rot.sin() * px, 0.0),
                v: Vec3::new(-rot.sin() * px, rot.cos() * px, 0.0),
                // A4 portrait at the display resolution until the file is found.
                size: Vec2::new(1240.0, 1754.0),
                path: t.s(340).map(|h| format!("{PDFDEF_REF}{}", h.trim().to_ascii_uppercase())).unwrap_or_default(),
            })
        }
        "IMAGE" => {
            // The file path lives on the IMAGEDEF object (340); resolved after OBJECTS is read.
            EntityKind::Image(Image {
                insert: t.p(10),
                u: t.p(11),
                v: t.p(12),
                size: Vec2::new(t.fd(13, 1.0), t.fd(23, 1.0)),
                path: t.s(340).map(|h| format!("{IMAGEDEF_REF}{}", h.trim().to_ascii_uppercase())).unwrap_or_default(),
            })
        }
        other => EntityKind::Unknown(Unknown {
            dxf_type: other.to_string(),
            tags: tags.iter().map(|tg| RawTag { code: tg.code, value: tg.str() }).collect(),
        }),
    };
    Some((c, k))
}

/// VNCCad: an MLINE: vertices with their directions, miters and element parameters.
fn mline(tags: &[Tag], t: &T) -> cadcraft_doc::MLine {
    const MAX: usize = 1_000_000;
    let flags = t.i(71).unwrap_or(1);
    let mut m = cadcraft_doc::MLine {
        style: t.s(2).filter(|s| !s.trim().is_empty()).unwrap_or_else(|| "STANDARD".into()),
        scale: t.fd(40, 1.0),
        justification: t.i(70).unwrap_or(0).clamp(0, 2) as u8,
        closed: flags & 2 != 0,
        no_start_caps: flags & 4 != 0,
        no_end_caps: flags & 8 != 0,
        vertices: Vec::new(),
    };
    let start = tags.iter().position(|x| x.code == 100 && x.str() == "AcDbMline").unwrap_or(0);
    let mut cur: Option<cadcraft_doc::MLineVertex> = None;
    let mut left = 0usize;
    for tg in tags.iter().skip(start) {
        if tg.code >= 1000 {
            break;
        }
        match tg.code {
            11 => {
                if let Some(v) = cur.take()
                    && m.vertices.len() < MAX
                {
                    m.vertices.push(v);
                }
                cur = Some(cadcraft_doc::MLineVertex { p: Vec2::new(tg.f64(), 0.0), dir: Vec2::X, miter: Vec2::Y, params: Vec::new() });
            }
            21 => cur.iter_mut().for_each(|v| v.p.y = tg.f64()),
            12 => cur.iter_mut().for_each(|v| v.dir.x = tg.f64()),
            22 => cur.iter_mut().for_each(|v| v.dir.y = tg.f64()),
            13 => cur.iter_mut().for_each(|v| v.miter.x = tg.f64()),
            23 => cur.iter_mut().for_each(|v| v.miter.y = tg.f64()),
            74 => {
                left = usize::try_from(tg.i64()).unwrap_or(0).min(MAX);
                if let Some(v) = cur.as_mut()
                    && v.params.len() < 10_000
                {
                    v.params.push(Vec::new());
                }
            }
            41 if left > 0 => {
                left -= 1;
                if let Some(ps) = cur.as_mut().and_then(|v| v.params.last_mut()) {
                    ps.push(tg.f64());
                }
            }
            _ => {}
        }
    }
    if let Some(v) = cur.take() {
        m.vertices.push(v);
    }
    for v in &mut m.vertices {
        v.dir = v.dir.normalized();
        v.miter = v.miter.normalized();
        if !v.p.is_finite() || v.dir.len() < 0.5 {
            v.dir = Vec2::X;
        }
        if v.miter.len() < 0.5 {
            v.miter = v.dir.perp();
        }
        for ps in &mut v.params {
            ps.retain(|x| x.is_finite());
            if ps.is_empty() {
                ps.push(0.0);
            }
        }
    }
    m
}

/// An ACAD_TABLE entity: sizes, cell texts and merges (DXF Reference), plus CADCraft's
/// title/header flags, text height and style name from xdata when present.
fn acad_table(tags: &[Tag]) -> Table {
    const MAX_CELLS: usize = 1_000_000;
    let start = tags.iter().position(|x| x.code == 100 && x.str() == "AcDbTable").unwrap_or(0);
    let tail = tags.get(start..).unwrap_or(&[]);
    let first_cell = tail.iter().position(|x| x.code == 171).unwrap_or(tail.len());
    let head = T(tail.get(..first_cell).unwrap_or(&[]));
    let mut rows = usize::try_from(head.i(91).unwrap_or(0)).unwrap_or(0).min(10_000);
    let mut cols = usize::try_from(head.i(92).unwrap_or(0)).unwrap_or(0).min(10_000);
    // Large declared sizes must be backed by cell records (no allocation from a bare count).
    let n_cells = tail.iter().filter(|x| x.code == 171).count();
    let declared = rows.saturating_mul(cols);
    if declared > MAX_CELLS || (declared > 10_000 && n_cells < declared) {
        rows = 0;
        cols = 0;
    }
    let size = |v: f64| if v.is_finite() && v > 0.0 { v } else { 0.27 };
    let mut row_heights: Vec<f64> = head.all_f(141).into_iter().take(rows).map(size).collect();
    row_heights.resize(rows, 0.27);
    let mut col_widths: Vec<f64> = head.all_f(142).into_iter().take(cols).map(size).collect();
    col_widths.resize(cols, 2.5);
    // Cells, row-major, each starting at a 171 group; xdata ends the last one.
    let body = tail.get(first_cell..).unwrap_or(&[]);
    let body = body.get(..body.iter().position(|x| x.code >= 1000).unwrap_or(body.len())).unwrap_or(&[]);
    let mut flat: Vec<TableCell> = Vec::new();
    let mut i = 0;
    while let Some(t0) = body.get(i) {
        if flat.len() >= rows * cols {
            break;
        }
        i += 1;
        if t0.code != 171 {
            continue;
        }
        let end = body.get(i..).and_then(|r| r.iter().position(|x| x.code == 171)).map(|p| i + p).unwrap_or(body.len());
        let cell = body.get(i..end).unwrap_or(&[]);
        i = end;
        let c = T(cell);
        let mut text: String = cell.iter().filter(|x| x.code == 2 || x.code == 3).map(Tag::str).collect();
        text.push_str(&c.s(1).unwrap_or_default());
        let span = |code: i32| c.i(code).and_then(|v| u32::try_from(v).ok());
        // The top-left cell of a merge carries the span (176 rows, 175 columns). Its merge flag
        // (173) is 1 in CADCraft's files but 0 in others (acadrust 0.6.9 sets it only on the
        // covered cells), so the span alone decides; covered cells have spans 0.
        let merged = match (span(176), span(175)) {
            (Some(rs), Some(cs)) if rs >= 1 && cs >= 1 && (rs, cs) != (1, 1) => Some((rs, cs)),
            _ => None,
        };
        flat.push(TableCell { text, merged });
    }
    flat.resize(rows * cols, TableCell { text: String::new(), merged: None });
    let cells: Vec<Vec<TableCell>> = if cols == 0 { vec![Vec::new(); rows] } else { flat.chunks(cols).map(<[TableCell]>::to_vec).collect() };
    let x = crate::dxf_ext::xdata(tags, crate::dxf_ext::APP);
    let ours = x.iter().position(|t| t.code == 1000 && t.str() == "TABLE").map(|p| x.get(p + 1..).unwrap_or(&[]));
    let (title, header, text_height, style) = match ours {
        Some(o) => {
            let flags: Vec<i64> = o.iter().filter(|t| t.code == 1070).map(Tag::i64).collect();
            let h = o.iter().find(|t| t.code == 1040).map(Tag::f64).filter(|h| h.is_finite() && *h > 0.0).unwrap_or(0.18);
            let style = o.iter().find(|t| t.code == 1000).map(Tag::str).unwrap_or_else(|| "Standard".into());
            (flags.first().is_some_and(|v| *v != 0), flags.get(1).is_some_and(|v| *v != 0), h, style)
        }
        // Other writers: a first row merged across every column reads as a title.
        None => (cols > 1 && cells.first().and_then(|r| r.first()).and_then(|c| c.merged) == Some((1, cols as u32)), false, 0.18, "Standard".into()),
    };
    // VNCCad: formulas (the cells hold their values).
    let mut cells = cells;
    let f = crate::dxf_ext::xdata_list(x, "FORMULAS");
    let mut k = 0;
    while k + 2 < f.len() + 1 {
        let (Some(r), Some(c), Some(text)) = (f.get(k), f.get(k + 1), f.get(k + 2)) else { break };
        if r.code == 1071 && c.code == 1071 && text.code == 1000 {
            if let Some(cell) = usize::try_from(r.i64())
                .ok()
                .and_then(|r| cells.get_mut(r))
                .and_then(|row| usize::try_from(c.i64()).ok().and_then(|c| row.get_mut(c)))
            {
                cell.text = text.str();
            }
            k += 3;
        } else {
            k += 1;
        }
    }
    Table { insert: T(tags).p(10), col_widths, row_heights, cells, style, text_height, title, header }
}

fn hatch(tags: &[Tag], t: &T) -> Option<EntityKind> {
    let pattern = t.s(2).unwrap_or_else(|| "SOLID".into());
    let solid = t.i(70).unwrap_or(0) == 1;
    let n_loops = t.i(91).unwrap_or(0).clamp(0, 100_000) as usize;
    let mut loops = Vec::new();
    // Walk the boundary data after the 91 tag.
    let start = tags.iter().position(|x| x.code == 91).map(|i| i + 1)?;
    let mut i = start;
    let get = |i: usize| tags.get(i);
    for _ in 0..n_loops {
        // 92: loop type flags.
        while get(i).is_some_and(|x| x.code != 92) {
            i += 1;
        }
        let flags = get(i)?.i64();
        i += 1;
        let outer = flags & 1 != 0;
        let mut verts: Vec<PolyVertex> = Vec::new();
        if flags & 2 != 0 {
            // Polyline boundary: 72 has-bulge, 73 closed, 93 count, then 10/20/42.
            let has_bulge = get(i).filter(|x| x.code == 72).map(Tag::i64).unwrap_or(0) != 0;
            while get(i).is_some_and(|x| x.code != 93) {
                i += 1;
            }
            let n = get(i)?.i64().clamp(0, 1_000_000) as usize;
            i += 1;
            for _ in 0..n {
                let x = get(i).filter(|t| t.code == 10)?.f64();
                let y = get(i + 1).filter(|t| t.code == 20)?.f64();
                i += 2;
                let mut b = 0.0;
                if has_bulge && get(i).is_some_and(|t| t.code == 42) {
                    b = get(i)?.f64();
                    i += 1;
                }
                verts.push(PolyVertex::with_bulge(Vec2::new(x, y), b));
            }
        } else {
            // Edge boundary: 93 edge count, each 72 edge type.
            while get(i).is_some_and(|x| x.code != 93) {
                i += 1;
            }
            let n = get(i)?.i64().clamp(0, 1_000_000) as usize;
            i += 1;
            for _ in 0..n {
                while get(i).is_some_and(|x| x.code != 72) {
                    i += 1;
                }
                let ty = get(i)?.i64();
                i += 1;
                let f = |i: usize| get(i).map(Tag::f64).unwrap_or(0.0);
                match ty {
                    1 => {
                        let a = Vec2::new(f(i), f(i + 1));
                        let b = Vec2::new(f(i + 2), f(i + 3));
                        i += 4;
                        if verts.last().is_none_or(|l| !l.p.near(a, 1e-9)) {
                            verts.push(PolyVertex::new(a));
                        }
                        verts.push(PolyVertex::new(b));
                    }
                    2 => {
                        let c = Vec2::new(f(i), f(i + 1));
                        let r = f(i + 2);
                        let sa = f(i + 3).to_radians();
                        let ea = f(i + 4).to_radians();
                        let ccw = get(i + 5).map(Tag::i64).unwrap_or(1) != 0;
                        i += 6;
                        let (s, e) = if ccw { (sa, ea) } else { (-sa, -ea) };
                        let p0 = Vec2::polar(c, r, s);
                        let p1 = Vec2::polar(c, r, e);
                        let sweep = if ccw { cadcraft_geom::ccw_sweep(s, e) } else { -cadcraft_geom::ccw_sweep(e, s) };
                        if verts.last().is_none_or(|l| !l.p.near(p0, 1e-9)) {
                            verts.push(PolyVertex::new(p0));
                        }
                        // VNCCad: arcs over a half turn (a full circle: start = end) go in two
                        // halves; one vertex with an infinite bulge cannot close a loop.
                        if sweep.abs() > std::f64::consts::PI {
                            let half = sweep / 2.0;
                            if let Some(l) = verts.last_mut() {
                                l.bulge = cadcraft_geom::arc_to_bulge(half);
                            }
                            verts.push(PolyVertex::with_bulge(Vec2::polar(c, r, s + half), cadcraft_geom::arc_to_bulge(half)));
                        } else if let Some(l) = verts.last_mut() {
                            l.bulge = cadcraft_geom::arc_to_bulge(sweep);
                        }
                        verts.push(PolyVertex::new(p1));
                    }
                    3 => {
                        // Elliptic arc: approximate with points.
                        let c = Vec2::new(f(i), f(i + 1));
                        let m = Vec2::new(f(i + 2), f(i + 3));
                        let ratio = f(i + 4);
                        let sa = f(i + 5).to_radians();
                        let ea = f(i + 6).to_radians();
                        i += 8;
                        let e = cadcraft_geom::Ellipse { center: c, major: m, ratio, start: sa, end: ea };
                        let mut pts = Vec::new();
                        e.tessellate(m.len() * 1e-3, &mut pts);
                        verts.extend(pts.into_iter().map(PolyVertex::new));
                    }
                    4 => {
                        // Spline edge: 94 degree, 73 rational, 74 periodic, 95 knots, 96 ctrl.
                        let _deg = get(i).map(Tag::i64).unwrap_or(3);
                        while get(i).is_some_and(|x| x.code != 96) {
                            i += 1;
                        }
                        let nc = get(i).map(Tag::i64).unwrap_or(0).clamp(0, 100_000) as usize;
                        i += 1;
                        let mut ctrl = Vec::new();
                        for _ in 0..nc {
                            if get(i).is_some_and(|t| t.code == 10) {
                                ctrl.push(Vec2::new(f(i), f(i + 1)));
                                i += 2;
                                if get(i).is_some_and(|t| t.code == 42) {
                                    i += 1;
                                }
                            }
                        }
                        let sp = Spline::from_control(ctrl, 3);
                        verts.extend(sp.tessellate(1e-3).into_iter().map(PolyVertex::new));
                    }
                    _ => {}
                }
            }
        }
        if verts.len() > 1 && verts.first().map(|f| f.p).zip(verts.last().map(|l| l.p)).is_some_and(|(a, b)| a.near(b, 1e-9)) {
            verts.pop();
        }
        loops.push(HatchLoop { vertices: verts, outer });
    }
    Some(EntityKind::Hatch(Hatch {
        pattern: pattern.to_ascii_uppercase(),
        solid: solid || pattern.eq_ignore_ascii_case("SOLID"),
        loops,
        scale: t.fd(41, 1.0),
        angle: t.fd(52, 0.0).to_radians(),
        associative: t.i(71).unwrap_or(0) != 0,
        style: t.i(75).unwrap_or(0) as u8,
        elevation: 0.0,
        gradient: None,
        origin: Vec2::ZERO,
        background: None,
        boundary: if t.i(71).unwrap_or(0) != 0 {
            // Boundary objects: the 330 handles after each loop's 97 count.
            let mut out = Vec::new();
            let mut j = start;
            while j < tags.len() {
                if tags[j].code == 97 {
                    let n = tags[j].i64().clamp(0, 100_000) as usize;
                    for k in 0..n {
                        if let Some(h) = tags.get(j + 1 + k).filter(|x| x.code == 330).and_then(|x| cadcraft_doc::Handle::parse_hex(&x.str())) {
                            out.push(h);
                        }
                    }
                    j += n;
                }
                j += 1;
            }
            out
        } else {
            Vec::new()
        },
        seeds: match tags.iter().rposition(|x| x.code == 98) {
            Some(k) => {
                let n = tags[k].i64().clamp(0, 10_000) as usize;
                (0..n)
                    .filter_map(|q| {
                        let x = tags.get(k + 1 + q * 2).filter(|t| t.code == 10)?.f64();
                        let y = tags.get(k + 2 + q * 2).filter(|t| t.code == 20)?.f64();
                        Some(Vec2::new(x, y))
                    })
                    .collect()
            }
            None => Vec::new(),
        },
    }))
}

/// Handle maps and references gathered while reading.
#[derive(Default)]
struct Rx {
    /// STYLE record handle (upper case) → text style name.
    styles: HashMap<String, String>,
    /// BLOCK_RECORD handle (upper case) → block name.
    brs: HashMap<String, String>,
    /// Upper-case names of anonymous `*T` blocks drawn by ACAD_TABLE entities.
    table_blocks: std::collections::HashSet<String>,
    /// Upper-case block names used by INSERTs.
    inserted: std::collections::HashSet<String>,
    /// Tables whose style is known only by TABLESTYLE handle: (table, style handle).
    table_style_fix: Vec<(Handle, String)>,
    /// VNCCad: BLOCK_RECORD extension dictionary handle → block name (dynamic blocks).
    br_xdict: HashMap<String, String>,
    /// VNCCad: VIEWPORT with non-rectangular clipping → the boundary entity's handle.
    vp_clips: Vec<(Handle, Handle)>,
    /// VNCCad: INSERT extension dictionary handle and the block it inserts.
    insert_xdict: Vec<(String, String, Handle)>,
}

/// Dimension overrides and associativity, table references: data of an entity record that
/// needs the file's handle maps.
fn entity_extras(kind: &str, tags: &[Tag], h: Handle, k: &mut EntityKind, rx: &mut Rx) {
    match (kind, k) {
        ("DIMENSION", EntityKind::Dimension(dm)) => {
            dm.overrides = crate::dxf_ext::read_dstyle(tags, &rx.styles, &rx.brs);
            dm.assoc = crate::dxf_ext::read_assoc(tags);
            // VNCCad: DIMBREAK gaps.
            let br = crate::dxf_ext::xdata_list(crate::dxf_ext::xdata(tags, crate::dxf_ext::APP), "BREAKS");
            if !br.is_empty() {
                let xs: Vec<f64> = br.iter().filter(|t| t.code == 1010).map(Tag::f64).collect();
                let ys: Vec<f64> = br.iter().filter(|t| t.code == 1020).map(Tag::f64).collect();
                let ss: Vec<f64> = br.iter().filter(|t| t.code == 1040).map(Tag::f64).collect();
                let pts: Vec<serde_json::Value> = xs
                    .iter()
                    .zip(&ys)
                    .enumerate()
                    .take(10_000)
                    .map(|(i, (x, y))| serde_json::json!([x, y, ss.get(i).copied().unwrap_or(0.0)]))
                    .collect();
                dm.overrides.insert("vnccadBreaks".into(), serde_json::Value::Array(pts));
            }
            // VNCCad: jogged radius.
            let jog = crate::dxf_ext::xdata_list(crate::dxf_ext::xdata(tags, crate::dxf_ext::APP), "JOG");
            if matches!(dm.kind, DimKind::Radius) && !jog.is_empty() {
                let f = |c: i32| jog.iter().find(|t| t.code == c).map(Tag::f64).filter(|v| v.is_finite()).unwrap_or(0.0);
                dm.kind = DimKind::Jogged;
                dm.p13 = Vec3::new(f(1010), f(1020), f(1030));
                dm.p14 = Vec3::new(f(1011), f(1021), f(1031));
            }
        }
        ("VIEWPORT", EntityKind::Viewport(_)) => {
            let t = T(tags);
            if t.i(90).unwrap_or(0) & 0x10000 != 0
                && let Some(c) = t.s(340).and_then(|x| Handle::parse_hex(&x))
                && c.0 != 0
            {
                rx.vp_clips.push((h, c));
            }
        }
        ("ACAD_TABLE", EntityKind::Table(_)) => {
            let t = T(tags);
            if let Some(b) = t.s(2) {
                rx.table_blocks.insert(b.to_ascii_uppercase());
            }
            let ours = crate::dxf_ext::xdata(tags, crate::dxf_ext::APP).iter().any(|t| t.code == 1000 && t.str() == "TABLE");
            if !ours && let Some(sh) = t.s(342) {
                rx.table_style_fix.push((h, sh.trim().to_ascii_uppercase()));
            }
        }
        ("INSERT", EntityKind::Insert(ins)) => {
            rx.inserted.insert(ins.block.to_ascii_uppercase());
        }
        _ => {}
    }
}

/// Parse a run of entity records (ENTITIES section or a block's body) into entities.
fn parse_entities(recs: &[(String, Vec<Tag>)], d: &mut Drawing, rx: &mut Rx) -> Vec<(Option<String>, bool, Entity)> {
    let mut out = Vec::new();
    let mut i = 0;
    while let Some((kind, tags)) = recs.get(i) {
        let t = T(tags);
        let owner = crate::dxf_ext::owner(tags);
        let paper = t.i(67) == Some(1);
        let handle = t.s(5).and_then(|h| Handle::parse_hex(&h));
        let mut kindent = entity(kind, tags);
        i += 1;
        match kind.as_str() {
            "POLYLINE" => {
                let flags = t.i(70).unwrap_or(0);
                let mut pts: Vec<(Vec3, f64, f64, f64)> = Vec::new();
                while let Some((k2, t2)) = recs.get(i) {
                    if k2 == "VERTEX" {
                        let tt = T(t2);
                        if tt.i(70).unwrap_or(0) & 16 == 0 {
                            pts.push((tt.p(10), tt.fd(42, 0.0), tt.fd(40, 0.0), tt.fd(41, 0.0)));
                        }
                        i += 1;
                    } else {
                        if k2 == "SEQEND" {
                            i += 1;
                        }
                        break;
                    }
                }
                let c = common(&t);
                let k = if flags & (8 | 16 | 64) != 0 {
                    EntityKind::Polyline3d(Polyline3d { points: pts.iter().map(|p| p.0).collect(), closed: flags & 1 != 0 })
                } else {
                    EntityKind::LwPolyline(LwPolyline {
                        vertices: pts.iter().map(|p| PolyVertex { p: p.0.xy(), bulge: p.1, start_width: p.2, end_width: p.3 }).collect(),
                        closed: flags & 1 != 0,
                        const_width: t.fd(40, 0.0).min(t.fd(41, 0.0)).max(0.0),
                        elevation: t.p(10).z,
                        plinegen: flags & 128 != 0,
                    })
                };
                kindent = Some((c, k));
            }
            "INSERT" => {
                if let (Some(x), Some(b)) = (crate::dxf_dyn::xdict(tags), t.s(2))
                    && rx.insert_xdict.len() < 1_000_000
                {
                    rx.insert_xdict.push((x, b, handle.unwrap_or(Handle(0))));
                }
                if t.i(66) == Some(1) {
                    let mut attribs = Vec::new();
                    while let Some((k2, t2)) = recs.get(i) {
                        if k2 == "ATTRIB" {
                            let tt = T(t2);
                            attribs.push(Attrib {
                                tag: tt.s(2).unwrap_or_default(),
                                text: text_from(&tt, true),
                                invisible: tt.i(70).unwrap_or(0) & 1 != 0,
                                constant: false,
                                prompt: String::new(),
                            });
                            i += 1;
                        } else {
                            if k2 == "SEQEND" {
                                i += 1;
                            }
                            break;
                        }
                    }
                    if let Some((_, EntityKind::Insert(ins))) = kindent.as_mut() {
                        ins.attribs = attribs;
                    }
                }
            }
            "SEQEND" | "VERTEX" | "ATTRIB" => continue,
            _ => {}
        }
        if let Some((c, mut k)) = kindent {
            let h = match handle {
                Some(h) => {
                    d.bump_handseed(h);
                    h
                }
                None => d.new_handle(),
            };
            entity_extras(kind, tags, h, &mut k, rx);
            out.push((owner, paper, Entity { handle: h, common: c, kind: k }));
        }
    }
    // Assign fresh handles to duplicates (hostile files).
    let mut seen = std::collections::HashSet::new();
    for (_, _, e) in &mut out {
        if !seen.insert(e.handle) {
            e.handle = d.new_handle();
            seen.insert(e.handle);
        }
    }
    out
}

fn header(tags: &[Tag], d: &mut Drawing) {
    let mut i = 0;
    while let Some(t) = tags.get(i) {
        if t.code == 9 {
            let name = t.str().trim_start_matches('$').to_ascii_uppercase();
            i += 1;
            let mut vals: Vec<&Tag> = Vec::new();
            while let Some(v) = tags.get(i) {
                if v.code == 9 {
                    break;
                }
                vals.push(v);
                i += 1;
            }
            let hv = match vals.as_slice() {
                [x, y, z] if x.code == 10 => HVal::Point(Vec3::new(x.f64(), y.f64(), z.f64())),
                [x, y] if x.code == 10 => HVal::Point(Vec3::new(x.f64(), y.f64(), 0.0)),
                [v] => match &v.value {
                    cadcraft_dxf::Value::Real(r) => HVal::Real(*r),
                    cadcraft_dxf::Value::Int(n) => HVal::Int(*n),
                    cadcraft_dxf::Value::Bool(b) => HVal::Int(i64::from(*b)),
                    other => HVal::Str(other.as_str()),
                },
                _ => continue,
            };
            d.header.set(&name, hv);
        } else {
            i += 1;
        }
    }
}

/// True when a style record carries `AcadAnnotative` xdata with the annotative flag set.
fn annotative(tags: &[Tag]) -> bool {
    let list = crate::dxf_ext::xdata_list(crate::dxf_ext::xdata(tags, "AcadAnnotative"), "AnnotativeData");
    list.iter().filter(|t| t.code == 1070).nth(1).is_some_and(|t| t.i64() != 0)
}

fn tables(tags: &[Tag], d: &mut Drawing, rx: &mut Rx) {
    let recs = records(tags);
    // Handle maps first: DIMSTYLE records refer to text styles and arrow blocks by handle.
    for (kind, tg) in &recs {
        let t = T(tg);
        let (Some(h), Some(n)) = (t.s(5), t.s(2)) else { continue };
        match kind.as_str() {
            "STYLE" => {
                rx.styles.insert(h.trim().to_ascii_uppercase(), n);
            }
            "BLOCK_RECORD" => {
                if let Some(x) = crate::dxf_dyn::xdict(tg) {
                    rx.br_xdict.insert(x, n.clone());
                }
                rx.brs.insert(h.trim().to_ascii_uppercase(), n);
            }
            _ => {}
        }
    }
    for (kind, tg) in recs {
        let t = T(&tg);
        match kind.as_str() {
            // VNCCad: the model view the drawing was saved with (*ACTIVE viewport), so it opens
            // where it was left instead of on its extents.
            "VPORT" => {
                let name = t.s(2).unwrap_or_default();
                let c = t.p(12);
                if name.eq_ignore_ascii_case("*ACTIVE")
                    && let Some(h) = t.f(40).filter(|h| h.is_finite() && *h > 0.0)
                    && c.is_finite()
                    && d.header.get("VNC_ACTIVEVIEW").is_none()
                {
                    d.header.set("VNC_ACTIVEVIEW", HVal::Point(Vec3::new(c.x, c.y, h)));
                }
            }
            "UCS" => {
                let name = t.s(2).unwrap_or_default();
                let (o, x, y) = (t.p(10), t.p(11), t.p(12));
                if !name.is_empty() && o.is_finite() && x.is_finite() && x.len() > 1e-12 && !d.ucss.iter().any(|u| u.name.eq_ignore_ascii_case(&name))
                {
                    d.ucss.push(Ucs { name, origin: o, x_axis: x, y_axis: if y.len() > 1e-12 { y } else { Vec3::new(-x.y, x.x, 0.0) } });
                }
            }
            "LAYER" => {
                let name = t.s(2).unwrap_or_default();
                if name.is_empty() {
                    continue;
                }
                let aci = t.i(62).unwrap_or(7);
                let flags = t.i(70).unwrap_or(0);
                let mut l = Layer {
                    name: name.clone(),
                    color: Color::Index(aci.unsigned_abs().clamp(1, 255) as u8),
                    linetype: t.s(6).unwrap_or_else(|| "Continuous".into()),
                    lineweight: t.i(370).map(|v| Lineweight::from_dxf(v as i16)).unwrap_or(Lineweight::Default),
                    on: aci >= 0,
                    frozen: flags & 1 != 0,
                    locked: flags & 4 != 0,
                    vp_freeze_new: flags & 2 != 0,
                    plot: t.i(290).unwrap_or(1) != 0,
                    ..Layer::default()
                };
                if let Some(tc) = t.i(420) {
                    l.color = Color::True(Rgb::from_u32(tc as u32));
                }
                // VNCCad: plot style name (STB drawings) — a handle into ACAD_PLOTSTYLENAME,
                // resolved with the objects.
                if let Some(h) = t.s(390).filter(|h| !h.trim().is_empty()) {
                    l.plot_style = format!("\u{1}{}", h.trim().to_ascii_uppercase());
                }
                match d.layer_mut(&name) {
                    Some(x) => *x = l,
                    None => d.layers.push(l),
                }
            }
            "LTYPE" => {
                let name = t.s(2).unwrap_or_default();
                if name.is_empty() || d.linetype(&name).is_some() {
                    continue;
                }
                let pattern = tg.iter().filter(|x| x.code == 49).map(|x| DashElement::dash(x.f64())).collect();
                d.linetypes.push(Linetype { name, description: t.s(3).unwrap_or_default(), pattern });
            }
            "STYLE" => {
                let name = t.s(2).unwrap_or_default();
                if name.is_empty() {
                    continue;
                }
                // 70 bit 4: vertical; 71 bits 2/4: backwards / upside down.
                let gen_flags = t.i(71).unwrap_or(0);
                let st = TextStyle {
                    name: name.clone(),
                    // TrueType styles may leave code 3 empty and name the typeface in ACAD xdata.
                    font: t
                        .s(3)
                        .filter(|f| !f.trim().is_empty())
                        .unwrap_or_else(|| crate::dxf_ext::xdata(&tg, "ACAD").iter().find(|x| x.code == 1000).map(Tag::str).unwrap_or_default()),
                    big_font: t.s(4).unwrap_or_default(),
                    height: t.fd(40, 0.0),
                    width_factor: t.fd(41, 1.0),
                    oblique: t.fd(50, 0.0).to_radians(),
                    backwards: gen_flags & 2 != 0,
                    upside_down: gen_flags & 4 != 0,
                    vertical: t.i(70).unwrap_or(0) & 4 != 0,
                    annotative: annotative(&tg),
                };
                match d.text_styles.iter_mut().find(|s| s.name.eq_ignore_ascii_case(&name)) {
                    Some(x) => *x = st,
                    None => d.text_styles.push(st),
                }
            }
            "DIMSTYLE" => {
                let name = t.s(2).unwrap_or_default();
                if name.is_empty() {
                    continue;
                }
                // Every variable with a DIMSTYLE group code; values the style can't take are
                // left at their defaults.
                let mut fields = serde_json::Map::new();
                for tag in tg.iter().take_while(|x| x.code < 1000) {
                    let Some((field, kind)) = crate::dxf_ext::dim_field(tag.code) else { continue };
                    if let Some(v) = crate::dxf_ext::decode(kind, tag, &rx.styles, &rx.brs) {
                        fields.insert(field.to_string(), v);
                    }
                }
                let mut st = DimStyle { name: name.clone(), annotative: annotative(&tg), ..DimStyle::default() };
                st.apply_fields(&fields);
                match d.dim_styles.iter_mut().find(|s| s.name.eq_ignore_ascii_case(&name)) {
                    Some(x) => *x = st,
                    None => d.dim_styles.push(st),
                }
            }
            _ => {}
        }
    }
}

/// Read a DXF file into a drawing.
pub fn read(bytes: &[u8]) -> Result<Drawing> {
    let tags = cadcraft_dxf::parse(bytes).map_err(|e| IoError::Format(e.to_string()))?;
    from_tags(tags)
}

/// VNCCad: read DXF bytes that are not needed afterwards (a DWG's DXF rendition): they are
/// freed as soon as they are parsed, so a big file doesn't hold the text and the tags at once.
pub fn read_vec(bytes: Vec<u8>) -> Result<Drawing> {
    let tags = cadcraft_dxf::parse(&bytes).map_err(|e| IoError::Format(e.to_string()))?;
    drop(bytes);
    from_tags(tags)
}

fn from_tags(tags: Vec<Tag>) -> Result<Drawing> {
    // The tags move into their sections and records instead of being copied (a big drawing's
    // tags run to gigabytes when copied twice).
    let secs = into_sections(tags);
    if secs.is_empty() {
        return Err(IoError::Format("no sections found".into()));
    }
    let mut d = Drawing::new_imperial();
    d.layouts.clear();
    let mut rx = Rx::default();
    let mut blocks: Vec<(String, Vec3, Vec<(Option<String>, bool, Entity)>, Option<String>)> = Vec::new();
    let mut layout_objs: Vec<(String, u32, String, PageSetup)> = Vec::new();
    let mut entities = Vec::new();
    let mut objs = Objects::default();
    for cadcraft_dxf::Section { name: sec_name, tags: sec_tags } in secs {
        match sec_name.as_str() {
            "HEADER" => header(&sec_tags, &mut d),
            "TABLES" => tables(&sec_tags, &mut d, &mut rx),
            "BLOCKS" => {
                let recs = into_records(sec_tags);
                let mut i = 0;
                while let Some((k, tg)) = recs.get(i) {
                    if k == "BLOCK" {
                        let t = T(tg);
                        let name = t.s(2).unwrap_or_default();
                        let base = t.p(10);
                        // External reference: flag 4, path in code 1.
                        let xref = (t.i(70).unwrap_or(0) & 4 != 0).then(|| t.s(1).unwrap_or_default());
                        let mut j = i + 1;
                        while recs.get(j).is_some_and(|(k, _)| k != "ENDBLK") {
                            j += 1;
                        }
                        let body = recs.get(i + 1..j).unwrap_or(&[]);
                        let ents = parse_entities(body, &mut d, &mut rx);
                        blocks.push((name, base, ents, xref));
                        i = j + 1;
                    } else {
                        i += 1;
                    }
                }
            }
            "ENTITIES" => entities = parse_entities(&into_records(sec_tags), &mut d, &mut rx),
            "OBJECTS" => {
                for (k, tg) in into_records(sec_tags) {
                    objs.add(&k, &tg);
                    if k == "LAYOUT" {
                        // Fields after the AcDbLayout marker (AcDbPlotSettings also has a code 1).
                        let start = tg.iter().position(|x| x.code == 100 && x.str() == "AcDbLayout").unwrap_or(0);
                        let tail = tg.get(start..).unwrap_or(&[]);
                        let t = T(tail);
                        // LAYOUT has two 330s: owner dict and the block record; take the last.
                        let br = tg.iter().rfind(|x| x.code == 330).map(Tag::str).unwrap_or_default();
                        let plot = T(tg.get(..start).unwrap_or(&[]));
                        layout_objs.push((t.s(1).unwrap_or_default(), t.i(71).unwrap_or(0) as u32, br.to_ascii_uppercase(), page_setup(&plot)));
                    }
                }
            }
            _ => {}
        }
    }
    // Layouts.
    let mut paper_block_for: HashMap<String, String> = HashMap::new();
    layout_objs.sort_by_key(|l| l.1);
    for (name, order, br, page) in &layout_objs {
        if name.eq_ignore_ascii_case("Model") {
            // Keep the model page setup (AutoCAD always writes one; plot type "layout" is
            // what older CADCraft files wrote as a placeholder).
            if page.plot_area != "layout" || !page.plot_style_table.is_empty() {
                d.model_page = Some(page.clone());
            }
            continue;
        }
        d.layouts.push(Layout { page: page.clone(), ..Layout::new(name, *order) });
        if let Some(bname) = rx.brs.get(br) {
            paper_block_for.insert(bname.to_ascii_uppercase(), name.clone());
        }
    }
    if d.layouts.is_empty() {
        d.layouts.push(Layout::new("Layout1", 1));
        paper_block_for.insert("*PAPER_SPACE".into(), "Layout1".into());
    }
    let first_layout = d.layouts.first().map(|l| l.name.clone()).unwrap_or_else(|| "Layout1".into());
    // Blocks: model/paper space blocks hold entities in newer files.
    for (name, base, ents, xref) in blocks {
        let up = name.to_ascii_uppercase();
        if up == "*MODEL_SPACE" {
            for (_, _, e) in ents {
                d.ensure_layer(&e.common.layer);
                d.model.push(e);
            }
            continue;
        }
        if up.starts_with("*PAPER_SPACE") {
            let lname = paper_block_for.get(&up).cloned().unwrap_or_else(|| first_layout.clone());
            if let Some(l) = d.layouts.iter_mut().find(|l| l.name == lname) {
                for (_, _, e) in ents {
                    l.entities.push(e);
                }
            }
            continue;
        }
        // Generated geometry we rebuild on save: table blocks, and standard arrowhead blocks
        // nothing inserts.
        if rx.table_blocks.contains(&up) || (crate::dxf_ext::is_standard_arrow(&name) && !rx.inserted.contains(&up)) {
            continue;
        }
        let mut b = Block::new(&name);
        b.base = base;
        if let Some(path) = xref {
            b.xref_path = Some(path);
        }
        for (_, _, e) in ents {
            b.entities.push(e);
        }
        d.blocks.insert(name, std::sync::Arc::new(b));
    }
    // ENTITIES section: model space, or paper space when flagged (67=1).
    for (owner, paper, e) in entities {
        d.ensure_layer(&e.common.layer);
        let owner_name = owner.and_then(|o| rx.brs.get(&o.trim().to_ascii_uppercase()).cloned()).map(|n| n.to_ascii_uppercase());
        let to_paper = paper || owner_name.as_deref().is_some_and(|n| n.starts_with("*PAPER_SPACE"));
        if to_paper {
            let lname = owner_name.and_then(|n| paper_block_for.get(&n).cloned()).unwrap_or_else(|| first_layout.clone());
            if let Some(l) = d.layouts.iter_mut().find(|l| l.name == lname) {
                l.entities.push(e);
            }
        } else {
            d.model.push(e);
        }
    }
    let imagedefs = std::mem::take(&mut objs.imagedefs);
    objs.apply(&mut d, &rx);
    resolve_image_paths(&mut d, &imagedefs);
    // Keep handles unique against the header's seed.
    let seed = d.header.str("HANDSEED", "");
    if let Some(h) = Handle::parse_hex(&seed) {
        d.bump_handseed(Handle(h.0.saturating_sub(1)));
    }
    if d.layer("0").is_none() {
        d.layers.insert(0, Layer::default());
    }
    Ok(d)
}

/// Marks an IMAGE path that still names its IMAGEDEF by handle.
const IMAGEDEF_REF: char = '\u{1}';
/// Marks a PDF underlay path that still names its PDFDEFINITION by handle.
const PDFDEF_REF: char = '\u{2}';

/// Replace IMAGEDEF handles in IMAGE paths by the file names the IMAGEDEF objects hold.
fn resolve_image_paths(d: &mut Drawing, defs: &HashMap<String, String>) {
    fn fix(store: &mut cadcraft_doc::EntityStore, defs: &HashMap<String, String>) {
        let hs: Vec<Handle> = store
            .iter()
            .filter(|e| matches!(&e.kind, EntityKind::Image(i) if i.path.starts_with([IMAGEDEF_REF, PDFDEF_REF])))
            .map(|e| e.handle)
            .collect();
        for h in hs {
            store.modify(h, |e| {
                if let EntityKind::Image(i) = &mut e.kind {
                    let pdf = i.path.starts_with(PDFDEF_REF);
                    let key = i.path.trim_start_matches([IMAGEDEF_REF, PDFDEF_REF]).to_string();
                    i.path = defs.get(&key).cloned().unwrap_or_default();
                    // A PDF page found on this computer gives the real page size.
                    if pdf
                        && let Some((_, page)) = crate::raster::pdf_parts(&i.path)
                        && let Some(b) = crate::raster::bytes(&i.path)
                        && let Some((w, h)) = crate::raster::pdf_page_size(&b, page)
                    {
                        i.size = Vec2::new((w * crate::raster::PDF_DPI / 72.0).round(), (h * crate::raster::PDF_DPI / 72.0).round());
                    }
                }
            });
        }
    }
    fix(&mut d.model, defs);
    for l in &mut d.layouts {
        fix(&mut l.entities, defs);
    }
    let names: Vec<String> = d.blocks.keys().cloned().collect();
    for n in names {
        if let Some(b) = d.blocks.get_mut(&n)
            && b.entities.iter().any(|e| matches!(&e.kind, EntityKind::Image(i) if i.path.starts_with([IMAGEDEF_REF, PDFDEF_REF])))
        {
            fix(&mut std::sync::Arc::make_mut(b).entities, defs);
        }
    }
}

/// VNCCad: an MLINESTYLE object.
fn mline_style(tags: &[Tag]) -> cadcraft_doc::MLineStyle {
    let t = T(tags);
    let mut st = cadcraft_doc::MLineStyle {
        name: t.s(2).unwrap_or_default(),
        description: t.s(3).unwrap_or_default(),
        start_angle: t.fd(51, 90.0),
        end_angle: t.fd(52, 90.0),
        elements: Vec::new(),
        ..Default::default()
    };
    st.set_flags(t.i(70).unwrap_or(0));
    // The fill colour comes before the elements (62 then 420), each element is 49, 62, 6.
    let mut in_elems = false;
    for tg in tags {
        match tg.code {
            71 => in_elems = true,
            62 if !in_elems => st.fill_color = cadcraft_color::Color::from_aci(tg.i64().clamp(0, 257) as i16),
            49 if in_elems && st.elements.len() < 16 => {
                st.elements.push(cadcraft_doc::MLineElement { offset: tg.f64(), ..Default::default() });
            }
            62 if in_elems => {
                if let Some(e) = st.elements.last_mut() {
                    e.color = cadcraft_color::Color::from_aci(tg.i64().clamp(0, 257) as i16);
                }
            }
            6 if in_elems => {
                if let Some(e) = st.elements.last_mut() {
                    e.linetype = tg.str();
                }
            }
            _ => {}
        }
    }
    if st.elements.is_empty() {
        st.elements = cadcraft_doc::MLineStyle::default().elements;
    }
    st
}

/// Non-graphical objects applied once every entity is placed.
#[derive(Default)]
struct Objects {
    /// Dictionary entry handle (upper case) → entry name.
    names: HashMap<String, String>,
    /// XRECORD handle (upper case) → its groups.
    xrecords: HashMap<String, Vec<Tag>>,
    /// TABLESTYLE objects: (handle, groups).
    table_styles: Vec<(String, Vec<Tag>)>,
    /// VNCCad: MLINESTYLE objects.
    mline_styles: Vec<Vec<Tag>>,
    /// DIMASSOC objects.
    dimassocs: Vec<Vec<Tag>>,
    /// VNCCad: GROUP objects: (handle, groups).
    groups: Vec<(String, Vec<Tag>)>,
    /// IMAGEDEF handle (upper case) → image file path.
    imagedefs: HashMap<String, String>,
    /// VNCCad: dynamic block objects.
    dynamic: crate::dxf_dyn::DynObjects,
}

const MAX_OBJECTS: usize = 1_000_000;

impl Objects {
    fn add(&mut self, kind: &str, tags: &[Tag]) {
        self.dynamic.add(kind, tags);
        let h = T(tags).s(5).map(|h| h.trim().to_ascii_uppercase()).unwrap_or_default();
        match kind {
            "IMAGEDEF" => {
                if self.imagedefs.len() < MAX_OBJECTS {
                    self.imagedefs.insert(h.clone(), T(tags).s(1).unwrap_or_default());
                }
            }
            "PDFDEFINITION" => {
                if self.imagedefs.len() < MAX_OBJECTS {
                    let t = T(tags);
                    let file = t.s(1).unwrap_or_default();
                    let page = t.s(2).and_then(|p| p.trim().parse::<usize>().ok()).unwrap_or(1);
                    // A PDF path that doesn't end in .pdf still marks the underlay as a PDF.
                    let file = if file.to_ascii_lowercase().ends_with(".pdf") { file } else { format!("{file}.pdf") };
                    self.imagedefs.insert(h.clone(), if page > 1 { format!("{file}#{page}") } else { file });
                }
            }
            "DICTIONARY" | "ACDBDICTIONARYWDFLT" => {
                let mut name: Option<String> = None;
                for t in tags {
                    match t.code {
                        3 => name = Some(t.str()),
                        350 | 360 => {
                            if let Some(n) = name.take()
                                && self.names.len() < MAX_OBJECTS
                            {
                                self.names.insert(t.str().trim().to_ascii_uppercase(), n);
                            }
                        }
                        _ => {}
                    }
                }
            }
            "XRECORD" if self.xrecords.len() < MAX_OBJECTS => {
                self.xrecords.insert(h, tags.to_vec());
            }
            "TABLESTYLE" if self.table_styles.len() < MAX_OBJECTS => self.table_styles.push((h, tags.to_vec())),
            "MLINESTYLE" if self.mline_styles.len() < 10_000 => self.mline_styles.push(tags.to_vec()),
            "DIMASSOC" if self.dimassocs.len() < MAX_OBJECTS => self.dimassocs.push(tags.to_vec()),
            "GROUP" if self.groups.len() < MAX_OBJECTS => self.groups.push((h, tags.to_vec())),
            _ => {}
        }
    }

    fn apply(self, d: &mut Drawing, rx: &Rx) {
        // VNCCad: multiline styles.
        for tags in &self.mline_styles {
            let st = mline_style(tags);
            if st.name.is_empty() {
                continue;
            }
            match d.mline_styles.iter_mut().find(|s| s.name.eq_ignore_ascii_case(&st.name)) {
                Some(x) => *x = st,
                None => d.mline_styles.push(st),
            }
        }
        // Table styles (named by their ACAD_TABLESTYLE dictionary entries).
        for (h, tags) in &self.table_styles {
            let Some(name) = self.names.get(h).filter(|n| !n.is_empty()) else { continue };
            let t = T(tags);
            let def = TableStyle::default();
            let pos = |v: f64, d: f64| if v.is_finite() && v > 0.0 { v } else { d };
            let st = TableStyle {
                name: name.clone(),
                text_height: pos(t.fd(140, def.text_height), def.text_height),
                margin: t.f(40).filter(|m| m.is_finite() && *m >= 0.0).unwrap_or(def.margin),
                title: t.i(280).unwrap_or(0) == 0,
                header: t.i(281).unwrap_or(0) == 0,
            };
            match d.table_styles.iter_mut().find(|s| s.name.eq_ignore_ascii_case(name)) {
                Some(x) => *x = st,
                None => d.table_styles.push(st),
            }
        }
        for (h, sh) in &rx.table_style_fix {
            if let Some(name) = self.names.get(sh) {
                let _ = d.modify_entity(*h, |e| {
                    if let EntityKind::Table(t) = &mut e.kind {
                        t.style = name.clone();
                    }
                });
            }
        }
        // VNCCad: groups, named by their ACAD_GROUP entries.
        for (h, tags) in &self.groups {
            let t = T(tags);
            let members: Vec<Handle> =
                tags.iter().filter(|x| x.code == 340).filter_map(|x| Handle::parse_hex(&x.str())).filter(|m| d.entity(*m).is_some()).collect();
            if members.is_empty() {
                continue;
            }
            let name = self.names.get(h).cloned().filter(|n| !n.is_empty()).unwrap_or_else(|| format!("*A{}", d.groups.len() + 1));
            if d.groups.iter().any(|g| g.name.eq_ignore_ascii_case(&name)) {
                continue;
            }
            d.groups.push(Group { name, description: t.s(300).unwrap_or_default(), selectable: t.i(71).unwrap_or(1) != 0, members });
        }
        // VNCCad: layer plot style names.
        for l in d.layers.iter_mut() {
            if let Some(h) = l.plot_style.strip_prefix('\u{1}') {
                l.plot_style = self.names.get(h).cloned().unwrap_or_default();
            }
        }
        // VNCCad settings.
        let key = self.names.iter().find(|(_, n)| n.as_str() == crate::dxf_ext::SETTINGS_KEY).map(|(h, _)| h.clone());
        if let Some(tags) = key.and_then(|k| self.xrecords.get(&k)) {
            let lines: Vec<String> = tags.iter().filter(|t| t.code == 1).map(Tag::str).collect();
            crate::dxf_ext::apply_settings(d, &lines);
        }
        // Parametric constraints and parameters.
        let key = self.names.iter().find(|(_, n)| n.as_str() == crate::dxf_ext::CONSTRAINTS_KEY).map(|(h, _)| h.clone());
        if let Some(tags) = key.and_then(|k| self.xrecords.get(&k)) {
            let mut text = String::new();
            for t in tags.iter().filter(|t| t.code == 1 || t.code == 3) {
                if text.len() > crate::dxf_ext::MAX_PAYLOAD {
                    break;
                }
                text.push_str(&t.str());
            }
            if let Some((c, p)) = crate::dxf_ext::parse_constraints(&text) {
                d.constraints = c;
                d.parametric = p;
            }
        }
        // Standard associativity, for dimensions without CADCraft's exact links.
        for tags in &self.dimassocs {
            dimassoc(d, tags);
        }
        // VNCCad: dynamic blocks (AutoCAD's objects; VNCCad's own record, read after, wins).
        crate::dxf_dyn::apply(d, &self.dynamic, &self.xrecords, &rx.br_xdict, &rx.brs, &rx.insert_xdict);
        crate::dxf_dyn::apply_clips(d, &self.dynamic, &rx.insert_xdict);
        // VNCCad: non-rectangular viewports take their boundary from the clip entity, which
        // VNCCad writes back when saving.
        for (vp, c) in &rx.vp_clips {
            let pts: Option<Vec<cadcraft_geom::Vec2>> = d.entity(*c).and_then(|e| match &e.kind {
                EntityKind::LwPolyline(p) => Some(p.vertices.iter().map(|v| v.p).collect()),
                EntityKind::Polyline3d(p) => Some(p.points.iter().map(|v| v.xy()).collect()),
                EntityKind::Circle(ci) => Some(
                    (0..96)
                        .map(|k| ci.center.xy() + cadcraft_geom::Vec2::from_angle(f64::from(k) * std::f64::consts::TAU / 96.0) * ci.radius)
                        .collect(),
                ),
                _ => None,
            });
            if let Some(pts) = pts.filter(|p| p.len() >= 3) {
                let ok = d
                    .modify_entity(*vp, |e| {
                        if let EntityKind::Viewport(v) = &mut e.kind {
                            v.clip = Some(pts);
                        }
                    })
                    .is_ok();
                if ok {
                    d.remove_entity(*c);
                }
            }
        }
        let key = self.names.iter().find(|(_, n)| n.as_str() == crate::dxf_ext::DYN_KEY).map(|(h, _)| h.clone());
        if let Some(tags) = key.and_then(|k| self.xrecords.get(&k)) {
            let mut text = String::new();
            for t in tags.iter().filter(|t| t.code == 1 || t.code == 3) {
                if text.len() > crate::dxf_ext::MAX_PAYLOAD {
                    break;
                }
                text.push_str(&t.str());
            }
            crate::dxf_ext::apply_dyn(d, &text);
        }
    }
}

/// Associativity from a DIMASSOC object (files from other writers).
fn dimassoc(d: &mut Drawing, tags: &[Tag]) {
    let start = tags.iter().position(|x| x.code == 100 && x.str() == "AcDbDimAssoc").unwrap_or(0);
    let tail = tags.get(start..).unwrap_or(&[]);
    let Some(dim_h) = tail.iter().find(|x| x.code == 330).and_then(|x| Handle::parse_hex(&x.str())) else { return };
    let Some(EntityKind::Dimension(dm)) = d.entity(dim_h).map(|e| &e.kind) else { return };
    if !dm.assoc.is_empty() {
        return;
    }
    let slots: &[&str] = match dm.kind {
        DimKind::Linear { .. } | DimKind::Aligned => &["p13", "p14"],
        DimKind::Ordinate { .. } => &["p13"],
        _ => return,
    };
    let flags = T(tail).i(90).unwrap_or(0);
    let used: Vec<&str> = slots.iter().enumerate().filter(|(i, _)| flags & (1 << i) != 0).map(|(_, s)| *s).collect();
    // Point references start at each `1 AcDbOsnapPointRef`.
    let starts: Vec<usize> = tail.iter().enumerate().filter(|(_, x)| x.code == 1).map(|(i, _)| i).take(8).collect();
    let mut links = Vec::new();
    for (k, s) in starts.iter().enumerate() {
        let Some(point) = used.get(k) else { break };
        let end = starts.get(k + 1).copied().unwrap_or(tail.len());
        let r = T(tail.get(s + 1..end).unwrap_or(&[]));
        let Some(main) = r.s(331).and_then(|h| Handle::parse_hex(&h)) else { continue };
        let other = r.s(332).and_then(|h| Handle::parse_hex(&h));
        let at = r.p(10).xy();
        if let Some(snap) = infer_snap(d, r.i(72).unwrap_or(0), main, other, at) {
            links.push(DimAssoc { point: (*point).to_string(), handle: main, snap });
        }
    }
    if !links.is_empty() {
        let _ = d.modify_entity(dim_h, |e| {
            if let EntityKind::Dimension(dm) = &mut e.kind {
                dm.assoc = links;
            }
        });
    }
}

/// A CADCraft snap from a DIMASSOC object snap type and point.
fn infer_snap(d: &Drawing, osnap: i64, main: Handle, other: Option<Handle>, at: Vec2) -> Option<AssocSnap> {
    let e = d.entity(main)?;
    Some(match osnap {
        1 | 13 => match &e.kind {
            EntityKind::Line(l) => {
                if osnap == 13 || l.a.xy().dist(at) <= l.b.xy().dist(at) {
                    AssocSnap::Start
                } else {
                    AssocSnap::End
                }
            }
            EntityKind::Arc(a) => {
                let g = cadcraft_geom::Arc::new(a.center.xy(), a.radius, a.start, a.end);
                if osnap == 13 || g.start_point().dist(at) <= g.end_point().dist(at) { AssocSnap::Start } else { AssocSnap::End }
            }
            EntityKind::LwPolyline(p) => {
                let index = p.vertices.iter().enumerate().min_by(|x, y| x.1.p.dist(at).total_cmp(&y.1.p.dist(at))).map(|(i, _)| i)?;
                AssocSnap::Vertex { index }
            }
            EntityKind::Point(_) => AssocSnap::Start,
            _ => return None,
        },
        2 => AssocSnap::Mid,
        3 | 4 => AssocSnap::Center,
        5 | 10 => match &e.kind {
            EntityKind::Circle(Circle { center, .. }) | EntityKind::Arc(Arc { center, .. }) => {
                let v = at - center.xy();
                AssocSnap::OnCircle { angle: v.y.atan2(v.x) }
            }
            _ => return None,
        },
        6 => AssocSnap::Intersection { other: other.filter(|o| d.entity(*o).is_some())? },
        _ => return None,
    })
}

/// Page setup from a LAYOUT object's AcDbPlotSettings fields (sizes and margins in mm).
fn page_setup(t: &T) -> PageSetup {
    let mut p = PageSetup::default();
    let mm = |code: i32, d: f64| {
        let v = t.fd(code, d);
        if v.is_finite() && (0.0..=100_000.0).contains(&v) { v } else { d }
    };
    let (w, h) = (mm(44, 0.0), mm(45, 0.0));
    if w > 0.0 && h > 0.0 {
        p.width_mm = w.min(h);
        p.height_mm = w.max(h);
    }
    p.margins_mm = [mm(40, p.margins_mm[0]), mm(41, p.margins_mm[1]), mm(42, p.margins_mm[2]), mm(43, p.margins_mm[3])];
    // Plot rotation 1 or 3 turns the media a quarter turn; media defined wider than tall is
    // already landscape.
    let rotated = matches!(t.i(73), Some(1 | 3));
    if w > 0.0 && h > 0.0 {
        p.landscape = rotated != (w > h);
    } else if t.i(73).is_some() {
        p.landscape = rotated;
    }
    if let Some(name) = t.s(4).filter(|n| !n.is_empty()) {
        p.paper = name.replace('_', " ");
    }
    // VNCCad: plot area, window and plot style table.
    p.plot_area = match t.i(74) {
        Some(0) => "display",
        Some(1) => "extents",
        Some(2) => "limits",
        Some(4) => "window",
        _ => "layout",
    }
    .into();
    if p.plot_area == "window" {
        let w = [t.fd(48, 0.0), t.fd(49, 0.0), t.fd(140, 0.0), t.fd(141, 0.0)];
        if w.iter().all(|v| v.is_finite()) && (w[2] - w[0]).abs() > 1e-9 && (w[3] - w[1]).abs() > 1e-9 {
            p.window = Some(w);
        } else {
            p.plot_area = "extents".into();
        }
    }
    p.plot_style_table = t.s(7).unwrap_or_default();
    p
}
