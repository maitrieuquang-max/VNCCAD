use serde_json::{Value, json};

use crate::agent::{Agent, Entry, MAX_ROUNDS, Next, StepStatus};
use crate::provider::{PRESETS, Provider, Wire, preset};
use crate::tools::{self, Action, command_allowed, plan, tool_defs};
use crate::wire::{self, HttpRequest, Method, Msg, ToolCall, ToolResult, call_in_text, chat_request, http_error, parse_chat, parse_models};

fn claude() -> Provider {
    Provider::from_preset(preset("claude").unwrap())
}

fn ollama(model: &str) -> Provider {
    let mut p = Provider::from_preset(preset("ollama").unwrap());
    p.model = model.into();
    p
}

fn body(r: &HttpRequest) -> Value {
    serde_json::from_str(r.body.as_deref().unwrap()).unwrap()
}

fn header<'a>(r: &'a HttpRequest, k: &str) -> Option<&'a str> {
    r.headers.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str())
}

fn sent(n: Next) -> HttpRequest {
    match n {
        Next::Send(r) => r,
        other => panic!("expected a request, got {other:?}"),
    }
}

fn ran(n: Next) -> Action {
    match n {
        Next::Run(a) => a,
        other => panic!("expected a command, got {other:?}"),
    }
}

fn claude_tool_use(id: &str, name: &str, input: Value) -> String {
    json!({
        "id": "msg_1", "type": "message", "role": "assistant", "model": "claude-opus-5-5",
        "content": [
            {"type": "thinking", "thinking": "", "signature": "sig-abc"},
            {"type": "text", "text": "Em vẽ mặt cắt ngang."},
            {"type": "tool_use", "id": id, "name": name, "input": input}
        ],
        "stop_reason": "tool_use"
    })
    .to_string()
}

fn claude_text(t: &str) -> String {
    json!({"content": [{"type": "text", "text": t}], "stop_reason": "end_turn"}).to_string()
}

#[test]
fn every_preset_is_usable_and_only_local_ones_are_on_this_computer() {
    for p in PRESETS {
        let pr = Provider::from_preset(p);
        if p.id != "custom" {
            assert!(pr.base().starts_with("https://") || pr.is_on_this_computer(), "{}", p.id);
        }
        assert_eq!(pr.is_on_this_computer(), p.local, "{}", p.id);
        assert_eq!(p.needs_key, !p.local && p.id != "custom", "{}", p.id);
    }
    assert_eq!(claude().host(), "api.anthropic.com");
    assert_eq!(ollama("x").host(), "localhost:11434");
}

#[test]
fn settings_round_trip_and_problems_are_explained() {
    let mut p = ollama("qwen3:8b");
    p.base_url = "http://127.0.0.1:11434/v1/".into();
    let back = Provider::from_json(&p.to_json()).unwrap();
    assert_eq!(back, p);
    assert_eq!(back.base(), "http://127.0.0.1:11434/v1");
    assert!(back.problem(false).is_none(), "a local model needs no key");

    let mut remote = Provider::from_preset(preset("custom").unwrap());
    remote.base_url = "http://ai.example.com/v1".into();
    remote.model = "m".into();
    assert!(remote.problem(false).unwrap().contains("https"), "plain http only on this computer");
    assert!(claude().problem(false).unwrap().contains("khóa"));
    assert!(claude().problem(true).is_none());
    let mut no_model = Provider::from_preset(preset("gemini").unwrap());
    assert!(no_model.problem(true).unwrap().contains("mô hình"));
    no_model.model = "gemini-x".into();
    assert!(no_model.problem(true).is_none());
    // Damaged settings fall back safely.
    assert!(Provider::from_json(&json!({"model": "x"})).is_none());
    let odd = Provider::from_json(&json!({"id": "../../x", "wire": "?", "baseUrl": 5})).unwrap();
    assert_eq!(odd.id, "x");
    assert_eq!(odd.wire, Wire::OpenAi);
}

