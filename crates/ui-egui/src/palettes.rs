//! Tool Sets (left) and the Layers / Properties palettes (right).

use cadcraft_color::Color;
use cadcraft_doc::EntityKind;
use egui::{Color32, Rect, Sense, Stroke, pos2, vec2};
use serde_json::{Value, json};

use crate::CadApp;
use crate::icons::{self, Icon};
use crate::theme::Tokens;

type Tool = (Icon, &'static str, &'static str);

/// Tool Sets groups: (name, large tools, small tools).
pub const DRAFTING: &[(&str, &[Tool], &[Tool])] = &[
    (
        "Draw",
        &[
            (Icon::Line, "line", "Line"),
            (Icon::Polyline, "pline", "Polyline"),
            (Icon::Circle, "circle", "Circle"),
            (Icon::Rectangle, "rectang", "Rectangle"),
        ],
        &[
            (Icon::Arc, "arc", "Arc"),
            (Icon::Spline, "spline", "Spline"),
            (Icon::XLine, "xline", "Construction Line"),
            (Icon::Ray, "ray", "Ray"),
            (Icon::Ellipse, "ellipse", "Ellipse"),
            (Icon::Polygon, "polygon", "Polygon"),
            (Icon::Point, "point.multiple", "Multiple Point"),
            (Icon::Donut, "donut", "Donut"),
            (Icon::RevCloud, "revcloud", "Revision Cloud"),
            (Icon::Region, "region", "Region"),
            (Icon::Wipeout, "wipeout", "Wipeout"),
        ],
    ),
    ("Hatch", &[(Icon::Hatch, "hatch", "Hatch"), (Icon::Gradient, "gradient", "Gradient"), (Icon::Boundary, "boundary", "Boundary")], &[]),
    (
        "Block",
        &[
            (Icon::BlockCreate, "block", "Create Block"),
            (Icon::Insert, "insert", "Insert Block"),
            (Icon::BlockEdit, "bedit", "Block Editor"),
            (Icon::AttDef, "attdef", "Define Attributes"),
        ],
        &[],
    ),
    (
        "Modify",
        &[(Icon::Move, "move", "Move")],
        &[
            (Icon::Copy, "copy", "Copy"),
            (Icon::Rotate, "rotate", "Rotate"),
            (Icon::Trim, "trim", "Trim"),
            (Icon::Fillet, "fillet", "Fillet"),
            (Icon::ArrayRect, "arrayrect", "Rectangular Array"),
            (Icon::Mirror, "mirror", "Mirror"),
            (Icon::Scale, "scale", "Scale"),
            (Icon::Extend, "extend", "Extend"),
            (Icon::Offset, "offset", "Offset"),
            (Icon::ArrayPolar, "arraypolar", "Polar Array"),
            (Icon::Stretch, "stretch", "Stretch"),
            (Icon::Chamfer, "chamfer", "Chamfer"),
            (Icon::Explode, "explode", "Explode"),
            (Icon::Break, "break", "Break"),
            (Icon::Join, "join", "Join"),
            (Icon::Erase, "erase", "Erase"),
            (Icon::Lengthen, "lengthen", "Lengthen"),
            (Icon::MatchProp, "matchprop", "Match Properties"),
        ],
    ),
    (
        "Text",
        &[(Icon::Text, "text", "Single Line Text"), (Icon::MText, "mtext", "Multiline Text")],
        &[(Icon::Table, "table", "Table"), (Icon::Search, "find", "Find and Replace")],
    ),
    // VNCCad: layer tools on the tool sets (layer manager, make current, off/isolate/freeze/lock…).
    (
        "Layers",
        &[(Icon::LayerProps, "layer", "Layer Properties (LA)"), (Icon::MakeCurrent, "laymcur", "Make Object's Layer Current")],
        &[
            (Icon::LayerMatch, "laymch", "Match Layer"),
            (Icon::LayerPrev, "layerp", "Previous Layer"),
            (Icon::LayerOff, "layoff", "Layer Off"),
            (Icon::Bulb, "layon", "Turn All Layers On"),
            (Icon::LayerIso, "layiso", "Isolate Layer"),
            (Icon::BulbOff, "layuniso", "Unisolate Layer"),
            (Icon::LayerFreeze, "layfrz", "Freeze Layer"),
            (Icon::Sun, "laythw", "Thaw All Layers"),
            (Icon::LayerLock, "laylck", "Lock Layer"),
            (Icon::Unlock, "layulk", "Unlock Layer"),
            (Icon::MakeCurrent, "laycur", "Change to Current Layer"),
        ],
    ),
    (
        "Dimension",
        &[(Icon::DimLinear, "dimlinear", "Linear"), (Icon::DimAligned, "dimaligned", "Aligned")],
        &[
            (Icon::DimRadius, "dimradius", "Radius"),
            (Icon::DimDiameter, "dimdiameter", "Diameter"),
            (Icon::DimAngular, "dimangular", "Angular"),
            (Icon::DimArc, "dimarc", "Arc Length"),
            (Icon::DimOrdinate, "dimordinate", "Ordinate"),
            (Icon::DimBaseline, "dimbaseline", "Baseline"),
            (Icon::DimContinue, "dimcontinue", "Continue"),
            (Icon::QDim, "qdim", "Quick Dimension"),
            (Icon::DimRadius, "dimjogged", "Jogged (curves)"),
            (Icon::Break, "dimbreak", "Dimension Break"),
            (Icon::DimBaseline, "dimspace", "Adjust Space"),
            (Icon::Move, "dimtedit", "Move Dimension Text"),
            (Icon::Circle, "centermark", "Center Mark"),
            (Icon::Gear, "dimstyle", "Dimension Style (D)"),
            (Icon::Gear, "mleaderstyle", "Multileader Style (MLS)"),
            (Icon::Text, "style", "Text Style (ST)"),
        ],
    ),
    (
        "Utilities",
        &[(Icon::Distance, "dist", "Distance (DI)"), (Icon::Area, "area", "Area (AA)")],
        &[
            (Icon::List, "list", "List (LI)"),
            (Icon::Measure, "measuregeom", "Measure"),
            (Icon::Erase, "purge", "Purge (PU)"),
            (Icon::Gear, "options", "Options (OP)"),
        ],
    ),
    (
        "Leader",
        &[(Icon::MLeader, "mleader", "Multileader")],
        &[
            (Icon::AddLeader, "mleaderedit", "Add Leader"),
            (Icon::RemoveLeader, "mleaderedit.remove", "Remove Leader"),
            (Icon::AlignLeaders, "mleaderalign", "Align"),
        ],
    ),
    ("Table", &[(Icon::Table, "table", "Table")], &[]),
    (
        "Parametric",
        &[(Icon::Constraint, "autoconstrain", "Auto Constrain")],
        &[
            (Icon::Coincident, "gccoincident", "Coincident"),
            (Icon::Parallel, "gcparallel", "Parallel"),
            (Icon::Perpendicular, "gcperpendicular", "Perpendicular"),
            (Icon::Horizontal, "gchorizontal", "Horizontal"),
            (Icon::Vertical, "gcvertical", "Vertical"),
            (Icon::Tangent, "gctangent", "Tangent"),
            (Icon::Concentric, "gcconcentric", "Concentric"),
            (Icon::Equal, "gcequal", "Equal"),
        ],
    ),
];

