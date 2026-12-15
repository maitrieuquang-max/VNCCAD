//! CADCraft desktop app.
//!
//! Usage: `cadcraft [--control <port>] [--sample] [files…]`
//!
//! `--control <port>` (or `CADCRAFT_CONTROL_PORT`) starts a localhost JSON-lines control server:
//! `{"id":1,"token":"…","method":"cmdline.input","params":{"text":"circle 0,0 5"}}` →
//! `{"id":1,"ok":true,…}`. VNCCad: the same server is started from Tools > Kết nối Claude (on
//! a free port). Either way the port and a fresh token are written to the link file that
//! `vnccad-cli mcp --auto` reads (see `cadcraft_mcp::link`). See `cadcraft_ui_egui::control`
//! for the methods.
#![cfg_attr(all(target_os = "windows", not(debug_assertions)), windows_subsystem = "windows")]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

mod ai_host;
mod autosave_store;
mod control_server;
#[cfg(target_os = "macos")]
mod native_menu;

use cadcraft_engine::Session;
use cadcraft_ui_egui::{CadApp, ClaudeLink, Services};

struct App(CadApp, #[cfg(target_os = "macos")] Option<native_menu::NativeMenu>);

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        #[cfg(target_os = "macos")]
        {
            if self.1.is_none() && std::env::var_os("CADCRAFT_NO_NATIVE_MENU").is_none() {
                self.1 = Some(native_menu::NativeMenu::install(&mut self.0));
            }
            if let Some(m) = &mut self.1 {
                m.poll(&mut self.0, ctx);
            }
        }
        self.0.logic(ctx);
        if self.0.quit_requested {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
    fn on_exit(&mut self) {
        // VNCCad: close the Claude control port and remove its link file.
        self.0.stop_claude();
    }
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        self.0.raw_input_hook(raw);
        self.0.intercept_keys(ctx, raw);
    }
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.0.ui(ui);
    }
}

/// File format hooks for the engine (it stays I/O-agnostic).
pub fn install_io() {
    cadcraft_engine::cmd::file::set_io(cadcraft_engine::cmd::file::IoHooks {
        read: |b, name| cadcraft_io::read(b, name).map_err(|e| e.to_string()),
        write: |d, name| cadcraft_io::write(d, name).map_err(|e| e.to_string()),
        plot: Some(|d, space, opts| cadcraft_io::plot(d, space, opts).map_err(|e| e.to_string())),
    });
}

/// VNCCad: open the control port on `port` (0 = any free port) with a fresh token and publish
/// the link file for `vnccad-cli mcp --auto`.
fn share_with_claude(port: u16, ctx: egui::Context) -> Result<ClaudeLink, String> {
    let token = cadcraft_mcp::link::new_token();
    let running = control_server::start(port, ctx, token.clone())?;
    let stop_server = running.stopper();
    let link = cadcraft_mcp::link::Link { port: running.port, token, pid: std::process::id() };
    if let Err(e) = link.write() {
        stop_server();
        return Err(format!("không ghi được tệp kết nối cho Claude: {e}"));
    }
    eprintln!("VNCCad: Claude control port 127.0.0.1:{}", running.port);
    Ok(ClaudeLink {
        rx: running.rx,
        port: running.port,
        stop: Box::new(move || {
            stop_server();
            link.remove_if_mine();
        }),
    })
}

fn install_claude_desktop() -> Result<String, String> {
    let cli = cadcraft_mcp::install::cli_next_to_exe()
        .ok_or("Không thấy vnccad-cli.exe cạnh VNCCad.exe. Hãy giải nén đủ cả thư mục VNCCad rồi thử lại.")?;
    let files = cadcraft_mcp::install::install(&cli)?;
    Ok(cadcraft_mcp::install::success_message(&files))
}

