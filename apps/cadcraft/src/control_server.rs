//! Loopback JSON-lines control server: one request per line, one reply per line.
//! This is the transport the MCP server (`vnccad-cli mcp --auto` / `--connect`) wraps.
//!
//! VNCCad: every request must carry the session token (`"token": "…"`) that the app publishes
//! in its link file (see `cadcraft_mcp::link`), and the first line that is not a JSON object
//! closes the connection. A web page can reach 127.0.0.1 with a POST, but its first line is
//! `POST / HTTP/1.1` and it cannot know the token, so it can never run a command.
//! Refusals that mean "this window is no longer shared" carry `"gone": true`.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use cadcraft_ui_egui::ControlRequest;
use serde_json::{Value, json};

/// Longest request line accepted (a script for `cmdline.script` can be long, but not this long).
const MAX_LINE: u64 = 16 * 1024 * 1024;

/// A running control server.
pub struct Running {
    pub rx: Receiver<ControlRequest>,
    pub port: u16,
    stop: Arc<AtomicBool>,
}

impl Running {
    /// Stop accepting and drop every open connection's access (the receiver is dropped by
    /// whoever holds it; requests then fail).
    pub fn stopper(&self) -> impl FnOnce() + Send + 'static {
        let stop = self.stop.clone();
        let port = self.port;
        move || {
            stop.store(true, Ordering::SeqCst);
            // Wake the blocking accept() so the listener thread sees the flag and exits.
            let _ = TcpStream::connect_timeout(&std::net::SocketAddr::from(([127, 0, 0, 1], port)), Duration::from_millis(300));
        }
    }
}

/// Listen on 127.0.0.1:`port` (0 = any free port). Requests without `token` are refused.
pub fn start(port: u16, ctx: egui::Context, token: String) -> Result<Running, String> {
    let (tx, rx) = channel::<ControlRequest>();
    let listener = TcpListener::bind(("127.0.0.1", port)).map_err(|e| format!("không mở được cổng 127.0.0.1:{port}: {e}"))?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let stop = Arc::new(AtomicBool::new(false));
    let stop2 = stop.clone();
    let token = Arc::new(token);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            if stop2.load(Ordering::SeqCst) {
                break;
            }
            let Ok(stream) = stream else { continue };
            let (tx, ctx, stop, token) = (tx.clone(), ctx.clone(), stop2.clone(), token.clone());
            std::thread::spawn(move || serve(stream, tx, ctx, &stop, &token));
        }
    });
    Ok(Running { rx, port, stop })
}

