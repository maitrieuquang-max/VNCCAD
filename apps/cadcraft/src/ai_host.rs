//! VNCCad desktop: what the AI chat panel needs from the computer: sending a request to an AI
//! service (off the UI thread, through the system proxy if one is set) and keeping API keys.
//!
//! Keys are never written into the program folder, the preferences or a drawing:
//! - Windows: Windows Credential Manager (entry "VNCCad AI", user = service id);
//! - macOS: the login Keychain (same names);
//! - elsewhere: `ai-keys.json` next to the preferences, readable by the user only.
//!
//! An environment variable wins over a saved key: `VNCCAD_AI_KEY_<SERVICE>` (for example
//! `VNCCAD_AI_KEY_GEMINI`), or the usual one for that service (`ANTHROPIC_API_KEY`,
//! `GEMINI_API_KEY`, `GROQ_API_KEY`, `OPENROUTER_API_KEY`).

use std::time::Duration;

use cadcraft_ui_egui::ai::{HttpRequest, Method};

/// Longest wait for an answer: large drawings with a careful model can take minutes.
const TIMEOUT: Duration = Duration::from_secs(600);
/// Replies larger than this are refused (a chat reply is a few kilobytes).
const MAX_BODY: u64 = 16 * 1024 * 1024;

type Done = Box<dyn FnOnce(Result<(u16, String), String>) + Send>;

/// Send `req` on a background thread and hand the outcome to `done`.
pub fn send(req: HttpRequest, done: Done) {
    let spawned = std::thread::Builder::new().name("vnccad-ai".into()).spawn(move || done(call(&req)));
    if let Err(e) = spawned {
        // `done` went with the closure; the panel sees the channel close and reports it.
        log::warn!("AI request thread: {e}");
    }
}

/// An AI running on this computer (Ollama, LM Studio) is reached directly, never through a
/// company proxy, which could not reach it anyway.
fn loopback(url: &str) -> bool {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = host.rsplit_once('@').map_or(host, |(_, h)| h);
    let name =
        if host.starts_with('[') { host.split(']').next().unwrap_or("").trim_start_matches('[') } else { host.split(':').next().unwrap_or("") };
    name.eq_ignore_ascii_case("localhost") || name.parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

fn call(req: &HttpRequest) -> Result<(u16, String), String> {
    let agent = ureq::AgentBuilder::new()
        .try_proxy_from_env(!loopback(&req.url))
        .timeout_connect(Duration::from_secs(20))
        .timeout(TIMEOUT)
        .user_agent(concat!("VNCCad/", env!("CARGO_PKG_VERSION")))
        .build();
    let mut r = match req.method {
        Method::Get => agent.get(&req.url),
        Method::Post => agent.post(&req.url),
    };
    for (k, v) in &req.headers {
        r = r.set(k, v);
    }
    let resp = match &req.body {
        Some(b) => r.send_string(b),
        None => r.call(),
    };
    match resp {
        Ok(resp) => {
            let status = resp.status();
            read(resp).map(|b| (status, b))
        }
        Err(ureq::Error::Status(code, resp)) => Ok((code, read(resp).unwrap_or_default())),
        Err(ureq::Error::Transport(t)) => Err(t.to_string()),
    }
}

fn read(resp: ureq::Response) -> Result<String, String> {
    use std::io::Read;
    let mut buf = Vec::new();
    resp.into_reader().take(MAX_BODY).read_to_end(&mut buf).map_err(|e| e.to_string())?;
    String::from_utf8(buf).map_err(|_| "câu trả lời không phải văn bản UTF-8".to_string())
}

/// Service ids come from the panel's own list; refuse anything else.
fn valid(id: &str) -> bool {
    !id.is_empty() && id.len() <= 32 && id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
}

fn from_env(id: &str) -> Option<String> {
    let own = format!("VNCCAD_AI_KEY_{}", id.to_ascii_uppercase().replace('-', "_"));
    let usual: &[&str] = match id {
        "claude" => &["ANTHROPIC_API_KEY"],
        "gemini" => &["GEMINI_API_KEY", "GOOGLE_API_KEY"],
        "groq" => &["GROQ_API_KEY"],
        "openrouter" => &["OPENROUTER_API_KEY"],
        _ => &[],
    };
    std::iter::once(own.as_str())
        .chain(usual.iter().copied())
        .find_map(|n| std::env::var(n).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty()))
}

