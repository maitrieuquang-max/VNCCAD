//! The conversation as a state machine.
//!
//! The host calls [`Agent::send`] with the engineer's question and then does what each
//! [`Next`] says: post the request and pass the answer to [`Agent::on_http`], or run the
//! command and pass the outcome to [`Agent::on_tool`] (or [`Agent::decline`] when the
//! engineer said no). It stops at [`Next::Idle`]. Nothing here blocks or touches the network.

use std::collections::VecDeque;

use serde_json::{Value, json};

use crate::provider::Provider;
use crate::tools::{self, Action};
use crate::wire::{self, HttpRequest, Msg, ToolCall, ToolResult};

/// Model round trips allowed for one question before the agent stops to let the engineer look.
pub const MAX_ROUNDS: u32 = 12;
/// Tool output passed back to the model is cut to this many characters.
pub const MAX_RESULT_CHARS: usize = 6000;
/// The engineer's question is cut to this many characters.
pub const MAX_QUESTION_CHARS: usize = 20_000;
/// The oldest messages are dropped beyond this many (the first question is kept).
pub const MAX_MESSAGES: usize = 80;

#[derive(Clone, Debug, PartialEq)]
pub enum StepStatus {
    Waiting,
    Done,
    Failed,
    Skipped,
}

/// One line of the transcript the chat panel shows.
#[derive(Clone, Debug, PartialEq)]
pub enum Entry {
    User(String),
    Ai(String),
    Step { label: String, command: String, params: Value, status: StepStatus, detail: String },
    Error(String),
    Note(String),
}

/// What the host must do next.
#[derive(Clone, Debug, PartialEq)]
pub enum Next {
    /// Post this request, then call [`Agent::on_http`] with the status and body.
    Send(HttpRequest),
    /// Run this action (asking the engineer first if it changes the drawing and they want to
    /// be asked), then call [`Agent::on_tool`] or [`Agent::decline`].
    Run(Action),
    /// Nothing to do until the engineer asks again.
    Idle,
}

pub struct Agent {
    pub provider: Provider,
    msgs: Vec<Msg>,
    pub log: Vec<Entry>,
    /// Calls of the latest answer still to run, in order.
    queue: VecDeque<(ToolCall, Result<Action, String>)>,
    results: Vec<ToolResult>,
    rounds: u32,
    waiting_http: bool,
    /// Bumped by [`Agent::stop`] and [`Agent::clear`]: answers to older requests are ignored.
    pub generation: u64,
    /// Drawing changes made in the current question (for "undo what the AI did").
    pub changes: u32,
}

fn cut(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut t: String = s.chars().take(max).collect();
    t.push_str("\n… (đã cắt bớt)");
    t
}

impl Agent {
    pub fn new(provider: Provider) -> Agent {
        Agent {
            provider,
            msgs: Vec::new(),
            log: Vec::new(),
            queue: VecDeque::new(),
            results: Vec::new(),
            rounds: 0,
            waiting_http: false,
            generation: 0,
            changes: 0,
        }
    }

    /// Waiting for the model or for a command to run.
    pub fn busy(&self) -> bool {
        self.waiting_http || !self.queue.is_empty()
    }

    pub fn messages(&self) -> &[Msg] {
        &self.msgs
    }

    /// Start a new conversation (the drawing is left as it is).
    pub fn clear(&mut self) {
        self.msgs.clear();
        self.log.clear();
        self.queue.clear();
        self.results.clear();
        self.rounds = 0;
        self.waiting_http = false;
        self.changes = 0;
        self.generation += 1;
    }

    fn request(&mut self, key: &str) -> Next {
        let compact = self.provider.compact;
        self.trim_history();
        self.waiting_http = true;
        Next::Send(wire::chat_request(&self.provider, key, &tools::system_prompt(compact), &tools::tool_defs(compact), &self.msgs))
    }

    /// Keep the conversation within reach of small context windows: drop the oldest turns,
    /// cutting only before a question so tool calls and their results stay together.
    /// Only for the OpenAI format: Claude has a long context, and its history (with thinking
    /// blocks) must be passed back unedited.
    fn trim_history(&mut self) {
        if self.provider.wire == crate::provider::Wire::Anthropic || self.msgs.len() <= MAX_MESSAGES {
            return;
        }
        let excess = self.msgs.len() - MAX_MESSAGES;
        let cut_at = self.msgs.iter().enumerate().skip(excess.max(1)).find(|(_, m)| matches!(m, Msg::User(_))).map(|(i, _)| i);
        if let Some(i) = cut_at {
            self.msgs.drain(..i);
        }
    }

