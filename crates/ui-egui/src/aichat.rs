//! VNCCad: the AI chat panel (TRỢ LÝ AI). The engineer types a request in Vietnamese; an AI
//! service (Claude, or any OpenAI-compatible one: Gemini, Groq, OpenRouter, Ollama, LM Studio…)
//! answers by calling VNCCad's drawing tools, which run here through the engine like any other
//! command, so every change can be undone.
//!
//! The conversation logic is in `cadcraft-ai` (pure, tested). The host app supplies the network
//! ([`crate::Services::ai_http`]) and where keys are kept ([`crate::Services::ai_key_get`]).

use std::sync::mpsc::{Receiver, TryRecvError, channel};

use cadcraft_ai::{Action, Agent, Entry, HttpRequest, Next, PRESETS, Provider, StepStatus, preset, tools, wire};
use egui::{Color32, RichText};
use serde_json::{Value, json};

use crate::CadApp;
use crate::theme::Tokens;

/// Preference key for the panel's settings (never the key itself).
pub const PREF: &str = "ai_chat";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Chat,
    Models,
}

type HttpRx = Receiver<Result<(u16, String), String>>;

/// The panel's state (not saved with the drawing).
pub struct AiChat {
    pub open: bool,
    loaded: bool,
    pub agent: Agent,
    /// Models remembered per service (switching back keeps the last one).
    remembered: Vec<Provider>,
    /// Ask before each step that changes the drawing.
    pub confirm: bool,
    pub input: String,
    key: String,
    key_edit: String,
    key_msg: String,
    models: Vec<String>,
    rx: Option<(u64, Kind, HttpRx)>,
    /// A step waiting for the engineer's yes.
    pub pending: Option<Action>,
    saved: String,
}

impl Default for AiChat {
    fn default() -> Self {
        AiChat {
            open: false,
            loaded: false,
            agent: Agent::new(Provider::default()),
            remembered: Vec::new(),
            confirm: true,
            input: String::new(),
            key: String::new(),
            key_edit: String::new(),
            key_msg: String::new(),
            models: Vec::new(),
            rx: None,
            pending: None,
            saved: String::new(),
        }
    }
}

impl AiChat {
    pub fn waiting(&self) -> bool {
        self.rx.as_ref().is_some_and(|(_, k, _)| *k == Kind::Chat) || self.agent.busy()
    }
}

/// Load the saved choice of service and model, and that service's key.
fn load(app: &mut CadApp) {
    if app.aichat.loaded {
        return;
    }
    app.aichat.loaded = true;
    let saved = app.services.prefs_get.as_ref().and_then(|g| g(PREF)).and_then(|t| serde_json::from_str::<Value>(&t).ok());
    if let Some(v) = saved {
        let list: Vec<Provider> =
            v.get("services").and_then(Value::as_array).map(|a| a.iter().filter_map(Provider::from_json).collect()).unwrap_or_default();
        app.aichat.remembered = list;
        let current = v.get("current").and_then(Value::as_str).unwrap_or("");
        if let Some(p) = app.aichat.remembered.iter().find(|p| p.id == current).cloned() {
            app.aichat.agent.provider = p;
        }
        if let Some(c) = v.get("confirm").and_then(Value::as_bool) {
            app.aichat.confirm = c;
        }
    }
    load_key(app);
}

fn load_key(app: &mut CadApp) {
    let id = app.aichat.agent.provider.id.clone();
    app.aichat.key = app.services.ai_key_get.as_ref().and_then(|g| g(&id)).unwrap_or_default();
    app.aichat.key_edit.clear();
}

fn save(app: &mut CadApp) {
    let c = &mut app.aichat;
    let cur = c.agent.provider.clone();
    c.remembered.retain(|p| p.id != cur.id);
    c.remembered.push(cur.clone());
    let v = json!({ "current": cur.id, "confirm": c.confirm, "services": c.remembered.iter().map(Provider::to_json).collect::<Vec<_>>() });
    let text = v.to_string();
    if text != c.saved {
        if let Some(set) = app.services.prefs_set.as_ref() {
            set(PREF, &text);
        }
        app.aichat.saved = text;
    }
}

