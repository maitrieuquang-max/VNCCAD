//! VNCCad: parameter forms of the drawing generators (MCNDH, VNCAU, THEPDAM, THEPBE), so that
//! the desktop and web apps can show a dialog with a live preview instead of asking for JSON or
//! the AI assistant. The form only describes the fields; [`params`] turns the values typed into
//! the command's JSON, and [`preview`] draws the result in a scratch drawing.

use serde_json::{Map, Value, json};

use crate::{Result, Session};

/// What a field holds.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// A number in `min..=max`.
    Num {
        default: f64,
        min: f64,
        max: f64,
    },
    /// A whole number in `min..=max`.
    Int {
        default: i64,
        min: i64,
        max: i64,
    },
    /// A number the user may leave empty (then it is not sent).
    OptNum,
    /// Numbers separated by commas or spaces ("33, 33, 33").
    List {
        default: &'static str,
    },
    /// Free text (left out when empty).
    Text {
        default: &'static str,
    },
    Bool {
        default: bool,
    },
    /// On/off for a group of fields: off sends `key: null` and none of the group's fields.
    Group {
        default: bool,
    },
}

/// One field: its JSON key (dots for nested objects: `bottom.dia`), label, unit, section.
#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub key: &'static str,
    pub label: &'static str,
    pub unit: &'static str,
    pub section: &'static str,
    pub kind: Kind,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Form {
    pub command: &'static str,
    pub title: &'static str,
    pub fields: Vec<Field>,
}

const fn num(key: &'static str, label: &'static str, unit: &'static str, section: &'static str, default: f64, min: f64, max: f64) -> Field {
    Field { key, label, unit, section, kind: Kind::Num { default, min, max } }
}
const fn int(key: &'static str, label: &'static str, unit: &'static str, section: &'static str, default: i64, min: i64, max: i64) -> Field {
    Field { key, label, unit, section, kind: Kind::Int { default, min, max } }
}
const fn opt(key: &'static str, label: &'static str, unit: &'static str, section: &'static str) -> Field {
    Field { key, label, unit, section, kind: Kind::OptNum }
}
const fn text(key: &'static str, label: &'static str, section: &'static str, default: &'static str) -> Field {
    Field { key, label, unit: "", section, kind: Kind::Text { default } }
}

/// The commands that have a form.
pub const COMMANDS: [&str; 4] = ["mcndh", "vncau", "thepdam", "thepbe"];

