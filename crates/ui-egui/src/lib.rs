//! The CADCraft egui front end.
//!
//! A thin shell over [`cadcraft_engine::Session`]: panels read engine state and act through
//! commands (`app.run(id, params)`) or the command line (`app.cmdline(text)`). Nothing here owns
//! drawing data. The layout follows the familiar CAD desktop: title and tool bar, file tabs,
//! Tool Sets on the left, the drawing area with its command line, Layers and Properties on the
//! right, layout tabs and drafting toggles in the status bar.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]
#![forbid(unsafe_code)]

pub mod aichat;
pub mod autosave;
pub mod canvas;
pub mod chrome;
pub mod cmdline;
pub mod control;
pub mod credits;
pub mod dcl_ui;
pub mod dialogs;
pub mod dyninput;
pub mod forms;
pub mod gpu;
pub mod i18n;
pub mod icons;
pub mod inplace;
pub mod layers;
pub mod menus;
pub mod openbg;
pub mod opts;
pub mod otrack;
pub mod palettes;
pub mod parametric;
pub mod quick;
pub mod selftest;
pub mod theme;
pub mod toolpal;
pub mod vdlg;

use std::sync::mpsc::Receiver;

use cadcraft_engine::Session;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub use cadcraft_ai as ai;
pub use control::{ControlRequest, ControlResponse};

/// Persisted UI state (serde, so automation can read and set it).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct UiState {
    /// VNCCad: the road / bridge tools dialog (profile, sections, quantities, layers).
    #[serde(skip)]
    pub road: Option<RoadDialog>,
    /// VNCCad: the "Kết nối Claude" dialog is showing; the last message it shows.
    #[serde(skip)]
    pub claude_dialog: bool,
    #[serde(skip)]
    pub claude_msg: String,
    /// VNCCad: the "attach an open drawing as a reference" chooser is showing.
    #[serde(skip)]
    pub xattach_pick: bool,
    pub show_toolsets: bool,
    pub show_palettes: bool,
    pub show_toolbar: bool,
    pub show_file_tabs: bool,
    pub show_status_bar: bool,
    pub show_command_line: bool,
    pub show_viewcube: bool,
    pub show_ucs_icon: bool,
    pub show_layer_list: bool,
    /// "Drafting" or "Modeling".
    pub toolset_tab: String,
    pub collapsed_groups: Vec<String>,
    pub properties_all: bool,
    /// Show an in-window menu bar (platforms without a native menu bar, or on request).
    pub in_window_menu: bool,
    pub start_tab: bool,
    pub dialog: Option<String>,
    pub history_lines: usize,
    /// VNCCad: right palette tab: 0 layers + properties, 1 DesignCenter, 2 tool palette.
    pub palette_tab: u8,
}

impl Default for UiState {
    fn default() -> Self {
        UiState {
            road: None,
            claude_dialog: false,
            claude_msg: String::new(),
            xattach_pick: false,
            show_toolsets: true,
            show_palettes: true,
            show_toolbar: true,
            show_file_tabs: true,
            show_status_bar: true,
            show_command_line: true,
            show_viewcube: true,
            show_ucs_icon: true,
            show_layer_list: false,
            toolset_tab: "Drafting".into(),
            collapsed_groups: Vec::new(),
            properties_all: true,
            in_window_menu: !cfg!(target_os = "macos"),
            start_tab: false,
            dialog: None,
            history_lines: 3,
            palette_tab: 0,
        }
    }
}

