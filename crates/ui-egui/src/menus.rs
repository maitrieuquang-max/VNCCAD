//! Menus (in-window menu bar; the native macOS menu is built from the same tree), UI-only
//! commands and keyboard shortcuts.

use serde_json::{Value, json};

use crate::CadApp;

/// The top-level menus, in order.
pub const MENUS: &[&str] = &["File", "Edit", "View", "Insert", "Format", "Tools", "Draw", "Dimension", "Modify", "Window", "Help"];

/// UI-only commands: (id, label, menu path, shortcut).
pub const UI_COMMANDS: &[(&str, &str, &[&str], Option<&str>)] = &[
    ("ui.open", "Open...", &[], Some("Cmd+O")),
    ("ui.road", "Road & Bridge Tools...", &["Tools", "Road & Bridge Tools..."], None),
    ("ui.claude", "Kết nối Claude...", &["Tools", "Kết nối Claude..."], None),
    ("claude", "Kết nối Claude (CLAUDE)", &[], None),
    ("ui.aichat", "Trợ lý AI (chat)...", &["Tools", "Trợ lý AI (chat)..."], None),
    ("aichat", "Trợ lý AI (AICHAT)", &[], None),
    ("ui.saveas", "Save As...", &[], None),
    ("ui.sample", "Open Sample Drawing", &["Help", "Open Sample Drawing"], None),
    ("ui.toggle.toolsets", "Tool Sets", &["Window", "Tool Sets"], Some("Cmd+3")),
    ("ui.toggle.palettes", "Properties Inspector", &["Window", "Properties Inspector"], Some("Cmd+1")),
    ("ui.toggle.toolbar", "Tool Bar", &["Window", "Tool Bar"], None),
    ("ui.toggle.filetabs", "File Tab", &["Window", "File Tab"], None),
    ("ui.toggle.statusbar", "Status Bar", &["Window", "Status Bar"], None),
    ("ui.toggle.cmdline", "Command Line", &["Window", "Command Line"], Some("Cmd+9")),
    ("ui.toggle.viewcube", "ViewCube", &["View", "ViewCube", "On"], None),
    ("ui.toggle.ucsicon", "UCS Icon", &["View", "UCS Icon", "On"], None),
    ("ui.toggle.menubar", "In-window Menu Bar", &["Window", "In-window Menu Bar"], None),
    ("ui.hidepalettes", "Hide Palettes", &["Window", "Hide Palettes"], None),
    ("ui.resetpalettes", "Reset Palettes", &["Window", "Reset Palettes"], None),
    ("ui.language", "Giao diện tiếng Việt / English", &["Window", "Giao diện tiếng Việt / English"], None),
    ("ui.bugreport", "Gom thông tin báo lỗi...", &["Help", "Gom thông tin báo lỗi..."], None),
    ("ui.start", "Start", &["Window", "Start"], None),
    ("ui.dialog.layers", "Layer Properties Manager", &["Window", "Layers"], None),
    ("ui.dialog.blocks", "Blocks", &["Window", "Blocks"], None),
    ("ui.dialog.qselect", "Quick Select...", &[], None),
    ("ui.dialog.parameters", "Parameters Manager", &["Window", "Parameters Manager"], None),
    ("ui.dialog.dsettings", "Drafting Settings...", &[], None),
    ("ui.dialog.about", "About CADCraft", &["Help", "About CADCraft"], None),
    ("ui.dialog.commands", "Command Reference", &["Help", "CADCraft Help"], Some("F1")),
    ("ui.noop", "", &[], None),
    ("ui.quit", "Quit CADCraft", &[], Some("Cmd+Q")),
];

pub fn is_ui_command(id: &str) -> bool {
    UI_COMMANDS.iter().any(|c| c.0 == id)
}

/// Write the active drawing in the format named by `name`'s extension and hand it to the
/// browser as a download (VNCCad web build).
fn download_drawing(app: &mut CadApp, name: &str) -> Result<Value, String> {
    let hooks = cadcraft_engine::cmd::file::io().ok_or_else(|| "file formats are not available in this build".to_string())?;
    let r = (|| {
        let doc = app.session.doc().map_err(|e| e.to_string())?;
        let bytes = (hooks.write)(doc, name)?;
        if let Some(dl) = app.services.download.as_ref() {
            dl(name, &bytes);
        }
        if let Ok(st) = app.session.state_mut() {
            st.saved = st.doc.clone();
            st.title = name.to_string();
        }
        Ok(json!({ "file": name, "bytes": bytes.len() }))
    })();
    echo_result(app, r, "Drawing")
}