    /// The engineer asks something.
    pub fn send(&mut self, text: &str, key: &str) -> Next {
        let text = cut(text.trim(), MAX_QUESTION_CHARS);
        if text.is_empty() || self.busy() {
            return Next::Idle;
        }
        self.rounds = 0;
        self.changes = 0;
        self.log.push(Entry::User(text.clone()));
        self.msgs.push(Msg::User(text));
        self.request(key)
    }

    /// The answer to the last [`Next::Send`]: `Ok((status, body))`, or `Err` when nothing
    /// came back (no network, refused connection, timeout).
    pub fn on_http(&mut self, outcome: Result<(u16, String), String>, key: &str) -> Next {
        if !self.waiting_http {
            return Next::Idle;
        }
        self.waiting_http = false;
        let names = tools::names(self.provider.compact);
        let reply = match outcome {
            Err(e) => Err(self.network_error(&e)),
            Ok((status, body)) => wire::parse_chat(self.provider.wire, status, &body, &names),
        };
        let reply = match reply {
            Ok(r) => r,
            Err(e) => {
                self.log.push(Entry::Error(e));
                self.close_open_turn();
                return Next::Idle;
            }
        };
        let silent = reply.text.is_empty();
        if !silent {
            self.log.push(Entry::Ai(reply.text.clone()));
        }
        if reply.refused {
            self.log.push(Entry::Note("Dịch vụ AI từ chối trả lời câu này. Thử diễn đạt lại hoặc chọn mô hình khác.".into()));
        }
        if reply.truncated {
            self.log.push(Entry::Note("Câu trả lời bị cắt vì quá dài.".into()));
        }
        let calls = if reply.refused { Vec::new() } else { reply.calls.clone() };
        self.msgs.push(Msg::Assistant { text: reply.text, calls: calls.clone(), raw: reply.raw });
        if calls.is_empty() {
            if silent && !reply.refused {
                self.log.push(Entry::Note("AI không trả lời gì.".into()));
            }
            return Next::Idle;
        }
        self.rounds += 1;
        self.results.clear();
        for c in calls {
            let planned = tools::plan(&c.name, &c.args, self.provider.compact);
            self.queue.push_back((c, planned));
        }
        self.advance(key)
    }

    fn network_error(&self, e: &str) -> String {
        let p = &self.provider;
        if p.is_on_this_computer() {
            format!(
                "Không kết nối được tới {}. Hãy mở Ollama hoặc LM Studio (bật Local Server) trên máy này rồi hỏi lại. ({})",
                p.base(),
                e.chars().take(200).collect::<String>()
            )
        } else {
            format!(
                "Không kết nối được tới {}: {}. Kiểm tra mạng Internet hoặc proxy của công ty.",
                p.host(),
                e.chars().take(200).collect::<String>()
            )
        }
    }

    /// Run calls that need nothing from the host (refused ones), then hand the next one over.
    fn advance(&mut self, key: &str) -> Next {
        while let Some((call, planned)) = self.queue.front().cloned() {
            match planned {
                Ok(action) => {
                    let (command, params) = match &action {
                        Action::Run { command, params, .. } => (command.clone(), params.clone()),
                        Action::ListCommands { filter } => ("list_commands".to_string(), json!({"filter": filter})),
                    };
                    self.log.push(Entry::Step { label: action.label(), command, params, status: StepStatus::Waiting, detail: String::new() });
                    return Next::Run(action);
                }
                Err(e) => {
                    self.queue.pop_front();
                    // Show the command the AI wanted, not the generic tool that carried it.
                    let wanted = match call.args.get("command").and_then(Value::as_str) {
                        Some(c) if call.name == "run_command" => c.trim().to_ascii_lowercase(),
                        _ => call.name.clone(),
                    };
                    self.log.push(Entry::Step {
                        label: format!("Không chạy \"{wanted}\""),
                        command: wanted,
                        params: call.args.clone(),
                        status: StepStatus::Skipped,
                        detail: e.clone(),
                    });
                    self.results.push(ToolResult { id: call.id, name: call.name, content: format!("Lỗi: {e}"), error: true });
                }
            }
        }
        self.after_calls(key)
    }