fn services(ctx: egui::Context) -> Services {
    Services {
        pick_open: Some(Box::new(|| {
            rfd::FileDialog::new()
                .add_filter("Drawing (DXF, DWG)", &["dxf", "dwg"])
                .add_filter(
                    "Tất cả VNCCad mở được",
                    &[
                        "dxf", "dwg", "vnss", "lsp", "fas", "vlx", "dcl", "sld", "scr", "shx", "ctb", "ttf", "ttc", "otf", "png", "jpg", "jpeg",
                        "bmp", "tif", "tiff", "pdf", "kml", "kmz",
                    ],
                )
                .add_filter("Google Earth (KML, KMZ)", &["kml", "kmz"])
                .add_filter("Font SHX", &["shx"])
                .add_filter("AutoLISP, DCL, Script", &["lsp", "fas", "vlx", "dcl", "sld", "scr"])
                .add_filter("Dữ liệu cho LISP (TXT, CSV)", &["txt", "csv", "dat", "xyz", "tsv"])
                .add_filter("Bộ bản vẽ (VNSS)", &["vnss"])
                .add_filter("Ảnh, PDF nền", &["png", "jpg", "jpeg", "bmp", "tif", "tiff", "pdf"])
                .add_filter("All files", &["*"])
                .pick_file()
                .map(|p| p.to_string_lossy().to_string())
        })),
        pick_save: Some(Box::new(|name: &str| {
            // VNCCad: the file type being saved is offered first (KMZ / KML exports).
            let lower = name.to_ascii_lowercase();
            let mut dlg = rfd::FileDialog::new().set_file_name(name);
            if lower.ends_with(".kmz") {
                dlg = dlg.add_filter("Google Earth (KMZ)", &["kmz"]);
            } else if lower.ends_with(".kml") {
                dlg = dlg.add_filter("Google Earth (KML)", &["kml"]);
            }
            dlg.add_filter("Drawing (DXF)", &["dxf"])
                .add_filter("Drawing (DWG)", &["dwg"])
                .add_filter("PDF", &["pdf"])
                .add_filter("SVG", &["svg"])
                .add_filter("PNG", &["png"])
                .save_file()
                .map(|p| p.to_string_lossy().to_string())
        })),
        pick_image: Some(Box::new(|| {
            rfd::FileDialog::new()
                .add_filter("Ảnh hoặc PDF (PNG, JPEG, BMP, TIFF, PDF)", &["png", "jpg", "jpeg", "bmp", "tif", "tiff", "pdf"])
                .pick_file()
                .map(|p| p.to_string_lossy().to_string())
        })),
        request_open: None,
        download: None,
        autosave: autosave_store::store(),
        local_fonts: None,
        print_pdf: Some(Box::new(print_pdf)),
        prefs_get: Some(Box::new(|k| autosave_store::pref_path(k).and_then(|p| std::fs::read_to_string(p).ok()))),
        prefs_set: Some(Box::new(|k, v| {
            if let Some(p) = autosave_store::pref_path(k) {
                if let Some(d) = p.parent() {
                    let _ = std::fs::create_dir_all(d);
                }
                let _ = std::fs::write(p, v);
            }
        })),
        enable_claude: Some(Box::new(move || share_with_claude(0, ctx.clone()))),
        install_claude: Some(Box::new(install_claude_desktop)),
        ai_http: Some(Box::new(ai_host::send)),
        ai_key_get: Some(Box::new(ai_host::key_get)),
        ai_key_set: Some(Box::new(ai_host::key_set)),
    }
}

const APP_ID: &str = "ai.storyteller.cadcraft";

fn app_icon() -> Option<egui::IconData> {
    let png: &[u8] = include_bytes!("../../../assets/app-icon/cadcraft-256.png");
    eframe::icon_data::from_png_bytes(png).map_err(|e| log::warn!("app icon: {e}")).ok()
}

fn version_string() -> String {
    let sha = option_env!("CADCRAFT_BUILD_SHA").unwrap_or("dev");
    format!("cadcraft {} ({sha})", env!("CARGO_PKG_VERSION"))
}