#[test]
fn claude_request_follows_the_messages_api() {
    let msgs = vec![
        Msg::User("Vẽ mặt cắt ngang".into()),
        Msg::Assistant {
            text: String::new(),
            calls: vec![],
            raw: Some(
                json!([{"type": "thinking", "thinking": "", "signature": "s"}, {"type": "tool_use", "id": "t1", "name": "mcndh", "input": {}}]),
            ),
        },
        Msg::Results(vec![ToolResult { id: "t1".into(), name: "mcndh".into(), content: "{\"area\":15}".into(), error: false }]),
        Msg::User("Rộng thêm 1 m".into()),
    ];
    let r = chat_request(&claude(), "sk-test", "hệ thống", &tool_defs(false), &msgs);
    assert_eq!(r.method, Method::Post);
    assert_eq!(r.url, "https://api.anthropic.com/v1/messages");
    assert_eq!(header(&r, "x-api-key"), Some("sk-test"));
    assert_eq!(header(&r, "anthropic-version"), Some(wire::ANTHROPIC_VERSION));
    assert_eq!(header(&r, "anthropic-beta"), Some("server-side-fallback-2026-07-01"));
    let b = body(&r);
    assert_eq!(b["model"], "claude-opus-5-5");
    assert_eq!(b["fallbacks"], "default");
    assert_eq!(b["output_config"]["effort"], "medium");
    assert!(b.get("thinking").is_none() && b.get("temperature").is_none());
    assert_eq!(b["system"], "hệ thống");
    assert!(b["tools"].as_array().unwrap().iter().all(|t| t["input_schema"]["type"] == "object"));
    let m = b["messages"].as_array().unwrap();
    assert_eq!(m.len(), 3, "the tool result and the next question share one user message");
    assert_eq!(m[1]["content"][0]["signature"], "s", "thinking blocks go back unchanged");
    assert_eq!(m[2]["content"][0]["type"], "tool_result");
    assert_eq!(m[2]["content"][1]["text"], "Rộng thêm 1 m");
    // An older model gets neither fallbacks nor effort.
    let mut old = claude();
    old.model = "claude-haiku-4-5".into();
    let r = chat_request(&old, "k", "s", &[], &msgs[..1]);
    assert!(header(&r, "anthropic-beta").is_none());
    assert!(body(&r).get("output_config").is_none());
}