/// Host services (file pickers, clipboard) injected by the app so this crate stays portable.
#[derive(Default)]
pub struct Services {
    pub pick_open: Option<Box<dyn Fn() -> Option<String>>>,
    pub pick_save: Option<Box<dyn Fn(&str) -> Option<String>>>,
    /// VNCCad web: ask the browser for a file. The host delivers the chosen file later through
    /// [`CadApp::open_bytes`] (browser file pickers are asynchronous).
    pub request_open: Option<Box<dyn Fn()>>,
    /// VNCCad: pick a raster image to attach (desktop file dialog).
    pub pick_image: Option<Box<dyn Fn() -> Option<String>>>,
    /// VNCCad web: hand `bytes` to the browser as a download named `name`.
    pub download: Option<Box<dyn Fn(&str, &[u8])>>,
    /// VNCCad: where autosaves are kept (a folder on desktop, browser storage on the web).
    pub autosave: Option<autosave::AutosaveStore>,
    /// VNCCad web: ask the browser for a CJK font installed on this computer (Local Font
    /// Access); the font arrives later through [`CadApp::open_bytes`].
    pub local_fonts: Option<Box<dyn Fn()>>,
    /// VNCCad: print a PDF (name, bytes) on a printer; returns a message for the command line.
    pub print_pdf: Option<Box<dyn Fn(&str, &[u8]) -> Result<String, String>>>,
    /// VNCCad: small preferences kept between runs (tool palette…): read and write by key.
    pub prefs_get: Option<Box<dyn Fn(&str) -> Option<String>>>,
    pub prefs_set: Option<Box<dyn Fn(&str, &str)>>,
    /// VNCCad (desktop): open the loopback control port for Claude and publish its link file.
    pub enable_claude: Option<Box<dyn Fn() -> Result<ClaudeLink, String>>>,
    /// VNCCad (desktop): add VNCCad to the Claude Desktop app; returns a message for the user.
    pub install_claude: Option<Box<dyn Fn() -> Result<String, String>>>,
    /// VNCCad (desktop): send one request to an AI service. The host does the network work off
    /// the UI thread and calls `done` with (HTTP status, body), or an error when nothing came back.
    #[allow(clippy::type_complexity)]
    pub ai_http: Option<Box<dyn Fn(ai::HttpRequest, Box<dyn FnOnce(Result<(u16, String), String>) + Send>)>>,
    /// VNCCad: the saved API key for an AI service (by service id), kept by the host outside the
    /// program folder and the drawings.
    pub ai_key_get: Option<Box<dyn Fn(&str) -> Option<String>>>,
    /// VNCCad: save the key for a service (an empty key forgets it); returns where it was kept.
    #[allow(clippy::type_complexity)]
    pub ai_key_set: Option<Box<dyn Fn(&str, &str) -> Result<String, String>>>,
}

/// VNCCad: an open control port that Claude (through `vnccad-cli mcp --auto`) can drive.
pub struct ClaudeLink {
    pub rx: Receiver<ControlRequest>,
    pub port: u16,
    /// Close the port and remove the link file.
    pub stop: Box<dyn FnOnce()>,
}

pub struct CadApp {
    pub session: Session,
    pub ui: UiState,
    pub services: Services,
    pub canvas: canvas::CanvasState,
    pub cmd: cmdline::CmdLine,
    pub status: Option<(String, f64)>,
    pub integrated_titlebar: bool,
    control_rx: Option<Receiver<ControlRequest>>,
    /// VNCCad: the port and the stopper of the control port shared with Claude, while shared.
    claude: Option<(u16, Box<dyn FnOnce()>)>,
    pending_shots: Vec<(u64, Option<String>, std::sync::mpsc::Sender<Value>, f64)>,
    queued_shots: Vec<(u64, f64, u32)>,
    shot_token: u64,
    pub synthetic: Vec<egui::Event>,
    styled: bool,
    pub frame_ms: f64,
    pub quit_requested: bool,
    pub autosave: autosave::AutosaveState,
    /// VNCCad: tool palette (loaded from preferences on first use).
    pub tools: Option<Vec<toolpal::ToolItem>>,
    /// VNCCad: DesignCenter source drawing and category.
    pub adc_doc: Option<usize>,
    pub adc_kind: String,
    /// VNCCad: the "add a command tool" fields.
    pub new_tool: (String, String),
    /// VNCCad: the object editor, units, styles, plot and alias dialogs.
    pub vd: vdlg::VState,
    /// VNCCad: a text being edited in place on the drawing.
    pub inplace: Option<inplace::InPlace>,
    /// VNCCad: the AI chat panel.
    pub aichat: aichat::AiChat,
    /// VNCCad: a big drawing being read on a background thread.
    pub loading: Option<openbg::Loading>,
}

impl CadApp {
    pub fn new(session: Session, services: Services) -> Self {
        CadApp {
            session,
            ui: UiState::default(),
            services,
            canvas: canvas::CanvasState::default(),
            cmd: cmdline::CmdLine::default(),
            status: None,
            integrated_titlebar: false,
            control_rx: None,
            claude: None,
            pending_shots: Vec::new(),
            queued_shots: Vec::new(),
            shot_token: 0,
            synthetic: Vec::new(),
            styled: false,
            frame_ms: 0.0,
            quit_requested: false,
            autosave: autosave::AutosaveState::default(),
            tools: None,
            adc_doc: None,
            adc_kind: "blocks".into(),
            new_tool: (String::new(), String::new()),
            vd: vdlg::VState::default(),
            inplace: None,
            aichat: aichat::AiChat::default(),
            loading: None,
        }
    }

