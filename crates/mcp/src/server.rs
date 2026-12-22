//! JSON-RPC 2.0 framing and the MCP lifecycle / tools / resources methods.

use std::io::{BufRead, Write};

use serde_json::{Value, json};

use crate::backend::Backend;
use crate::tools::{call_tool, tool_definitions};

pub const PROTOCOL_VERSION: &str = "2025-06-18";
const SUPPORTED: &[&str] = &[PROTOCOL_VERSION, "2025-03-26", "2024-11-05"];

const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;

const INSTRUCTIONS: &str = "VNCCad is a 2D/3D CAD drafting app for Vietnamese road and bridge engineers (AutoCAD-style \
commands, DWG/DXF in and out). Coordinates are drawing units (metric drawings: 1 unit = 1 mm unless the user says \
metres), y up. Call `connection` first to see whether you are drawing in the user's open window or in a hidden \
session. Fastest path: command_line with AutoCAD syntax, e.g. `line 0,0 10,0 10,5 c`, `circle 5,2.5 1`, \
`rectang 0,0 4,3`, `zoom e`; or execute with JSON (list_commands shows ids and parameter docs). AutoLISP works \
too: command_line `(command \"line\" \"0,0\" \"100,0\" \"\")` or a whole `(defun ...)` program through script. \
Engineering tools: `vnlayers` makes the TCVN 8-20:2002 road/bridge layer set; `tracdoc` draws a longitudinal \
profile and `tracngang` cross sections from stake tables pasted as text; `tractuyen` builds a ground surface (TIN) \
from the plan's contours (elevation/Z), survey points or spot-height numbers and, from a centre line drawn on the plan \
(handle of a polyline/line/arc), sets out the stakes (Km, H, detail stakes, TĐ/P/TC, terrain stakes) and draws the \
natural longitudinal profile and a cross section at each stake (metres); `duongdo` redraws a profile made by \
`tracdoc`/`tractuyen` with its design line from grade points `pvi` [[chainage, level, R?]…] (vertical curves R, T, P, \
design levels, cut/fill at stakes; `tracdoc` and `tractuyen` take `pvi` too); `apmcn` then applies a typical \
section (carriageway, shoulders, slopes, cut ditches) at every stake from the design line, redraws the cross sections \
with cut/fill areas and adds the earthwork quantity table; `danto` lays the profile, cross sections and quantity \
table out on TCVN sheet layouts (frame, title block, locked viewports at scale) for `publish`; `xuatcoc` writes the stake table \
(chainages, X/Y on the centre line, ground and design levels, cut/fill areas and volumes) to an .xlsx file; `bangkl` makes the cut/fill quantity \
table; `vnstyles` makes the `VN` text style and `VN_1-<scale>` dimension styles (2.5 mm text and arrows on paper); \
`khungten` inserts an A0–A4 sheet frame with a title block (attributes DU_AN, HANG_MUC, TEN_BAN_VE, SO_TO, \
TONG_SO_TO, TY_LE, NGAY, DON_VI, THIET_KE, KIEM_TRA, CHU_TRI, CHU_NHIEM) scaled for the drawing and returns the \
free drawing `area` inside it. Parametric generators (one undo step each, all sizes as parameters, see list_commands): \
`mcndh` typical road cross section (metres: widths, crossfalls, fill height or cut depth, slopes, ditch, pavement layers; \
returns the embankment or cutting area); `vncau` bridge general layout elevation (metres: spans, deck level, girder depth, \
ground points, water levels, pier/abutment/pile sizes; returns pile tip and footing levels per support); `thepdam` beam and \
`thepbe` pile cap reinforcement drawings (millimetres) with their rebar schedule; `bangthep` a rebar schedule table from a \
bar list. Prefer them to drawing those by hand, then add to their output. Put each kind of line on its layer, keep text and dimensions on their own layers, and write labels in \
Vietnamese with full diacritics. Verify with inspect_drawing / query_entities and look with render before \
reporting; save with the extension the user wants (.dwg for AutoCAD users). The prompts list has step-by-step \
recipes for common drawings.";

