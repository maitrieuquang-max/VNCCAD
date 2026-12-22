//! The tools an AI may call from the chat, and the VNCCad command each one runs.
//!
//! Two sets:
//! - compact (small models, usually on this computer): the drawing generators with full
//!   parameter schemas, plus reading the drawing and undo. A small model only has to fill in
//!   numbers, which it does well; VNCCad checks them and draws.
//! - full (Claude and other strong models): the same plus any VNCCad command with JSON
//!   parameters, the command list and an entity query, for drawings no generator covers.
//!
//! Whatever the AI asks, it may not open, save, export, print or load files, run scripts or
//! LISP, or touch the user interface: [`command_allowed`] refuses those, and the engineer
//! does them from the menus.

use serde_json::{Value, json};

/// A tool as offered to the model.
#[derive(Clone, Debug)]
pub struct ToolDef {
    pub name: &'static str,
    pub description: &'static str,
    pub schema: Value,
}

/// What the host must do for one tool call.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// Run a VNCCad command with JSON parameters (no prompts, no dialogs).
    Run { command: String, params: Value, changes: bool, label: String },
    /// Answer with the command catalogue, optionally filtered.
    ListCommands { filter: String },
}

impl Action {
    /// True when the call changes the drawing (the host may ask first).
    pub fn changes_drawing(&self) -> bool {
        matches!(self, Action::Run { changes: true, .. })
    }

    pub fn label(&self) -> String {
        match self {
            Action::Run { label, .. } => label.clone(),
            Action::ListCommands { .. } => "Tra danh sách lệnh".into(),
        }
    }
}

const GENERATORS: &[(&str, &str)] = &[
    ("mcndh", "Vẽ mặt cắt ngang điển hình"),
    ("vncau", "Vẽ bố trí chung cầu"),
    ("thepdam", "Vẽ cốt thép dầm"),
    ("thepbe", "Vẽ cốt thép bệ cọc"),
    ("bangthep", "Lập bảng thống kê thép"),
    ("tracdoc", "Vẽ trắc dọc"),
    ("tractuyen", "Vẽ trắc dọc, trắc ngang theo tuyến trên bình đồ"),
    ("duongdo", "Vẽ đường đỏ thiết kế trên trắc dọc"),
    ("apmcn", "Áp mặt cắt điển hình lên trắc ngang, tính khối lượng đào đắp"),
    ("danto", "Dàn trắc dọc, trắc ngang, bảng khối lượng vào khung tên"),
];

/// Commands an AI may never run from the chat: files, printing, scripts, LISP, the window.
const DENIED: &[&str] = &[
    "open",
    "close",
    "closeall",
    "qsave",
    "save",
    "saveas",
    "document.bytes",
    "document.switch",
    "new",
    "publish",
    "publish.sheets",
    "plot",
    "plot.window",
    "printer",
    "exportpdf",
    "exportkml",
    "exportkmz",
    "xuatcoc",
    "importkml",
    "wblock",
    "bsave",
    "blockfromfile",
    "adcenter.importfile",
    "adcenter.import",
    "appload",
    "lisp",
    "lisp.commands",
    "script",
    "xattach",
    "xref",
    "imageattach",
    "pdfattach",
    "recover",
    "reinit",
    "aliasedit",
    "cjkfont",
    "shxfonts",
    "options",
];

/// Parameter names that point at files or folders.
const FILE_KEYS: &[&str] = &["path", "file", "filename", "folder", "dir", "directory", "url"];

/// Why the chat refuses a command, or `Ok` when an AI may run it.
pub fn command_allowed(command: &str, params: &Value) -> Result<(), String> {
    let c = command.trim().to_ascii_lowercase();
    if c.is_empty() {
        return Err("thiếu tên lệnh".into());
    }
    if c.starts_with("ui.") || DENIED.contains(&c.as_str()) {
        return Err(format!(
            "lệnh \"{c}\" không dùng được từ khung chat: AI không mở, lưu, in, xuất tệp hay chạy script/LISP. Hãy nhờ người dùng làm việc đó từ menu."
        ));
    }
    if let Some(o) = params.as_object()
        && let Some(k) = o.keys().find(|k| FILE_KEYS.contains(&k.to_ascii_lowercase().as_str()))
    {
        return Err(format!("tham số \"{k}\" trỏ tới tệp trên máy; AI trong khung chat không đọc hay ghi tệp."));
    }
    Ok(())
}