/// Switch to another service (starts a new conversation: formats differ between services).
fn choose(app: &mut CadApp, id: &str) {
    if app.aichat.agent.provider.id == id {
        return;
    }
    save(app);
    let p = app.aichat.remembered.iter().find(|p| p.id == id).cloned().or_else(|| preset(id).map(Provider::from_preset));
    if let Some(p) = p {
        stop(app);
        let had = !app.aichat.agent.log.is_empty();
        app.aichat.agent = Agent::new(p);
        if had {
            app.aichat.agent.log.push(Entry::Note("Đã đổi dịch vụ AI: bắt đầu cuộc trò chuyện mới.".into()));
        }
        app.aichat.models.clear();
        load_key(app);
        app.aichat.key_msg.clear();
        save(app);
    }
}

fn stop(app: &mut CadApp) {
    app.aichat.agent.stop();
    app.aichat.pending = None;
    if app.aichat.rx.as_ref().is_some_and(|(_, k, _)| *k == Kind::Chat) {
        app.aichat.rx = None;
    }
}

/// Send one request through the host; the answer arrives in [`poll`].
fn http(app: &mut CadApp, ctx: &egui::Context, kind: Kind, req: HttpRequest) {
    let Some(send) = app.services.ai_http.as_ref() else {
        let msg = "Bản VNCCad này chưa gọi được dịch vụ AI (khung chat chạy trên bản cài trên máy tính).".to_string();
        match kind {
            Kind::Chat => {
                let next = app.aichat.agent.on_http(Err(msg), "");
                drive(app, ctx, next);
            }
            Kind::Models => app.aichat.key_msg = msg,
        }
        return;
    };
    let (tx, rx) = channel();
    let wake = ctx.clone();
    send(
        req,
        Box::new(move |r| {
            let _ = tx.send(r);
            wake.request_repaint();
        }),
    );
    app.aichat.rx = Some((app.aichat.agent.generation, kind, rx));
}

/// Carry the conversation forward: run steps until the next request, a question for the
/// engineer, or the end of the turn.
fn drive(app: &mut CadApp, ctx: &egui::Context, mut next: Next) {
    for _ in 0..256 {
        match next {
            Next::Idle => return,
            Next::Send(req) => {
                http(app, ctx, Kind::Chat, req);
                return;
            }
            Next::Run(action) => {
                if app.aichat.confirm && action.changes_drawing() {
                    app.aichat.pending = Some(action);
                    return;
                }
                let out = run_action(app, &action);
                let key = app.aichat.key.clone();
                next = app.aichat.agent.on_tool(out, &key);
            }
        }
    }
}

/// Run one step the AI asked for, through the engine (undoable, like a typed command).
pub fn run_action(app: &mut CadApp, action: &Action) -> Result<Value, String> {
    match action {
        Action::Run { command, params, .. } => {
            if app.session.docs.is_empty() || app.ui.start_tab {
                return Err("Chưa có bản vẽ nào đang mở: hãy mở hoặc tạo một bản vẽ rồi hỏi lại.".into());
            }
            if app.session.running.is_some() {
                app.session.cancel();
            }
            let r = app.session.execute(command, params).map_err(|e| e.to_string());
            match &r {
                Ok(v) => {
                    let m = v.get("message").and_then(Value::as_str).unwrap_or("");
                    let first = m.lines().next().unwrap_or("");
                    app.session.echo(format!("AI: {} {first}", command.to_ascii_uppercase()));
                }
                Err(e) => app.session.echo(format!("AI: {}: {e}", command.to_ascii_uppercase())),
            }
            r
        }
        Action::ListCommands { filter } => Ok(list_commands(app, filter)),
    }
}