/// The form of a command (by id), if it has one.
pub fn form(id: &str) -> Option<Form> {
    let (command, title, fields) = match id {
        "mcndh" => (
            "mcndh",
            "Mặt cắt ngang điển hình",
            vec![
                num("carriageway", "Mặt đường xe chạy", "m", "Bề rộng", 7.0, 2.0, 60.0),
                num("shoulder", "Lề gia cố mỗi bên", "m", "Bề rộng", 0.5, 0.0, 10.0),
                num("verge", "Lề đất mỗi bên", "m", "Bề rộng", 0.5, 0.0, 10.0),
                num("crossfall", "Dốc ngang mặt đường", "%", "Dốc ngang", 2.0, 0.0, 10.0),
                num("vergeSlope", "Dốc ngang lề đất", "%", "Dốc ngang", 4.0, 0.0, 15.0),
                num("height", "Chiều cao đắp tại tim (âm = đào)", "m", "Nền đường", 1.5, -30.0, 30.0),
                num("fillSlope", "Mái đắp 1:m", "", "Nền đường", 1.5, 0.1, 10.0),
                num("cutSlope", "Mái đào 1:m", "", "Nền đường", 1.0, 0.1, 10.0),
                num("ditch.depth", "Rãnh dọc: sâu", "m", "Nền đường", 0.4, 0.0, 3.0),
                num("ditch.bottom", "Rãnh dọc: rộng đáy", "m", "Nền đường", 0.4, 0.0, 3.0),
                int("scale", "Tỷ lệ 1:", "", "Bản vẽ", 100, 10, 1000),
                text("title", "Tên bản vẽ", "Bản vẽ", ""),
            ],
        ),
        "vncau" => (
            "vncau",
            "Bố trí chung cầu",
            vec![
                Field {
                    key: "spans", label: "Các nhịp (tim trụ)", unit: "m", section: "Kết cấu nhịp", kind: Kind::List { default: "33, 33, 33" }
                },
                num("deckLevel", "Cao độ mặt cầu", "m", "Kết cấu nhịp", 10.0, -100.0, 3000.0),
                num("depth", "Chiều cao kết cấu nhịp", "m", "Kết cấu nhịp", 1.65, 0.2, 15.0),
                num("bearing", "Chiều cao gối + đá kê", "m", "Kết cấu nhịp", 0.3, 0.0, 3.0),
                opt("ground", "Cao độ mặt đất tự nhiên", "m", "Địa hình, thủy văn"),
                opt("water.mncn", "MNCN", "m", "Địa hình, thủy văn"),
                opt("water.mntt", "MNTT", "m", "Địa hình, thủy văn"),
                opt("water.mntn", "MNTN", "m", "Địa hình, thủy văn"),
                num("pier.capHeight", "Trụ: cao xà mũ", "m", "Trụ", 1.5, 0.3, 10.0),
                num("pier.capWidth", "Trụ: rộng xà mũ", "m", "Trụ", 2.0, 0.3, 10.0),
                num("pier.column", "Trụ: bề rộng thân", "m", "Trụ", 1.2, 0.2, 10.0),
                num("pier.footingWidth", "Trụ: rộng bệ", "m", "Trụ", 5.0, 0.5, 40.0),
                num("pier.footingHeight", "Trụ: cao bệ", "m", "Trụ", 2.0, 0.3, 10.0),
                num("pier.embed", "Trụ: chôn bệ dưới đất", "m", "Trụ", 1.0, 0.0, 10.0),
                num("abutment.footingWidth", "Mố: rộng bệ", "m", "Mố", 6.0, 0.5, 40.0),
                num("abutment.footingHeight", "Mố: cao bệ", "m", "Mố", 2.0, 0.3, 10.0),
                num("abutment.embed", "Mố: chôn bệ dưới đất", "m", "Mố", 1.0, 0.0, 10.0),
                num("piles.diameter", "Cọc: đường kính", "m", "Cọc", 1.0, 0.2, 5.0),
                num("piles.length", "Cọc: chiều dài", "m", "Cọc", 30.0, 1.0, 150.0),
                int("piles.count", "Cọc: số cọc thấy trên mặt chính", "", "Cọc", 3, 1, 20),
                text("startChainage", "Lý trình tim mố M0", "Bản vẽ", "Km0+000"),
                int("scale", "Tỷ lệ 1:", "", "Bản vẽ", 200, 10, 5000),
                text("title", "Tên bản vẽ", "Bản vẽ", ""),
            ],
        ),
        "thepdam" => (
            "thepdam",
            "Cốt thép dầm",
            vec![
                num("b", "Bề rộng dầm b", "mm", "Kích thước", 300.0, 100.0, 3000.0),
                num("h", "Chiều cao dầm h", "mm", "Kích thước", 600.0, 100.0, 5000.0),
                num("length", "Chiều dài dầm", "mm", "Kích thước", 6000.0, 500.0, 60000.0),
                num("cover", "Lớp bê tông bảo vệ", "mm", "Kích thước", 30.0, 10.0, 100.0),
                int("bottom.n", "Thép dưới: số thanh", "", "Cốt thép dọc", 3, 2, 20),
                int("bottom.dia", "Thép dưới: Ø", "mm", "Cốt thép dọc", 20, 6, 40),
                int("top.n", "Thép trên: số thanh", "", "Cốt thép dọc", 2, 2, 20),
                int("top.dia", "Thép trên: Ø", "mm", "Cốt thép dọc", 16, 6, 40),
                int("stirrup.dia", "Cốt đai: Ø", "mm", "Cốt đai", 8, 6, 16),
                num("stirrup.spacing", "Cốt đai: bước giữa nhịp", "mm", "Cốt đai", 200.0, 50.0, 500.0),
                num("stirrup.endSpacing", "Cốt đai: bước đầu dầm", "mm", "Cốt đai", 100.0, 50.0, 500.0),
                text("name", "Tên dầm", "Bản vẽ", "DẦM D1"),
                int("scale", "Tỷ lệ 1:", "", "Bản vẽ", 25, 1, 200),
                Field {
                    key: "schedule", label: "Kèm bảng thống kê thép", unit: "", section: "Bản vẽ", kind: Kind::Bool { default: true }
                },
            ],
        ),
        "thepbe" => (
            "thepbe",
            "Cốt thép bệ cọc",
            vec![
                num("a", "Kích thước bệ theo phương x (a)", "mm", "Kích thước", 5000.0, 500.0, 50000.0),
                num("b", "Kích thước bệ theo phương y (b)", "mm", "Kích thước", 5000.0, 500.0, 50000.0),
                num("h", "Chiều cao bệ h", "mm", "Kích thước", 2000.0, 300.0, 10000.0),
                num("cover", "Lớp bê tông bảo vệ", "mm", "Kích thước", 100.0, 25.0, 200.0),
                int("bottom.dia", "Lưới dưới: Ø", "mm", "Cốt thép", 25, 10, 40),
                num("bottom.spacing", "Lưới dưới: bước", "mm", "Cốt thép", 150.0, 75.0, 500.0),
                int("top.dia", "Lưới trên: Ø", "mm", "Cốt thép", 16, 10, 40),
                num("top.spacing", "Lưới trên: bước", "mm", "Cốt thép", 200.0, 75.0, 500.0),
                Field { key: "piles", label: "Có cọc", unit: "", section: "Cọc", kind: Kind::Group { default: true } },
                num("piles.diameter", "Đường kính cọc", "mm", "Cọc", 1000.0, 200.0, 3000.0),
                int("piles.rows", "Số hàng cọc", "", "Cọc", 2, 1, 10),
                int("piles.cols", "Số cột cọc", "", "Cọc", 2, 1, 10),
                num("piles.edge", "Tim cọc tới mép bệ", "mm", "Cọc", 750.0, 100.0, 5000.0),
                num("piles.embed", "Cọc ngàm vào bệ", "mm", "Cọc", 100.0, 0.0, 2000.0),
                text("name", "Tên bệ", "Bản vẽ", "BỆ TRỤ"),
                int("scale", "Tỷ lệ 1:", "", "Bản vẽ", 50, 1, 500),
                Field {
                    key: "schedule", label: "Kèm bảng thống kê thép", unit: "", section: "Bản vẽ", kind: Kind::Bool { default: true }
                },
            ],
        ),
        _ => return None,
    };
    Some(Form { command, title, fields })
}

