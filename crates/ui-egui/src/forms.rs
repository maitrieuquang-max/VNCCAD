//! VNCCad: parameter dialogs of the drawing generators (MCNDH, VNCAU, THEPDAM, THEPBE) with a
//! live preview. The fields come from the engine ([`cadcraft_engine::cmd::forms`]); the preview
//! is the command run in a scratch drawing, drawn into the dialog; OK runs the command in the
//! drawing (one undo step) and zooms to the result.

use cadcraft_engine::cmd::forms::{self, Form, Kind};
use cadcraft_render::Options;
use cadcraft_render::raster::{RasterOptions, View};
use egui::{Color32, Sense, vec2};
use serde_json::{Value, json};

use crate::CadApp;

pub struct FormDlg {
    form: Form,
    values: Vec<String>,
    /// Parameters of the preview on show, its drawing and the problems found.
    shown: Option<Value>,
    list: Option<cadcraft_render::DisplayList>,
    /// The preview as an image (drawn on the CPU, so that tens of thousands of hatch lines cost
    /// nothing in the window) and its texture once uploaded.
    image: Option<egui::ColorImage>,
    tex: Option<egui::TextureHandle>,
    problems: Vec<String>,
    error: Option<String>,
}

impl FormDlg {
    /// The dialog for `id`, if that command has a form.
    pub fn new(id: &str) -> Option<FormDlg> {
        let form = forms::form(id)?;
        let values = form.defaults();
        Some(FormDlg { form, values, shown: None, list: None, image: None, tex: None, problems: Vec::new(), error: None })
    }

    /// Redraw the preview when the parameters changed.
    fn refresh(&mut self) {
        let (p, problems) = forms::params(&self.form, &self.values);
        self.problems = problems;
        if self.shown.as_ref() == Some(&p) {
            return;
        }
        match forms::preview(&self.form, &p) {
            Ok(s) => {
                self.list = s.doc().ok().map(|d| cadcraft_render::build(d, &cadcraft_doc::Space::Model, &Options::default()));
                self.image = self.list.as_ref().and_then(|l| raster(l, PREVIEW.0, PREVIEW.1));
                self.tex = None;
                self.error = None;
            }
            Err(e) => {
                self.list = None;
                self.image = None;
                self.tex = None;
                self.error = Some(e.to_string());
            }
        }
        self.shown = Some(p);
    }
}

/// Preview size in pixels (drawn at twice the size shown, for sharp lines).
const PREVIEW: (u32, u32) = (880, 800);

/// The display list fitted into a `w`×`h` image.
fn raster(l: &cadcraft_render::DisplayList, w: u32, h: u32) -> Option<egui::ColorImage> {
    let b = l.bounds;
    if b.is_empty() || !b.min.is_finite() || !b.max.is_finite() {
        return None;
    }
    let view = View::fit(&b, w, h, 0.04);
    // tiny-skia's anti-aliased hairlines trip a debug assertion on some off-image lines (harmless
    // in release builds): anti-alias only there.
    let pm = cadcraft_render::raster::render(l, &view, &RasterOptions { antialias: !cfg!(debug_assertions), ..RasterOptions::default() })?;
    Some(egui::ColorImage::from_rgba_premultiplied([w as usize, h as usize], pm.data()))
}