fn command_known(id: &str) -> bool {
    cadcraft_engine::find_command(id).is_some() || crate::menus::is_ui_command(id)
}

pub fn toolsets(app: &mut CadApp, ui: &mut egui::Ui) {
    let t = Tokens::get();
    egui::Panel::left("cc_toolsets").exact_size(220.0).resizable(false).frame(egui::Frame::NONE.fill(t.panel)).show(ui, |ui| {
        let r = ui.max_rect();
        let p = ui.painter().clone();
        // Tabs.
        let tab_h = 28.0;
        let mut x = r.left();
        for name in ["Drafting", "Modeling"] {
            let w = 92.0;
            let tr = Rect::from_min_size(pos2(x, r.top()), vec2(w, tab_h));
            let active = app.ui.toolset_tab == name;
            let resp = ui.interact(tr, ui.id().with(("ts", name)), Sense::click());
            p.rect_filled(tr, 0.0, if active { t.tab_active } else { t.chrome });
            p.text(
                tr.center(),
                egui::Align2::CENTER_CENTER,
                crate::i18n::tr(name),
                egui::FontId::proportional(13.5),
                if active { t.text } else { t.text_dim },
            );
            if resp.clicked() {
                app.ui.toolset_tab = name.into();
            }
            x += w;
        }
        p.rect_filled(Rect::from_min_max(pos2(x, r.top()), pos2(r.right(), r.top() + tab_h)), 0.0, t.chrome);
        let cr = Rect::from_center_size(pos2(r.right() - 14.0, r.top() + tab_h / 2.0), vec2(14.0, 14.0));
        let cresp = ui.interact(cr, ui.id().with("ts_collapse"), Sense::click());
        icons::paint(&p, cr, Icon::ChevronLeft, false);
        if cresp.on_hover_text("Collapse Tool Sets").clicked() {
            app.ui.show_toolsets = false;
        }
        let body = Rect::from_min_max(pos2(r.left(), r.top() + tab_h), r.max);
        let mut clicked: Option<&'static str> = None;
        let mut toggle_group = None;
        ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                let groups: &[(&str, &[Tool], &[Tool])] = if app.ui.toolset_tab == "Drafting" { DRAFTING } else { MODELING };
                for (name, large, small) in groups {
                    let collapsed = app.ui.collapsed_groups.iter().any(|g| g == name);
                    // Header.
                    let (hr, hresp) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::click());
                    let pp = ui.painter();
                    icons::paint(
                        pp,
                        Rect::from_center_size(pos2(hr.left() + 11.0, hr.center().y), vec2(11.0, 11.0)),
                        if collapsed { Icon::ChevronRight } else { Icon::ChevronDown },
                        false,
                    );
                    pp.text(
                        pos2(hr.left() + 22.0, hr.center().y),
                        egui::Align2::LEFT_CENTER,
                        crate::i18n::tr(name),
                        egui::FontId::proportional(12.5),
                        t.text,
                    );
                    icons::paint(pp, Rect::from_center_size(pos2(hr.right() - 12.0, hr.center().y), vec2(11.0, 11.0)), Icon::Gear, false);
                    if hresp.clicked() {
                        toggle_group = Some(name.to_string());
                    }
                    if !collapsed {
                        ui.add_space(4.0);
                        // Large icons.
                        if !large.is_empty() {
                            ui.horizontal(|ui| {
                                ui.add_space(8.0);
                                ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
                                for (icon, cmd, tip) in large.iter() {
                                    ui.add_enabled_ui(command_known(cmd), |ui| {
                                        if icons::button(ui, *icon, 40.0, crate::i18n::tr(tip), false).clicked() {
                                            clicked = Some(cmd);
                                        }
                                    });
                                }
                            });
                        }
                        // Small icons, 8 per row.
                        for row in small.chunks(8) {
                            ui.add_space(2.0);
                            ui.horizontal(|ui| {
                                ui.add_space(8.0);
                                ui.spacing_mut().item_spacing = vec2(2.0, 0.0);
                                for (icon, cmd, tip) in row.iter() {
                                    ui.add_enabled_ui(command_known(cmd), |ui| {
                                        if icons::button(ui, *icon, 23.0, crate::i18n::tr(tip), false).clicked() {
                                            clicked = Some(cmd);
                                        }
                                    });
                                }
                            });
                        }
                        ui.add_space(6.0);
                    }
                    let (sr, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
                    ui.painter().hline(sr.x_range().shrink(6.0), sr.center().y, Stroke::new(1.0, t.border));
                }
            });
        });
        if let Some(g) = toggle_group {
            if let Some(i) = app.ui.collapsed_groups.iter().position(|x| *x == g) {
                app.ui.collapsed_groups.remove(i);
            } else {
                app.ui.collapsed_groups.push(g);
            }
        }
        if let Some(c) = clicked {
            app.cmd.buffer.clear();
            app.start(c);
        }
    });
}

