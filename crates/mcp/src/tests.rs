//! An agent completes realistic drafting tasks through MCP only, and verifies through MCP only.

use serde_json::{Value, json};

use crate::{Headless, Server};

fn call(s: &mut Server, id: u64, method: &str, params: Value) -> Value {
    let line = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string();
    let r = s.handle_line(&line).expect("reply");
    serde_json::from_str(&r).unwrap()
}

fn tool(s: &mut Server, name: &str, args: Value) -> Value {
    let r = call(s, 99, "tools/call", json!({"name": name, "arguments": args}));
    let c = &r["result"]["content"][0];
    assert_ne!(r["result"]["isError"], json!(true), "{name} failed: {c}");
    if c["type"] == "text" { serde_json::from_str(c["text"].as_str().unwrap()).unwrap_or(Value::Null) } else { c.clone() }
}

#[test]
fn lifecycle_and_tools() {
    let mut s = Server::new(Box::new(Headless::default()));
    let init = call(&mut s, 1, "initialize", json!({"protocolVersion": "2025-06-18"}));
    assert_eq!(init["result"]["serverInfo"]["name"], "cadcraft");
    assert!(s.handle_line(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).is_none());
    assert!(s.is_initialized());
    let tools = call(&mut s, 2, "tools/list", json!({}));
    assert!(tools["result"]["tools"].as_array().unwrap().iter().any(|t| t["name"] == "command_line"));
    let bad = call(&mut s, 3, "nope", json!({}));
    assert_eq!(bad["error"]["code"], -32601);
}

#[test]
fn agent_draws_a_plate_with_holes() {
    let mut s = Server::new(Box::new(Headless::default()));
    // Task 1: an outline via the command line, AutoCAD style.
    tool(&mut s, "command_line", json!({"text": "rectang 0,0 100,60"}));
    // Task 2: four holes with JSON.
    for (x, y) in [(10, 10), (90, 10), (10, 50), (90, 50)] {
        tool(&mut s, "execute", json!({"command": "circle", "params": {"center": [x, y], "radius": 4}}));
    }
    // Task 3: a layer and a centre line on it.
    tool(&mut s, "execute", json!({"command": "layer.new", "params": {"name": "Center", "color": "red", "current": true}}));
    tool(&mut s, "command_line", json!({"text": "line -5,30 105,30"}));
    tool(&mut s, "command_line", json!({"text": ""}));
    // Task 4: a script with text.
    tool(&mut s, "script", json!({"text": "TEXT 0,-10 5 0 PLATE 100x60\n"}));
    // Verify only through MCP.
    let d = tool(&mut s, "inspect_drawing", json!({}));
    assert_eq!(d["counts"]["Circle"], 4);
    assert_eq!(d["counts"]["Polyline"], 1);
    assert_eq!(d["counts"]["Line"], 1);
    assert_eq!(d["counts"]["Text"], 1);
    let lines = tool(&mut s, "query_entities", json!({"type": "Line", "layer": "Center"}));
    assert_eq!(lines["count"], 1);
    // Task 5: undo the text, check, then render.
    tool(&mut s, "execute", json!({"command": "undo"}));
    let d = tool(&mut s, "inspect_drawing", json!({"entities": false}));
    assert!(d["counts"].get("Text").is_none());
    let img = tool(&mut s, "render", json!({"width": 320, "height": 200}));
    assert_eq!(img["type"], "image");
    assert!(img["data"].as_str().unwrap().len() > 100);
}

#[test]
fn errors_are_tool_errors_not_crashes() {
    let mut s = Server::new(Box::new(Headless::default()));
    let r = call(&mut s, 1, "tools/call", json!({"name": "execute", "arguments": {"command": "circle", "params": {"center": "x"}}}));
    assert_eq!(r["result"]["isError"], true);
    let r = call(&mut s, 2, "tools/call", json!({"name": "screenshot", "arguments": {}}));
    assert_eq!(r["result"]["isError"], true);
    assert!(s.handle_line("{not json").unwrap().contains("-32700"));
}

#[test]
fn vnccad_prompts_and_connection() {
    let mut s = Server::new(Box::new(Headless::default()));
    let init = call(&mut s, 1, "initialize", json!({"protocolVersion": "2025-06-18"}));
    assert!(init["result"]["capabilities"]["prompts"].is_object());
    let list = call(&mut s, 2, "prompts/list", json!({}));
    let names: Vec<&str> = list["result"]["prompts"].as_array().unwrap().iter().filter_map(|p| p["name"].as_str()).collect();
    assert!(names.contains(&"trac_doc") && names.contains(&"trac_ngang"), "{names:?}");
    let got = call(&mut s, 3, "prompts/get", json!({"name": "trac_doc", "arguments": {"bang_coc": "H1\tKm0+100\t3.1\t6.8"}}));
    let text = got["result"]["messages"][0]["content"]["text"].as_str().unwrap();
    assert!(text.contains("H1\tKm0+100") && !text.contains("{bang_coc}"), "{text}");
    assert_eq!(call(&mut s, 4, "prompts/get", json!({"name": "nope"}))["error"]["code"], -32602);
    let c = tool(&mut s, "connection", json!({}));
    assert_eq!(c["window"], false);
}