#[test]
fn claude_reply_keeps_its_blocks_and_reads_refusals() {
    let names = tools::names(false);
    let r = parse_chat(Wire::Anthropic, 200, &claude_tool_use("t9", "mcndh", json!({"carriageway": 9})), &names).unwrap();
    assert_eq!(r.text, "Em vẽ mặt cắt ngang.");
    assert_eq!(r.calls, vec![ToolCall { id: "t9".into(), name: "mcndh".into(), args: json!({"carriageway": 9}) }]);
    assert_eq!(r.raw.as_ref().unwrap()[0]["signature"], "sig-abc");
    let refused = parse_chat(Wire::Anthropic, 200, &json!({"content": [], "stop_reason": "refusal"}).to_string(), &names).unwrap();
    assert!(refused.refused);
    let e = parse_chat(Wire::Anthropic, 401, r#"{"type":"error","error":{"type":"authentication_error","message":"invalid x-api-key"}}"#, &names)
        .unwrap_err();
    assert!(e.contains("Khóa API") && e.contains("invalid x-api-key"), "{e}");
    assert!(parse_chat(Wire::Anthropic, 200, "<html>", &names).is_err());
}

#[test]
fn openai_request_and_reply() {
    let msgs = vec![
        Msg::User("q".into()),
        Msg::Assistant {
            text: String::new(),
            calls: vec![ToolCall { id: "c1".into(), name: "vncau".into(), args: json!({"spans": [20, 20]}) }],
            raw: None,
        },
        Msg::Results(vec![ToolResult { id: "c1".into(), name: "vncau".into(), content: "ok".into(), error: false }]),
    ];
    let p = ollama("qwen3:8b");
    let r = chat_request(&p, "", "sys", &tool_defs(true), &msgs);
    assert_eq!(r.url, "http://localhost:11434/v1/chat/completions");
    assert!(header(&r, "authorization").is_none(), "no key, no header");
    let b = body(&r);
    assert_eq!(b["messages"][0]["role"], "system");
    assert_eq!(b["messages"][2]["tool_calls"][0]["function"]["arguments"], "{\"spans\":[20,20]}");
    assert_eq!(b["messages"][3]["role"], "tool");
    assert_eq!(b["messages"][3]["tool_call_id"], "c1");
    assert!(b["tools"].as_array().unwrap().iter().all(|t| t["type"] == "function"));
    let mut g = Provider::from_preset(preset("gemini").unwrap());
    g.model = "m".into();
    assert_eq!(header(&chat_request(&g, " key1 ", "s", &[], &[]), "authorization"), Some("Bearer key1"));

    let names = tools::names(true);
    let reply = json!({"choices": [{"message": {"role": "assistant", "content": null, "tool_calls": [
        {"id": "x1", "type": "function", "function": {"name": "thepdam", "arguments": "{\"b\": 250}"}},
        {"type": "function", "function": {"name": "undo", "arguments": "không phải json"}}
    ]}, "finish_reason": "tool_calls"}]});
    let r = parse_chat(Wire::OpenAi, 200, &reply.to_string(), &names).unwrap();
    assert_eq!(r.calls[0].args, json!({"b": 250}));
    assert_eq!(r.calls[1].id, "call_1", "a missing id is made up");
    assert!(r.calls[1].args.is_string(), "bad arguments are kept for the error message");
    assert!(parse_chat(Wire::OpenAi, 200, r#"{"choices":[]}"#, &names).is_err());
    let e = parse_chat(Wire::OpenAi, 429, r#"{"error":{"message":"Resource exhausted"}}"#, &names).unwrap_err();
    assert!(e.contains("giới hạn") && e.contains("Resource exhausted"), "{e}");
}

#[test]
fn small_models_writing_the_call_as_text_still_work() {
    let names = tools::names(true);
    let t = "```json\n{\"name\": \"mcndh\", \"arguments\": {\"height\": -2}}\n```";
    let c = call_in_text(t, &names).unwrap();
    assert_eq!((c.name.as_str(), c.args.clone()), ("mcndh", json!({"height": -2})));
    assert!(call_in_text("{\"name\": \"rm_rf\", \"arguments\": {}}", &names).is_none());
    assert!(call_in_text("Xin chào", &names).is_none());
    let reply = json!({"choices": [{"message": {"content": "{\"name\":\"undo\",\"parameters\":\"{\\\"count\\\":2}\"}"}, "finish_reason": "stop"}]});
    let r = parse_chat(Wire::OpenAi, 200, &reply.to_string(), &names).unwrap();
    assert_eq!(r.calls[0].args, json!({"count": 2}));
    assert!(r.text.is_empty());
}

#[test]
fn model_lists() {
    let l = parse_models(200, r#"{"data":[{"id":"b"},{"id":"a"},{"id":"a"}]}"#).unwrap();
    assert_eq!(l, vec!["a", "b"]);
    assert_eq!(parse_models(200, r#"{"models":[{"name":"models/gemini-x"}]}"#).unwrap(), vec!["gemini-x"]);
    assert!(parse_models(200, r#"{"data":[]}"#).is_err());
    assert!(parse_models(401, "").unwrap_err().contains("Khóa"));
    let r = wire::models_request(&claude(), "k");
    assert_eq!((r.method, r.url.as_str()), (Method::Get, "https://api.anthropic.com/v1/models?limit=100"));
    assert_eq!(wire::models_request(&ollama("m"), "").url, "http://localhost:11434/v1/models");
}

#[test]
fn files_scripts_and_the_window_are_off_limits() {
    for c in ["open", "saveas", "qsave", "lisp", "appload", "script", "exportpdf", "ui.quit", "UI.OPEN", "wblock", "plot"] {
        assert!(command_allowed(c, &json!({})).is_err(), "{c}");
    }
    assert!(command_allowed("insert", &json!({"name": "A", "path": "C:/x.dwg"})).is_err());
    assert!(command_allowed("line", &json!({"points": [[0, 0], [1, 1]]})).is_ok());
    assert!(command_allowed("", &json!({})).is_err());
    // Compact models only get the generators and a few safe tools.
    assert!(plan("run_command", &json!({"command": "line"}), true).is_err());
    assert!(plan("list_commands", &json!({}), true).is_err());
    let a = plan("run_command", &json!({"command": "LINE", "params": {"points": [[0, 0], [5, 0]]}}), false).unwrap();
    assert!(matches!(&a, Action::Run { command, changes: true, .. } if command == "line"));
    let z = plan("run_command", &json!({"command": "zoom", "params": {"extents": true}}), false).unwrap();
    assert!(!z.changes_drawing());
    assert!(plan("run_command", &json!({"command": "saveas", "params": {}}), false).is_err());
    let u = plan("undo", &json!({"count": 9999}), true).unwrap();
    assert_eq!(u, Action::Run { command: "undo".into(), params: json!({"count": 50}), changes: true, label: "Hoàn tác 50 bước".into() });
    let f = plan("find_entities", &json!({"limit": 100000}), false).unwrap();
    assert!(matches!(f, Action::Run { params, .. } if params["limit"] == 200));
    // Every offered tool can be planned.
    for compact in [true, false] {
        for t in tool_defs(compact) {
            let args = if t.name == "run_command" { json!({"command": "line"}) } else { json!({}) };
            assert!(plan(t.name, &args, compact).is_ok(), "{}", t.name);
        }
    }
}

#[test]
fn one_question_draws_and_reports_back() {
    let mut a = Agent::new(claude());
    let r = sent(a.send("Vẽ mặt cắt ngang đường cấp IV, nền đắp 2 m", "k"));
    assert_eq!(body(&r)["messages"][0]["content"][0]["text"], "Vẽ mặt cắt ngang đường cấp IV, nền đắp 2 m");
    assert!(a.busy());
    let act = ran(a.on_http(Ok((200, claude_tool_use("t1", "mcndh", json!({"height": 2})))), "k"));
    assert_eq!(act, Action::Run { command: "mcndh".into(), params: json!({"height": 2}), changes: true, label: "Vẽ mặt cắt ngang điển hình".into() });
    let r = sent(a.on_tool(Ok(json!({"width": 9.0, "area": 22.1, "message": "Đã vẽ"})), "k"));
    let m = body(&r)["messages"].as_array().unwrap().clone();
    assert_eq!(m.last().unwrap()["content"][0]["tool_use_id"], "t1");
    assert!(m.last().unwrap()["content"][0]["content"].as_str().unwrap().contains("22.1"));
    assert_eq!(a.on_http(Ok((200, claude_text("Đã vẽ nền rộng 9 m."))), "k"), Next::Idle);
    assert!(!a.busy());
    assert_eq!(a.changes, 1);
    assert!(a.log.iter().any(|e| matches!(e, Entry::Step { status: StepStatus::Done, detail, .. } if detail == "Đã vẽ")));
    assert!(matches!(a.log.last(), Some(Entry::Ai(t)) if t == "Đã vẽ nền rộng 9 m."));
    // A late or duplicate answer is ignored.
    assert_eq!(a.on_http(Ok((200, claude_text("x"))), "k"), Next::Idle);
    assert_eq!(a.on_tool(Ok(json!({})), "k"), Next::Idle);
}

#[test]
fn refused_and_failed_steps_go_back_to_the_model() {
    let mut a = Agent::new(ollama("m"));
    sent(a.send("lưu bản vẽ", ""));
    let reply = json!({"choices": [{"message": {"content": "", "tool_calls": [
        {"id": "a", "function": {"name": "run_command", "arguments": "{\"command\":\"line\"}"}},
        {"id": "b", "function": {"name": "mcndh", "arguments": "{\"carriageway\": -3}"}}
    ]}}]});
    // run_command is not offered to compact models: skipped without asking the host.
    let act = ran(a.on_http(Ok((200, reply.to_string())), ""));
    assert!(matches!(act, Action::Run { ref command, .. } if command == "mcndh"));
    let r = sent(a.on_tool(Err("carriageway phải dương".into()), ""));
    let m = body(&r)["messages"].as_array().unwrap().clone();
    let tool_msgs: Vec<&Value> = m.iter().filter(|x| x["role"] == "tool").collect();
    assert_eq!(tool_msgs.len(), 2);
    assert!(tool_msgs.iter().all(|x| x["content"].as_str().unwrap().starts_with("Lỗi")));
    assert_eq!(a.changes, 0);
    assert!(a.log.iter().any(|e| matches!(e, Entry::Step { status: StepStatus::Skipped, .. })));
    assert!(a.log.iter().any(|e| matches!(e, Entry::Step { status: StepStatus::Failed, .. })));
}

#[test]
fn declining_and_stopping_leave_a_valid_conversation() {
    let mut a = Agent::new(claude());
    sent(a.send("vẽ cầu", "k"));
    ran(a.on_http(Ok((200, claude_tool_use("t1", "vncau", json!({})))), "k"));
    let r = sent(a.decline("k"));
    let m = body(&r)["messages"].as_array().unwrap().clone();
    assert_eq!(m.last().unwrap()["content"][0]["is_error"], true);

    // Stop while waiting for the model: the late answer is dropped, the next question works.
    let g = a.generation;
    a.stop();
    assert!(a.generation > g && !a.busy());
    assert_eq!(a.on_http(Ok((200, claude_text("muộn"))), "k"), Next::Idle);
    let r = sent(a.send("thôi, vẽ thép dầm", "k"));
    let m = body(&r)["messages"].as_array().unwrap().clone();
    let roles: Vec<&str> = m.iter().map(|x| x["role"].as_str().unwrap()).collect();
    assert!(roles.windows(2).all(|w| w[0] != w[1] || w[0] == "user"), "{roles:?}");
    assert_eq!(roles.first(), Some(&"user"));

    // Stop while a command waits for the engineer's yes.
    ran(a.on_http(Ok((200, claude_tool_use("t2", "thepdam", json!({})))), "k"));
    a.stop();
    assert!(!a.busy());
    assert!(matches!(a.messages().last(), Some(Msg::Results(r)) if r[0].content.contains("dừng")));
}

#[test]
fn network_and_service_errors_are_explained() {
    let mut a = Agent::new(ollama("m"));
    sent(a.send("x", ""));
    assert_eq!(a.on_http(Err("connection refused".into()), ""), Next::Idle);
    assert!(matches!(a.log.last(), Some(Entry::Error(e)) if e.contains("Ollama")));
    let mut c = Agent::new(claude());
    sent(c.send("x", "k"));
    c.on_http(Ok((529, r#"{"type":"error","error":{"message":"Overloaded"}}"#.into())), "k");
    assert!(matches!(c.log.last(), Some(Entry::Error(e)) if e.contains("quá tải") && e.contains("Overloaded")));
    assert!(matches!(c.messages().last(), Some(Msg::Assistant { .. })), "the failed turn is closed");
    assert!(http_error(418, "").contains("418"));
}

#[test]
fn a_runaway_loop_stops_for_the_engineer() {
    let mut a = Agent::new(claude());
    sent(a.send("vẽ thật nhiều", "k"));
    let mut next = a.on_http(Ok((200, claude_tool_use("t0", "drawing_info", json!({})))), "k");
    let mut rounds = 1;
    loop {
        ran(next);
        match a.on_tool(Ok(json!({"entities": 0})), "k") {
            Next::Send(_) => {
                rounds += 1;
                next = a.on_http(Ok((200, claude_tool_use(&format!("t{rounds}"), "drawing_info", json!({})))), "k");
            }
            Next::Idle => break,
            Next::Run(_) => panic!("a reply was expected, not a command"),
        }
    }
    assert_eq!(rounds, MAX_ROUNDS);
    assert!(matches!(a.log.last(), Some(Entry::Note(n)) if n.contains("tiếp")));
    assert_eq!(a.changes, 0, "reading the drawing changes nothing");
}

#[test]
fn undo_by_the_ai_is_counted_back() {
    let mut a = Agent::new(claude());
    sent(a.send("vẽ rồi hoàn tác", "k"));
    ran(a.on_http(Ok((200, claude_tool_use("t1", "thepbe", json!({})))), "k"));
    sent(a.on_tool(Ok(json!({"mass": 1200})), "k"));
    ran(a.on_http(Ok((200, claude_tool_use("t2", "undo", json!({"count": 1})))), "k"));
    sent(a.on_tool(Ok(json!({"message": "Undo"})), "k"));
    assert_eq!(a.changes, 0);
}

#[test]
fn long_chats_with_small_models_drop_the_oldest_turns() {
    let mut a = Agent::new(ollama("m"));
    for i in 0..60 {
        sent(a.send(&format!("câu {i}"), ""));
        a.on_http(Ok((200, json!({"choices": [{"message": {"content": "ok"}}]}).to_string())), "");
    }
    let r = sent(a.send("câu cuối", ""));
    let m = body(&r)["messages"].as_array().unwrap().clone();
    assert!(m.len() <= crate::agent::MAX_MESSAGES + 2, "{}", m.len());
    assert_eq!(m[1]["role"], "user", "history starts with a question");
    // Claude's history is never edited.
    let mut c = Agent::new(claude());
    for i in 0..50 {
        sent(c.send(&format!("câu {i}"), "k"));
        c.on_http(Ok((200, claude_text("ok"))), "k");
    }
    assert_eq!(c.messages().len(), 100);
}