/// Compare without stopping at the first difference.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn serve(stream: TcpStream, tx: Sender<ControlRequest>, ctx: egui::Context, stop: &AtomicBool, token: &str) {
    let Ok(read) = stream.try_clone() else { return };
    let mut out = stream;
    let mut reader = BufReader::new(read.take(MAX_LINE));
    loop {
        let mut line = String::new();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        // Allow the next line its own budget.
        reader.get_mut().set_limit(MAX_LINE);
        if stop.load(Ordering::SeqCst) {
            let _ = writeln!(out, "{}", json!({"ok": false, "gone": true, "error": "VNCCad đã tắt quyền điều khiển cho Claude"}));
            break;
        }
        if line.trim().is_empty() {
            continue;
        }
        let msg = match serde_json::from_str::<Value>(&line) {
            Ok(m @ Value::Object(_)) => m,
            // Not our protocol (an HTTP request from a browser, garbage…): hang up.
            _ => {
                let _ = writeln!(out, "{}", json!({"ok": false, "error": "bad request"}));
                break;
            }
        };
        let id = msg.get("id").cloned().unwrap_or(Value::Null);
        if !msg.get("token").and_then(Value::as_str).is_some_and(|t| same(t, token)) {
            let _ = writeln!(
                out,
                "{}",
                json!({"id": id, "ok": false, "gone": true, "error": "sai hoặc thiếu mã phiên (token): hãy bật lại \"Cho Claude điều khiển\" trong VNCCad"})
            );
            break;
        }
        let method = msg.get("method").and_then(Value::as_str).unwrap_or("").to_string();
        let params = msg.get("params").cloned().unwrap_or(json!({}));
        let (req, rrx) = ControlRequest::new(method, params);
        if tx.send(req).is_err() {
            let _ = writeln!(out, "{}", json!({"id": id, "ok": false, "gone": true, "error": "VNCCad đã tắt quyền điều khiển cho Claude"}));
            break;
        }
        ctx.request_repaint();
        let mut r = rrx.recv_timeout(Duration::from_secs(60)).unwrap_or_else(|_| json!({"ok": false, "error": "timeout"}));
        if let Some(o) = r.as_object_mut() {
            o.insert("id".into(), id);
        }
        if writeln!(out, "{r}").is_err() {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn talk(port: u16, lines: &[&str]) -> Vec<String> {
        let s = TcpStream::connect(("127.0.0.1", port)).expect("connect");
        s.set_read_timeout(Some(Duration::from_secs(5))).ok();
        let mut w = s.try_clone().expect("clone");
        for l in lines {
            let _ = writeln!(w, "{l}");
        }
        let _ = w.shutdown(std::net::Shutdown::Write);
        BufReader::new(s).lines().map_while(Result::ok).collect()
    }

    /// Answer every request the way the app would (`{"ok":true,"result":method}`).
    fn pump(rx: Receiver<ControlRequest>) {
        std::thread::spawn(move || {
            while let Ok(req) = rx.recv() {
                let _ = req.reply.send(json!({"ok": true, "result": req.method}));
            }
        });
    }

    #[test]
    fn token_is_required_and_http_is_refused() {
        let run = start(0, egui::Context::default(), "abc123".into()).expect("start");
        let port = run.port;
        let stop = run.stopper();
        pump(run.rx);
        // Right token: served.
        let ok = talk(port, &[r#"{"id":1,"token":"abc123","method":"cmdline.state"}"#]);
        assert_eq!(ok.len(), 1);
        assert!(ok[0].contains("\"ok\":true"), "{ok:?}");
        // Missing or wrong token: refused and the connection is closed (second line unanswered).
        let bad = talk(port, &[r#"{"id":1,"method":"cmdline.state"}"#, r#"{"id":2,"token":"abc123","method":"x"}"#]);
        assert_eq!(bad.len(), 1, "{bad:?}");
        assert!(bad[0].contains("\"ok\":false"));
        let wrong = talk(port, &[r#"{"id":1,"token":"abc124","method":"cmdline.state"}"#]);
        assert!(wrong[0].contains("\"ok\":false"));
        // A browser's POST: the request line is not JSON, so nothing after it is read.
        let http = talk(port, &["POST / HTTP/1.1", "Host: 127.0.0.1", "", r#"{"id":1,"token":"abc123","method":"engine.execute"}"#]);
        assert_eq!(http.len(), 1, "{http:?}");
        assert!(!http[0].contains("\"ok\":true"));
        // After stop, requests are refused.
        stop();
        std::thread::sleep(Duration::from_millis(100));
        let after = TcpStream::connect_timeout(&std::net::SocketAddr::from(([127, 0, 0, 1], port)), Duration::from_millis(300));
        if let Ok(s) = after {
            s.set_read_timeout(Some(Duration::from_secs(2))).ok();
            let mut w = s.try_clone().expect("clone");
            let _ = writeln!(w, r#"{{"id":1,"token":"abc123","method":"cmdline.state"}}"#);
            let lines: Vec<String> = BufReader::new(s).lines().map_while(Result::ok).collect();
            assert!(lines.iter().all(|l| !l.contains("\"ok\":true")), "{lines:?}");
        }
    }

    /// The whole chain Claude uses: MCP server → Remote (with token) → this control server →
    /// a drawing session (headless here; the app's UI loop in real use).
    #[test]
    fn mcp_drives_the_app_through_the_control_port() {
        use cadcraft_mcp::Backend;
        let run = start(0, egui::Context::default(), "tok42".into()).expect("start");
        let (port, rx) = (run.port, run.rx);
        std::thread::spawn(move || {
            let mut h = cadcraft_mcp::Headless::default();
            while let Ok(req) = rx.recv() {
                let r = match h.call(&req.method, req.params) {
                    Ok(v) => json!({"ok": true, "result": v}),
                    Err(e) => json!({"ok": false, "error": e}),
                };
                let _ = req.reply.send(r);
            }
        });
        let addr = format!("127.0.0.1:{port}");
        let remote = cadcraft_mcp::Remote::connect_with_token(&addr, Some("tok42".into())).expect("connect");
        let mut server = cadcraft_mcp::Server::new(Box::new(remote));
        let mut tool = |name: &str, args: Value| -> Value {
            let line = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": name, "arguments": args}}).to_string();
            serde_json::from_str(&server.handle_line(&line).expect("reply")).expect("json")
        };
        let r = tool("execute", json!({"command": "circle", "params": {"center": [0, 0], "radius": 5}}));
        assert_ne!(r["result"]["isError"], json!(true), "{r}");
        let d = tool("inspect_drawing", json!({}));
        assert!(d.to_string().contains("Circle"), "{d}");
        // Without the token the same call is refused and reported as a lost window.
        let mut bad = cadcraft_mcp::Remote::connect_with_token(&addr, None).expect("connect");
        let e = bad.call("drawing.inspect", json!({})).expect_err("must be refused");
        assert!(e.contains("unreachable"), "{e}");
    }
}