pub const MODELING: &[(&str, &[Tool], &[Tool])] = &[
    (
        "Primitives",
        &[(Icon::Blocks, "box", "Box"), (Icon::Circle, "cylinder", "Cylinder"), (Icon::Polygon, "pyramid", "Pyramid")],
        &[(Icon::Ellipse, "sphere", "Sphere"), (Icon::Donut, "torus", "Torus"), (Icon::Arc, "cone", "Cone")],
    ),
    (
        "Solid",
        &[(Icon::Extend, "extrude", "Extrude"), (Icon::Rotate, "revolve", "Revolve")],
        &[(Icon::Spline, "sweep", "Sweep"), (Icon::Offset, "loft", "Loft")],
    ),
    ("Boolean", &[(Icon::Join, "union", "Union"), (Icon::Trim, "subtract", "Subtract"), (Icon::Region, "intersect", "Intersect")], &[]),
    ("View", &[(Icon::Orbit, "3dorbit", "Orbit"), (Icon::ZoomExtents, "zoom.extents", "Zoom Extents")], &[]),
];

fn section_header(ui: &mut egui::Ui, title: &str) -> Rect {
    let t = Tokens::get();
    let (hr, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
    ui.painter().text(
        pos2(hr.left() + 10.0, hr.center().y),
        egui::Align2::LEFT_CENTER,
        crate::i18n::tr(title),
        egui::FontId::proportional(14.0),
        t.text,
    );
    hr
}

fn swatch(p: &egui::Painter, r: Rect, c: Color) {
    let rgb = c.resolve(Color::Index(7), Color::Index(7));
    p.rect_filled(r, 1.0, Color32::from_rgb(rgb.0, rgb.1, rgb.2));
    p.rect_stroke(r, 1.0, Stroke::new(1.0, Color32::from_gray(30)), egui::StrokeKind::Inside);
}

pub fn right_palettes(app: &mut CadApp, ui: &mut egui::Ui) {
    let t = Tokens::get();
    egui::Panel::right("cc_palettes").exact_size(300.0).resizable(false).frame(egui::Frame::NONE.fill(t.panel)).show(ui, |ui| {
        let r = ui.max_rect();
        // Palette icon tabs.
        let p = ui.painter().clone();
        let tab_h = 30.0;
        p.rect_filled(Rect::from_min_size(r.min, vec2(r.width(), tab_h)), 0.0, t.chrome);
        // VNCCad: Layers + Properties, DesignCenter, Tool Palettes.
        for (i, (icon, tip)) in [
            (Icon::Layers, "Lớp và thuộc tính"),
            (Icon::Blocks, "DesignCenter (Ctrl+2)"),
            (Icon::Hatch, "Bảng công cụ (TOOLPALETTES)"),
            (Icon::Publish, "Bộ bản vẽ (SHEETSET)"),
        ]
        .iter()
        .enumerate()
        {
            let br = Rect::from_center_size(pos2(r.left() + 30.0 + i as f32 * 52.0, r.top() + tab_h / 2.0), vec2(20.0, 20.0));
            let hit = br.expand2(vec2(14.0, 4.0));
            let resp = ui.interact(hit, ui.id().with(("paltab", i)), Sense::click()).on_hover_text(*tip);
            if app.ui.palette_tab == i as u8 {
                p.rect_filled(hit, 3.0, t.tab_active);
            }
            if resp.clicked() {
                app.ui.palette_tab = i as u8;
            }
            icons::paint(&p, br, *icon, false);
        }
        icons::paint(&p, Rect::from_center_size(pos2(r.right() - 14.0, r.top() + tab_h / 2.0), vec2(14.0, 14.0)), Icon::ChevronRight, false);
        let body = Rect::from_min_max(pos2(r.left(), r.top() + tab_h), r.max);
        ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| match app.ui.palette_tab {
            1 => crate::toolpal::designcenter(app, ui),
            3 => {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| crate::toolpal::sheet_manager(app, ui));
            }
            2 => {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| crate::toolpal::tool_palette(app, ui));
            }
            _ => {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    layers_section(app, ui);
                    ui.add_space(8.0);
                    properties_section(app, ui);
                });
            }
        });
    });
}