/// VNCCad: ready-made recipes (MCP prompts) for common engineering drawings.
const PROMPTS: &[(&str, &str, &[(&str, &str)], &str)] = &[
    (
        "trac_doc",
        "Vẽ trắc dọc tuyến đường từ bảng cọc",
        &[("bang_coc", "Bảng cọc: Tên cọc | Lý trình | Cao độ TN | Cao độ TK, mỗi cọc một dòng")],
        "Draw a road longitudinal profile in VNCCad. 1) Call connection. 2) If the drawing is empty, new_drawing {metric:true}. \
3) execute vnlayers {set:\"duong\"}. 4) execute tracdoc with data = the stake table below (keep it as text, one stake per line), \
hscale 1000 and vscale 100 unless the user asked otherwise. 5) zoom e, render, check the data band (stake names, chainages, \
ground and design levels, cut/fill depths) against the table, fix anything wrong. 6) Ask where to save (.dwg by default).\n\nBảng cọc:\n{bang_coc}",
    ),
    (
        "trac_ngang",
        "Vẽ trắc ngang và bảng khối lượng đào đắp",
        &[("bang_trac_ngang", "Mỗi dòng: Tên cọc | Lý trình | TN hoặc TK | k/c₁ | cao độ₁ | k/c₂ | cao độ₂ … (k/c âm bên trái tim)")],
        "Draw road cross sections in VNCCad. 1) Call connection. 2) new_drawing {metric:true} if needed, execute vnlayers {set:\"duong\"}. \
3) execute tracngang with data = the table below, scale 200, columns 3, table true. 4) render and check each section has both a \
ground (TN) and a design (TK) line and sensible cut/fill areas; report the totals. 5) Ask where to save.\n\nBảng trắc ngang:\n{bang_trac_ngang}",
    ),
    (
        "trac_doc_tu_binh_do",
        "Vẽ trắc dọc, trắc ngang theo tuyến kẻ trên bình đồ",
        &[("yeu_cau", "Khoảng cách cọc, bề rộng trắc ngang, tỷ lệ… (để trống = mặc định 20 m, 20 m, 1/1000-1/100, 1/200)")],
        "Draw the natural longitudinal profile and cross sections along a centre line drawn on the open topographic plan. \
1) Call connection. 2) query_entities to find the centre line (usually layer TIM_TUYEN, a polyline) and check the contours carry \
an elevation (LWPOLYLINE elevation or 3D polyline Z) or that spot heights exist (points/blocks with Z, numeric texts). \
3) execute tractuyen {alignment: <handle>, interval, width, …} using the request below. 4) Read its message and warnings, zoom \
to the returned bounds, render, check the stake names, chainages and ground levels in the band. 5) Ask where to save.\n\nYêu cầu:\n{yeu_cau}",
    ),
    (
        "ban_ve_ky_thuat",
        "Vẽ một bản vẽ kỹ thuật theo mô tả",
        &[("mo_ta", "Mô tả bản vẽ: đối tượng, kích thước, tỷ lệ, khổ giấy")],
        "Make a professional engineering drawing in VNCCad from the description below. Plan first: list the views, scale and sheet \
size. Then: connection; new_drawing {metric:true}; vnlayers {set:\"all\"}; draw outlines on the thick layers, axes on the centre-line \
layer, hidden edges on the dashed layer; add dimensions and Vietnamese labels (text height 2.5 mm × scale for notes, 3.5–5 mm × scale \
for titles); vnstyles for the chosen scale and khungten (size, scale, unit, fields) for the frame and title block, keeping \
the drawing inside the returned area; zoom e; render and check every dimension against the description; then ask where to save.\n\nMô tả:\n{mo_ta}",
    ),
    (
        "mat_cat_dien_hinh",
        "Vẽ mặt cắt ngang điển hình đường",
        &[("thong_so", "Bề rộng mặt đường, lề gia cố, lề đất, độ dốc ngang, chiều cao đắp hoặc sâu đào, ta luy, kết cấu áo đường")],
        "Draw a typical road cross section in VNCCad. 1) connection; new_drawing {metric:true} if the drawing is empty. 2) Map the \
data below to execute mcndh parameters (metres; crossfall in %; layers top down as [[name, thickness m]…]); ask only if the \
carriageway width or the fill height is missing. 3) zoom e, render, check the widths, crossfalls and layer list against the data. \
4) Optionally vnstyles + khungten (A3, the same scale, unit m) around it. 5) Report the formation width and area, ask where to save.\n\nThông số:\n{thong_so}",
    ),
    (
        "bo_tri_chung_cau",
        "Vẽ bố trí chung cầu (mặt chính)",
        &[(
            "thong_so",
            "Sơ đồ nhịp, cao độ mặt cầu, chiều cao dầm, cao độ tự nhiên tại các trụ, mực nước, kích thước trụ, mố, cọc, lý trình đầu cầu",
        )],
        "Draw a bridge general layout (elevation) in VNCCad. 1) connection; new_drawing {metric:true} if needed. 2) execute vncau with \
spans, deckLevel, depth, ground ([[x from M0, level]…] or one level), water, pier, abutment, piles and startChainage from the data \
below; if it refuses a pier, report why instead of guessing new levels. 3) zoom e, render, check spans, levels and the data band. \
4) Report total length and pile tip levels per support; ask where to save.\n\nThông số:\n{thong_so}",
    ),
    (
        "cot_thep",
        "Vẽ cốt thép dầm hoặc bệ cọc kèm bảng thống kê",
        &[("thong_so", "Cấu kiện (dầm hoặc bệ), kích thước (mm), lớp bảo vệ, thép dọc/lưới (số thanh hoặc khoảng cách, đường kính), cốt đai, cọc")],
        "Draw reinforcement in VNCCad. 1) connection; new_drawing {metric:true} if needed. 2) For a beam execute thepdam, for a pile cap \
or footing execute thepbe, with sizes in millimetres from the data below; for a bar list only, execute bangthep. 3) zoom e, render, \
check bar counts, spacings and the schedule totals. 4) Report the total steel mass (Ø ≤ 10 and Ø > 10); ask where to save.\n\nThông số:\n{thong_so}",
    ),
];