/// Echo a file result (or error) on the command line.
fn echo_result(app: &mut CadApp, r: Result<Value, String>, what: &str) -> Result<Value, String> {
    match &r {
        Ok(v) => {
            let f = v.get("file").or_else(|| v.get("path")).and_then(Value::as_str).unwrap_or("");
            let n = v.get("bytes").and_then(Value::as_u64).unwrap_or(0);
            app.session.echo(format!("{what} saved: {f} ({n} bytes)"));
        }
        Err(e) => app.session.echo(e.clone()),
    }
    r
}

/// Run a UI-only command. `None` if `id` isn't one.
pub fn run_ui_command(app: &mut CadApp, id: &str, params: &Value) -> Option<Result<Value, String>> {
    let toggle = |b: &mut bool, p: &Value| {
        *b = p.get("on").and_then(Value::as_bool).unwrap_or(!*b);
    };
    let no_path = params.is_null() || (params.get("path").is_none() && params.get("data").is_none());
    // VNCCad: dialogs for UNITS, STYLE, DIMSTYLE, PLOT, PAGESETUP, ALIASEDIT, REINIT, XREF.
    if params.is_null()
        && let Some(r) = crate::vdlg::route(app, id)
    {
        return Some(r);
    }
    let r = match id {
        "blockfromfile" if no_path => {
            app.session.insert_next_open = true;
            if let Some(req) = app.services.request_open.as_ref() {
                req();
                return Some(Ok(Value::Null));
            }
            match app.services.pick_open.as_ref().and_then(|f| f()) {
                Some(p) => app.open_path(&p),
                None => app.session.insert_next_open = false,
            }
            Ok(Value::Null)
        }
        "recover" if no_path => {
            app.session.audit_next_open = true;
            if let Some(req) = app.services.request_open.as_ref() {
                req();
                return Some(Ok(Value::Null));
            }
            match app.services.pick_open.as_ref().and_then(|f| f()) {
                Some(p) => app.open_path(&p),
                None => app.session.audit_next_open = false,
            }
            Ok(Value::Null)
        }
        // VNCCad: one zip with what a bug report needs (version, system, the command line history
        // and the current drawing as DXF), saved where the user picks / downloaded on the web.
        "ui.bugreport" => {
            let (name, bytes, msg) = bug_report(app);
            let data = cadcraft_engine::cmd::file::base64_encode(&bytes);
            return run_ui_command(app, "ui.savebytes", &json!({ "name": name, "data": data, "message": msg }));
        }
        // VNCCad: switch the interface between Vietnamese and English (saved for next time).
        "ui.language" => {
            let vi = match params.get("vi").and_then(Value::as_bool) {
                Some(v) => v,
                None => !crate::i18n::is_vietnamese(),
            };
            crate::i18n::set_vietnamese(vi);
            if let Some(set) = app.services.prefs_set.as_ref() {
                set(crate::i18n::PREF, if vi { "vi" } else { "en" });
            }
            app.session.echo(if vi { "Giao diện: tiếng Việt." } else { "Interface: English." });
            Ok(Value::Null)
        }
        // VNCCad: bytes made by a command (EXPORTKMZ): a download on the web, a save dialog on
        // the desktop.
        "ui.savebytes" => {
            let name = params.get("name").and_then(Value::as_str).unwrap_or("export.bin").to_string();
            let bytes = params.get("data").and_then(Value::as_str).and_then(cadcraft_engine::cmd::file::base64_decode).unwrap_or_default();
            let msg = params.get("message").and_then(Value::as_str).unwrap_or("").to_string();
            if app.services.pick_save.is_none() {
                if let Some(dl) = app.services.download.as_ref() {
                    dl(&name, &bytes);
                    app.session.echo(msg);
                }
                return Some(Ok(Value::Null));
            }
            if let Some(path) = app.services.pick_save.as_ref().and_then(|f| f(&name)) {
                #[cfg(not(target_arch = "wasm32"))]
                match std::fs::write(&path, &bytes) {
                    Ok(()) => app.session.echo(format!("{msg} Tệp: {path}")),
                    Err(e) => app.session.echo(format!("Không ghi được {path}: {e}")),
                }
                #[cfg(target_arch = "wasm32")]
                let _ = path;
            }
            Ok(Value::Null)
        }
        "importkml" if no_path => run_ui_command(app, "ui.open", &Value::Null).unwrap_or(Ok(Value::Null)),
        "ui.open" | "open" if no_path => {
            if let Some(req) = app.services.request_open.as_ref() {
                req();
                return Some(Ok(Value::Null));
            }
            let picked = app.services.pick_open.as_ref().and_then(|f| f());
            if let Some(p) = picked {
                app.open_path(&p);
            }
            Ok(Value::Null)
        }
        // VNCCad: pick a .lsp to load or a .scr to run (the file goes through open, which
        // loads/runs it by its extension).
        "appload" | "ap" | "script" | "scr" if params.is_null() => {
            if let Some(req) = app.services.request_open.as_ref() {
                req();
                return Some(Ok(Value::Null));
            }
            if let Some(p) = app.services.pick_open.as_ref().and_then(|f| f()) {
                app.open_path(&p);
            }
            Ok(Value::Null)
        }
        "cjkfont" => {
            if cadcraft_fonts::ttf::fallback_cjk().is_some() {
                app.session.echo("Đã có font cho chữ Trung/Nhật/Hàn.");
            } else if let Some(f) = app.services.local_fonts.as_ref() {
                app.session.echo("Đang tìm font chữ Trung/Nhật/Hàn: trước hết trong máy (Chrome/Edge sẽ hỏi quyền), nếu không có thì tải font mã nguồn mở (~11 MB, chỉ tải một lần, sau đó dùng được khi offline)…");
                f();
            } else {
                app.session
                    .echo("Không tìm thấy font có chữ Trung/Nhật/Hàn trên máy: kéo-thả một file font (ví dụ simsun.ttc, msyh.ttc) vào cửa sổ.");
            }
            return Some(Ok(Value::Null));
        }
        "ui.saveas" | "saveas" if no_path => {
            let name = app.session.state().map(|s| s.title.clone()).unwrap_or_else(|_| "Drawing.dxf".into());
            let name = if name.contains('.') { name } else { format!("{name}.dxf") };
            if app.services.pick_save.is_none() && app.services.download.is_some() {
                return Some(download_drawing(app, &name));
            }
            if let Some(p) = app.services.pick_save.as_ref().and_then(|f| f(&name)) {
                return Some(app.session.execute("saveas", &json!({ "path": p })).map_err(|e| e.to_string()));
            }
            Ok(Value::Null)
        }
        // VNCCad: share the window with Claude. With no parameters (menu, tool bar, typed
        // CLAUDE) the dialog opens; programmatic calls pass {action: "on" | "off" | "install"}.
        "ui.claude" | "claude" => {
            let action = params.get("action").and_then(Value::as_str).unwrap_or("").to_string();
            let r = match action.as_str() {
                "" => {
                    app.ui.claude_dialog = true;
                    return Some(Ok(Value::Null));
                }
                "on" => app
                    .start_claude()
                    .map(|p| json!({ "shared": true, "port": p, "message": format!("Claude đã điều khiển được VNCCad (cổng 127.0.0.1:{p}).") })),
                "off" => {
                    app.stop_claude();
                    Ok(json!({ "shared": false, "message": "Đã ngừng cho Claude điều khiển VNCCad." }))
                }
                "install" => match app.services.install_claude.as_ref() {
                    Some(f) => f().map(|m| json!({ "message": m })),
                    None => Err("Chỉ bản VNCCad cài trên máy tính mới cài được vào Claude Desktop.".to_string()),
                },
                other => Err(format!("CLAUDE: không hiểu \"{other}\" (dùng on, off hoặc install)")),
            };
            let msg = match &r {
                Ok(v) => v.get("message").and_then(Value::as_str).unwrap_or("").to_string(),
                Err(e) => e.clone(),
            };
            app.session.echo(msg.clone());
            app.ui.claude_msg = msg;
            r
        }
        // VNCCad: the AI chat panel. No parameters toggle it; {open: bool} sets it.
        "ui.aichat" | "aichat" => crate::aichat::command(app, params),
        "ui.road" => {
            app.ui.road = Some(app.ui.road.take().unwrap_or_default());
            Ok(Value::Null)
        }
        "tracdoc" | "td" | "tracngang" | "tn" | "bangkl" if params.is_null() => {
            let mut d = app.ui.road.take().unwrap_or_default();
            d.tab = match id {
                "tracngang" | "tn" => 1,
                "bangkl" => 2,
                _ => 0,
            };
            app.ui.road = Some(d);
            return Some(Ok(Value::Null));
        }
        "xattach" | "xa" if params.is_null() => {
            if app.services.request_open.is_some() {
                app.ui.xattach_pick = true;
                return Some(Ok(Value::Null));
            }
            if let Some(p) = app.services.pick_open.as_ref().and_then(|f| f()) {
                return Some(app.run("xattach", json!({ "path": p })));
            }
            Ok(Value::Null)
        }
        "pdfattach" | "pdfa" if params.is_null() => {
            if let Some(req) = app.services.request_open.as_ref() {
                req();
                return Some(Ok(Value::Null));
            }
            if let Some(p) = app.services.pick_image.as_ref().and_then(|f| f()) {
                crate::canvas::reload_images(app);
                return Some(app.run(if p.to_ascii_lowercase().ends_with(".pdf") { "pdfattach" } else { "imageattach" }, json!({ "path": p })));
            }
            Ok(Value::Null)
        }
        "imageattach" | "iat" if params.is_null() => {
            if let Some(req) = app.services.request_open.as_ref() {
                // Web: the browser's picker accepts images; the file is attached when it arrives.
                req();
                return Some(Ok(Value::Null));
            }
            if let Some(p) = app.services.pick_image.as_ref().and_then(|f| f()) {
                crate::canvas::reload_images(app);
                return Some(app.run(if p.to_ascii_lowercase().ends_with(".pdf") { "pdfattach" } else { "imageattach" }, json!({ "path": p })));
            }
            Ok(Value::Null)
        }
        // VNCCad: DesignCenter and Tool Palettes are tabs of the right palette.
        "sheetset.show" => {
            app.ui.show_palettes = true;
            app.ui.palette_tab = 3;
            Ok(Value::Null)
        }
        "adcenter" | "toolpalettes" | "sheetset" | "ssm" => {
            let tab = match id {
                "adcenter" => 1,
                "toolpalettes" => 2,
                _ => 3,
            };
            if app.ui.show_palettes && app.ui.palette_tab == tab {
                app.ui.palette_tab = 0;
            } else {
                app.ui.show_palettes = true;
                app.ui.palette_tab = tab;
            }
            Ok(Value::Null)
        }
        // VNCCad: a text file written by a LISP routine on the web: hand it to the browser.
        "download" => {
            let name = params.get("name").and_then(Value::as_str).unwrap_or("vnccad.txt").to_string();
            let bytes = params.get("data").and_then(Value::as_str).and_then(cadcraft_engine::cmd::file::base64_decode).unwrap_or_default();
            if let Some(dl) = app.services.download.as_ref() {
                dl(&name, &bytes);
                app.session.echo(format!("Đã tải xuống {name}."));
            }
            Ok(Value::Null)
        }
        // Only interactive invocations (menu, toolbar, command line) pick a file; JSON calls with
        // parameters keep returning base64 `data` and never open a dialog.
        "printer" => {
            let stem = app.session.state().map(|s| s.title.clone()).unwrap_or_else(|_| "Drawing".into());
            let stem = stem.rsplit_once('.').map_or(stem.as_str(), |(a, _)| a).to_string();
            let name = format!("{stem}.pdf");
            let opts = if params.is_null() { json!({}) } else { params.clone() };
            let r = app.session.execute("printer", &opts).map_err(|e| e.to_string()).and_then(|v| {
                let data = v.get("data").and_then(Value::as_str).ok_or_else(|| "no PDF data".to_string())?;
                cadcraft_engine::cmd::file::base64_decode(data).ok_or_else(|| "invalid PDF data".to_string())
            });
            let r = match (r, app.services.print_pdf.as_ref()) {
                (Ok(bytes), Some(print)) => print(&name, &bytes),
                (Ok(_), None) => Err("Bản này chưa in thẳng ra máy in được: dùng PLOT để lưu PDF rồi in.".into()),
                (Err(e), _) => Err(e),
            };
            match r {
                Ok(m) => app.session.echo(m),
                Err(e) => app.session.echo(format!("Không in được: {e}")),
            }
            Ok(Value::Null)
        }
        "plot.now" | "exportpdf" | "publish" if params.is_null() => {
            let id = if id == "plot.now" { "plot" } else { id };
            let stem = app.session.state().map(|s| s.title.clone()).unwrap_or_else(|_| "Drawing".into());
            let stem = stem.rsplit_once('.').map_or(stem.as_str(), |(a, _)| a).to_string();
            let name = format!("{stem}.pdf");
            let mut opts = json!({});
            if app.services.pick_save.is_none() && app.services.download.is_some() {
                let r = app.session.execute(id, &opts).map_err(|e| e.to_string());
                let r = r.and_then(|v| {
                    let data = v.get("data").and_then(Value::as_str).ok_or_else(|| "no PDF data".to_string())?;
                    let bytes = cadcraft_engine::cmd::file::base64_decode(data).ok_or_else(|| "invalid PDF data".to_string())?;
                    if let Some(dl) = app.services.download.as_ref() {
                        dl(&name, &bytes);
                    }
                    Ok(json!({ "file": name, "bytes": bytes.len() }))
                });
                return Some(echo_result(app, r, "PDF"));
            }
            match app.services.pick_save.as_ref().and_then(|f| f(&name)) {
                Some(p) => {
                    if let Some(o) = opts.as_object_mut() {
                        o.insert("path".into(), json!(p));
                    }
                    let r = app.session.execute(id, &opts).map_err(|e| e.to_string());
                    return Some(echo_result(app, r, "PDF"));
                }
                None => Ok(Value::Null),
            }
        }
        "qsave" if no_path && app.session.state().is_ok_and(|s| s.path.is_none()) => return run_ui_command(app, "ui.saveas", &Value::Null),
        "ui.edit" => {
            if let Some(h) = params.get("handle").and_then(Value::as_str).and_then(cadcraft_doc::Handle::parse_hex) {
                crate::vdlg::open_edit(app, h);
            }
            Ok(Value::Null)
        }
        "ui.sample" => {
            let d = cadcraft_engine::sample::default_sample();
            app.session.open_drawing(d, "Bracket", None);
            app.canvas.zoom_pending = true;
            app.ui.start_tab = false;
            Ok(Value::Null)
        }
        "ui.toggle.toolsets" => {
            toggle(&mut app.ui.show_toolsets, params);
            Ok(Value::Null)
        }
        "ui.toggle.palettes" => {
            toggle(&mut app.ui.show_palettes, params);
            Ok(Value::Null)
        }
        "ui.toggle.toolbar" => {
            toggle(&mut app.ui.show_toolbar, params);
            Ok(Value::Null)
        }
        "ui.toggle.filetabs" => {
            toggle(&mut app.ui.show_file_tabs, params);
            Ok(Value::Null)
        }
        "ui.toggle.statusbar" => {
            toggle(&mut app.ui.show_status_bar, params);
            Ok(Value::Null)
        }
        "ui.toggle.cmdline" => {
            toggle(&mut app.ui.show_command_line, params);
            Ok(Value::Null)
        }
        "ui.toggle.viewcube" => {
            toggle(&mut app.ui.show_viewcube, params);
            Ok(Value::Null)
        }
        "ui.toggle.ucsicon" => {
            toggle(&mut app.ui.show_ucs_icon, params);
            Ok(Value::Null)
        }
        "ui.toggle.menubar" => {
            toggle(&mut app.ui.in_window_menu, params);
            Ok(Value::Null)
        }
        "ui.hidepalettes" => {
            app.ui.show_palettes = false;
            app.ui.show_toolsets = false;
            Ok(Value::Null)
        }
        "ui.resetpalettes" => {
            let menu = app.ui.in_window_menu;
            app.ui = crate::UiState { in_window_menu: menu, ..Default::default() };
            Ok(Value::Null)
        }
        "ui.start" => {
            app.ui.start_tab = true;
            Ok(Value::Null)
        }
        "ui.dialog.layers"
        | "ui.dialog.blocks"
        | "ui.dialog.dsettings"
        | "ui.dialog.about"
        | "ui.dialog.commands"
        | "ui.dialog.qselect"
        | "ui.dialog.parameters" => {
            app.ui.dialog = Some(id.trim_start_matches("ui.dialog.").to_string());
            Ok(Value::Null)
        }
        "ui.dialog.close" => {
            app.ui.dialog = None;
            Ok(Value::Null)
        }
        "ui.quit" => {
            app.quit_requested = true;
            Ok(Value::Null)
        }
        "ui.noop" => Ok(Value::Null),
        "layer" | "la" | "layers" if params.is_null() => {
            app.ui.dialog = Some("layers".into());
            Ok(Value::Null)
        }
        // Typed or menu-invoked (no parameters) these open their dialogs; JSON calls run the command.
        "qselect" | "qs" if params.is_null() => {
            app.ui.dialog = Some("qselect".into());
            Ok(Value::Null)
        }
        "parameters" | "par" if params.is_null() => {
            app.ui.dialog = Some("parameters".into());
            Ok(Value::Null)
        }
        "parametersclose" if params.is_null() => {
            if app.ui.dialog.as_deref() == Some("parameters") {
                app.ui.dialog = None;
            }
            Ok(Value::Null)
        }
        _ => return None,
    };
    Some(r)
}