fn list_commands(app: &CadApp, filter: &str) -> Value {
    let f = filter.trim().to_lowercase();
    let mut out = Vec::new();
    let mut more = 0usize;
    for spec in cadcraft_engine::command_specs() {
        let i = spec.info(&app.session);
        if tools::command_allowed(i.id, &json!({})).is_err() {
            continue;
        }
        let hit = f.is_empty()
            || i.id.contains(f.as_str())
            || i.label.to_lowercase().contains(f.as_str())
            || i.aliases.iter().any(|a| a.to_lowercase() == f);
        if !hit {
            continue;
        }
        if out.len() >= 60 {
            more += 1;
            continue;
        }
        out.push(json!({ "id": i.id, "label": i.label, "aliases": i.aliases, "params": i.params }));
    }
    json!({ "commands": out, "more": more })
}

/// Each frame: pick up an answer that came back.
pub fn poll(app: &mut CadApp, ctx: &egui::Context) {
    let Some((asked, kind, rx)) = app.aichat.rx.take() else { return };
    let got = match rx.try_recv() {
        Ok(r) => r,
        Err(TryRecvError::Empty) => {
            app.aichat.rx = Some((asked, kind, rx));
            return;
        }
        Err(TryRecvError::Disconnected) => Err("không gửi được yêu cầu".into()),
    };
    match kind {
        Kind::Chat => {
            if asked != app.aichat.agent.generation {
                return;
            }
            let key = app.aichat.key.clone();
            let next = app.aichat.agent.on_http(got, &key);
            drive(app, ctx, next);
        }
        Kind::Models => match got.and_then(|(status, body)| wire::parse_models(status, &body)) {
            Ok(list) => {
                if app.aichat.agent.provider.model.is_empty()
                    && let Some(first) = list.first()
                {
                    app.aichat.agent.provider.model = first.clone();
                    save(app);
                }
                app.aichat.key_msg = format!("Có {} mô hình.", list.len());
                app.aichat.models = list;
            }
            Err(e) => app.aichat.key_msg = e,
        },
    }
}

/// Ask a question, as if typed in the panel.
pub fn ask(app: &mut CadApp, ctx: &egui::Context, text: &str) -> Result<(), String> {
    load(app);
    if app.aichat.waiting() || app.aichat.pending.is_some() {
        return Err("AI đang làm câu trước: đợi xong hoặc bấm Dừng.".into());
    }
    if let Some(p) = app.aichat.agent.provider.problem(!app.aichat.key.trim().is_empty()) {
        return Err(p);
    }
    let key = app.aichat.key.clone();
    let next = app.aichat.agent.send(text, &key);
    drive(app, ctx, next);
    Ok(())
}

/// The engineer's answer to the step waiting for a yes: run it, or tell the AI no.
pub fn answer(app: &mut CadApp, ctx: &egui::Context, yes: bool) {
    let Some(a) = app.aichat.pending.take() else { return };
    let key = app.aichat.key.clone();
    let next = if yes {
        let out = run_action(app, &a);
        app.aichat.agent.on_tool(out, &key)
    } else {
        app.aichat.agent.decline(&key)
    };
    drive(app, ctx, next);
}

/// Undo what the AI drew in the last question.
pub fn undo_turn(app: &mut CadApp) {
    let n = app.aichat.agent.changes;
    if n == 0 {
        return;
    }
    let r = app.run("undo", json!({ "count": n }));
    app.aichat.agent.changes = 0;
    let note = match r {
        Ok(_) => format!("Đã hoàn tác {n} bước AI vừa vẽ."),
        Err(e) => format!("Không hoàn tác được: {e}"),
    };
    app.aichat.agent.log.push(Entry::Note(note));
}