fn main() -> eframe::Result {
    let mut control_port: Option<u16> = std::env::var("CADCRAFT_CONTROL_PORT").ok().and_then(|p| p.parse().ok());
    let mut files = Vec::new();
    let mut sample = false;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--control" => control_port = args.next().and_then(|p| p.parse().ok()),
            "--sample" => sample = true,
            "--version" | "-V" => {
                println!("{}", version_string());
                return Ok(());
            }
            _ => files.push(a),
        }
    }
    install_io();
    let mut options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("CADCraft")
            .with_inner_size([1600.0, 1000.0])
            .with_min_inner_size([900.0, 560.0])
            .with_drag_and_drop(true)
            .with_fullsize_content_view(true)
            .with_titlebar_shown(false)
            .with_title_shown(false)
            .with_app_id(APP_ID),
        ..Default::default()
    };
    if let Some(icon) = app_icon() {
        options.viewport = options.viewport.with_icon(icon);
    }
    eframe::run_native(
        "CADCraft",
        options,
        Box::new(move |cc| {
            let mut app = CadApp::new(Session::empty(), services(cc.egui_ctx.clone()));
            app.integrated_titlebar = cfg!(target_os = "macos");
            if let Some(rs) = &cc.wgpu_render_state {
                app.set_wgpu(rs);
            }
            if let Some(port) = control_port {
                match share_with_claude(port, cc.egui_ctx.clone()) {
                    Ok(link) => app.set_claude(link),
                    Err(e) => eprintln!("cadcraft: control server: {e}"),
                }
            }
            if sample {
                let _ = app.run("ui.sample", serde_json::json!({}));
            }
            for f in &files {
                app.open_path(f);
            }
            // VNCCad: a big file given on the command line opens in the background; no empty
            // drawing beside it.
            if app.session.docs.is_empty() && app.loading.is_none() {
                app.session.new_drawing(false);
            }
            Ok(Box::new(App(
                app,
                #[cfg(target_os = "macos")]
                None,
            )))
        }),
    )
}

/// VNCCad: print a PDF on the default printer. Windows: the PDF viewer's "Print" verb (Acrobat,
/// Foxit, SumatraPDF…); macOS/Linux: `lp` (CUPS). When that is not possible the PDF is opened
/// so it can be printed from the viewer.
fn print_pdf(name: &str, bytes: &[u8]) -> Result<String, String> {
    use std::process::Command;
    let dir = std::env::temp_dir().join("vnccad-print");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let safe: String = name.chars().map(|c| if c.is_alphanumeric() || matches!(c, '.' | '-' | '_') { c } else { '_' }).collect();
    let path = dir.join(if safe.is_empty() { "VNCCad.pdf".to_string() } else { safe });
    std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
    let p = path.to_string_lossy().to_string();
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const NO_WINDOW: u32 = 0x0800_0000;
        let script = format!("Start-Process -FilePath '{}' -Verb Print", p.replace('\'', "''"));
        let ok = Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .creation_flags(NO_WINDOW)
            .status()
            .is_ok_and(|s| s.success());
        if ok {
            return Ok(format!("Đã gửi {name} tới máy in mặc định."));
        }
        let opened = Command::new("cmd").args(["/C", "start", "", &p]).creation_flags(NO_WINDOW).spawn().is_ok();
        if opened {
            return Ok(format!("Máy chưa có chương trình in PDF trực tiếp: đã mở {name}, hãy chọn In (Ctrl+P) trong trình xem."));
        }
    }
    #[cfg(not(windows))]
    {
        if Command::new("lp").arg(&p).status().is_ok_and(|s| s.success()) {
            return Ok(format!("Đã gửi {name} tới máy in mặc định (lp)."));
        }
        let opener = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
        // Do not wait: the viewer stays open.
        if Command::new(opener).arg(&p).spawn().is_ok() {
            return Ok(format!("Không gửi thẳng được tới máy in: đã mở {name}, hãy chọn In trong trình xem."));
        }
    }
    Err(format!("không tìm thấy máy in hay trình xem PDF; file PDF ở {p}"))
}