/// The bug report bundle: (file name, zip bytes, message).
pub fn bug_report(app: &CadApp) -> (String, Vec<u8>, String) {
    let s = &app.session;
    let mut info = String::new();
    info.push_str(&format!("VNCCad {} (bản dựng {})\n", env!("CARGO_PKG_VERSION"), option_env!("CADCRAFT_BUILD_SHA").unwrap_or("dev")));
    info.push_str(&format!("Hệ điều hành: {} {}\n", std::env::consts::OS, std::env::consts::ARCH));
    info.push_str(&format!("Giao diện: {}\n", if crate::i18n::is_vietnamese() { "tiếng Việt" } else { "English" }));
    info.push_str(&format!("Số bản vẽ đang mở: {}\n", s.docs.len()));
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    if let Ok(st) = s.state() {
        info.push_str(&format!("Bản vẽ hiện tại: {} ({} đối tượng)\n", st.title, st.doc.model.len()));
        if let Some(io) = cadcraft_engine::cmd::file::io()
            && let Ok(b) = (io.write)(&st.doc, "ban-ve.dxf")
        {
            files.push(("ban-ve.dxf".into(), b));
        }
    }
    info.push_str("\nHãy ghi thêm: đang làm gì, bấm gì, thấy gì, mong đợi gì.\n\n--- Dòng lệnh (gần nhất) ---\n");
    let from = s.log.len().saturating_sub(500);
    for l in s.log.iter().skip(from) {
        info.push_str(l);
        info.push('\n');
    }
    files.insert(0, ("thong-tin.txt".into(), info.into_bytes()));
    let refs: Vec<(&str, &[u8])> = files.iter().map(|(n, b)| (n.as_str(), b.as_slice())).collect();
    let zip = cadcraft_io::kml::zip_files(&refs);
    let msg = format!(
        "Đã gom thông tin báo lỗi ({} KB): phiên bản, hệ điều hành, lịch sử dòng lệnh và bản vẽ hiện tại. Bản vẽ có thể là tài liệu nội bộ: chỉ gửi cho người phụ trách VNCCad.",
        zip.len().div_ceil(1024)
    );
    ("VNCCad-bao-loi.zip".into(), zip, msg)
}