    /// Draw the canvas on the GPU with the app's wgpu render state (eframe's
    /// `CreationContext::wgpu_render_state`). Without it the canvas draws on the CPU.
    pub fn set_wgpu(&mut self, rs: &egui_wgpu::RenderState) {
        self.canvas.gpu = Some(gpu::install(rs));
    }

    pub fn with_control(mut self, rx: Receiver<ControlRequest>) -> Self {
        self.control_rx = Some(rx);
        self
    }

    /// VNCCad: start sharing this window with Claude through `link` (replaces any earlier one).
    pub fn set_claude(&mut self, link: ClaudeLink) {
        self.stop_claude();
        self.control_rx = Some(link.rx);
        self.claude = Some((link.port, link.stop));
    }

    /// VNCCad: the control port Claude can use, while this window is shared.
    pub fn claude_port(&self) -> Option<u16> {
        self.claude.as_ref().map(|c| c.0)
    }

    /// VNCCad: share this window with Claude (no-op if already shared).
    pub fn start_claude(&mut self) -> Result<u16, String> {
        if let Some(p) = self.claude_port() {
            return Ok(p);
        }
        let f = self.services.enable_claude.as_ref().ok_or("Chỉ bản VNCCad cài trên máy tính (Windows) mới cho Claude điều khiển được.")?;
        let link = f()?;
        let port = link.port;
        self.set_claude(link);
        Ok(port)
    }

    /// VNCCad: stop sharing this window with Claude.
    pub fn stop_claude(&mut self) {
        if let Some((_, stop)) = self.claude.take() {
            stop();
            self.control_rx = None;
        }
    }

    /// Run a command programmatically (or a UI command).
    pub fn run(&mut self, id: &str, params: Value) -> Result<Value, String> {
        if let Some(r) = menus::run_ui_command(self, id, &params) {
            return r;
        }
        let r = self.session.execute(id, &params).map_err(|e| e.to_string());
        if let Ok(v) = &r
            && let Some(m) = v.get("message").and_then(Value::as_str)
        {
            for l in m.lines() {
                self.session.echo(l.to_string());
            }
        }
        if let Err(e) = &r {
            self.session.echo(e.clone());
        }
        r
    }

    /// Start a command as if typed (interactive when it has prompts).
    pub fn start(&mut self, name: &str) {
        let lower = name.trim().to_ascii_lowercase();
        let name = self.session.user_aliases.get(&lower).cloned().unwrap_or_else(|| name.to_string());
        let name = name.as_str();
        if menus::run_ui_command(self, name, &Value::Null).is_some() {
            return;
        }
        if let Err(e) = self.session.start(name) {
            self.session.echo(e.to_string());
        }
    }

    /// Submit a line of command-line text.
    pub fn cmdline(&mut self, text: &str) {
        if self.session.running.is_none() {
            let first = text.split_whitespace().next().unwrap_or("").to_ascii_lowercase();
            let first = self.session.user_aliases.get(&first).cloned().unwrap_or(first);
            if !first.is_empty() && !text.contains('{') && menus::run_ui_command(self, &first, &Value::Null).is_some() {
                return;
            }
        }
        if let Err(e) = self.session.cmdline(text) {
            self.session.echo(e.to_string());
        }
    }

    /// VNCCad: a drawing with Chinese/Japanese/Korean text but no font for it here.
    pub fn hint_missing_cjk(&mut self) {
        if cadcraft_fonts::ttf::fallback_cjk().is_some() {
            return;
        }
        let cjk = |s: &str| s.chars().any(|c| matches!(u32::from(c), 0x3040..=0x30FF | 0x3400..=0x9FFF | 0xAC00..=0xD7AF | 0xF900..=0xFAFF));
        let has = self.session.doc().is_ok_and(|d| {
            d.model.iter().take(200_000).any(|e| match &e.kind {
                cadcraft_doc::EntityKind::Text(t) => cjk(&t.value),
                cadcraft_doc::EntityKind::MText(t) => cjk(&t.contents),
                _ => false,
            })
        });
        if has {
            self.session.echo(
                "Bản vẽ có chữ Trung/Nhật/Hàn nhưng chưa có font để hiển thị: gõ CJKFONT (dùng font của máy, hoặc tải font mã nguồn mở), hoặc kéo-thả một file font (ví dụ simsun.ttc).",
            );
        }
    }

