//! The AI services the chat can use, and one service's settings.
//!
//! Two wire formats cover them all: Anthropic's Messages API (Claude) and the OpenAI Chat
//! Completions format, which Google Gemini, Groq, OpenRouter, Ollama, LM Studio and most other
//! servers also speak. A preset only fills in the address and a few hints; every field stays
//! editable, because model names and free plans change over time.

use serde_json::{Value, json};

/// The request format a service speaks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wire {
    /// Anthropic Messages API (`POST /v1/messages`).
    Anthropic,
    /// OpenAI-compatible Chat Completions (`POST /chat/completions`).
    OpenAi,
}

impl Wire {
    pub fn as_str(self) -> &'static str {
        match self {
            Wire::Anthropic => "anthropic",
            Wire::OpenAi => "openai",
        }
    }

    pub fn parse(s: &str) -> Option<Wire> {
        match s {
            "anthropic" => Some(Wire::Anthropic),
            "openai" => Some(Wire::OpenAi),
            _ => None,
        }
    }
}

/// A service offered in the chat panel's list.
#[derive(Clone, Copy, Debug)]
pub struct Preset {
    pub id: &'static str,
    pub label: &'static str,
    pub wire: Wire,
    pub base_url: &'static str,
    /// Suggested model; empty when the list should be fetched from the service.
    pub model: &'static str,
    /// Runs on this computer: nothing leaves the machine.
    pub local: bool,
    pub needs_key: bool,
    /// Small models: only the drawing generators, and ask before each drawing.
    pub compact: bool,
    /// One or two lines for the engineer: cost, limits, where the data goes.
    pub note: &'static str,
}

pub const PRESETS: &[Preset] = &[
    Preset {
        id: "claude",
        label: "Claude (Anthropic) - trả phí theo lượng dùng",
        wire: Wire::Anthropic,
        base_url: "https://api.anthropic.com",
        model: "claude-opus-5-5",
        local: false,
        needs_key: true,
        compact: false,
        note: "Mạnh nhất cho việc nhiều bước. Cần khóa API của Anthropic; tính tiền theo lượng chữ gửi và nhận.",
    },
    Preset {
        id: "gemini",
        label: "Google Gemini - có gói miễn phí",
        wire: Wire::OpenAi,
        base_url: "https://generativelanguage.googleapis.com/v1beta/openai",
        model: "",
        local: false,
        needs_key: true,
        compact: false,
        note: "Khóa lấy ở Google AI Studio. Gói miễn phí giới hạn số lần hỏi; hãy đọc điều khoản về việc dùng dữ liệu gửi lên.",
    },
    Preset {
        id: "groq",
        label: "Groq - có gói miễn phí",
        wire: Wire::OpenAi,
        base_url: "https://api.groq.com/openai/v1",
        model: "",
        local: false,
        needs_key: true,
        compact: false,
        note: "Trả lời rất nhanh. Gói miễn phí giới hạn số lần hỏi mỗi phút và mỗi ngày.",
    },
    Preset {
        id: "openrouter",
        label: "OpenRouter - nhiều mô hình, có loại miễn phí",
        wire: Wire::OpenAi,
        base_url: "https://openrouter.ai/api/v1",
        model: "",
        local: false,
        needs_key: true,
        compact: false,
        note: "Một khóa dùng được nhiều hãng. Mô hình có đuôi \":free\" không tính tiền nhưng giới hạn lượt và có thể lưu dữ liệu.",
    },
    Preset {
        id: "ollama",
        label: "Ollama - AI chạy trong máy, miễn phí",
        wire: Wire::OpenAi,
        base_url: "http://localhost:11434/v1",
        model: "",
        local: true,
        needs_key: false,
        compact: true,
        note: "Không gửi gì ra ngoài. Cần cài Ollama và tải một mô hình biết gọi công cụ (tool calling); máy càng mạnh càng nhanh.",
    },
    Preset {
        id: "lmstudio",
        label: "LM Studio - AI chạy trong máy, miễn phí",
        wire: Wire::OpenAi,
        base_url: "http://localhost:1234/v1",
        model: "",
        local: true,
        needs_key: false,
        compact: true,
        note: "Không gửi gì ra ngoài. Mở LM Studio, nạp một mô hình và bật Local Server.",
    },
    Preset {
        id: "custom",
        label: "Máy chủ khác (chuẩn OpenAI)",
        wire: Wire::OpenAi,
        base_url: "",
        model: "",
        local: false,
        needs_key: false,
        compact: false,
        note: "Bất kỳ dịch vụ nào nói chuẩn OpenAI Chat Completions, kể cả máy chủ AI nội bộ sau này.",
    },
];