fn layers_section(app: &mut CadApp, ui: &mut egui::Ui) {
    let t = Tokens::get();
    section_header(ui, "Layers");
    // Layer tools row.
    let mut cmd = None;
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        ui.spacing_mut().item_spacing = vec2(3.0, 0.0);
        for (icon, c, tip) in [
            (Icon::LayerProps, "ui.dialog.layers", "Layer Properties"),
            (Icon::MakeCurrent, "laymcur", "Make Object's Layer Current"),
            (Icon::LayerMatch, "laymch", "Match Layer"),
            (Icon::LayerPrev, "layerp", "Previous Layer"),
            (Icon::LayerIso, "layiso", "Isolate"),
            (Icon::LayerOff, "layoff", "Turn Off Layer"),
            (Icon::LayerFreeze, "layfrz", "Freeze Layer"),
            (Icon::LayerLock, "laylck", "Lock Layer"),
            (Icon::Unlock, "layulk", "Unlock Layer"),
        ] {
            if icons::button(ui, icon, 26.0, tip, false).clicked() {
                cmd = Some(c);
            }
        }
    });
    if let Some(c) = cmd {
        if c.starts_with("ui.") {
            app.start(c);
        } else {
            let _ = app.run(c, json!({}));
        }
    }
    ui.add_space(4.0);
    // Current layer combo.
    let Ok(d) = app.session.doc() else { return };
    let cur = d.header.str("CLAYER", "0");
    let layers: Vec<(String, bool, bool, bool, Color)> = d.layers.iter().map(|l| (l.name.clone(), l.on, l.frozen, l.locked, l.color)).collect();
    let cur_info = layers.iter().find(|l| l.0.eq_ignore_ascii_case(&cur)).cloned();
    let mut set_current = None;
    let mut toggle: Option<(String, &str, bool)> = None;
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        let w = ui.available_width() - 10.0;
        let (rect, resp) = ui.allocate_exact_size(vec2(w, 24.0), Sense::click());
        let p = ui.painter();
        p.rect_filled(rect, 3.0, t.control);
        if let Some((name, on, frozen, locked, color)) = &cur_info {
            let mut x = rect.left() + 6.0;
            for icon in [
                if *on { Icon::Bulb } else { Icon::BulbOff },
                if *locked { Icon::Lock } else { Icon::Unlock },
                if *frozen { Icon::Snowflake } else { Icon::Sun },
            ] {
                icons::paint(p, Rect::from_min_size(pos2(x, rect.top() + 4.0), vec2(16.0, 16.0)), icon, false);
                x += 18.0;
            }
            swatch(p, Rect::from_min_size(pos2(x + 2.0, rect.top() + 7.0), vec2(10.0, 10.0)), *color);
            p.text(pos2(x + 20.0, rect.center().y), egui::Align2::LEFT_CENTER, name, crate::theme::body(), t.text);
        }
        icons::paint(p, Rect::from_center_size(pos2(rect.right() - 12.0, rect.center().y), vec2(12.0, 12.0)), Icon::ChevronDown, false);
        egui::Popup::from_toggle_button_response(&resp).width(w).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
            for (name, on, frozen, locked, color) in &layers {
                ui.horizontal(|ui| {
                    if icons::button(ui, if *on { Icon::Bulb } else { Icon::BulbOff }, 18.0, "On/Off", false).clicked() {
                        toggle = Some((name.clone(), "on", !*on));
                    }
                    if icons::button(ui, if *frozen { Icon::Snowflake } else { Icon::Sun }, 18.0, "Freeze/Thaw", false).clicked() {
                        toggle = Some((name.clone(), "frozen", !*frozen));
                    }
                    if icons::button(ui, if *locked { Icon::Lock } else { Icon::Unlock }, 18.0, "Lock/Unlock", false).clicked() {
                        toggle = Some((name.clone(), "locked", !*locked));
                    }
                    let (sr, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
                    swatch(ui.painter(), sr, *color);
                    if ui.selectable_label(name.eq_ignore_ascii_case(&cur), name).clicked() {
                        set_current = Some(name.clone());
                    }
                });
            }
        });
    });
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        let w = ui.available_width() - 10.0;
        let (rect, _) = ui.allocate_exact_size(vec2(w, 24.0), Sense::hover());
        ui.painter().rect_filled(rect, 3.0, t.control);
        ui.painter().text(
            pos2(rect.left() + 8.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            crate::i18n::tr("Unsaved Layer State"),
            crate::theme::body(),
            t.text,
        );
        icons::paint(ui.painter(), Rect::from_center_size(pos2(rect.right() - 12.0, rect.center().y), vec2(12.0, 12.0)), Icon::ChevronDown, false);
    });
    ui.add_space(4.0);
    let label = crate::i18n::tr(if app.ui.show_layer_list { "Hide Layer List" } else { "Show Layer List" });
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        let (rect, resp) = ui.allocate_exact_size(vec2(160.0, 20.0), Sense::click());
        icons::paint(
            ui.painter(),
            Rect::from_center_size(pos2(rect.left() + 7.0, rect.center().y), vec2(11.0, 11.0)),
            if app.ui.show_layer_list { Icon::ChevronDown } else { Icon::ChevronRight },
            false,
        );
        ui.painter().text(pos2(rect.left() + 20.0, rect.center().y), egui::Align2::LEFT_CENTER, label, crate::theme::body(), t.text);
        if resp.clicked() {
            app.ui.show_layer_list = !app.ui.show_layer_list;
        }
    });
    if app.ui.show_layer_list {
        ui.add_space(2.0);
        for (name, on, frozen, locked, color) in &layers {
            ui.horizontal(|ui| {
                ui.add_space(14.0);
                if icons::button(ui, if *on { Icon::Bulb } else { Icon::BulbOff }, 18.0, "On/Off", false).clicked() {
                    toggle = Some((name.clone(), "on", !*on));
                }
                if icons::button(ui, if *frozen { Icon::Snowflake } else { Icon::Sun }, 18.0, "Freeze/Thaw", false).clicked() {
                    toggle = Some((name.clone(), "frozen", !*frozen));
                }
                if icons::button(ui, if *locked { Icon::Lock } else { Icon::Unlock }, 18.0, "Lock/Unlock", false).clicked() {
                    toggle = Some((name.clone(), "locked", !*locked));
                }
                let (sr, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
                swatch(ui.painter(), sr, *color);
                if ui.selectable_label(name.eq_ignore_ascii_case(&cur), name).clicked() {
                    set_current = Some(name.clone());
                }
            });
        }
    }
    if let Some(n) = set_current {
        let _ = app.run("layer.current", json!({ "name": n }));
    }
    if let Some((n, k, v)) = toggle {
        let _ = app.run("layer.set", json!({ "name": n, k: v }));
    }
}

fn prop_row(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui)) {
    let t = Tokens::get();
    ui.horizontal(|ui| {
        let (lr, _) = ui.allocate_exact_size(vec2(118.0, 22.0), Sense::hover());
        ui.painter().text(
            pos2(lr.right() - 6.0, lr.center().y),
            egui::Align2::RIGHT_CENTER,
            crate::i18n::tr(label),
            crate::theme::body(),
            t.text_dim,
        );
        add(ui);
    });
}

fn value_box(ui: &mut egui::Ui, text: &str, combo: bool, enabled: bool) -> egui::Response {
    let t = Tokens::get();
    let w = ui.available_width() - 10.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 20.0), Sense::click());
    ui.painter().rect_filled(rect, 2.0, if enabled { t.control } else { t.panel });
    if !enabled {
        ui.painter().rect_stroke(rect, 2.0, Stroke::new(1.0, t.control), egui::StrokeKind::Inside);
    }
    ui.painter().text(
        pos2(rect.left() + 6.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        text,
        crate::theme::body(),
        if enabled { t.text } else { t.text_faint },
    );
    if combo {
        icons::paint(ui.painter(), Rect::from_center_size(pos2(rect.right() - 10.0, rect.center().y), vec2(11.0, 11.0)), Icon::ChevronDown, false);
    }
    resp
}