    pub fn set_status(&mut self, s: impl Into<String>) {
        self.status = Some((s.into(), now_ms()));
    }

    /// Open a drawing from bytes (web uploads and drag-and-drop).
    pub fn open_bytes(&mut self, name: &str, bytes: &[u8]) {
        if cadcraft_io::raster::is_image_name(name) || name.to_ascii_lowercase().ends_with('w') {
            canvas::reload_images(self);
        }
        let data = cadcraft_engine::cmd::file::base64_encode(bytes);
        let lower = name.to_ascii_lowercase();
        let font = [".ttf", ".ttc", ".otf"].iter().any(|e| lower.ends_with(e));
        let support = font
            || [
                ".lsp", ".fas", ".vlx", ".dcl", ".sld", ".scr", ".shx", ".ctb", ".stb", ".txt", ".csv", ".dat", ".xyz", ".tsv", ".vnss", ".kml",
                ".kmz",
            ]
            .iter()
            .any(|e| lower.ends_with(e));
        if let Err(e) = self.run("open", json!({ "data": data, "name": name })) {
            self.set_status(e);
        } else if font {
            // The interface picks up CJK letters from the new font too.
            self.styled = false;
        } else if !support && self.session.running.is_none() {
            self.ui.start_tab = false;
            self.canvas.zoom_pending = true;
            self.hint_missing_cjk();
        }
    }

    pub fn open_path(&mut self, path: &str) {
        canvas::reload_images(self);
        // VNCCad: a big DXF/DWG is read in the background so the window doesn't freeze.
        if openbg::wanted(self, path) {
            openbg::start(self, path);
            return;
        }
        if let Err(e) = self.run("open", json!({ "path": path })) {
            self.set_status(e);
        } else {
            let lower = path.to_ascii_lowercase();
            // Fonts, plot styles, LISP and scripts don't open a drawing: keep the view.
            let support = [
                ".lsp", ".fas", ".vlx", ".dcl", ".sld", ".scr", ".shx", ".ctb", ".stb", ".ttf", ".ttc", ".otf", ".txt", ".csv", ".dat", ".xyz",
                ".tsv", ".vnss", ".kml", ".kmz",
            ]
            .iter()
            .any(|e| lower.ends_with(e));
            // A drawing inserted as a block (INSERT running) keeps the view.
            if !support && self.session.running.is_none() {
                self.ui.start_tab = false;
                self.canvas.zoom_pending = true;
            }
        }
    }

    /// Per-frame logic before layout.
    pub fn logic(&mut self, ctx: &egui::Context) {
        if !self.styled {
            theme::install_fonts(ctx);
            theme::apply(ctx);
            self.styled = true;
        }
        self.drain_control(ctx);
        aichat::poll(self, ctx);
        openbg::poll(self, ctx);
        // VNCCad: while a command runs (or a command name is being typed), Space and Enter belong
        // to the command line. A button left with keyboard focus (Tab) would otherwise be
        // "clicked" again by Space/Enter, restarting the tool and throwing away the work in hand.
        if (self.session.running.is_some() || !self.cmd.buffer.is_empty())
            && !ctx.egui_wants_keyboard_input()
            && let Some(id) = ctx.memory(|m| m.focused())
        {
            ctx.memory_mut(|m| m.surrender_focus(id));
        }
        // VNCCad: UI steps requested by finished commands (PLOTWINDOW → save the PDF).
        for (id, params) in std::mem::take(&mut self.session.ui_requests) {
            if let Some(Err(e)) = menus::run_ui_command(self, &id, &params) {
                self.session.echo(e);
            }
            ctx.request_repaint();
        }
        if !self.synthetic.is_empty() {
            ctx.request_repaint();
        }
        self.collect_screenshots(ctx);
        self.issue_screenshots(ctx);
        menus::shortcuts(self, ctx);
        let now = ctx.input(|i| i.time);
        if self.quit_requested || ctx.input(|i| i.viewport().close_requested()) {
            autosave::flush(self, now);
        } else {
            autosave::tick(self, now);
        }
        // Web drops are read asynchronously by the web host (apps/cadcraft-web).
        #[cfg(not(target_arch = "wasm32"))]
        for f in ctx.input(|i| i.raw.dropped_files.clone()) {
            let p = f.path().to_string_lossy().to_string();
            if !p.is_empty() {
                self.open_path(&p);
            }
        }
    }