fn obj(props: Value) -> Value {
    json!({"type": "object", "properties": props})
}

fn num(desc: &str) -> Value {
    json!({"type": "number", "description": desc})
}

fn int(desc: &str) -> Value {
    json!({"type": "integer", "description": desc})
}

fn text(desc: &str) -> Value {
    json!({"type": "string", "description": desc})
}

fn point(desc: &str) -> Value {
    json!({"type": "array", "items": {"type": "number"}, "minItems": 2, "maxItems": 2, "description": desc})
}

fn generator_defs() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "mcndh",
            description: "Vẽ mặt cắt ngang điển hình đường ô tô (nền đắp hoặc nền đào có rãnh), kèm kết cấu áo đường, kích thước, độ dốc, ta luy, cao độ tim. Đơn vị bản vẽ: mét. Trả về bề rộng nền, diện tích đắp/đào trên 1 m dài. Mọi tham số đều có giá trị mặc định; chỉ điền những gì người dùng nói.",
            schema: obj(json!({
                "carriageway": num("Bề rộng phần xe chạy (m), mặc định 7"),
                "shoulder": num("Lề gia cố mỗi bên (m), mặc định 0.5"),
                "verge": num("Lề đất mỗi bên (m), mặc định 0.5"),
                "crossfall": num("Dốc ngang mặt đường (%), mặc định 2"),
                "vergeSlope": num("Dốc ngang lề đất (%), mặc định 4"),
                "height": num("Cao độ tim đường so với mặt đất tự nhiên (m); âm = nền đào. Mặc định 1.5"),
                "fillSlope": num("Ta luy đắp 1:m, mặc định 1.5"),
                "cutSlope": num("Ta luy đào 1:m, mặc định 1.0"),
                "ditch": {"type": "object", "description": "Rãnh dọc (chỉ nền đào)", "properties": {"depth": num("Sâu rãnh (m), mặc định 0.4"), "bottom": num("Đáy rãnh (m), mặc định 0.4")}},
                "layers": {"type": "array", "description": "Các lớp áo đường từ trên xuống: [[tên, bề dày m], …]. Mặc định BTN C12,5 0.05; BTN C19 0.07; CPĐD loại I 0.15; CPĐD loại II 0.18", "items": {"type": "array", "items": {}}},
                "scale": int("Tỷ lệ bản vẽ 1:n, mặc định 100"),
                "origin": point("Vị trí tim đường tại mặt đất tự nhiên [x, y] (m)"),
                "title": text("Tên bản vẽ")
            })),
        },
        ToolDef {
            name: "vncau",
            description: "Vẽ bố trí chung cầu (mặt chính) dầm giản đơn: dầm, mố, trụ, bệ, cọc khoan nhồi, mặt đất, mực nước, tim mố trụ và bảng lý trình, cao độ đáy bệ, mũi cọc. Đơn vị: mét. Đây là sơ đồ bố trí; kích thước kết cấu vẫn theo tính toán.",
            schema: obj(json!({
                "spans": {"type": "array", "items": {"type": "number"}, "description": "Chiều dài các nhịp tính theo tim mố trụ (m), mặc định [33, 33, 33]"},
                "deckLevel": num("Cao độ mặt cầu (m), mặc định 10"),
                "depth": num("Chiều cao từ mặt cầu tới đáy dầm (m), mặc định 1.65"),
                "bearing": num("Chiều cao gối + đá kê (m), mặc định 0.3"),
                "ground": {"description": "Mặt đất tự nhiên: một cao độ, hoặc [[x, z], …] với x tính từ tim mố M0 (m)"},
                "water": {"type": "object", "description": "Mực nước (m)", "properties": {"mncn": num("Mực nước cao nhất"), "mntt": num("Mực nước thông thuyền"), "mntn": num("Mực nước thấp nhất")}},
                "pier": {"type": "object", "description": "Trụ (m)", "properties": {"capHeight": num("Cao xà mũ, mặc định 1.5"), "capWidth": num("Rộng xà mũ, mặc định 2"), "column": num("Bề rộng thân trụ, mặc định 1.2"), "footingWidth": num("Rộng bệ, mặc định 5"), "footingHeight": num("Cao bệ, mặc định 2"), "embed": num("Đỉnh bệ dưới mặt đất, mặc định 1")}},
                "abutment": {"type": "object", "description": "Mố (m)", "properties": {"footingWidth": num("Rộng bệ, mặc định 6"), "footingHeight": num("Cao bệ, mặc định 2"), "embed": num("Đỉnh bệ dưới mặt đất, mặc định 1")}},
                "piles": {"type": "object", "description": "Cọc khoan nhồi", "properties": {"diameter": num("Đường kính (m), mặc định 1"), "length": num("Chiều dài (m), mặc định 30"), "count": int("Số cọc thấy trên mặt chính, mặc định 3")}},
                "startChainage": text("Lý trình tim mố M0, ví dụ \"Km0+000\""),
                "scale": int("Tỷ lệ 1:n, mặc định 200"),
                "origin": point("Vị trí tim mố M0 tại cao độ mặt cầu [x, y] (m)"),
                "title": text("Tên bản vẽ")
            })),
        },
        ToolDef {
            name: "thepdam",
            description: "Vẽ cốt thép dầm bê tông cốt thép chữ nhật: mặt chính có thép chủ uốn móc, cốt đai dày ở hai đầu, mặt cắt 1-1, ký hiệu thanh và bảng thống kê thép. Đơn vị: mm. Từ chối nếu thép không đủ chỗ.",
            schema: obj(json!({
                "b": num("Bề rộng dầm (mm), mặc định 300"),
                "h": num("Chiều cao dầm (mm), mặc định 600"),
                "length": num("Chiều dài dầm (mm), mặc định 6000"),
                "cover": num("Lớp bê tông bảo vệ (mm), mặc định 30"),
                "bottom": {"type": "object", "description": "Thép chủ dưới", "properties": {"n": int("Số thanh, mặc định 3"), "dia": num("Đường kính (mm), mặc định 20")}},
                "top": {"type": "object", "description": "Thép chủ trên", "properties": {"n": int("Số thanh, mặc định 2"), "dia": num("Đường kính (mm), mặc định 16")}},
                "stirrup": {"type": "object", "description": "Cốt đai", "properties": {"dia": num("Đường kính (mm), mặc định 8"), "spacing": num("Bước giữa dầm (mm), mặc định 200"), "endSpacing": num("Bước hai đầu (mm), mặc định 100"), "endZone": num("Chiều dài đoạn đầu dầm (mm), mặc định L/4")}},
                "scale": int("Tỷ lệ 1:n, mặc định 25"),
                "origin": point("Góc dưới trái dầm [x, y] (mm)"),
                "name": text("Tên cấu kiện, mặc định \"DẦM D1\""),
                "schedule": {"type": "boolean", "description": "Vẽ bảng thống kê thép, mặc định true"}
            })),
        },
        ToolDef {
            name: "thepbe",
            description: "Vẽ cốt thép bệ cọc / móng: mặt bằng lưới thép, vị trí cọc, mặt cắt 1-1, bảng thống kê. Đơn vị: mm.",
            schema: obj(json!({
                "a": num("Kích thước theo phương x (mm), mặc định 5000"),
                "b": num("Kích thước theo phương y (mm), mặc định 5000"),
                "h": num("Chiều cao bệ (mm), mặc định 2000"),
                "cover": num("Lớp bảo vệ (mm), mặc định 100"),
                "bottom": {"type": "object", "description": "Lưới thép dưới", "properties": {"dia": num("Đường kính (mm), mặc định 25"), "spacing": num("Bước (mm), mặc định 150")}},
                "top": {"type": "object", "description": "Lưới thép trên", "properties": {"dia": num("Đường kính (mm), mặc định 16"), "spacing": num("Bước (mm), mặc định 200")}},
                "piles": {"description": "Cọc: {diameter: 1000, rows: 2, cols: 2, edge: 750 (tim cọc tới mép bệ), embed: 100} hoặc null nếu móng không cọc"},
                "scale": int("Tỷ lệ 1:n, mặc định 50"),
                "origin": point("Góc dưới trái mặt bằng [x, y] (mm)"),
                "name": text("Tên cấu kiện, mặc định \"BỆ TRỤ\""),
                "schedule": {"type": "boolean", "description": "Vẽ bảng thống kê thép, mặc định true"}
            })),
        },
        ToolDef {
            name: "bangthep",
            description: "Lập bảng thống kê cốt thép (khối lượng theo đường kính, cộng riêng Ø≤10 và Ø>10). Đơn vị: mm.",
            schema: json!({"type": "object", "properties": {
                "bars": {"type": "array", "description": "Các thanh", "items": {"type": "object", "properties": {
                    "mark": text("Số hiệu"), "dia": num("Đường kính (mm)"), "length": num("Chiều dài một thanh (mm)"), "count": int("Số thanh"), "shape": text("Hình dạng (tùy chọn)")
                }, "required": ["mark", "dia", "length", "count"]}},
                "data": text("Hoặc dán bảng chữ: mỗi dòng Số hiệu; Ø; Chiều dài; Số thanh; Hình dạng"),
                "insert": point("Góc trên trái bảng [x, y]"),
                "scale": int("Tỷ lệ 1:n, mặc định 25"),
                "title": text("Tiêu đề bảng")
            }}),
        },
        ToolDef {
            name: "tracdoc",
            description: "Vẽ trắc dọc tuyến đường từ danh sách cọc, có hàng độ dốc dọc và chiều dài dốc.",
            schema: obj(json!({
                "rows": {"type": "array", "description": "[[tên cọc, lý trình (m), cao độ tự nhiên, cao độ thiết kế], …]", "items": {"type": "array", "items": {}}},
                "data": text("Hoặc dán bảng chữ: mỗi dòng Tên cọc, Lý trình, Cao độ TN, Cao độ TK"),
                "hscale": int("Tỷ lệ ngang 1:n, mặc định 1000"),
                "vscale": int("Tỷ lệ đứng 1:n, mặc định 100"),
                "origin": point("Góc dưới trái [x, y]"),
                "datum": num("Cao độ so sánh (m)"),
                "title": text("Tên bản vẽ"),
                "pvi": pvi_schema()
            })),
        },
        ToolDef {
            name: "duongdo",
            description: "Vẽ lại trắc dọc đã có (vẽ bằng tracdoc hoặc tractuyen) với đường đỏ thiết kế: đỉnh đổi dốc, đường cong đứng (R, T, P), cao độ thiết kế, đào đắp tại cọc, độ dốc dọc. Đơn vị: m.",
            schema: json!({"type": "object", "properties": {
                "pvi": pvi_schema(),
                "profile": text("Tên nhóm trắc dọc VNCCAD_TD<n>; bỏ trống = trắc dọc vẽ sau cùng"),
                "rConvex": num("Bán kính cong đứng lồi mặc định (m), 4000"),
                "rConcave": num("Bán kính cong đứng lõm mặc định (m), 1500")
            }, "required": ["pvi"]}),
        },
        ToolDef {
            name: "apmcn",
            description: "Sau tractuyen và duongdo: áp mặt cắt ngang điển hình (mặt đường, lề, mái taluy, rãnh đào) lên trắc ngang tại từng cọc theo cao độ đường đỏ, vẽ lại trắc ngang có đường thiết kế, diện tích đào/đắp và bảng khối lượng (diện tích trung bình). Đơn vị: m.",
            schema: json!({"type": "object", "properties": {
                "alignment": text("Handle của tim tuyến (như khi chạy tractuyen)"),
                "terrain": {"type": "array", "items": {"type": "string"}, "description": "Handle các đường đồng mức, điểm cao độ; bỏ trống = cả bản vẽ"},
                "profile": text("Tên nhóm trắc dọc VNCCAD_TD<n> có đường đỏ; bỏ trống = trắc dọc vẽ sau cùng"),
                "carriageway": num("Bề rộng mặt đường xe chạy (m), mặc định 7"),
                "shoulder": num("Lề gia cố mỗi bên (m), mặc định 0.5"),
                "verge": num("Lề đất mỗi bên (m), mặc định 0.5"),
                "fillSlope": num("Mái đắp 1:m, mặc định 1.5"),
                "cutSlope": num("Mái đào 1:m, mặc định 1"),
                "width": num("Bề rộng lấy mặt đất mỗi bên tim (m), mặc định 40")
            }, "required": ["alignment"]}),
        },
        ToolDef {
            name: "danto",
            description: "Dàn trắc dọc (tractuyen/tracdoc/duongdo), trắc ngang và bảng khối lượng (apmcn) vào các tờ khung tên TCVN: mỗi tờ một layout với khung nhìn đúng tỷ lệ, số tờ, tên bản vẽ theo lý trình. In tất cả bằng publish.",
            schema: json!({"type": "object", "properties": {
                "profile": text("Tên nhóm trắc dọc VNCCAD_TD<n>; bỏ trống = trắc dọc vẽ sau cùng"),
                "size": text("Khổ giấy A4, A3, A2, A1, A0; mặc định A3 (tự tăng khổ khi không vừa)"),
                "parts": {"type": "array", "items": {"type": "string", "enum": ["profile", "sections", "table"]}, "description": "Phần cần dàn; mặc định cả ba"},
                "fields": {"type": "object", "description": "Ô khung tên: DU_AN, HANG_MUC, DON_VI, CHU_NHIEM, CHU_TRI, KIEM_TRA, THIET_KE, NGAY, MA_DU_AN"}
            }}),
        },
        ToolDef {
            name: "tractuyen",
            description: "Từ bình đồ có đường đồng mức (có cao độ) hoặc điểm/chữ cao độ và tim tuyến đã kẻ, dựng mặt địa hình, rải cọc (Km, H, cọc chi tiết, TĐ/P/TC, cọc địa hình), vẽ trắc dọc tự nhiên và trắc ngang tại từng cọc. Đơn vị: m. Tìm handle tim tuyến bằng query_entities (thường ở lớp TIM_TUYEN).",
            schema: json!({"type": "object", "properties": {
                "alignment": text("Handle của tim tuyến (polyline, line, cung)"),
                "terrain": {"type": "array", "items": {"type": "string"}, "description": "Handle các đường đồng mức, điểm cao độ; bỏ trống = cả bản vẽ"},
                "interval": num("Khoảng cách cọc chi tiết (m), mặc định 20"),
                "width": num("Bề rộng trắc ngang mỗi bên tim (m), mặc định 20"),
                "startChainage": num("Lý trình điểm đầu (m), mặc định 0"),
                "hscale": int("Tỷ lệ ngang trắc dọc 1:n, mặc định 1000"),
                "vscale": int("Tỷ lệ đứng trắc dọc 1:n, mặc định 100"),
                "xscale": int("Tỷ lệ trắc ngang 1:n, mặc định 200"),
                "columns": int("Số cột trắc ngang, mặc định 4"),
                "pvi": pvi_schema()
            }, "required": ["alignment"]}),
        },
    ]
}