/// A menu entry.
#[derive(Clone, Debug)]
pub enum Entry {
    Item { label: String, id: String, shortcut: Option<String>, enabled: bool },
    Sub { label: String, children: Vec<Entry> },
}

/// The full menu tree from the command registry plus UI commands, in registration order.
pub fn tree(app: &CadApp) -> Vec<(String, Vec<Entry>)> {
    let mut out: Vec<(String, Vec<Entry>)> = MENUS.iter().map(|m| (m.to_string(), Vec::new())).collect();
    let mut add = |path: &[&str], label: &str, id: &str, shortcut: Option<&str>, enabled: bool| {
        let Some((top, rest)) = path.split_first() else { return };
        let Some((_, entries)) = out.iter_mut().find(|(m, _)| m == top) else { return };
        let mut cur = entries;
        let n = rest.len();
        for (i, seg) in rest.iter().enumerate() {
            if i + 1 == n {
                cur.push(Entry::Item {
                    label: if seg.is_empty() { label.to_string() } else { seg.to_string() },
                    id: id.to_string(),
                    shortcut: shortcut.map(str::to_string),
                    enabled,
                });
            } else {
                let pos = cur.iter().position(|e| matches!(e, Entry::Sub { label, .. } if label == seg));
                let idx = match pos {
                    Some(p) => p,
                    None => {
                        cur.push(Entry::Sub { label: seg.to_string(), children: Vec::new() });
                        cur.len() - 1
                    }
                };
                let Some(Entry::Sub { children, .. }) = cur.get_mut(idx) else { return };
                cur = children;
            }
        }
    };
    for c in cadcraft_engine::command_specs() {
        if !c.menu.is_empty() {
            add(c.menu, c.label, c.id, c.shortcut, (c.enabled)(&app.session).is_ok());
        }
    }
    for (id, label, menu, sc) in UI_COMMANDS {
        if !menu.is_empty() {
            add(menu, label, id, *sc, true);
        }
    }
    // VNCCad: labels in the interface language (ids unchanged).
    fn translate(e: &mut Entry) {
        match e {
            Entry::Item { label, .. } => *label = crate::i18n::tr(label).to_string(),
            Entry::Sub { label, children } => {
                *label = crate::i18n::tr(label).to_string();
                children.iter_mut().for_each(translate);
            }
        }
    }
    for (name, entries) in out.iter_mut() {
        *name = crate::i18n::tr(name).to_string();
        entries.iter_mut().for_each(translate);
    }
    out
}