    /// VNCCad: Tab belongs to the command line (Dynamic Input fields, AutoComplete) unless a text
    /// field has the keyboard; egui would otherwise move the keyboard focus to the next widget.
    pub fn intercept_keys(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        if ctx.egui_wants_keyboard_input() || self.session.current_prompt().is_some_and(|p| p.dialog.is_some()) {
            return;
        }
        let before = raw.events.len();
        raw.events.retain(
            |e| !matches!(e, egui::Event::Key { key: egui::Key::Tab, modifiers, .. } if !modifiers.ctrl && !modifiers.alt && !modifiers.command),
        );
        let pressed = before - raw.events.len();
        if pressed > 0 {
            // Each Tab arrives as a press and a release.
            self.cmd.pending_tabs += pressed.div_ceil(2);
        }
    }

    /// Inject synthetic events (one pointer event per frame).
    pub fn raw_input_hook(&mut self, raw: &mut egui::RawInput) {
        if self.synthetic.is_empty() {
            return;
        }
        let n = match self.synthetic.first() {
            Some(egui::Event::PointerMoved(_) | egui::Event::PointerButton { .. }) => 1,
            _ => self.synthetic.iter().position(|e| matches!(e, egui::Event::Key { pressed: false, .. })).map_or(self.synthetic.len(), |i| i + 1),
        };
        if let Some(egui::Event::PointerMoved(p) | egui::Event::PointerButton { pos: p, .. }) = self.synthetic.first() {
            raw.events.push(egui::Event::PointerMoved(*p));
        }
        let n = n.min(self.synthetic.len());
        raw.events.extend(self.synthetic.drain(..n));
    }

    /// Lay out the whole window.
    pub fn ui(&mut self, ui: &mut egui::Ui) {
        let t0 = now_ms();
        let t = theme::Tokens::get();
        chrome::title_and_toolbar(self, ui);
        if self.ui.in_window_menu {
            menus::menu_bar(self, ui);
        }
        if self.ui.show_status_bar {
            chrome::status_bar(self, ui);
        }
        if self.ui.show_file_tabs {
            chrome::file_tabs(self, ui);
        }
        let has_doc = !self.session.docs.is_empty() && !self.ui.start_tab;
        if has_doc && self.ui.show_toolsets {
            palettes::toolsets(self, ui);
        }
        if has_doc && self.ui.show_palettes {
            palettes::right_palettes(self, ui);
        }
        aichat::panel(self, ui);
        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(t.canvas)).show(ui, |ui| {
            if has_doc {
                canvas::show(self, ui);
            } else {
                chrome::start_page(self, ui);
            }
        });
        dialogs::show(self, ui.ctx());
        autosave::recovery_dialog(self, ui.ctx());
        xattach_dialog(self, ui.ctx());
        road_dialog(self, ui.ctx());
        claude_dialog(self, ui.ctx());
        dcl_ui::show(self, ui.ctx());
        self.frame_ms = now_ms() - t0;
    }

    fn drain_control(&mut self, ctx: &egui::Context) {
        let Some(rx) = self.control_rx.take() else { return };
        while let Ok(req) = rx.try_recv() {
            let reply = req.reply.clone();
            match control::handle(self, ctx, &req) {
                control::Outcome::Done(v) => {
                    let _ = reply.send(v);
                }
                control::Outcome::Screenshot { path } => {
                    self.shot_token += 1;
                    let token = self.shot_token;
                    self.queued_shots.push((token, now_ms() + 120.0, 0));
                    self.pending_shots.push((token, path, reply, now_ms() + 8000.0));
                }
            }
            ctx.request_repaint();
        }
        self.control_rx = Some(rx);
    }

    fn issue_screenshots(&mut self, ctx: &egui::Context) {
        let now = now_ms();
        self.queued_shots.retain_mut(|(token, at, frames)| {
            *frames += 1;
            if now >= *at && *frames >= 3 {
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(*token)));
                false
            } else {
                true
            }
        });
        if !self.queued_shots.is_empty() || !self.pending_shots.is_empty() {
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
        }
    }

    fn collect_screenshots(&mut self, ctx: &egui::Context) {
        if self.pending_shots.is_empty() {
            return;
        }
        let events: Vec<_> = ctx.input(|i| {
            i.raw
                .events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::Screenshot { user_data, image, .. } => {
                        let token = user_data.data.as_ref().and_then(|d| d.downcast_ref::<u64>()).copied()?;
                        Some((token, image.clone()))
                    }
                    _ => None,
                })
                .collect()
        });
        for (token, image) in events {
            if let Some(i) = self.pending_shots.iter().position(|(t, ..)| *t == token) {
                let (_, path, reply, _) = self.pending_shots.remove(i);
                let _ = reply.send(control::save_screenshot(&image, path.as_deref()));
            }
        }
        let now = now_ms();
        self.pending_shots.retain(|(_, _, reply, deadline)| {
            if now < *deadline {
                return true;
            }
            let _ = reply.send(json!({"ok": false, "error": "no frame was presented (screen locked or window hidden); use ui.render"}));
            false
        });
    }
}