fn prompt_list() -> Value {
    let prompts: Vec<Value> = PROMPTS
        .iter()
        .map(|(name, title, args, _)| {
            let a: Vec<Value> = args.iter().map(|(n, d)| json!({"name": n, "description": d, "required": true})).collect();
            json!({"name": name, "title": title, "description": title, "arguments": a})
        })
        .collect();
    json!({ "prompts": prompts })
}

fn prompt_get(params: &Value) -> Result<Value, (i64, String)> {
    let name = params.get("name").and_then(Value::as_str).unwrap_or("");
    let Some((_, title, args, body)) = PROMPTS.iter().find(|p| p.0 == name) else {
        return Err((INVALID_PARAMS, format!("unknown prompt `{name}`")));
    };
    let mut text = (*body).to_string();
    for (n, _) in *args {
        let v = params.get("arguments").and_then(|a| a.get(*n)).and_then(Value::as_str).unwrap_or("");
        text = text.replace(&format!("{{{n}}}"), v);
    }
    Ok(json!({"description": title, "messages": [{"role": "user", "content": {"type": "text", "text": text}}]}))
}

pub struct Server {
    backend: Box<dyn Backend>,
    initialized: bool,
}

fn response(id: Value, result: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}
fn error(id: Value, code: i64, message: impl Into<String>) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message.into()}})
}

impl Server {
    pub fn new(backend: Box<dyn Backend>) -> Self {
        Self { backend, initialized: false }
    }
    pub fn backend(&mut self) -> &mut dyn Backend {
        self.backend.as_mut()
    }
    pub fn is_initialized(&self) -> bool {
        self.initialized
    }

