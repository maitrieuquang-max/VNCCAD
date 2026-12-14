//! VNCCad AI chat, provider-neutral.
//!
//! The chat panel lets an engineer ask an AI to draw. This crate holds everything about that
//! conversation that does not touch the network or the screen:
//! - [`provider`]: the AI services offered (Claude, Google Gemini, Groq, OpenRouter, Ollama,
//!   LM Studio, any OpenAI-compatible server) and their settings;
//! - [`wire`]: building HTTP requests and reading replies in the two formats in use (Anthropic
//!   Messages, OpenAI Chat Completions);
//! - [`tools`]: the drawing tools an AI may call and the commands they run, with the rules on
//!   what an AI may not do (files, the user interface);
//! - [`agent`]: the conversation as a state machine — the host sends what it is told to send,
//!   runs the commands it is told to run, and reports back.
//!
//! The host (the desktop app) does the HTTP and runs the commands on its own session, so the
//! same AI tools reach the same commands as the menus, the command line and MCP.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]
#![forbid(unsafe_code)]

pub mod agent;
pub mod provider;
pub mod tools;
pub mod wire;

pub use agent::{Agent, Entry, Next, StepStatus};
pub use provider::{PRESETS, Preset, Provider, Wire, preset};
pub use tools::{Action, ToolDef};
pub use wire::{HttpRequest, Method};

#[cfg(test)]
mod tests;