/// VNCCad: state of the road / bridge tools dialog.
#[derive(Clone, Debug)]
pub struct RoadDialog {
    /// 0 profile, 1 cross sections, 2 quantity table, 3 layers, 4 sheet frame and styles.
    pub tab: usize,
    pub profile: String,
    pub sections: String,
    pub quantities: String,
    pub hscale: f64,
    pub vscale: f64,
    pub xscale: f64,
    pub columns: u32,
    pub with_table: bool,
    /// VNCCad: sheet frame (KHUNGTEN): size index (A0..A4), portrait, scale, unit index, fields.
    pub sheet: usize,
    pub portrait: bool,
    pub sheet_scale: f64,
    pub unit: usize,
    pub fields: [String; 6],
}

impl Default for RoadDialog {
    fn default() -> Self {
        RoadDialog {
            tab: 0,
            profile: "Tên cọc\tLý trình\tCao độ TN\tCao độ TK\nH0\tKm0+000\t10.25\t11.00\nC1\tKm0+025\t10.80\t11.20\nH1\tKm0+100\t11.60\t11.80\n"
                .into(),
            sections: "H0\tKm0+000\tTN\t-12\t10.1\t-4\t10.3\t0\t10.25\t5\t10.2\t12\t9.9\nH0\tKm0+000\tTK\t-7\t10.2\t-3.5\t11.0\t3.5\t11.0\t7\t10.1\n"
                .into(),
            quantities: "H0\tKm0+000\t0.00\t12.40\nH1\tKm0+100\t3.10\t6.80\n".into(),
            hscale: 1000.0,
            vscale: 100.0,
            xscale: 200.0,
            columns: 3,
            with_table: true,
            sheet: 3,
            portrait: false,
            sheet_scale: 100.0,
            unit: 0,
            fields: Default::default(),
        }
    }
}