    /// Serve newline-delimited JSON-RPC until `input` closes (logs to stderr only).
    pub fn serve(&mut self, input: impl BufRead, mut output: impl Write) -> std::io::Result<()> {
        for line in input.lines() {
            let line = line?;
            if let Some(reply) = self.handle_line(&line) {
                output.write_all(reply.as_bytes())?;
                output.write_all(b"\n")?;
                output.flush()?;
            }
        }
        Ok(())
    }

    pub fn handle_line(&mut self, line: &str) -> Option<String> {
        let line = line.trim();
        if line.is_empty() {
            return None;
        }
        let reply = match serde_json::from_str::<Value>(line) {
            Ok(Value::Array(batch)) => {
                let replies: Vec<Value> = batch.into_iter().filter_map(|m| self.handle(m)).collect();
                (!replies.is_empty()).then_some(Value::Array(replies))
            }
            Ok(msg) => self.handle(msg),
            Err(e) => Some(error(Value::Null, PARSE_ERROR, format!("parse error: {e}"))),
        };
        reply.map(|r| r.to_string())
    }

    pub fn handle(&mut self, msg: Value) -> Option<Value> {
        let Value::Object(o) = &msg else { return Some(error(Value::Null, INVALID_REQUEST, "message must be an object")) };
        let id = o.get("id").cloned();
        let Some(method) = o.get("method").and_then(Value::as_str) else {
            if o.contains_key("result") || o.contains_key("error") {
                return None;
            }
            return Some(error(id.unwrap_or(Value::Null), INVALID_REQUEST, "missing `method`"));
        };
        let params = o.get("params").cloned().unwrap_or(Value::Null);
        let Some(id) = id else {
            if method == "notifications/initialized" {
                self.initialized = true;
            }
            return None;
        };
        Some(match self.request(method, &params) {
            Ok(r) => response(id, r),
            Err((code, m)) => error(id, code, m),
        })
    }

    fn request(&mut self, method: &str, params: &Value) -> Result<Value, (i64, String)> {
        match method {
            "initialize" => {
                let st = self.backend.status();
                let detail = st.get("detail").and_then(Value::as_str).unwrap_or("").to_string();
                let asked = params.get("protocolVersion").and_then(Value::as_str).unwrap_or(PROTOCOL_VERSION);
                let version = if SUPPORTED.contains(&asked) { asked } else { PROTOCOL_VERSION };
                Ok(json!({
                    "protocolVersion": version,
                    "capabilities": {"tools": {"listChanged": false}, "resources": {"listChanged": false}, "prompts": {"listChanged": false}},
                    "serverInfo": {"name": "cadcraft", "title": "VNCCad", "version": env!("CARGO_PKG_VERSION")},
                    "instructions": format!("{INSTRUCTIONS} Backend: {detail}."),
                }))
            }
            "ping" => Ok(json!({})),
            "tools/list" => Ok(tool_definitions(self.backend.has_ui())),
            "prompts/list" => Ok(prompt_list()),
            "prompts/get" => prompt_get(params),
            "tools/call" => {
                let name = params.get("name").and_then(Value::as_str).ok_or((INVALID_PARAMS, "missing tool `name`".to_string()))?;
                let args = params.get("arguments").cloned().unwrap_or(json!({}));
                Ok(call_tool(self.backend.as_mut(), name, &args))
            }
            "resources/list" => Ok(json!({"resources": [
                {"uri": "cadcraft://drawing", "name": "Active drawing", "mimeType": "application/json"},
                {"uri": "cadcraft://commands", "name": "Command catalog", "mimeType": "application/json"},
            ]})),
            "resources/read" => {
                let uri = params.get("uri").and_then(Value::as_str).unwrap_or("");
                let v = match uri {
                    "cadcraft://drawing" => self.backend.call("drawing.inspect", json!({})),
                    "cadcraft://commands" => self.backend.call("engine.commands", json!({})),
                    _ => return Err((-32002, format!("unknown resource `{uri}`"))),
                }
                .map_err(|e| (-32603, e))?;
                Ok(json!({"contents": [{"uri": uri, "mimeType": "application/json", "text": v.to_string()}]}))
            }
            _ => Err((METHOD_NOT_FOUND, format!("method `{method}` not found"))),
        }
    }
}