/// The panel (right side, beside the palettes).
pub fn panel(app: &mut CadApp, ui: &mut egui::Ui) {
    if !app.aichat.open {
        return;
    }
    load(app);
    let t = Tokens::get();
    egui::Panel::right("cc_aichat")
        .default_size(380.0)
        .size_range(300.0..=720.0)
        .resizable(true)
        .frame(egui::Frame::NONE.fill(t.panel).inner_margin(8.0))
        .show(ui, |ui| contents(app, ui));
}

fn contents(app: &mut CadApp, ui: &mut egui::Ui) {
    let t = Tokens::get();
    let ctx = ui.ctx().clone();
    // Long lines wrap instead of widening the panel (and squeezing the drawing).
    ui.set_max_width(ui.available_width());
    ui.horizontal(|ui| {
        ui.label(RichText::new("Trợ lý AI").strong().size(15.0));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.small_button("Đóng").clicked() {
                app.aichat.open = false;
            }
        });
    });
    settings(app, ui);
    // Where the engineer's words and the drawing's data go.
    let p = &app.aichat.agent.provider;
    let route = if p.is_on_this_computer() {
        "Dữ liệu ở lại trong máy này (AI chạy trên máy).".to_string()
    } else {
        format!("Câu hỏi và thông tin bản vẽ được gửi tới {}.", p.host())
    };
    ui.label(RichText::new(route).small().color(t.text_dim));
    ui.separator();

    let busy = app.aichat.waiting();
    // Room under the conversation for the question box, and for the confirm card and the
    // undo button when they show.
    let mut bottom_h = 132.0;
    if app.aichat.pending.is_some() {
        bottom_h += 96.0;
    }
    if app.aichat.agent.changes > 0 && !busy {
        bottom_h += 30.0;
    }
    let log_h = (ui.available_height() - bottom_h).max(80.0);
    egui::ScrollArea::vertical().id_salt("aichat_log").max_height(log_h).auto_shrink([false, false]).stick_to_bottom(true).show(ui, |ui| {
        if app.aichat.agent.log.is_empty() {
            ui.label(RichText::new(EXAMPLES).color(t.text_dim));
        }
        for e in &app.aichat.agent.log {
            entry(ui, e, &t);
            ui.add_space(4.0);
        }
        if busy && app.aichat.pending.is_none() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new("Đang chờ AI…").color(t.text_dim));
            });
        }
    });

    // A step waiting for the engineer's yes.
    let mut choice: Option<bool> = None;
    if let Some(a) = &app.aichat.pending {
        egui::Frame::group(ui.style()).fill(t.tab_active).show(ui, |ui| {
            ui.label(RichText::new(format!("AI muốn: {}", a.label())).strong());
            if let Action::Run { command, params, .. } = a {
                let mut shown = serde_json::to_string(params).unwrap_or_default();
                if shown.chars().count() > 300 {
                    shown = shown.chars().take(300).collect::<String>() + "…";
                }
                ui.label(RichText::new(format!("{} {shown}", command.to_ascii_uppercase())).small().monospace().color(t.text_dim));
            }
            ui.horizontal(|ui| {
                if ui.button("Vẽ").clicked() {
                    choice = Some(true);
                }
                if ui.button("Bỏ qua").clicked() {
                    choice = Some(false);
                }
            });
        });
    }
    if let Some(yes) = choice {
        answer(app, &ctx, yes);
    }

    let n = app.aichat.agent.changes;
    if n > 0 && !busy && ui.button(format!("Hoàn tác thay đổi của AI ở lượt này ({n} bước)")).clicked() {
        undo_turn(app);
    }

    // The question box.
    let edit = egui::TextEdit::multiline(&mut app.aichat.input)
        .hint_text("Ví dụ: vẽ mặt cắt ngang đường cấp IV đồng bằng, nền đắp cao 2 m")
        .desired_rows(3)
        .desired_width(ui.available_width());
    let resp = ui.add_enabled(!busy, edit);
    let ctrl_enter = resp.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter) && i.modifiers.command);
    let mut send = false;
    ui.horizontal(|ui| {
        if busy {
            if ui.button("Dừng").clicked() {
                stop(app);
            }
        } else if ui.button("Gửi").on_hover_text("Ctrl+Enter").clicked() {
            send = true;
        }
        if ui.add_enabled(!app.aichat.agent.log.is_empty(), egui::Button::new("Cuộc trò chuyện mới")).clicked() {
            stop(app);
            app.aichat.agent.clear();
        }
    });
    if (send || ctrl_enter) && !busy {
        let text = app.aichat.input.trim().to_string();
        if !text.is_empty() {
            match ask(app, &ctx, &text) {
                Ok(()) => app.aichat.input.clear(),
                Err(e) => app.aichat.agent.log.push(Entry::Error(e)),
            }
        }
    }
}