fn road_dialog(app: &mut CadApp, ctx: &egui::Context) {
    let Some(mut st) = app.ui.road.clone() else { return };
    let mut open = true;
    let mut run: Option<(&'static str, serde_json::Value)> = None;
    egui::Window::new("Công cụ cầu đường")
        .open(&mut open)
        .resizable(true)
        .default_width(560.0)
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                for (i, t) in ["Trắc dọc", "Trắc ngang", "Bảng khối lượng", "Layer TCVN", "Khung tên"].iter().enumerate() {
                    if ui.selectable_label(st.tab == i, *t).clicked() {
                        st.tab = i;
                    }
                }
            });
            ui.separator();
            let editor = |ui: &mut egui::Ui, text: &mut String| {
                egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                    ui.add(egui::TextEdit::multiline(text).code_editor().desired_rows(10).desired_width(f32::INFINITY));
                });
            };
            match st.tab {
                0 => {
                    ui.label("Dán từ Excel: Tên cọc | Lý trình (Km0+100 hoặc 100) | Cao độ TN | Cao độ TK. Dòng tiêu đề được bỏ qua.");
                    editor(ui, &mut st.profile);
                    ui.horizontal(|ui| {
                        ui.label("Tỷ lệ ngang 1/");
                        ui.add(egui::DragValue::new(&mut st.hscale).range(10.0..=100_000.0));
                        ui.label("đứng 1/");
                        ui.add(egui::DragValue::new(&mut st.vscale).range(1.0..=100_000.0));
                    });
                    if ui.button("Vẽ trắc dọc").clicked() {
                        run = Some(("tracdoc", json!({ "data": st.profile, "hscale": st.hscale, "vscale": st.vscale })));
                    }
                }
                1 => {
                    ui.label("Mỗi dòng một đường: Tên cọc | Lý trình | TN hoặc TK | k/c₁ | cao độ₁ | k/c₂ | cao độ₂ … (k/c âm bên trái tim).");
                    editor(ui, &mut st.sections);
                    ui.horizontal(|ui| {
                        ui.label("Tỷ lệ 1/");
                        ui.add(egui::DragValue::new(&mut st.xscale).range(10.0..=10_000.0));
                        ui.label("Số cột");
                        ui.add(egui::DragValue::new(&mut st.columns).range(1..=20));
                        ui.checkbox(&mut st.with_table, "Kèm bảng khối lượng");
                    });
                    if ui.button("Vẽ trắc ngang").clicked() {
                        run = Some(("tracngang", json!({ "data": st.sections, "scale": st.xscale, "columns": st.columns, "table": st.with_table })));
                    }
                }
                2 => {
                    ui.label("Tên cọc | Lý trình | F đào (m²) | F đắp (m²). Khối lượng tính theo mặt cắt trung bình.");
                    editor(ui, &mut st.quantities);
                    if ui.button("Tạo bảng khối lượng").clicked() {
                        run = Some(("bangkl", json!({ "data": st.quantities })));
                    }
                }
                4 => {
                    const SIZES: [&str; 5] = ["A0", "A1", "A2", "A3", "A4"];
                    const UNITS: [&str; 3] = ["mm", "cm", "m"];
                    ui.label("Khung bản vẽ theo TCVN 7285:2003 (lề trái 20 mm, các lề khác 10 mm) với khung tên 180 mm có thuộc tính để Bộ bản vẽ điền số tờ, tên bản vẽ.");
                    ui.horizontal(|ui| {
                        for (i, n) in SIZES.iter().enumerate() {
                            if ui.selectable_label(st.sheet == i, *n).clicked() {
                                st.sheet = i;
                            }
                        }
                        ui.checkbox(&mut st.portrait, "Khổ đứng");
                    });
                    ui.horizontal(|ui| {
                        ui.label("Tỷ lệ 1/");
                        ui.add(egui::DragValue::new(&mut st.sheet_scale).range(1.0..=100_000.0));
                        ui.label("Đơn vị bản vẽ");
                        for (i, n) in UNITS.iter().enumerate() {
                            if ui.selectable_label(st.unit == i, *n).clicked() {
                                st.unit = i;
                            }
                        }
                    });
                    egui::Grid::new("vn_khung_fields").num_columns(2).show(ui, |ui| {
                        for (i, label) in ["Dự án", "Hạng mục", "Tên bản vẽ", "Số tờ", "Đơn vị thiết kế", "Thiết kế"].iter().enumerate() {
                            ui.label(*label);
                            if let Some(f) = st.fields.get_mut(i) {
                                ui.add(egui::TextEdit::singleline(f).desired_width(320.0));
                            }
                            ui.end_row();
                        }
                    });
                    let unit = UNITS.get(st.unit).copied().unwrap_or("mm");
                    ui.horizontal(|ui| {
                        if ui.button("Chèn khung tên").clicked() {
                            let tags = ["DU_AN", "HANG_MUC", "TEN_BAN_VE", "SO_TO", "DON_VI", "THIET_KE"];
                            let fields: serde_json::Map<String, serde_json::Value> = tags
                                .iter()
                                .zip(st.fields.iter())
                                .filter(|(_, v)| !v.trim().is_empty())
                                .map(|(t, v)| ((*t).to_string(), json!(v.trim())))
                                .collect();
                            run = Some((
                                "khungten",
                                json!({ "size": SIZES.get(st.sheet).copied().unwrap_or("A3"), "orientation": if st.portrait { "dung" } else { "ngang" },
                                        "scale": st.sheet_scale, "unit": unit, "fields": fields }),
                            ));
                        }
                        if ui.button("Kiểu chữ và kích thước").clicked() {
                            run = Some(("vnstyles", json!({ "scales": [st.sheet_scale], "unit": unit })));
                        }
                    });
                }
                _ => {
                    ui.label("Tạo bộ layer đường và cầu với kiểu nét, độ dày nét theo TCVN 8-20:2002 (nét đậm 0,5 mm; nét mảnh 0,25/0,18 mm; tim/trục chấm gạch; cạnh khuất nét đứt).");
                    ui.horizontal(|ui| {
                        if ui.button("Layer đường").clicked() {
                            run = Some(("vnlayers", json!({ "set": "duong" })));
                        }
                        if ui.button("Layer cầu").clicked() {
                            run = Some(("vnlayers", json!({ "set": "cau" })));
                        }
                        if ui.button("Cả hai").clicked() {
                            run = Some(("vnlayers", json!({ "set": "all" })));
                        }
                    });
                }
            }
            ui.small("Kết quả và lỗi hiện ở dòng lệnh. Có thể hoàn tác bằng Undo.");
        });
    app.ui.road = if open { Some(st) } else { None };
    if let Some((cmd, params)) = run {
        if app.session.docs.is_empty() {
            let _ = app.run("new", json!({ "metric": true }));
            app.ui.start_tab = false;
        }
        if app.run(cmd, params).is_ok() && cmd != "vnlayers" && cmd != "vnstyles" {
            app.canvas.zoom_pending = true;
        }
    }
}

