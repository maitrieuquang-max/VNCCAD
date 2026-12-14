//! VNCCad: the "link file" that lets `vnccad-cli mcp --auto` find a running VNCCad window.
//!
//! When the user turns on *Cho Claude điều khiển VNCCad* (or starts the app with `--control`),
//! the app opens its loopback control port and writes `claude-link.json` into the user's data
//! folder (Windows: `%LOCALAPPDATA%\VNCCad`; macOS: `~/Library/Application Support/VNCCad`;
//! Linux: `$XDG_DATA_HOME` or `~/.local/share/VNCCad`). It holds the port and a random token;
//! every control request must carry that token, so another program (or a web page) that
//! merely guesses the port cannot drive the app. `VNCCAD_LINK_FILE` overrides the path.

use std::hash::{BuildHasher, Hasher};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

/// What the app publishes for the MCP bridge.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub port: u16,
    pub token: String,
    pub pid: u32,
}

/// The user's VNCCad data folder (not created here).
pub fn data_dir() -> Option<PathBuf> {
    let base = if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").or_else(|| std::env::var_os("APPDATA")).map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library").join("Application Support"))
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local").join("share")))
    };
    base.map(|b| b.join("VNCCad"))
}

/// Where the link file lives.
pub fn path() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("VNCCAD_LINK_FILE") {
        return Some(PathBuf::from(p));
    }
    data_dir().map(|d| d.join("claude-link.json"))
}

/// A fresh 128-bit random token as 32 hex digits. `RandomState` is seeded from the OS's
/// random source once per process and then varied per instance; we also mix in the time and
/// process id, so two tokens are never equal and cannot be guessed from outside.
pub fn new_token() -> String {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let mut out = String::with_capacity(32);
    for salt in 0u64..2 {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u128(nanos);
        h.write_u32(std::process::id());
        h.write_u64(salt);
        out.push_str(&format!("{:016x}", h.finish()));
    }
    out
}

impl Link {
    pub fn to_json(&self) -> Value {
        json!({"app": "VNCCad", "port": self.port, "token": self.token, "pid": self.pid})
    }

    /// Parse a link file's contents; anything malformed is `None` (the file is user-writable).
    pub fn parse(text: &str) -> Option<Link> {
        let v: Value = serde_json::from_str(text).ok()?;
        let port = u16::try_from(v.get("port")?.as_u64()?).ok().filter(|p| *p != 0)?;
        let token = v.get("token")?.as_str()?.to_string();
        if token.is_empty() || token.len() > 128 || !token.chars().all(|c| c.is_ascii_alphanumeric()) {
            return None;
        }
        let pid = v.get("pid").and_then(Value::as_u64).and_then(|p| u32::try_from(p).ok()).unwrap_or(0);
        Some(Link { port, token, pid })
    }

    /// Read the current link file, if any.
    pub fn read() -> Option<Link> {
        let text = std::fs::read_to_string(path()?).ok()?;
        Link::parse(&text)
    }

    /// Publish this link (atomically: write then rename).
    pub fn write(&self) -> Result<PathBuf, String> {
        let p = path().ok_or("không tìm thấy thư mục dữ liệu của người dùng")?;
        if let Some(dir) = p.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        let tmp = p.with_extension("tmp");
        std::fs::write(&tmp, self.to_json().to_string()).map_err(|e| format!("{}: {e}", tmp.display()))?;
        std::fs::rename(&tmp, &p).map_err(|e| format!("{}: {e}", p.display()))?;
        Ok(p)
    }

    /// Remove the link file, but only if it is still ours (another VNCCad window may have
    /// replaced it since).
    pub fn remove_if_mine(&self) {
        if Link::read().as_ref() == Some(self)
            && let Some(p) = path()
        {
            let _ = std::fs::remove_file(p);
        }
    }

    pub fn addr(&self) -> String {
        format!("127.0.0.1:{}", self.port)
    }
}