fn entry_ui(ui: &mut egui::Ui, e: &Entry, clicked: &mut Option<String>) {
    match e {
        Entry::Item { label, id, shortcut, enabled } => {
            let mut b = egui::Button::new(label);
            if let Some(s) = shortcut {
                b = b.shortcut_text(s.replace("Cmd+", "⌘").replace("Shift+", "⇧"));
            }
            if ui.add_enabled(*enabled, b).clicked() {
                *clicked = Some(id.clone());
                ui.close();
            }
        }
        Entry::Sub { label, children } => {
            ui.menu_button(label, |ui| {
                for c in children {
                    entry_ui(ui, c, clicked);
                }
            });
        }
    }
}

pub fn menu_bar(app: &mut CadApp, ui: &mut egui::Ui) {
    let t = crate::theme::Tokens::get();
    let tree = tree(app);
    let mut clicked = None;
    egui::Panel::top("cc_menubar").exact_size(22.0).frame(egui::Frame::NONE.fill(t.chrome_dark).inner_margin(egui::Margin::symmetric(6, 0))).show(
        ui,
        |ui| {
            egui::MenuBar::new().ui(ui, |ui| {
                for (name, entries) in &tree {
                    ui.menu_button(name, |ui| {
                        for e in entries {
                            entry_ui(ui, e, &mut clicked);
                        }
                    });
                }
            });
        },
    );
    if let Some(id) = clicked {
        activate(app, &id);
    }
}