/// An editable numeric/text field that commits on Enter or focus loss.
fn edit_field(ui: &mut egui::Ui, id: egui::Id, value: String) -> Option<String> {
    let mut buf = ui.data_mut(|d| d.get_temp::<String>(id)).unwrap_or_else(|| value.clone());
    let w = ui.available_width() - 10.0;
    let resp = ui.add_sized([w, 20.0], egui::TextEdit::singleline(&mut buf).id(id.with("te")).font(crate::theme::body()));
    let mut out = None;
    if resp.has_focus() {
        ui.data_mut(|d| d.insert_temp(id, buf.clone()));
    } else {
        ui.data_mut(|d| d.remove::<String>(id));
    }
    if resp.lost_focus() && buf != value {
        out = Some(buf);
    }
    out
}

fn properties_section(app: &mut CadApp, ui: &mut egui::Ui) {
    let t = Tokens::get();
    let hr = section_header(ui, "Properties");
    // All | My segmented control.
    let seg = Rect::from_min_size(pos2(hr.right() - 120.0, hr.top() + 4.0), vec2(70.0, 18.0));
    ui.painter().rect_filled(seg, 3.0, t.chrome_dark);
    let half = Rect::from_min_size(seg.min, vec2(35.0, 18.0));
    ui.painter().rect_filled(if app.ui.properties_all { half } else { half.translate(vec2(35.0, 0.0)) }, 3.0, t.control);
    ui.painter().text(half.center(), egui::Align2::CENTER_CENTER, "All", crate::theme::small(), t.text);
    ui.painter().text(half.center() + vec2(35.0, 0.0), egui::Align2::CENTER_CENTER, "My", crate::theme::small(), t.text);
    let sel = app.session.selection();
    let Ok(d) = app.session.doc() else { return };
    // Selection type combo.
    let types: Vec<&'static str> = sel.iter().filter_map(|h| d.entity(*h).map(|e| e.kind.type_name())).collect();
    let header = match types.len() {
        0 => crate::i18n::tr("No selection").to_string(),
        1 => types.first().map(|s| s.to_string()).unwrap_or_default(),
        n => {
            let first = types.first().copied().unwrap_or("");
            if types.iter().all(|t| *t == first) { format!("{first} ({n})") } else { format!("All ({n})") }
        }
    };
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        value_box(ui, &header, true, !sel.is_empty());
    });
    // VNCCad: the object editor (text, attributes, table cells, viewport scale…).
    if sel.len() == 1
        && let Some(h) = sel.first().copied()
    {
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            if ui.small_button("✏ Sửa chi tiết…").on_hover_text("Hoặc kích đúp vào đối tượng").clicked() {
                ui.ctx().data_mut(|m| m.insert_temp(egui::Id::new("vnc_open_edit"), h));
            }
        });
    }
    ui.add_space(4.0);
    let h = &d.header;
    if sel.is_empty() {
        let rows: Vec<(&str, String, bool)> = vec![
            ("Color", Color::from_aci(h.i64("CECOLOR", 256) as i16).name(), true),
            ("Layer", h.str("CLAYER", "0"), true),
            ("Linetype", h.str("CELTYPE", "ByLayer"), true),
            ("Linetype scale", format!("{:.4}", h.f64("CELTSCALE", 1.0)), true),
            ("Lineweight", cadcraft_doc::Lineweight::from_dxf(h.i64("CELWEIGHT", -1) as i16).name(), true),
            ("Transparency", "ByLayer".into(), true),
            ("Thickness", format!("{:.4}", h.f64("THICKNESS", 0.0)), true),
            ("Text style", h.str("TEXTSTYLE", "Standard"), true),
            ("Dimension style", h.str("DIMSTYLE", "Standard"), true),
            ("Multileader style", h.str("CMLEADERSTYLE", "Standard"), true),
            ("Table style", h.str("CTABLESTYLE", "Standard"), true),
            ("Annotation scale", h.str("CANNOSCALE", "1:1"), true),
            ("Text height", format!("{:.4}", h.f64("TEXTSIZE", 0.2)), true),
            ("Plot style", "ByColor".into(), true),
            (
                "Plot style table",
                d.model_page
                    .as_ref()
                    .map(|p| p.plot_style_table.clone())
                    .filter(|t| !t.is_empty())
                    .unwrap_or_else(|| Some(h.str("VNCCAD_PLOTSTYLE", "")).filter(|t| !t.is_empty()).unwrap_or_else(|| "None".into())),
                true,
            ),
            ("Plot style attached to", "Model".into(), false),
            ("Plot table type", "Not available".into(), false),
        ];
        let layers: Vec<String> = d.layers.iter().map(|l| l.name.clone()).collect();
        let mut action: Option<(&str, Value)> = None;
        for (label, val, en) in rows {
            prop_row(ui, label, |ui| match label {
                "Color" => {
                    ui.menu_button(format!("■ {val}"), |ui| {
                        for (n, c) in [
                            ("ByLayer", 256),
                            ("ByBlock", 0),
                            ("Red", 1),
                            ("Yellow", 2),
                            ("Green", 3),
                            ("Cyan", 4),
                            ("Blue", 5),
                            ("Magenta", 6),
                            ("White", 7),
                        ] {
                            if ui.button(n).clicked() {
                                action = Some(("color", json!({ "color": c })));
                                ui.close();
                            }
                        }
                    });
                }
                "Layer" => {
                    ui.menu_button(val.clone(), |ui| {
                        for l in &layers {
                            if ui.button(l).clicked() {
                                action = Some(("layer.current", json!({ "name": l })));
                                ui.close();
                            }
                        }
                    });
                }
                "Text height" => {
                    if let Some(v) = edit_field(ui, ui.id().with("cur_textsize"), val.clone())
                        && let Ok(f) = v.trim().parse::<f64>()
                    {
                        action = Some(("setvar", json!({ "name": "TEXTSIZE", "value": f })));
                    }
                }
                "Linetype scale" => {
                    if let Some(v) = edit_field(ui, ui.id().with("cur_celtscale"), val.clone())
                        && let Ok(f) = v.trim().parse::<f64>()
                    {
                        action = Some(("setvar", json!({ "name": "CELTSCALE", "value": f })));
                    }
                }
                _ => {
                    value_box(ui, &val, en, en);
                }
            });
        }
        // VNCCad: working inside a viewport (MSPACE): its scale, lock and view here too.
        let active = app.session.state().ok().and_then(|st| st.active_viewport());
        if let Some((vh, v)) = active {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover());
            ui.painter().rect_filled(r.shrink2(vec2(6.0, 1.0)), 2.0, t.chrome_dark);
            ui.painter().text(
                pos2(r.left() + 12.0, r.center().y),
                egui::Align2::LEFT_CENTER,
                "Khung nhìn đang làm việc",
                crate::theme::small(),
                t.text_dim,
            );
            if let Some(p) = viewport_rows(ui, vh, &v) {
                action = Some(("vpprops", p));
            }
        }
        if let Some((c, p)) = action {
            let _ = app.run(c, p);
        }
        return;
    }
    // Selected objects: common + geometry for a single object.
    let first = sel.first().and_then(|h| d.entity(*h)).map(|e| (**e).clone());
    let Some(e) = first else { return };
    let same = |f: &dyn Fn(&cadcraft_doc::Entity) -> String| -> String {
        let vals: Vec<String> = sel.iter().filter_map(|h| d.entity(*h)).map(|e| f(e)).collect();
        match vals.first() {
            Some(v0) if vals.iter().all(|v| v == v0) => v0.clone(),
            _ => "*VARIES*".into(),
        }
    };
    let color = same(&|e| e.common.color.name());
    let layer = same(&|e| e.common.layer.clone());
    let linetype = same(&|e| e.common.linetype.clone());
    let lts = same(&|e| format!("{:.4}", e.common.ltscale));
    let lw = same(&|e| e.common.lineweight.name());
    let layers: Vec<String> = d.layers.iter().map(|l| l.name.clone()).collect();
    let linetypes: Vec<String> = d.linetypes.iter().map(|l| l.name.clone()).collect();
    let ids: Vec<String> = sel.iter().map(|h| h.hex()).collect();
    let mut set: Option<Value> = None;
    let mut dyn_set: Option<(String, String, Value)> = None;
    let mut vp_set: Option<Value> = None;
    let group = |ui: &mut egui::Ui, title: &str| {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover());
        ui.painter().rect_filled(r.shrink2(vec2(6.0, 1.0)), 2.0, t.chrome_dark);
        ui.painter().text(pos2(r.left() + 12.0, r.center().y), egui::Align2::LEFT_CENTER, title, crate::theme::small(), t.text_dim);
    };
    group(ui, "General");
    prop_row(ui, "Color", |ui| {
        ui.menu_button(format!("■ {color}"), |ui| {
            for (n, c) in [
                ("ByLayer", 256),
                ("ByBlock", 0),
                ("Red", 1),
                ("Yellow", 2),
                ("Green", 3),
                ("Cyan", 4),
                ("Blue", 5),
                ("Magenta", 6),
                ("White", 7),
                ("Color 8", 8),
                ("Color 9", 9),
            ] {
                if ui.button(n).clicked() {
                    set = Some(json!({ "handles": ids, "color": c }));
                    ui.close();
                }
            }
        });
    });
    prop_row(ui, "Layer", |ui| {
        ui.menu_button(layer.clone(), |ui| {
            for l in &layers {
                if ui.button(l).clicked() {
                    set = Some(json!({ "handles": ids, "layer": l }));
                    ui.close();
                }
            }
        });
    });
    prop_row(ui, "Linetype", |ui| {
        ui.menu_button(linetype.clone(), |ui| {
            for l in std::iter::once("ByLayer".to_string())
                .chain(std::iter::once("ByBlock".to_string()))
                .chain(linetypes.iter().filter(|l| !["ByLayer", "ByBlock"].contains(&l.as_str())).cloned())
            {
                if ui.button(&l).clicked() {
                    set = Some(json!({ "handles": ids, "linetype": l }));
                    ui.close();
                }
            }
        });
    });
    prop_row(ui, "Linetype scale", |ui| {
        if let Some(v) = edit_field(ui, ui.id().with(("lts", &ids)), lts.clone())
            && let Ok(f) = v.trim().parse::<f64>()
        {
            set = Some(json!({ "handles": ids, "ltscale": f }));
        }
    });
    prop_row(ui, "Lineweight", |ui| {
        ui.menu_button(lw.clone(), |ui| {
            if ui.button("ByLayer").clicked() {
                set = Some(json!({ "handles": ids, "lineweight": "ByLayer" }));
                ui.close();
            }
            for v in cadcraft_doc::Lineweight::STANDARD {
                if ui.button(format!("{:.2} mm", f64::from(v) / 100.0)).clicked() {
                    set = Some(json!({ "handles": ids, "lineweight": f64::from(v) / 100.0 }));
                    ui.close();
                }
            }
        });
    });
    prop_row(ui, "Transparency", |ui| {
        value_box(ui, "ByLayer", true, true);
    });
    if sel.len() == 1 {
        group(ui, "Geometry");
        let num = |ui: &mut egui::Ui, label: &str, key: &str, v: f64, set: &mut Option<Value>, ids: &Vec<String>| {
            prop_row(ui, label, |ui| {
                if let Some(s) = edit_field(ui, ui.id().with((key, ids)), format!("{v:.4}"))
                    && let Ok(f) = s.trim().parse::<f64>()
                {
                    *set = Some(json!({ "handles": ids, key: f }));
                }
            });
        };
        match &e.kind {
            EntityKind::Line(l) => {
                let fixed = |ui: &mut egui::Ui, label: &str, v: f64| {
                    prop_row(ui, label, |ui| {
                        value_box(ui, &format!("{v:.4}"), false, true);
                    })
                };
                prop_row(ui, "Start X", |ui| {
                    if let Some(s) = edit_field(ui, ui.id().with(("sx", &ids)), format!("{:.4}", l.a.x))
                        && let Ok(f) = s.trim().parse::<f64>()
                    {
                        set = Some(json!({ "handles": ids, "start": [f, l.a.y] }));
                    }
                });
                prop_row(ui, "Start Y", |ui| {
                    if let Some(s) = edit_field(ui, ui.id().with(("sy", &ids)), format!("{:.4}", l.a.y))
                        && let Ok(f) = s.trim().parse::<f64>()
                    {
                        set = Some(json!({ "handles": ids, "start": [l.a.x, f] }));
                    }
                });
                prop_row(ui, "End X", |ui| {
                    if let Some(s) = edit_field(ui, ui.id().with(("ex", &ids)), format!("{:.4}", l.b.x))
                        && let Ok(f) = s.trim().parse::<f64>()
                    {
                        set = Some(json!({ "handles": ids, "end": [f, l.b.y] }));
                    }
                });
                prop_row(ui, "End Y", |ui| {
                    if let Some(s) = edit_field(ui, ui.id().with(("ey", &ids)), format!("{:.4}", l.b.y))
                        && let Ok(f) = s.trim().parse::<f64>()
                    {
                        set = Some(json!({ "handles": ids, "end": [l.b.x, f] }));
                    }
                });
                let dlt = l.b.xy() - l.a.xy();
                fixed(ui, "Delta X", dlt.x);
                fixed(ui, "Delta Y", dlt.y);
                fixed(ui, "Length", dlt.len());
                fixed(ui, "Angle", dlt.angle().to_degrees());
            }
            EntityKind::Circle(c) => {
                num(ui, "Center X", "cx", c.center.x, &mut set, &ids);
                num(ui, "Center Y", "cy", c.center.y, &mut set, &ids);
                num(ui, "Radius", "radius", c.radius, &mut set, &ids);
                num(ui, "Diameter", "diameter", c.radius * 2.0, &mut set, &ids);
                prop_row(ui, "Circumference", |ui| {
                    value_box(ui, &format!("{:.4}", c.radius * std::f64::consts::TAU), false, true);
                });
                prop_row(ui, "Area", |ui| {
                    value_box(ui, &format!("{:.4}", c.radius * c.radius * std::f64::consts::PI), false, true);
                });
                if let Some(v) = &mut set
                    && let Some(o) = v.as_object_mut()
                {
                    if let Some(x) = o.remove("cx") {
                        o.insert("center".into(), json!([x, c.center.y]));
                    }
                    if let Some(y) = o.remove("cy") {
                        o.insert("center".into(), json!([c.center.x, y]));
                    }
                }
            }
            EntityKind::Viewport(v) => {
                vp_set = viewport_rows(ui, e.handle, v);
            }
            EntityKind::Arc(a) => {
                num(ui, "Radius", "radius", a.radius, &mut set, &ids);
                num(ui, "Start angle", "startAngle", a.start.to_degrees(), &mut set, &ids);
                num(ui, "End angle", "endAngle", a.end.to_degrees(), &mut set, &ids);
            }
            EntityKind::Text(tx) => {
                prop_row(ui, "Contents", |ui| {
                    if let Some(s) = edit_field(ui, ui.id().with(("txt", &ids)), tx.value.clone()) {
                        set = Some(json!({ "handles": ids, "text": s }));
                    }
                });
                num(ui, "Height", "height", tx.height, &mut set, &ids);
                num(ui, "Rotation", "rotation", tx.rotation.to_degrees(), &mut set, &ids);
                num(ui, "Width factor", "widthFactor", tx.width_factor, &mut set, &ids);
            }
            EntityKind::MText(tx) => {
                prop_row(ui, "Contents", |ui| {
                    if let Some(s) = edit_field(ui, ui.id().with(("mtxt", &ids)), tx.contents.clone()) {
                        set = Some(json!({ "handles": ids, "text": s }));
                    }
                });
                num(ui, "Text height", "height", tx.height, &mut set, &ids);
                num(ui, "Defined width", "width", tx.width, &mut set, &ids);
            }
            // VNCCad: multileader — text, arrowhead size and an overall scale.
            EntityKind::MLeader(ml) => {
                if let Some(tx) = &ml.text {
                    prop_row(ui, "Contents", |ui| {
                        if let Some(s) = edit_field(ui, ui.id().with(("mltxt", &ids)), tx.contents.replace("\\P", "\n")) {
                            set = Some(json!({ "handles": ids, "text": s }));
                        }
                    });
                    num(ui, "Text height", "height", tx.height, &mut set, &ids);
                }
                num(ui, "Arrow size", "arrowSize", ml.arrow_size, &mut set, &ids);
                num(ui, "Overall scale", "scaleBy", 1.0, &mut set, &ids);
                prop_row(ui, "Style", |ui| {
                    value_box(ui, &ml.style, true, true);
                });
            }
            EntityKind::LwPolyline(pl) => {
                num(ui, "Global width", "width", pl.const_width, &mut set, &ids);
                let g = cadcraft_geom::Polyline { vertices: pl.vertices.clone(), closed: pl.closed };
                prop_row(ui, "Length", |ui| {
                    value_box(ui, &format!("{:.4}", g.len()), false, true);
                });
                // VNCCad: area of open polylines too (as if closed), like AutoCAD.
                let area = cadcraft_geom::Polyline { vertices: pl.vertices.clone(), closed: true }.area().abs();
                prop_row(ui, "Area", |ui| {
                    value_box(ui, &format!("{area:.4}"), false, true);
                });
                prop_row(ui, "Closed", |ui| {
                    let mut c = pl.closed;
                    let label = if c { "Yes" } else { "No" };
                    if ui.checkbox(&mut c, label).changed() {
                        set = Some(json!({ "handles": ids, "closed": c }));
                    }
                });
            }
            EntityKind::Hatch(hh) => {
                prop_row(ui, "Pattern", |ui| {
                    ui.menu_button(hh.pattern.clone(), |ui| {
                        for pat in cadcraft_doc::library::standard_patterns() {
                            if ui.button(pat.name).clicked() {
                                set = Some(json!({ "handles": ids, "pattern": pat.name }));
                                ui.close();
                            }
                        }
                    });
                });
                num(ui, "Scale", "scale", hh.scale, &mut set, &ids);
                num(ui, "Angle", "angle", hh.angle.to_degrees(), &mut set, &ids);
                // VNCCad: hatch area (islands subtracted) and boundary length.
                let (area, perim) = cadcraft_engine::cmd::round3::hatch_area(hh);
                prop_row(ui, "Area", |ui| {
                    value_box(ui, &format!("{area:.4}"), false, true);
                });
                prop_row(ui, "Perimeter", |ui| {
                    value_box(ui, &format!("{perim:.4}"), false, true);
                });
            }
            EntityKind::Dimension(dm) => {
                prop_row(ui, "Text override", |ui| {
                    if let Some(s) = edit_field(ui, ui.id().with(("dimtxt", &ids)), dm.text.clone()) {
                        set = Some(json!({ "handles": ids, "textOverride": s }));
                    }
                });
                prop_row(ui, "Dim style", |ui| {
                    value_box(ui, &dm.style, true, true);
                });
            }
            EntityKind::Insert(i) => {
                prop_row(ui, "Name", |ui| {
                    value_box(ui, &i.block, false, true);
                });
                num(ui, "Rotation", "rotation", i.rotation.to_degrees(), &mut set, &ids);
                num(ui, "Scale", "scale", i.scale.x, &mut set, &ids);
                // VNCCad: dynamic block properties.
                let handle = e.handle.hex();
                if let Ok(list) = app.session.execute("dynprop.list", &json!({ "handle": handle })) {
                    group(ui, "Dynamic block");
                    prop_row(ui, "Definition", |ui| {
                        value_box(ui, list["block"].as_str().unwrap_or(""), false, true);
                    });
                    for pr in list["properties"].as_array().cloned().unwrap_or_default() {
                        let name = pr["name"].as_str().unwrap_or("").to_string();
                        let value = pr["value"].as_str().unwrap_or("").to_string();
                        prop_row(ui, &name, |ui| match pr["kind"].as_str() {
                            Some("visibility") => {
                                ui.menu_button(value.clone(), |ui| {
                                    for st in pr["states"].as_array().cloned().unwrap_or_default() {
                                        let st = st.as_str().unwrap_or("").to_string();
                                        if ui.button(&st).clicked() {
                                            dyn_set = Some((handle.clone(), name.clone(), json!(st)));
                                            ui.close();
                                        }
                                    }
                                });
                            }
                            Some("flip") => {
                                let mut on = value == "Lật";
                                if ui.checkbox(&mut on, "").changed() {
                                    dyn_set = Some((handle.clone(), name.clone(), json!(on)));
                                }
                            }
                            _ => {
                                if let Some(v) = edit_field(ui, ui.id().with(("dyn", &handle, &name)), value.clone()) {
                                    dyn_set = Some((handle.clone(), name.clone(), json!(v)));
                                }
                            }
                        });
                    }
                }
            }
            _ => {}
        }
    }
    if let Some(p) = set {
        let _ = app.run("properties.set", p);
    }
    if let Some(p) = vp_set {
        let _ = app.run("vpprops", p);
    }
    if let Some((h, name, value)) = dyn_set {
        let _ = app.run("dynprop", json!({ "handle": h, "name": name, "value": value }));
    }
}