/// Grade points of a profile design line.
fn pvi_schema() -> Value {
    json!({"type": "array", "description": "Đường đỏ: các đỉnh đổi dốc [lý trình (m), cao độ thiết kế (m), bán kính cong đứng R (m, tùy chọn)], theo thứ tự lý trình", "items": {"type": "array", "items": {"type": "number"}}})
}

fn common_defs() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "drawing_info",
            description: "Xem tóm tắt bản vẽ đang mở: số đối tượng, phạm vi (extents), lớp, kiểu, khối. Dùng trước khi vẽ thêm để đặt bản vẽ mới cạnh bản vẽ cũ, không chồng lên.",
            schema: obj(json!({})),
        },
        ToolDef {
            name: "undo", description: "Hoàn tác các bước vừa làm trên bản vẽ.", schema: obj(json!({"count": int("Số bước, mặc định 1")}))
        },
        ToolDef { name: "zoom_extents", description: "Thu phóng để thấy toàn bộ bản vẽ.", schema: obj(json!({})) },
    ]
}

fn full_defs() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "run_command",
            description: "Chạy một lệnh VNCCad bất kỳ với tham số JSON (không có hộp thoại). Dùng list_commands để tìm tên lệnh và tham số. Ví dụ: line {points:[[0,0],[10,0]]}, circle {center:[0,0], radius:5}, layer.new {name:\"KET_CAU\", color:\"red\", current:true}, text {insert:[0,0], height:2.5, text:\"...\"}, hatch {handles:[\"1A\"], pattern:\"ANSI31\"}. Không mở, lưu, in hay xuất tệp được.",
            schema: json!({"type": "object", "properties": {"command": text("Tên lệnh (chữ thường)"), "params": {"type": "object", "description": "Tham số JSON của lệnh"}}, "required": ["command"]}),
        },
        ToolDef {
            name: "list_commands",
            description: "Tra danh sách lệnh VNCCad: tên, nhãn, bí danh và mô tả tham số. Nên lọc theo từ khóa (ví dụ \"dim\", \"hatch\", \"layer\").",
            schema: obj(json!({"filter": text("Từ khóa lọc")})),
        },
        ToolDef {
            name: "find_entities",
            description: "Tìm đối tượng theo loại (Line, Circle, Polyline, Text…), lớp và/hoặc khung [[x0,y0],[x1,y1]]; trả về handle và hình học.",
            schema: obj(
                json!({"type": text("Loại đối tượng"), "layer": text("Tên lớp"), "window": {"type": "array", "description": "[[x0,y0],[x1,y1]]", "items": {}}, "limit": int("Tối đa, mặc định 50")}),
            ),
        },
    ]
}

