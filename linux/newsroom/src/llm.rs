//! What the research side needs from a language model (the subset of Models.cs that
//! `Investigator`, `Facts.Read` and `Discovery` call), as a trait. The models module's
//! [`crate::models::Models`] implements it; tests use [`Scripted`].
//!
//! Every call follows `shared/spec/research.md` 5.17: system and user messages, temperature
//! 0.15, `max_tokens`, `chat_template_kwargs.enable_thinking = false`, and when a schema is given
//! `response_format = {"type":"json_schema","json_schema":{"name":"newsroom","schema":<schema>}}`;
//! the reply is `choices[0].message.content`.

use crate::dotnet_json::Json;
use crate::{Cancel, Error, Result};
use std::path::Path;

/// A local chat model (C# `Models`).
pub trait Chat {
    /// Makes sure the runtime is serving `model` (a GGUF path) for chat, starting or
    /// restarting it as needed (`Models.Ready(model, progress, ct)`).
    fn ready(&mut self, model: &str, progress: &dyn Fn(&str), cancel: &Cancel) -> Result<()>;

    /// The context size in tokens the model runs with (`Models.Context`, setting `context`,
    /// default 8192). Prompt budgets are worked out from it.
    fn context(&self) -> i32;

    /// One chat completion (`Models.Chat(system, prompt, ct, schema, maxTokens)`).
    fn chat(&self, system: &str, prompt: &str, cancel: &Cancel, schema: Option<&Json>, max_tokens: i32) -> Result<String>;
}

/// The default `max_tokens` of `Models.Chat` (used by the discovery grade).
pub const DEFAULT_MAX_TOKENS: i32 = 1400;

impl Chat for crate::models::Models {
    fn ready(&mut self, model: &str, progress: &dyn Fn(&str), cancel: &Cancel) -> Result<()> {
        crate::models::Models::ready(self, model, progress, cancel, false)
    }

    fn context(&self) -> i32 {
        self.context
    }

    fn chat(&self, system: &str, prompt: &str, cancel: &Cancel, schema: Option<&Json>, max_tokens: i32) -> Result<String> {
        crate::models::Models::chat(self, system, prompt, cancel, schema, max_tokens)
    }
}

/// The local model runtime whose runtime and model library live under `runtime_root`
/// (`new Models(root)`), with the context size from the desk's `context` setting.
pub fn local(runtime_root: &Path) -> Box<dyn Chat> {
    Box::new(crate::models::Models::new(runtime_root))
}

/// A schema file from `shared/prompts` as the JSON value sent to the model (properties in
/// file order, so the request bytes match Windows').
pub fn schema(file: &str) -> Result<Json> {
    let v: serde_json::Value = serde_json::from_str(&crate::shared::prompt(file)?).map_err(|e| Error::Other(e.to_string()))?;
    Ok(crate::dotnet_json::from_value(&v))
}

/// A model that answers from a script, for tests: each call returns the next reply in order.
/// Calls after the last reply fail. The prompts it was given are kept for inspection.
pub struct Scripted {
    replies: std::sync::Mutex<std::collections::VecDeque<String>>,
    /// Every (system, user, schema) the model was asked, in order.
    pub asked: std::sync::Mutex<Vec<(String, String, Option<String>)>>,
    /// The context size reported (8192 unless changed).
    pub context: i32,
}

impl Scripted {
    pub fn new(replies: &[&str]) -> Scripted {
        Scripted {
            replies: std::sync::Mutex::new(replies.iter().map(|s| s.to_string()).collect()),
            asked: std::sync::Mutex::new(Vec::new()),
            context: 8192,
        }
    }

    /// How many replies are left.
    pub fn left(&self) -> usize {
        self.replies.lock().unwrap_or_else(|e| e.into_inner()).len()
    }
}

impl Chat for Scripted {
    fn ready(&mut self, _model: &str, _progress: &dyn Fn(&str), cancel: &Cancel) -> Result<()> {
        cancel.check()
    }

    fn context(&self) -> i32 {
        self.context
    }

    fn chat(&self, system: &str, prompt: &str, cancel: &Cancel, schema: Option<&Json>, _max_tokens: i32) -> Result<String> {
        cancel.check()?;
        self.asked.lock().unwrap_or_else(|e| e.into_inner()).push((system.to_string(), prompt.to_string(), schema.map(|s| s.to_compact())));
        self.replies
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .pop_front()
            .ok_or_else(|| Error::Http("Inference failed: the scripted model has no more replies.".into()))
    }
}