/// VNCCad: the Viewport rows of the Properties palette (a selected viewport, or the one being
/// worked in after a double-click). Returns parameters for `viewport.set`.
fn viewport_rows(ui: &mut egui::Ui, h: cadcraft_doc::Handle, v: &cadcraft_doc::Viewport) -> Option<Value> {
    let ids = vec![h.hex()];
    let mut out: Option<Value> = None;
    let k = v.view_height / v.height.max(1e-12);
    let scale_txt = {
        let r = (k * 1e4).round() / 1e4;
        if (r - r.round()).abs() < 1e-9 { format!("1:{}", r.round() as i64) } else { format!("1:{r}") }
    };
    prop_row(ui, "Display locked", |ui| {
        let mut on = v.locked;
        let label = if on { "Yes" } else { "No" };
        if ui.checkbox(&mut on, label).changed() {
            out = Some(json!({ "handles": ids, "locked": on }));
        }
    });
    prop_row(ui, "Standard scale", |ui| {
        ui.menu_button(scale_txt.clone(), |ui| {
            for n in [1.0, 2.0, 5.0, 10.0, 20.0, 25.0, 50.0, 100.0, 200.0, 250.0, 500.0, 1000.0, 2000.0, 2500.0, 5000.0, 10000.0] {
                if ui.button(format!("1:{n}")).clicked() {
                    out = Some(json!({ "handles": ids, "scale": n }));
                    ui.close();
                }
            }
        });
    });
    prop_row(ui, "Custom scale", |ui| {
        if let Some(t) = edit_field(ui, ui.id().with(("vpscale", h.0)), scale_txt.clone()) {
            out = Some(json!({ "handles": ids, "scale": t }));
        }
    });
    let mut num = |ui: &mut egui::Ui, label: &str, key: &str, val: f64, make: &dyn Fn(f64) -> Value| {
        prop_row(ui, label, |ui| {
            if let Some(t) = edit_field(ui, ui.id().with((key, h.0)), format!("{val:.4}"))
                && let Ok(f) = t.trim().replace(',', ".").parse::<f64>()
            {
                let mut p = make(f);
                if let Some(o) = p.as_object_mut() {
                    o.insert("handles".into(), json!(ids));
                }
                out = Some(p);
            }
        });
    };
    let (vc, c) = (v.view_center, v.center);
    num(ui, "View center X", "vcx", vc.x, &|f| json!({ "viewCenter": [f, vc.y] }));
    num(ui, "View center Y", "vcy", vc.y, &|f| json!({ "viewCenter": [vc.x, f] }));
    num(ui, "Center X", "vpcx", c.x, &|f| json!({ "center": [f, c.y] }));
    num(ui, "Center Y", "vpcy", c.y, &|f| json!({ "center": [c.x, f] }));
    num(ui, "Width", "vpw", v.width, &|f| json!({ "width": f }));
    num(ui, "Height", "vph", v.height, &|f| json!({ "height": f }));
    prop_row(ui, "Clipped", |ui| {
        value_box(ui, if v.clip.is_some() { "Yes" } else { "No" }, false, true);
    });
    out
}