#[test]
fn vnccad_recipe_runs_headless() {
    // What the trac_doc prompt asks for, end to end through MCP.
    cadcraft_engine::cmd::file::set_io(cadcraft_engine::cmd::file::IoHooks {
        read: |b, name| cadcraft_io::read(b, name).map_err(|e| e.to_string()),
        write: |d, name| cadcraft_io::write(d, name).map_err(|e| e.to_string()),
        plot: Some(|d, space, opts| cadcraft_io::plot(d, space, opts).map_err(|e| e.to_string())),
    });
    let mut s = Server::new(Box::new(Headless::default()));
    tool(&mut s, "new_drawing", json!({"metric": true}));
    tool(&mut s, "execute", json!({"command": "vnlayers", "params": {"set": "duong"}}));
    tool(&mut s, "execute", json!({"command": "tracdoc", "params": {"data": "H0\tKm0+000\t2.0\t3.0\nH1\tKm0+100\t3.1\t3.5\nH2\tKm0+200\t2.5\t4.0"}}));
    let d = tool(&mut s, "inspect_drawing", json!({}));
    assert!(d.to_string().contains("H1"), "profile labels missing");
    let dir = std::env::temp_dir().join(format!("vnccad-mcp-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for ext in ["dwg", "pdf"] {
        let p = dir.join(format!("td.{ext}"));
        tool(&mut s, "save", json!({"path": p.to_string_lossy()}));
        assert!(std::fs::metadata(&p).map(|m| m.len() > 100).unwrap_or(false), "{ext} not written");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn generators_run_through_mcp_and_save_as_dwg() {
    cadcraft_engine::cmd::file::set_io(cadcraft_engine::cmd::file::IoHooks {
        read: |b, name| cadcraft_io::read(b, name).map_err(|e| e.to_string()),
        write: |d, name| cadcraft_io::write(d, name).map_err(|e| e.to_string()),
        plot: Some(|d, space, opts| cadcraft_io::plot(d, space, opts).map_err(|e| e.to_string())),
    });
    let mut s = Server::new(Box::new(Headless::default()));
    tool(&mut s, "new_drawing", json!({"metric": true}));
    let r = tool(&mut s, "execute", json!({"command": "mcndh", "params": {"origin": [0, 0]}})).to_string();
    assert!(r.contains("diện tích đắp"), "{r}");
    let r = tool(&mut s, "execute", json!({"command": "vncau", "params": {"spans": [20, 20], "origin": [0, -200]}})).to_string();
    assert!(r.contains("2 nhịp"), "{r}");
    let r = tool(&mut s, "execute", json!({"command": "thepdam", "params": {"origin": [0, -20000]}})).to_string();
    assert!(r.contains("kg"), "{r}");
    let list = call(&mut s, 9, "prompts/list", json!({})).to_string();
    for name in ["mat_cat_dien_hinh", "bo_tri_chung_cau", "cot_thep"] {
        assert!(list.contains(name), "{name}");
    }
    let dir = std::env::temp_dir().join(format!("vnccad-gen-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join("sinh.dwg");
    tool(&mut s, "save", json!({"path": p.to_string_lossy()}));
    let bytes = std::fs::read(&p).unwrap();
    let back = cadcraft_io::read(&bytes, "sinh.dwg").unwrap();
    assert!(back.model.iter().any(|e| matches!(e.kind, cadcraft_engine::doc::EntityKind::Table(_))));
    assert!(back.model.iter().any(|e| matches!(e.kind, cadcraft_engine::doc::EntityKind::Hatch(_))));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn link_file_parsing_is_strict() {
    use crate::link::{Link, new_token};
    let l = Link { port: 51234, token: new_token(), pid: 7 };
    assert_eq!(l.token.len(), 32);
    assert_ne!(new_token(), new_token());
    assert_eq!(Link::parse(&l.to_json().to_string()), Some(l.clone()));
    assert_eq!(l.addr(), "127.0.0.1:51234");
    assert!(Link::parse("").is_none());
    assert!(Link::parse(r#"{"port":0,"token":"ab"}"#).is_none());
    assert!(Link::parse(r#"{"port":70000,"token":"ab"}"#).is_none());
    assert!(Link::parse(r#"{"port":5000,"token":"a b"}"#).is_none());
    assert!(Link::parse(r#"{"port":5000}"#).is_none());
}