/// The tools offered for a model of this kind.
pub fn tool_defs(compact: bool) -> Vec<ToolDef> {
    let mut v = generator_defs();
    v.extend(common_defs());
    if !compact {
        v.extend(full_defs());
    }
    v
}

/// The Vietnamese label of a generator, for the chat transcript.
fn generator_label(name: &str) -> Option<&'static str> {
    GENERATORS.iter().find(|(n, _)| *n == name).map(|(_, l)| *l)
}

fn clamp_limit(v: Option<&Value>, dflt: u64) -> u64 {
    v.and_then(Value::as_u64).unwrap_or(dflt).clamp(1, 200)
}

/// Turn one tool call into what the host must do, or say why it can't be done.
pub fn plan(name: &str, args: &Value, compact: bool) -> Result<Action, String> {
    let empty = json!({});
    let a = if args.is_object() { args } else { &empty };
    if let Some(label) = generator_label(name) {
        return Ok(Action::Run { command: name.to_string(), params: a.clone(), changes: true, label: label.into() });
    }
    match name {
        "drawing_info" => {
            Ok(Action::Run { command: "drawing.inspect".into(), params: json!({}), changes: false, label: "Xem thông tin bản vẽ".into() })
        }
        "undo" => {
            let n = a.get("count").and_then(Value::as_u64).unwrap_or(1).clamp(1, 50);
            Ok(Action::Run { command: "undo".into(), params: json!({"count": n}), changes: true, label: format!("Hoàn tác {n} bước") })
        }
        "zoom_extents" => {
            Ok(Action::Run { command: "zoom".into(), params: json!({"extents": true}), changes: false, label: "Thu phóng toàn bản vẽ".into() })
        }
        "list_commands" if !compact => {
            Ok(Action::ListCommands { filter: a.get("filter").and_then(Value::as_str).unwrap_or("").chars().take(60).collect() })
        }
        "find_entities" if !compact => {
            let mut p = a.clone();
            if let Some(o) = p.as_object_mut() {
                o.insert("limit".into(), json!(clamp_limit(a.get("limit"), 50)));
            }
            Ok(Action::Run { command: "entities".into(), params: p, changes: false, label: "Tìm đối tượng".into() })
        }
        "run_command" if !compact => {
            let command = a.get("command").and_then(Value::as_str).unwrap_or("").trim().to_ascii_lowercase();
            let params = a.get("params").cloned().filter(Value::is_object).unwrap_or_else(|| json!({}));
            command_allowed(&command, &params)?;
            let label = match generator_label(&command) {
                Some(l) => l.to_string(),
                None => format!("Chạy lệnh {}", command.to_ascii_uppercase()),
            };
            Ok(Action::Run { changes: !is_read_only(&command), command, params, label })
        }
        _ => Err(format!("không có công cụ \"{name}\"")),
    }
}

