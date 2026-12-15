//! VNCCad: open a big DXF/DWG on a background thread.
//!
//! Reading a large drawing (a 26 MB site layout is half a million entities) takes seconds. Done
//! on the window's own thread it froze the window and Windows marked it "Not Responding". The
//! slow half (reading and converting the file) now runs on its own thread while the window keeps
//! drawing and shows how long it has been; the quick half (the new tab, external references,
//! messages) runs back on the window's thread when the drawing is ready.

use crate::CadApp;

/// Files smaller than this open straight away: they take a moment, and scripts and tests
/// expect them open once `open_path` returns.
#[cfg(not(target_arch = "wasm32"))]
const BACKGROUND_FROM_BYTES: u64 = 2 * 1024 * 1024;

type Outcome = Result<cadcraft_engine::cmd::file::ReadDrawing, String>;

/// A drawing being read.
pub struct Loading {
    pub path: String,
    pub name: String,
    started: f64,
    #[cfg(not(target_arch = "wasm32"))]
    rx: std::sync::mpsc::Receiver<Outcome>,
}

/// True when `open_path` should read this file in the background.
#[cfg(not(target_arch = "wasm32"))]
pub fn wanted(app: &CadApp, path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    (lower.ends_with(".dwg") || lower.ends_with(".dxf"))
        && !app.session.insert_next_open
        && app.session.running.is_none()
        && std::fs::metadata(path).is_ok_and(|m| m.len() >= BACKGROUND_FROM_BYTES)
}

#[cfg(target_arch = "wasm32")]
pub fn wanted(_app: &CadApp, _path: &str) -> bool {
    false
}

/// Start reading `path`. Another file still being read is left to finish first.
#[cfg(not(target_arch = "wasm32"))]
pub fn start(app: &mut CadApp, path: &str) {
    let name = std::path::Path::new(path).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| path.to_string());
    if let Some(l) = &app.loading {
        app.set_status(format!("Đang mở {}, chờ mở xong rồi mở {name}.", l.name));
        return;
    }
    // Fonts and images sent alongside the drawing (same folder or its fonts/ subfolder), as the
    // OPEN command does.
    if let Some(dir) = std::path::Path::new(path).parent() {
        cadcraft_fonts::shx::add_font_dir(dir);
        cadcraft_io::raster::add_dir(dir);
    }
    let (tx, rx) = std::sync::mpsc::channel::<Outcome>();
    let owned = path.to_string();
    let spawned = std::thread::Builder::new().name("vnccad-open".into()).stack_size(32 * 1024 * 1024).spawn(move || {
        let outcome = std::panic::catch_unwind(|| {
            let bytes = std::fs::read(&owned).map_err(|e| format!("{owned}: {e}"))?;
            cadcraft_engine::cmd::file::read_drawing(&bytes, &owned)
                .map(|(drawing, vn)| cadcraft_engine::cmd::file::ReadDrawing { drawing, vn })
                .map_err(|e| e.to_string())
        })
        .unwrap_or_else(|_| Err(format!("{owned}: bộ đọc gặp lỗi với file này")));
        let _ = tx.send(outcome);
    });
    if spawned.is_err() {
        // No thread to spare: open it the old way.
        open_now(app, path);
        return;
    }
    app.set_status(format!("Đang mở {name}…"));
    app.loading = Some(Loading { path: path.to_string(), name, started: crate::now_ms() / 1000.0, rx });
}

#[cfg(target_arch = "wasm32")]
pub fn start(app: &mut CadApp, path: &str) {
    open_now(app, path);
}

fn open_now(app: &mut CadApp, path: &str) {
    if let Err(e) = app.run("open", serde_json::json!({ "path": path })) {
        app.set_status(e);
    } else if app.session.running.is_none() {
        app.ui.start_tab = false;
        app.canvas.zoom_pending = true;
    }
}

/// Every frame: show the progress, and open the drawing once it has been read.
pub fn poll(app: &mut CadApp, ctx: &egui::Context) {
    let Some(l) = &app.loading else { return };
    #[cfg(not(target_arch = "wasm32"))]
    let got = match l.rx.try_recv() {
        Ok(r) => Some(r),
        Err(std::sync::mpsc::TryRecvError::Empty) => None,
        Err(std::sync::mpsc::TryRecvError::Disconnected) => Some(Err(format!("{}: bộ đọc gặp lỗi với file này", l.name))),
    };
    #[cfg(target_arch = "wasm32")]
    let got: Option<Outcome> = None;
    let Some(outcome) = got else {
        progress(ctx, l);
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
        return;
    };
    let Some(l) = app.loading.take() else { return };
    let secs = crate::now_ms() / 1000.0 - l.started;
    match outcome {
        Ok(read) => {
            let i = cadcraft_engine::cmd::file::finish_open(&mut app.session, read, &l.path);
            app.session.active = i;
            app.ui.start_tab = false;
            app.canvas.zoom_pending = true;
            let n = app.session.docs.get(i).map(|d| d.doc.entity_count()).unwrap_or(0);
            let msg = format!("Đã mở {} ({n} đối tượng, {secs:.1} giây).", l.name);
            app.session.echo(msg.clone());
            app.set_status(msg);
        }
        Err(e) => {
            app.session.echo(format!("Không mở được {}: {e}", l.name));
            app.set_status(format!("Không mở được {}: {e}", l.name));
        }
    }
    ctx.request_repaint();
}

/// A small card in the middle of the window while the file is read.
fn progress(ctx: &egui::Context, l: &Loading) {
    let secs = (crate::now_ms() / 1000.0 - l.started).max(0.0);
    egui::Area::new(egui::Id::new("vnccad_open_progress")).order(egui::Order::Foreground).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(
        ctx,
        |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_max_width(360.0);
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.strong(format!("Đang mở {}", l.name));
                });
                ui.label(format!("{secs:.0} giây. File lớn có thể mất một lúc; cửa sổ vẫn dùng được, các bản vẽ khác vẫn mở bình thường."));
            });
        },
    );
}