pub fn dialog(app: &mut CadApp, ctx: &egui::Context) {
    let Some(mut dlg) = app.vd.form.take() else { return };
    dlg.refresh();
    let mut open = true;
    let mut ok = false;
    let mut cancel = false;
    egui::Window::new(format!("{} ({})", dlg.form.title, dlg.form.command.to_ascii_uppercase()))
        .id(egui::Id::new("vnc_form"))
        .open(&mut open)
        .resizable(false)
        .pivot(egui::Align2::CENTER_CENTER)
        .default_pos(ctx.content_rect().center())
        .show(ctx, |ui| {
            // A fixed body: fields on the left, the preview on the right, buttons under both.
            ui.allocate_ui_with_layout(vec2(860.0, 480.0), egui::Layout::left_to_right(egui::Align::Min), |ui| {
                ui.set_height(480.0);
                // Fields, grouped by section.
                ui.vertical(|ui| {
                    ui.set_width(380.0);
                    egui::ScrollArea::vertical().max_height(470.0).show(ui, |ui| {
                        let mut section = "";
                        let groups_off: Vec<&str> = dlg
                            .form
                            .fields
                            .iter()
                            .zip(&dlg.values)
                            .filter(|(f, v)| matches!(f.kind, Kind::Group { .. }) && v.as_str() != "true")
                            .map(|(f, _)| f.key)
                            .collect();
                        for (i, f) in dlg.form.fields.iter().enumerate() {
                            if f.section != section {
                                section = f.section;
                                ui.add_space(4.0);
                                ui.strong(section);
                            }
                            let Some(v) = dlg.values.get_mut(i) else { continue };
                            let disabled = groups_off.iter().any(|g| f.key.strip_prefix(g).is_some_and(|r| r.starts_with('.')));
                            ui.add_enabled_ui(!disabled, |ui| {
                                ui.horizontal(|ui| match f.kind {
                                    Kind::Bool { .. } | Kind::Group { .. } => {
                                        let mut b = v.as_str() == "true";
                                        if ui.checkbox(&mut b, f.label).changed() {
                                            *v = b.to_string();
                                        }
                                    }
                                    _ => {
                                        ui.add_sized(vec2(220.0, 20.0), egui::Label::new(f.label).truncate());
                                        let w = if matches!(f.kind, Kind::Text { .. } | Kind::List { .. }) { 130.0 } else { 80.0 };
                                        ui.add(egui::TextEdit::singleline(v).desired_width(w));
                                        if !f.unit.is_empty() {
                                            ui.label(f.unit);
                                        }
                                    }
                                });
                            });
                        }
                    });
                });
                ui.separator();
                // Preview.
                ui.vertical(|ui| {
                    let size = vec2(440.0, 400.0);
                    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                    let painter = ui.painter_at(rect);
                    painter.rect_filled(rect, 4.0, Color32::from_rgb(33, 40, 48));
                    if let Some(e) = &dlg.error {
                        painter.text(rect.center(), egui::Align2::CENTER_CENTER, e, egui::FontId::proportional(13.0), Color32::LIGHT_RED);
                    } else if let Some(img) = &dlg.image {
                        let tex = dlg.tex.get_or_insert_with(|| ui.ctx().load_texture("vnc_form_preview", img.clone(), egui::TextureOptions::LINEAR));
                        let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                        painter.image(tex.id(), rect, uv, Color32::WHITE);
                    }
                    for p in dlg.problems.iter().take(4) {
                        ui.colored_label(Color32::from_rgb(230, 170, 60), p);
                    }
                });
            });
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button("Mặc định").clicked() {
                    dlg.values = dlg.form.defaults();
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Hủy").clicked() {
                        cancel = true;
                    }
                    if ui.add_enabled(dlg.error.is_none(), egui::Button::new("Vẽ vào bản vẽ")).clicked() {
                        ok = true;
                    }
                });
            });
        });
    if ok {
        let (p, _) = forms::params(&dlg.form, &dlg.values);
        if app.run(dlg.form.command, p).is_ok() {
            let _ = app.session.execute("zoom", &json!({ "extents": true }));
            return;
        }
    }
    if open && !cancel {
        app.vd.form = Some(dlg);
    }
}

/// Values a test (or the self test) can type into the open dialog.
pub fn set_value(app: &mut CadApp, key: &str, value: &str) -> bool {
    let Some(d) = app.vd.form.as_mut() else { return false };
    match d.form.fields.iter().position(|f| f.key == key).and_then(|i| d.values.get_mut(i)) {
        Some(v) => {
            *v = value.to_string();
            true
        }
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_follows_the_values() {
        let mut d = FormDlg::new("mcndh").unwrap();
        d.refresh();
        let n0 = d.list.as_ref().unwrap().prims.len();
        assert!(n0 > 0 && d.error.is_none());
        let img = d.image.as_ref().unwrap();
        assert_eq!(img.size, [PREVIEW.0 as usize, PREVIEW.1 as usize]);
        // Something other than the background was drawn.
        assert!(img.pixels.iter().any(|p| *p != img.pixels[0]));
        let at = d.form.fields.iter().position(|f| f.key == "height").unwrap();
        d.values[at] = "-2".into();
        d.refresh();
        assert_ne!(d.shown.as_ref().unwrap()["height"], json!(1.5));
        assert!(d.list.is_some());
        assert!(FormDlg::new("line").is_none());
    }
}