/// Commands that only read the drawing or move the view (no confirmation needed).
fn is_read_only(command: &str) -> bool {
    command.starts_with("zoom")
        || command.starts_with("pan")
        || command.starts_with("view.get")
        || matches!(
            command,
            "drawing.inspect"
                | "entities"
                | "count"
                | "list"
                | "dist"
                | "id"
                | "area"
                | "massprop"
                | "measuregeom"
                | "radius.measure"
                | "angle.measure"
                | "getvar"
                | "blocks.list"
                | "layout.list"
                | "style.list"
                | "dimstyle.list"
                | "layerstate.list"
                | "groups"
                | "qselect.info"
                | "constraints.inspect"
                | "find"
                | "cal"
                | "time"
                | "status"
                | "regen"
                | "regenall"
                | "redraw"
        )
}

/// The instructions given to the model at the start of every conversation.
pub fn system_prompt(compact: bool) -> String {
    let mut s = String::from(
        "Bạn là trợ lý vẽ kỹ thuật trong VNCCad, phần mềm CAD của kỹ sư cầu đường Việt Nam. \
Luôn trả lời bằng tiếng Việt, ngắn gọn, đúng thuật ngữ ngành.\n\
- Khi người dùng muốn vẽ mặt cắt ngang, bố trí chung cầu, cốt thép dầm, cốt thép bệ, bảng thống kê thép hay trắc dọc, hãy gọi đúng công cụ sinh bản vẽ (mcndh, vncau, thepdam, thepbe, bangthep, tracdoc; trắc dọc/trắc ngang từ bình đồ có tim tuyến: tractuyen) thay vì vẽ từng nét.\n\
- Chỉ điền tham số người dùng nói hoặc suy ra chắc chắn; phần còn lại để mặc định. Sau khi vẽ, nói rõ đã vẽ gì, các giả thiết đã dùng và số liệu công cụ trả về (diện tích, khối lượng thép…). Không bịa kết quả.\n\
- Đơn vị: đường và cầu tính bằng mét; cốt thép tính bằng milimét.\n\
- Nếu bản vẽ đã có đối tượng, gọi drawing_info trước rồi đặt origin của bản vẽ mới sang phải phạm vi cũ để không chồng lên nhau.\n\
- Một lệnh báo lỗi thì đọc lỗi, sửa tham số và thử lại một lần; nếu vẫn lỗi thì giải thích cho người dùng.\n\
- Bạn không mở, lưu, in hay xuất tệp; khi cần, hãy nhắc người dùng làm từ menu Tệp.\n\
- Bản vẽ do bạn tạo là bản nháp để kỹ sư kiểm tra; kích thước kết cấu phải theo tính toán.",
    );
    if !compact {
        s.push_str(
            "\n- Với bản vẽ không có công cụ sinh sẵn, dùng list_commands để tìm lệnh rồi run_command. Đặt các đối tượng lên lớp phù hợp (tạo lớp bằng layer.new nếu cần).",
        );
    }
    s
}

/// The names of all tools in a set (for reading tool calls written as text by small models).
pub fn names(compact: bool) -> Vec<&'static str> {
    tool_defs(compact).iter().map(|t| t.name).collect()
}