const EXAMPLES: &str = "Hãy viết yêu cầu bằng tiếng Việt, ví dụ:\n\
• Vẽ mặt cắt ngang đường cấp IV đồng bằng, nền đắp 2 m\n\
• Vẽ bố trí chung cầu 3 nhịp 33 m, dầm Super T\n\
• Vẽ cốt thép dầm 300x600, 4 thanh D22 phía dưới\n\
• Bản vẽ này có những lớp nào?\n\n\
Mọi thứ AI vẽ đều hoàn tác được. Kiểm tra lại số liệu trước khi dùng.";

fn entry(ui: &mut egui::Ui, e: &Entry, t: &Tokens) {
    match e {
        Entry::User(s) => {
            ui.label(RichText::new("Bạn").small().strong().color(t.accent));
            ui.add(egui::Label::new(s.as_str()).selectable(true));
        }
        Entry::Ai(s) => {
            ui.label(RichText::new("AI").small().strong().color(t.icon_accent));
            ui.add(egui::Label::new(s.as_str()).selectable(true));
        }
        Entry::Step { label, command, status, detail, .. } => {
            let (word, color) = match status {
                StepStatus::Waiting => ("Chờ", t.text_dim),
                StepStatus::Done => ("Đã chạy", Color32::from_rgb(90, 180, 100)),
                StepStatus::Failed => ("Lỗi", Color32::from_rgb(225, 95, 85)),
                StepStatus::Skipped => ("Bỏ qua", t.text_faint),
            };
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(word).small().strong().color(color));
                ui.label(RichText::new(label.as_str()).small());
                ui.label(RichText::new(command.to_ascii_uppercase()).small().monospace().color(t.text_dim));
            });
            if !detail.is_empty() {
                let d: String = detail.lines().take(3).collect::<Vec<_>>().join("\n");
                ui.label(RichText::new(d).small().color(t.text_dim));
            }
        }
        Entry::Error(s) => {
            ui.add(egui::Label::new(RichText::new(s.as_str()).color(Color32::from_rgb(225, 95, 85))).selectable(true));
        }
        Entry::Note(s) => {
            ui.label(RichText::new(s.as_str()).small().italics().color(t.text_dim));
        }
    }
}