/// VNCCad: "Kết nối Claude": share this window with Claude and set up Claude Desktop.
fn claude_dialog(app: &mut CadApp, ctx: &egui::Context) {
    if !app.ui.claude_dialog {
        return;
    }
    let mut open = true;
    let mut action: Option<&'static str> = None;
    let desktop = app.services.enable_claude.is_some();
    let port = app.claude_port();
    egui::Window::new("Kết nối Claude").open(&mut open).collapsible(false).resizable(false).default_width(460.0).show(ctx, |ui| {
        if !desktop {
            ui.label("Claude chỉ điều khiển được bản VNCCad cài trên máy tính (Windows).");
            ui.label("Trên bản web, hãy dùng VNCCad bản Windows rồi mở lại hộp thoại này.");
            return;
        }
        ui.label("Bước 1 (làm một lần): thêm VNCCad vào ứng dụng Claude Desktop.");
        if ui.button("Cài vào Claude Desktop").clicked() {
            action = Some("install");
        }
        ui.add_space(6.0);
        ui.label("Bước 2: cho Claude vẽ vào cửa sổ này.");
        match port {
            Some(p) => {
                ui.colored_label(egui::Color32::from_rgb(70, 170, 90), format!("Claude đang điều khiển được VNCCad (cổng 127.0.0.1:{p})."));
                if ui.button("Ngừng cho Claude điều khiển").clicked() {
                    action = Some("off");
                }
            }
            None => {
                ui.label("Đang tắt: Claude chỉ vẽ trên một bản vẽ ẩn.");
                if ui.button("Cho Claude điều khiển VNCCad").clicked() {
                    action = Some("on");
                }
            }
        }
        ui.add_space(6.0);
        ui.small(
            "Chỉ chương trình trên máy này, có mã phiên VNCCad vừa tạo, mới điều khiển được. Mọi thay đổi của Claude đều hoàn tác được bằng Undo.",
        );
        if !app.ui.claude_msg.is_empty() {
            ui.separator();
            ui.label(app.ui.claude_msg.as_str());
        }
    });
    if !open {
        app.ui.claude_dialog = false;
        app.ui.claude_msg.clear();
    }
    if let Some(a) = action {
        let _ = menus::run_ui_command(app, "claude", &json!({ "action": a }));
    }
}

/// VNCCad: choose an open drawing to attach as an external reference (web, where there are no
/// file paths: the referenced drawing is opened in another tab first).
fn xattach_dialog(app: &mut CadApp, ctx: &egui::Context) {
    if !app.ui.xattach_pick {
        return;
    }
    let others: Vec<String> = app.session.docs.iter().enumerate().filter(|(i, _)| *i != app.session.active).map(|(_, st)| st.title.clone()).collect();
    let mut chosen: Option<String> = None;
    let mut close = false;
    egui::Window::new("Gắn tham chiếu ngoài (XATTACH)")
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .show(ctx, |ui| {
            if others.is_empty() {
                ui.label("Hãy mở bản vẽ cần tham chiếu (DXF) trong một tab khác trước,");
                ui.label("rồi quay lại tab này và chạy XATTACH.");
            } else {
                ui.label("Chọn bản vẽ đang mở để gắn làm tham chiếu tại gốc tọa độ:");
                for t in &others {
                    if ui.button(t).clicked() {
                        chosen = Some(t.clone());
                    }
                }
            }
            ui.add_space(6.0);
            if ui.button("Đóng").clicked() {
                close = true;
            }
        });
    if let Some(t) = chosen {
        app.ui.xattach_pick = false;
        let _ = app.run("xattach", json!({ "name": t }));
    } else if close {
        app.ui.xattach_pick = false;
    }
}

pub fn now_ms() -> f64 {
    #[cfg(not(target_arch = "wasm32"))]
    {
        use std::time::{SystemTime, UNIX_EPOCH};
        SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64() * 1000.0).unwrap_or(0.0)
    }
    #[cfg(target_arch = "wasm32")]
    {
        0.0
    }
}
