//! VNCCad: one-click setup of the Claude Desktop app.
//!
//! Adds a `vnccad` entry to Claude Desktop's `claude_desktop_config.json` that runs
//! `vnccad-cli mcp --auto`. Other servers and settings in the file are kept, and the old file
//! is copied to `claude_desktop_config.json.bak` first. Nothing is written unless the user
//! asks (the menu item or `vnccad-cli mcp install`).

use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

/// The name the server is registered under in Claude Desktop.
pub const SERVER_NAME: &str = "vnccad";

/// Where Claude Desktop keeps its configuration on this computer. On Windows the Microsoft
/// Store build of Claude keeps it inside its package folder, so that one is listed too when
/// it exists.
pub fn claude_desktop_configs() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(p) = std::env::var_os("VNCCAD_CLAUDE_CONFIG") {
        out.push(PathBuf::from(p));
        return out;
    }
    let file = "claude_desktop_config.json";
    if cfg!(windows) {
        if let Some(a) = std::env::var_os("APPDATA") {
            out.push(PathBuf::from(a).join("Claude").join(file));
        }
        if let Some(l) = std::env::var_os("LOCALAPPDATA")
            && let Ok(rd) = std::fs::read_dir(PathBuf::from(l).join("Packages"))
        {
            for e in rd.flatten() {
                if e.file_name().to_string_lossy().starts_with("Claude_") {
                    let dir = e.path().join("LocalCache").join("Roaming").join("Claude");
                    if dir.is_dir() {
                        out.push(dir.join(file));
                    }
                }
            }
        }
    } else if cfg!(target_os = "macos") {
        if let Some(h) = std::env::var_os("HOME") {
            out.push(PathBuf::from(h).join("Library").join("Application Support").join("Claude").join(file));
        }
    } else {
        let base =
            std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")));
        if let Some(b) = base {
            out.push(b.join("Claude").join(file));
        }
    }
    out
}

/// `vnccad-cli` next to the running executable (VNCCad.exe and vnccad-cli.exe ship together).
pub fn cli_next_to_exe() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    let names: &[&str] = if cfg!(windows) { &["vnccad-cli.exe", "cadcraft-cli.exe"] } else { &["vnccad-cli", "cadcraft-cli"] };
    names.iter().map(|n| dir.join(n)).find(|p| p.is_file())
}

/// The config entry that starts VNCCad's MCP server.
pub fn server_entry(cli: &Path) -> Value {
    json!({"command": cli.to_string_lossy(), "args": ["mcp", "--auto"]})
}

/// `existing` (the file's text, if any) with the `vnccad` server added or updated. Refuses to
/// touch a file that is not a JSON object, so a hand-edited config is never clobbered.
pub fn merged_config(existing: Option<&str>, cli: &Path) -> Result<String, String> {
    let mut root = match existing.map(str::trim) {
        None | Some("") => Map::new(),
        Some(t) => match serde_json::from_str::<Value>(t) {
            Ok(Value::Object(m)) => m,
            Ok(_) => return Err("tệp cấu hình của Claude Desktop không phải một đối tượng JSON; VNCCad không sửa nó".into()),
            Err(e) => return Err(format!("tệp cấu hình của Claude Desktop bị lỗi JSON ({e}); hãy sửa hoặc xóa nó rồi thử lại")),
        },
    };
    let servers = root.entry("mcpServers").or_insert_with(|| json!({}));
    let Value::Object(servers) = servers else {
        return Err("mục \"mcpServers\" trong cấu hình Claude Desktop không phải một đối tượng; VNCCad không sửa nó".into());
    };
    servers.insert(SERVER_NAME.into(), server_entry(cli));
    serde_json::to_string_pretty(&Value::Object(root)).map_err(|e| e.to_string())
}