    fn after_calls(&mut self, key: &str) -> Next {
        let results = std::mem::take(&mut self.results);
        if results.is_empty() {
            return Next::Idle;
        }
        self.msgs.push(Msg::Results(results));
        if self.rounds >= MAX_ROUNDS {
            self.log.push(Entry::Note(format!("Đã dừng sau {MAX_ROUNDS} lượt để bạn kiểm tra bản vẽ. Gõ \"tiếp\" nếu muốn AI làm tiếp.")));
            return Next::Idle;
        }
        self.request(key)
    }

    fn finish_step(&mut self, status: StepStatus, detail: String) {
        if let Some(Entry::Step { status: s, detail: d, .. }) =
            self.log.iter_mut().rev().find(|e| matches!(e, Entry::Step { status: StepStatus::Waiting, .. }))
        {
            *s = status;
            *d = detail;
        }
    }

    /// The outcome of the last [`Next::Run`].
    pub fn on_tool(&mut self, outcome: Result<Value, String>, key: &str) -> Next {
        let Some((call, planned)) = self.queue.pop_front() else { return Next::Idle };
        let changes = planned.as_ref().is_ok_and(Action::changes_drawing);
        match outcome {
            Ok(v) => {
                let msg = v.get("message").and_then(Value::as_str).unwrap_or("").to_string();
                if changes {
                    if call.name == "undo" {
                        let n = v.get("count").and_then(Value::as_u64).or_else(|| call.args.get("count").and_then(Value::as_u64)).unwrap_or(1);
                        self.changes = self.changes.saturating_sub(u32::try_from(n).unwrap_or(u32::MAX));
                    } else {
                        self.changes = self.changes.saturating_add(1);
                    }
                }
                self.finish_step(StepStatus::Done, msg);
                let text = serde_json::to_string(&v).unwrap_or_default();
                self.results.push(ToolResult { id: call.id, name: call.name, content: cut(&text, MAX_RESULT_CHARS), error: false });
            }
            Err(e) => {
                self.finish_step(StepStatus::Failed, e.clone());
                self.results.push(ToolResult { id: call.id, name: call.name, content: format!("Lỗi: {}", cut(&e, 2000)), error: true });
            }
        }
        self.advance(key)
    }

    /// The engineer said no to the last [`Next::Run`].
    pub fn decline(&mut self, key: &str) -> Next {
        let Some((call, _)) = self.queue.pop_front() else { return Next::Idle };
        self.finish_step(StepStatus::Skipped, "Đã bỏ qua bước này.".into());
        self.results.push(ToolResult {
            id: call.id,
            name: call.name,
            content: "Người dùng không đồng ý chạy bước này. Hỏi lại họ muốn thay đổi gì, đừng chạy lại y nguyên.".into(),
            error: true,
        });
        self.advance(key)
    }

    /// Stop the current question: pending commands are not run, a late answer is ignored.
    pub fn stop(&mut self) {
        if !self.busy() {
            return;
        }
        self.generation += 1;
        while let Some((call, _)) = self.queue.pop_front() {
            self.results.push(ToolResult { id: call.id, name: call.name, content: "Người dùng đã dừng.".into(), error: true });
        }
        self.finish_step(StepStatus::Skipped, "Đã dừng.".into());
        if !self.results.is_empty() {
            let r = std::mem::take(&mut self.results);
            self.msgs.push(Msg::Results(r));
        }
        if self.waiting_http {
            self.waiting_http = false;
            self.close_open_turn();
        }
        self.log.push(Entry::Note("Đã dừng.".into()));
    }

    /// After a failed or abandoned request the history ends with the engineer's side; add an
    /// empty answer so the next question starts a proper turn in both formats.
    fn close_open_turn(&mut self) {
        if matches!(self.msgs.last(), Some(Msg::User(_) | Msg::Results(_))) {
            self.msgs.push(Msg::Assistant { text: "(không có trả lời)".into(), calls: Vec::new(), raw: None });
        }
    }
}