/// Service, model, address, key, "ask first".
fn settings(app: &mut CadApp, ui: &mut egui::Ui) {
    let t = Tokens::get();
    let has_key = !app.aichat.key.trim().is_empty();
    let problem = app.aichat.agent.provider.problem(has_key);
    let busy = app.aichat.waiting();
    let ctx = ui.ctx().clone();
    egui::CollapsingHeader::new("Chọn AI và khóa").id_salt("aichat_settings").default_open(problem.is_some()).show(ui, |ui| {
        ui.add_enabled_ui(!busy, |ui| {
            let cur = app.aichat.agent.provider.id.clone();
            let cur_label = preset(&cur).map_or(cur.as_str(), |p| p.label).to_string();
            let mut pick: Option<&'static str> = None;
            egui::ComboBox::from_id_salt("aichat_service").selected_text(cur_label).width(ui.available_width() - 8.0).show_ui(ui, |ui| {
                for p in PRESETS {
                    if ui.selectable_label(p.id == cur, p.label).clicked() {
                        pick = Some(p.id);
                    }
                }
            });
            if let Some(id) = pick {
                choose(app, id);
            }
            if let Some(p) = preset(&app.aichat.agent.provider.id)
                && !p.note.is_empty()
            {
                ui.label(RichText::new(p.note).small().color(t.text_dim));
            }

            let mut changed = false;
            ui.horizontal(|ui| {
                ui.label("Mô hình");
                let w = (ui.available_width() - 100.0).max(80.0);
                changed |= ui.add(egui::TextEdit::singleline(&mut app.aichat.agent.provider.model).desired_width(w)).changed();
                if ui.button("Lấy danh sách").on_hover_text("Hỏi dịch vụ các mô hình có thể dùng").clicked() {
                    let p = app.aichat.agent.provider.clone();
                    let key = app.aichat.key.clone();
                    app.aichat.key_msg = "Đang lấy danh sách…".into();
                    http(app, &ctx, Kind::Models, wire::models_request(&p, &key));
                }
            });
            if !app.aichat.models.is_empty() {
                let mut chosen: Option<String> = None;
                egui::ComboBox::from_id_salt("aichat_models").selected_text("Chọn trong danh sách").width(ui.available_width() - 8.0).show_ui(
                    ui,
                    |ui| {
                        for m in &app.aichat.models {
                            if ui.selectable_label(*m == app.aichat.agent.provider.model, m.as_str()).clicked() {
                                chosen = Some(m.clone());
                            }
                        }
                    },
                );
                if let Some(m) = chosen {
                    app.aichat.agent.provider.model = m;
                    changed = true;
                }
            }
            ui.horizontal(|ui| {
                ui.label("Địa chỉ");
                let w = ui.available_width();
                changed |= ui.add(egui::TextEdit::singleline(&mut app.aichat.agent.provider.base_url).desired_width(w)).changed();
            });
            if app.aichat.agent.provider.id == "custom" {
                ui.horizontal(|ui| {
                    changed |= ui.checkbox(&mut app.aichat.agent.provider.needs_key, "Cần khóa").changed();
                    changed |= ui.checkbox(&mut app.aichat.agent.provider.compact, "Mô hình nhỏ (ít công cụ)").changed();
                });
            }

            // The key: typed here, kept by the host outside the program and the drawings.
            if app.aichat.agent.provider.needs_key || has_key {
                ui.horizontal(|ui| {
                    ui.label("Khóa API");
                    let hint = if has_key { "đã lưu (gõ để thay)" } else { "dán khóa vào đây" };
                    let w = (ui.available_width() - 90.0).max(80.0);
                    ui.add(egui::TextEdit::singleline(&mut app.aichat.key_edit).password(true).hint_text(hint).desired_width(w));
                    let can = !app.aichat.key_edit.trim().is_empty();
                    if ui.add_enabled(can, egui::Button::new("Lưu")).clicked() {
                        let id = app.aichat.agent.provider.id.clone();
                        let k = app.aichat.key_edit.trim().to_string();
                        match app.services.ai_key_set.as_ref().map(|f| f(&id, &k)) {
                            Some(Ok(where_)) => app.aichat.key_msg = format!("Đã lưu khóa {where_}."),
                            Some(Err(e)) => app.aichat.key_msg = format!("Chỉ dùng khóa trong lần chạy này: {e}"),
                            None => app.aichat.key_msg = "Chỉ dùng khóa trong lần chạy này.".into(),
                        }
                        app.aichat.key = k;
                        app.aichat.key_edit.clear();
                    }
                    if has_key && ui.small_button("Xóa").on_hover_text("Quên khóa đã lưu").clicked() {
                        let id = app.aichat.agent.provider.id.clone();
                        if let Some(f) = app.services.ai_key_set.as_ref() {
                            let _ = f(&id, "");
                        }
                        app.aichat.key.clear();
                        app.aichat.key_msg = "Đã xóa khóa.".into();
                    }
                });
            }
            if ui.checkbox(&mut app.aichat.confirm, "Hỏi trước khi AI thay đổi bản vẽ").changed() {
                changed = true;
            }
            if changed {
                save(app);
            }
        });
        if let Some(p) = &problem {
            ui.colored_label(Color32::from_rgb(230, 170, 70), p.as_str());
        }
        if !app.aichat.key_msg.is_empty() {
            ui.label(RichText::new(app.aichat.key_msg.as_str()).small());
        }
    });
}