impl Form {
    /// The defaults, as the text the dialog edits (one string per field).
    pub fn defaults(&self) -> Vec<String> {
        self.fields
            .iter()
            .map(|f| match &f.kind {
                Kind::Num { default, .. } => trim(*default),
                Kind::Int { default, .. } => default.to_string(),
                Kind::OptNum => String::new(),
                Kind::List { default } | Kind::Text { default } => (*default).to_string(),
                Kind::Bool { default } | Kind::Group { default } => default.to_string(),
            })
            .collect()
    }
}

fn trim(v: f64) -> String {
    let s = format!("{v:.4}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() || s == "-0" { "0".into() } else { s.to_string() }
}

/// A number typed with a comma or a dot for decimals.
pub fn parse_num(t: &str) -> Option<f64> {
    t.trim().replace(',', ".").parse::<f64>().ok().filter(|v| v.is_finite())
}

fn set(root: &mut Map<String, Value>, key: &str, v: Value) {
    match key.split_once('.') {
        None => {
            root.insert(key.to_string(), v);
        }
        Some((head, rest)) => {
            let e = root.entry(head.to_string()).or_insert_with(|| json!({}));
            if !e.is_object() {
                *e = json!({});
            }
            if let Some(m) = e.as_object_mut() {
                set(m, rest, v);
            }
        }
    }
}

/// The command's JSON from the field values (as typed), and the problems found (field label and
/// what is wrong). Out-of-range numbers are clamped and reported.
pub fn params(form: &Form, values: &[String]) -> (Value, Vec<String>) {
    let mut root = Map::new();
    let mut problems = Vec::new();
    let off: Vec<&str> =
        form.fields.iter().zip(values).filter(|(f, v)| matches!(f.kind, Kind::Group { .. }) && v.trim() != "true").map(|(f, _)| f.key).collect();
    for (i, f) in form.fields.iter().enumerate() {
        let v = values.get(i).map(String::as_str).unwrap_or("").trim();
        if off.iter().any(|g| f.key.strip_prefix(g).is_some_and(|r| r.starts_with('.'))) {
            continue;
        }
        match &f.kind {
            Kind::Num { default, min, max } => {
                let x = parse_num(v).unwrap_or_else(|| {
                    problems.push(format!("{}: \"{v}\" không phải số, dùng {}", f.label, trim(*default)));
                    *default
                });
                let c = x.clamp(*min, *max);
                if c != x {
                    problems.push(format!("{}: giới hạn {}…{}", f.label, trim(*min), trim(*max)));
                }
                set(&mut root, f.key, json!(c));
            }
            Kind::Int { default, min, max } => {
                let x = parse_num(v).map(|x| x.round()).filter(|x| x.abs() < 1e12).map(|x| x as i64).unwrap_or_else(|| {
                    problems.push(format!("{}: \"{v}\" không phải số nguyên, dùng {default}", f.label));
                    *default
                });
                let c = x.clamp(*min, *max);
                if c != x {
                    problems.push(format!("{}: giới hạn {min}…{max}", f.label));
                }
                set(&mut root, f.key, json!(c));
            }
            Kind::OptNum => {
                if !v.is_empty() {
                    match parse_num(v) {
                        Some(x) => set(&mut root, f.key, json!(x)),
                        None => problems.push(format!("{}: \"{v}\" không phải số, bỏ qua", f.label)),
                    }
                }
            }
            Kind::List { default } => {
                let nums: Vec<f64> =
                    v.split([';', ' ', '\t']).flat_map(|p| p.split(", ")).filter_map(parse_num).filter(|x| *x > 0.0).take(100).collect();
                let nums = if nums.is_empty() {
                    problems.push(format!("{}: cần ít nhất một số dương", f.label));
                    default.split(',').filter_map(parse_num).collect()
                } else {
                    nums
                };
                set(&mut root, f.key, json!(nums));
            }
            Kind::Text { .. } => {
                if !v.is_empty() {
                    set(&mut root, f.key, json!(v.chars().take(200).collect::<String>()));
                }
            }
            Kind::Bool { .. } => set(&mut root, f.key, json!(v == "true")),
            Kind::Group { .. } => {
                if v != "true" {
                    set(&mut root, f.key, Value::Null);
                }
            }
        }
    }
    (Value::Object(root), problems)
}

/// Draw the command with `p` in a scratch metric drawing (for the dialog's preview). Returns
/// that session; the caller renders its model space.
pub fn preview(form: &Form, p: &Value) -> Result<Session> {
    let mut s = Session::new();
    s.execute("new", &json!({ "metric": true }))?;
    let mut q = p.clone();
    if let Some(o) = q.as_object_mut() {
        o.insert("origin".into(), json!([0, 0]));
    }
    s.execute(form.command, &q)?;
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_form_runs_with_its_defaults() {
        for id in COMMANDS {
            let f = form(id).unwrap();
            assert!(crate::cmd::find_command(f.command).is_some(), "{id}");
            let (p, problems) = params(&f, &f.defaults());
            assert!(problems.is_empty(), "{id}: {problems:?}");
            let s = preview(&f, &p).unwrap();
            assert!(!s.doc().unwrap().model.is_empty(), "{id}");
        }
        assert!(form("line").is_none());
    }

    #[test]
    fn values_become_nested_json() {
        let f = form("thepbe").unwrap();
        let mut v = f.defaults();
        let at = |k: &str| f.fields.iter().position(|x| x.key == k).unwrap();
        v[at("bottom.dia")] = "28".into();
        v[at("a")] = "4,5e3".into();
        let (p, problems) = params(&f, &v);
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(p["bottom"]["dia"], 28);
        assert_eq!(p["a"], 4500.0);
        assert_eq!(p["piles"]["rows"], 2);
        // No piles: `piles: null` and no pile fields.
        v[at("piles")] = "false".into();
        let (p, _) = params(&f, &v);
        assert!(p["piles"].is_null());
        assert!(preview(&f, &p).is_ok());
    }

    #[test]
    fn bad_values_are_reported_and_clamped() {
        let f = form("vncau").unwrap();
        let mut v = f.defaults();
        let at = |k: &str| f.fields.iter().position(|x| x.key == k).unwrap();
        v[at("spans")] = "24; 33 ,  24".into();
        v[at("depth")] = "abc".into();
        v[at("deckLevel")] = "1e9".into();
        v[at("water.mncn")] = "6,2".into();
        let (p, problems) = params(&f, &v);
        assert_eq!(p["spans"], json!([24.0, 33.0, 24.0]));
        assert_eq!(p["depth"], 1.65);
        assert_eq!(p["deckLevel"], 3000.0);
        assert_eq!(p["water"]["mncn"], 6.2);
        assert!(p.get("ground").is_none());
        assert_eq!(problems.len(), 2, "{problems:?}");
        v[at("spans")] = "-1, x".into();
        let (p, problems) = params(&f, &v);
        assert_eq!(p["spans"], json!([33.0, 33.0, 33.0]));
        assert_eq!(problems.len(), 3);
        // Short or hostile value lists never panic.
        let _ = params(&f, &[]);
        let _ = params(&f, &vec!["\u{0}".repeat(10_000); 50]);
    }
}