/// Like choosing a menu item: starts the command interactively.
pub fn activate(app: &mut CadApp, id: &str) {
    app.cmd.buffer.clear();
    app.start(id);
}

/// Keyboard shortcuts and function keys.
pub fn shortcuts(app: &mut CadApp, ctx: &egui::Context) {
    use egui::{Key, KeyboardShortcut, Modifiers};
    let sc = |m: Modifiers, k: Key| KeyboardShortcut::new(m, k);
    let cmd = Modifiers::COMMAND;
    let cmd_shift = Modifiers::COMMAND | Modifiers::SHIFT;
    let pairs: &[(KeyboardShortcut, &str)] = &[
        (sc(cmd_shift, Key::Z), "redo"),
        (sc(cmd, Key::Z), "undo"),
        (sc(cmd, Key::Y), "redo"),
        (sc(cmd, Key::N), "new"),
        (sc(cmd, Key::O), "ui.open"),
        (sc(cmd_shift, Key::S), "ui.saveas"),
        (sc(cmd, Key::S), "qsave"),
        (sc(cmd, Key::A), "selectall"),
        (sc(cmd_shift, Key::C), "copybase"),
        (sc(cmd, Key::C), "copyclip"),
        (sc(cmd, Key::X), "cutclip"),
        (sc(cmd_shift, Key::V), "pasteblock"),
        (sc(cmd, Key::V), "pasteclip"),
        (sc(cmd, Key::Num1), "ui.toggle.palettes"),
        (sc(cmd, Key::Num2), "adcenter"),
        (sc(cmd, Key::Num3), "ui.toggle.toolsets"),
        (sc(cmd, Key::Num9), "ui.toggle.cmdline"),
        (sc(Modifiers::NONE, Key::F1), "ui.dialog.commands"),
        (sc(Modifiers::NONE, Key::F3), "osnap"),
        (sc(Modifiers::NONE, Key::F7), "grid"),
        (sc(Modifiers::NONE, Key::F8), "ortho"),
        (sc(Modifiers::NONE, Key::F9), "snap"),
        (sc(Modifiers::NONE, Key::F10), "polar"),
        (sc(Modifiers::NONE, Key::F11), "otrack"),
        (sc(Modifiers::NONE, Key::F12), "dynmode"),
    ];
    if ctx.egui_wants_keyboard_input() {
        return;
    }
    let mut fire = Vec::new();
    // VNCCad: the desktop turns Ctrl+C / Ctrl+X / Ctrl+V into clipboard events (no key event
    // reaches us), and Ctrl+V only when the system clipboard holds text.
    ctx.input(|i| {
        for ev in &i.events {
            let id = match ev {
                egui::Event::Copy if i.modifiers.shift => "copybase",
                egui::Event::Copy => "copyclip",
                egui::Event::Cut => "cutclip",
                egui::Event::Paste(_) if i.modifiers.shift => "pasteblock",
                egui::Event::Paste(_) => "pasteclip",
                _ => continue,
            };
            if !fire.contains(&id) {
                fire.push(id);
            }
        }
    });
    ctx.input_mut(|i| {
        for (s, id) in pairs {
            if i.consume_shortcut(s) && !fire.contains(id) {
                fire.push(*id);
            }
        }
    });
    if fire.iter().any(|id| ["copyclip", "cutclip", "copybase"].contains(id)) {
        // Something in the system clipboard, so that Ctrl+V comes back as a paste event.
        ctx.copy_text("VNCCad".into());
    }
    for id in fire {
        // Toggles run transparently (they don't cancel the active command).
        let transparent = ["osnap", "grid", "ortho", "snap", "polar", "otrack", "dynmode"].contains(&id);
        if transparent || id.starts_with("ui.") {
            match app.session.execute(id, &json!({})) {
                Ok(v) => {
                    if let Some(m) = v.get("message").and_then(Value::as_str) {
                        app.session.echo(m.to_string());
                    }
                }
                Err(_) => {
                    let _ = app.run(id, json!({}));
                }
            }
        } else {
            activate(app, id);
        }
    }
}

#[cfg(test)]
mod bug_report_tests {
    #[test]
    fn bundle_has_info_and_drawing() {
        let mut app = crate::CadApp::new(cadcraft_engine::Session::new(), crate::Services::default());
        let _ = app.session.execute("line", &serde_json::json!({ "points": [[0, 0], [10, 0]] }));
        app.session.echo("LINE");
        let (name, zip, msg) = super::bug_report(&app);
        assert!(name.ends_with(".zip") && msg.contains("KB"));
        assert_eq!(zip.get(..2), Some(&b"PK"[..]));
        let count = zip.windows(4).filter(|w| *w == [0x50, 0x4b, 0x01, 0x02]).count();
        assert!(count >= 1);
    }
}