pub fn preset(id: &str) -> Option<&'static Preset> {
    PRESETS.iter().find(|p| p.id == id)
}

/// One service's settings as the engineer left them. The API key is never part of this: it
/// is kept by the host in the user's own key store and passed in only when a request is built.
#[derive(Clone, Debug, PartialEq)]
pub struct Provider {
    pub id: String,
    pub wire: Wire,
    pub base_url: String,
    pub model: String,
    pub local: bool,
    pub needs_key: bool,
    pub compact: bool,
}

impl Default for Provider {
    /// The first service offered (Claude).
    fn default() -> Provider {
        PRESETS.first().map(Provider::from_preset).unwrap_or(Provider {
            id: "claude".into(),
            wire: Wire::Anthropic,
            base_url: "https://api.anthropic.com".into(),
            model: "claude-opus-5-5".into(),
            local: false,
            needs_key: true,
            compact: false,
        })
    }
}

impl Provider {
    pub fn from_preset(p: &Preset) -> Provider {
        Provider {
            id: p.id.to_string(),
            wire: p.wire,
            base_url: p.base_url.to_string(),
            model: p.model.to_string(),
            local: p.local,
            needs_key: p.needs_key,
            compact: p.compact,
        }
    }

    /// The address with no trailing slash.
    pub fn base(&self) -> &str {
        self.base_url.trim().trim_end_matches('/')
    }

    /// The host name requests go to (for "your question goes to …").
    pub fn host(&self) -> String {
        let b = self.base();
        let rest = b.split_once("://").map_or(b, |(_, r)| r);
        rest.split(['/', '?']).next().unwrap_or("").to_string()
    }

    /// True when the address is this computer, whatever the preset said.
    pub fn is_on_this_computer(&self) -> bool {
        let h = self.host();
        let name = h.rsplit_once(':').map_or(h.as_str(), |(n, port)| if port.chars().all(|c| c.is_ascii_digit()) { n } else { h.as_str() });
        matches!(name, "localhost" | "127.0.0.1" | "[::1]" | "::1")
    }

    /// What is missing before a question can be sent, in the engineer's words.
    pub fn problem(&self, has_key: bool) -> Option<String> {
        let b = self.base();
        if b.is_empty() {
            return Some("Chưa có địa chỉ máy chủ AI.".into());
        }
        if !(b.starts_with("https://") || b.starts_with("http://")) {
            return Some("Địa chỉ máy chủ phải bắt đầu bằng https:// (hoặc http:// cho máy này).".into());
        }
        if b.starts_with("http://") && !self.is_on_this_computer() {
            return Some("Địa chỉ ngoài máy này phải dùng https:// để khóa và bản vẽ không bị đọc trộm trên đường truyền.".into());
        }
        if self.model.trim().is_empty() {
            return Some("Chưa chọn mô hình: bấm \"Lấy danh sách\" hoặc gõ tên mô hình.".into());
        }
        if self.needs_key && !has_key {
            return Some("Chưa có khóa API cho dịch vụ này.".into());
        }
        None
    }

    pub fn to_json(&self) -> Value {
        json!({"id": self.id, "wire": self.wire.as_str(), "baseUrl": self.base_url, "model": self.model, "local": self.local, "needsKey": self.needs_key, "compact": self.compact})
    }

    /// Settings saved earlier; unknown or damaged fields fall back to the preset.
    pub fn from_json(v: &Value) -> Option<Provider> {
        let id = v.get("id").and_then(Value::as_str)?;
        let base = preset(id).or(PRESETS.last()).copied()?;
        let mut p = Provider::from_preset(&base);
        p.id = id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').take(40).collect();
        if let Some(w) = v.get("wire").and_then(Value::as_str).and_then(Wire::parse) {
            p.wire = w;
        }
        let s = |k: &str, max: usize| v.get(k).and_then(Value::as_str).map(|s| s.chars().take(max).collect::<String>());
        if let Some(u) = s("baseUrl", 300) {
            p.base_url = u;
        }
        if let Some(m) = s("model", 200) {
            p.model = m;
        }
        let b = |k: &str, d: bool| v.get(k).and_then(Value::as_bool).unwrap_or(d);
        p.local = b("local", p.local);
        p.needs_key = b("needsKey", p.needs_key);
        p.compact = b("compact", p.compact);
        Some(p)
    }
}