pub fn key_get(id: &str) -> Option<String> {
    if !valid(id) {
        return None;
    }
    from_env(id).or_else(|| store::get(id)).filter(|k| !k.trim().is_empty())
}

pub fn key_set(id: &str, key: &str) -> Result<String, String> {
    if !valid(id) {
        return Err("tên dịch vụ không hợp lệ".into());
    }
    store::set(id, key.trim())
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
mod store {
    const SERVICE: &str = "VNCCad AI";

    fn entry(id: &str) -> Result<keyring::Entry, String> {
        keyring::Entry::new(SERVICE, id).map_err(|e| e.to_string())
    }

    pub fn get(id: &str) -> Option<String> {
        entry(id).ok()?.get_password().ok()
    }

    pub fn set(id: &str, key: &str) -> Result<String, String> {
        let e = entry(id)?;
        if key.is_empty() {
            return match e.delete_credential() {
                Ok(()) | Err(keyring::Error::NoEntry) => Ok(String::new()),
                Err(err) => Err(err.to_string()),
            };
        }
        e.set_password(key).map_err(|err| err.to_string())?;
        Ok(if cfg!(windows) { "trong Windows Credential Manager".into() } else { "trong Keychain của macOS".into() })
    }
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
mod store {
    use serde_json::{Map, Value};

    fn path() -> Option<std::path::PathBuf> {
        crate::autosave_store::pref_path("ai-keys")
    }

    fn read() -> Map<String, Value> {
        path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default()
    }

    pub fn get(id: &str) -> Option<String> {
        read().get(id).and_then(Value::as_str).map(str::to_string)
    }

    pub fn set(id: &str, key: &str) -> Result<String, String> {
        let p = path().ok_or("không tìm thấy thư mục người dùng")?;
        let mut m = read();
        if key.is_empty() {
            m.remove(id);
        } else {
            m.insert(id.to_string(), Value::String(key.to_string()));
        }
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        let text = Value::Object(m).to_string();
        write_private(&p, &text)?;
        Ok(format!("trong tệp riêng của bạn ({})", p.display()))
    }

    #[cfg(unix)]
    fn write_private(p: &std::path::Path, text: &str) -> Result<(), String> {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(p).map_err(|e| e.to_string())?;
        f.write_all(text.as_bytes()).map_err(|e| e.to_string())
    }

    #[cfg(not(unix))]
    fn write_private(p: &std::path::Path, text: &str) -> Result<(), String> {
        std::fs::write(p, text).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn service_ids_cannot_name_files_or_entries() {
        for bad in ["", "../x", "Claude", "a b", "x/y", &"a".repeat(40)] {
            assert!(!valid(bad), "{bad}");
            assert!(key_get(bad).is_none());
            assert!(key_set(bad, "k").is_err());
        }
        assert!(valid("openrouter") && valid("lmstudio") && valid("custom"));
    }

    #[test]
    fn local_models_skip_the_proxy() {
        for u in ["http://localhost:11434/v1", "http://127.0.0.1:1234/v1/models", "http://[::1]:8080", "http://LOCALHOST"] {
            assert!(loopback(u), "{u}");
        }
        for u in ["https://api.anthropic.com/v1/messages", "http://localhost.example.com/", "https://127.example/", "http://user@evil.com/localhost"]
        {
            assert!(!loopback(u), "{u}");
        }
    }

    #[test]
    fn nothing_listening_is_an_error_not_a_hang() {
        // Port 9 (discard) on this machine: refused at once.
        let req = HttpRequest { method: Method::Get, url: "http://127.0.0.1:9/v1/models".into(), headers: vec![], body: None };
        assert!(call(&req).is_err());
    }
}