/// `AICHAT` / `ui.aichat`: open or close the panel. `{open: bool}` sets it; no parameters toggle.
pub fn command(app: &mut CadApp, params: &Value) -> Result<Value, String> {
    load(app);
    app.aichat.open = params.get("open").and_then(Value::as_bool).unwrap_or(!app.aichat.open);
    let p = &app.aichat.agent.provider;
    Ok(json!({
        "open": app.aichat.open,
        "service": p.id,
        "model": p.model,
        "local": p.is_on_this_computer(),
        "ready": p.problem(!app.aichat.key.trim().is_empty()).is_none(),
        "available": app.services.ai_http.is_some(),
    }))
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;
    use crate::Services;

    type Seen = Arc<Mutex<Vec<HttpRequest>>>;

    /// An app whose AI service is a script of replies (OpenAI format), answered at once.
    fn app_with(replies: Vec<Value>) -> (CadApp, Seen) {
        let seen: Seen = Arc::default();
        let script = Arc::new(Mutex::new(replies.into_iter().map(|v| v.to_string()).collect::<std::collections::VecDeque<_>>()));
        let log = seen.clone();
        let services = Services {
            ai_http: Some(Box::new(move |req, done| {
                log.lock().unwrap().push(req);
                let next = script.lock().unwrap().pop_front();
                done(next.map(|b| (200, b)).ok_or_else(|| "connection refused".to_string()));
            })),
            ..Services::default()
        };
        let mut session = cadcraft_engine::Session::new();
        session.execute("new", &json!({})).unwrap();
        let mut app = CadApp::new(session, services);
        let mut p = Provider::from_preset(preset("custom").unwrap());
        p.base_url = "http://localhost:11434/v1".into();
        p.model = "test-model".into();
        p.needs_key = false;
        app.aichat.loaded = true;
        app.aichat.agent = Agent::new(p);
        (app, seen)
    }

    fn call(name: &str, args: Value) -> Value {
        json!({"choices": [{"message": {"content": "", "tool_calls": [
            {"id": format!("c-{name}"), "type": "function", "function": {"name": name, "arguments": args.to_string()}}
        ]}, "finish_reason": "tool_calls"}]})
    }

    fn text(t: &str) -> Value {
        json!({"choices": [{"message": {"content": t}, "finish_reason": "stop"}]})
    }

    fn count(app: &mut CadApp) -> u64 {
        app.session.execute("drawing.inspect", &json!({})).unwrap()["entityCount"].as_u64().unwrap()
    }

    #[test]
    fn a_question_draws_after_the_engineers_yes_and_can_be_undone() {
        let (mut app, seen) = app_with(vec![call("drawing_info", json!({})), call("mcndh", json!({})), text("Đã vẽ mặt cắt ngang.")]);
        let ctx = egui::Context::default();
        let before = count(&mut app);
        ask(&mut app, &ctx, "Vẽ mặt cắt ngang điển hình").unwrap();
        // Reading the drawing needs no yes; drawing does.
        for _ in 0..4 {
            poll(&mut app, &ctx);
        }
        assert!(matches!(&app.aichat.pending, Some(Action::Run { command, .. }) if command == "mcndh"), "{:?}", app.aichat.agent.log);
        assert_eq!(count(&mut app), before, "nothing drawn before the yes");
        answer(&mut app, &ctx, true);
        for _ in 0..4 {
            poll(&mut app, &ctx);
        }
        assert!(!app.aichat.waiting());
        let after = count(&mut app);
        assert!(after > before, "the section was drawn");
        assert_eq!(app.aichat.agent.changes, 1);
        assert!(matches!(app.aichat.agent.log.last(), Some(Entry::Ai(t)) if t.contains("mặt cắt")));
        let reqs = seen.lock().unwrap();
        assert_eq!(reqs.len(), 3);
        assert!(reqs.iter().all(|r| r.url == "http://localhost:11434/v1/chat/completions"));
        let last: Value = serde_json::from_str(reqs[2].body.as_deref().unwrap()).unwrap();
        assert!(last["messages"].as_array().unwrap().iter().any(|m| m["role"] == "tool" && m["tool_call_id"] == "c-mcndh"));
        drop(reqs);
        undo_turn(&mut app);
        assert_eq!(count(&mut app), before, "one press takes back everything the AI drew");
    }

    #[test]
    fn saying_no_and_forbidden_commands_leave_the_drawing_alone() {
        let (mut app, _) = app_with(vec![
            call("run_command", json!({"command": "saveas", "params": {"path": "C:/x.dwg"}})),
            call("vncau", json!({})),
            text("Vâng, em không vẽ."),
        ]);
        let ctx = egui::Context::default();
        let before = count(&mut app);
        ask(&mut app, &ctx, "lưu rồi vẽ cầu").unwrap();
        for _ in 0..4 {
            poll(&mut app, &ctx);
        }
        assert!(app.aichat.pending.is_some(), "the refused save went back to the AI, which then asked to draw");
        answer(&mut app, &ctx, false);
        for _ in 0..4 {
            poll(&mut app, &ctx);
        }
        assert_eq!(count(&mut app), before);
        assert_eq!(app.aichat.agent.changes, 0);
        assert!(app.aichat.agent.log.iter().any(|e| matches!(e, Entry::Step { status: StepStatus::Skipped, command, .. } if command == "saveas")));
    }

    #[test]
    fn no_service_and_lost_connections_are_reported() {
        let (mut app, _) = app_with(vec![]);
        let ctx = egui::Context::default();
        ask(&mut app, &ctx, "xin chào").unwrap();
        poll(&mut app, &ctx);
        assert!(!app.aichat.waiting());
        assert!(
            matches!(app.aichat.agent.log.last(), Some(Entry::Error(e)) if e.contains("Ollama") || e.contains("máy")),
            "{:?}",
            app.aichat.agent.log
        );
        // The web build has no network for the panel.
        let mut web = CadApp::new(cadcraft_engine::Session::new(), Services::default());
        web.aichat.loaded = true;
        let mut p = Provider::from_preset(preset("ollama").unwrap());
        p.model = "m".into();
        web.aichat.agent = Agent::new(p);
        ask(&mut web, &ctx, "xin chào").unwrap();
        assert!(matches!(web.aichat.agent.log.last(), Some(Entry::Error(_))));
        // A key is required before anything is sent to a paid service.
        web.aichat.agent = Agent::new(Provider::default());
        assert!(ask(&mut web, &ctx, "x").unwrap_err().contains("khóa"));
    }

    #[test]
    fn the_command_opens_the_panel_and_says_where_data_goes() {
        let mut app = CadApp::new(cadcraft_engine::Session::new(), Services::default());
        let v = app.run("aichat", json!({})).unwrap();
        assert_eq!(v["open"], true);
        assert_eq!(v["available"], false);
        assert_eq!(v["local"], false);
        let v = app.run("ui.aichat", json!({"open": false})).unwrap();
        assert_eq!(v["open"], false);
    }
}