/// Write the entry into `config` (creating its folder), keeping a `.bak` of the old file.
pub fn install_into(config: &Path, cli: &Path) -> Result<(), String> {
    let old = match std::fs::read_to_string(config) {
        Ok(t) => Some(t),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(format!("{}: {e}", config.display())),
    };
    let new = merged_config(old.as_deref(), cli)?;
    if let Some(dir) = config.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    if let Some(old) = &old {
        let mut bak = config.as_os_str().to_owned();
        bak.push(".bak");
        std::fs::write(PathBuf::from(bak), old).map_err(|e| format!("{}.bak: {e}", config.display()))?;
    }
    let tmp = config.with_extension("json.tmp");
    std::fs::write(&tmp, new).map_err(|e| format!("{}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, config).map_err(|e| format!("{}: {e}", config.display()))
}

/// Install into every Claude Desktop config found; returns the files written.
pub fn install(cli: &Path) -> Result<Vec<PathBuf>, String> {
    let configs = claude_desktop_configs();
    if configs.is_empty() {
        return Err("không tìm thấy thư mục người dùng để ghi cấu hình Claude Desktop".into());
    }
    let mut done = Vec::new();
    for c in configs {
        install_into(&c, cli)?;
        done.push(c);
    }
    Ok(done)
}

/// The command that registers VNCCad with Claude Code (the terminal app).
pub fn claude_code_command(cli: &Path) -> String {
    format!("claude mcp add {SERVER_NAME} -- \"{}\" mcp --auto", cli.display())
}

/// What the user is told after a successful install (Vietnamese).
pub fn success_message(files: &[PathBuf]) -> String {
    let list: Vec<String> = files.iter().map(|f| f.display().to_string()).collect();
    format!(
        "Đã thêm VNCCad vào Claude Desktop ({}). Hãy thoát hẳn Claude Desktop rồi mở lại; trong ô chat sẽ thấy công cụ \"vnccad\". Bật \"Cho Claude điều khiển\" trong VNCCad để Claude vẽ thẳng vào cửa sổ đang mở.",
        list.join("; ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_other_servers_and_settings() {
        let cli = Path::new("C:/VNCCad/vnccad-cli.exe");
        let old = r#"{"globalShortcut":"Ctrl+Space","mcpServers":{"files":{"command":"npx","args":["x"]},"vnccad":{"command":"old"}}}"#;
        let new: Value = serde_json::from_str(&merged_config(Some(old), cli).unwrap()).unwrap();
        assert_eq!(new["globalShortcut"], "Ctrl+Space");
        assert_eq!(new["mcpServers"]["files"]["command"], "npx");
        assert_eq!(new["mcpServers"]["vnccad"]["command"], "C:/VNCCad/vnccad-cli.exe");
        assert_eq!(new["mcpServers"]["vnccad"]["args"], json!(["mcp", "--auto"]));
        // Fresh file.
        let fresh: Value = serde_json::from_str(&merged_config(None, cli).unwrap()).unwrap();
        assert_eq!(fresh["mcpServers"]["vnccad"]["args"][1], "--auto");
        // Never clobber what we cannot read.
        assert!(merged_config(Some("{not json"), cli).is_err());
        assert!(merged_config(Some("[1,2]"), cli).is_err());
        assert!(merged_config(Some(r#"{"mcpServers":[]}"#), cli).is_err());
    }

    #[test]
    fn install_writes_and_backs_up() {
        let dir = std::env::temp_dir().join(format!("vnccad-install-{}", std::process::id()));
        let cfg = dir.join("Claude").join("claude_desktop_config.json");
        let cli = Path::new("/opt/vnccad/vnccad-cli");
        install_into(&cfg, cli).unwrap();
        install_into(&cfg, cli).unwrap();
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&cfg).unwrap()).unwrap();
        assert_eq!(v["mcpServers"]["vnccad"]["command"], "/opt/vnccad/vnccad-cli");
        assert!(dir.join("Claude").join("claude_desktop_config.json.bak").is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
