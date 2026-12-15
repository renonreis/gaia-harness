//! The agent runtime: whatever runs the model and its tools for one call.
//!
//! Gaia orchestrates around this trait, so a second runtime can be compared
//! with the first on the same tasks.

pub mod claude_cli;

use std::collections::HashMap;
use std::path::Path;

use anyhow::Result;
use serde::Serialize;
use serde_json::Value;

/// One call to the runtime: a prompt, where to work and how far it may go.
#[derive(Debug, Clone)]
pub struct Call<'a> {
    pub dir: &'a Path,
    pub prompt: &'a str,
    /// Added to the runtime's system prompt. Only read when a session starts.
    pub system: Option<&'a str>,
    /// The session to continue, with its context intact.
    pub resume: Option<&'a str>,
    pub model: &'a str,
    pub max_turns: u32,
    pub max_cost_usd: f64,
    /// Tool rules the agent may use without anyone approving them.
    pub allowed_tools: &'a [String],
}

/// Why a call ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stop {
    Completed,
    MaxTurns,
    Budget,
    /// The runtime failed; the text says how.
    Error(String),
}

impl Stop {
    pub fn name(&self) -> &'static str {
        match self {
            Stop::Completed => "completed",
            Stop::MaxTurns => "max_turns",
            Stop::Budget => "budget",
            Stop::Error(_) => "error",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Tokens {
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
}

impl Tokens {
    pub fn add(&mut self, other: Tokens) {
        self.input += other.input;
        self.output += other.output;
        self.cache_read += other.cache_read;
        self.cache_write += other.cache_write;
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ToolCall {
    /// The model turn that made the call, counted from 1.
    pub turn: u32,
    pub name: String,
    /// One line saying what the call was about: a command, a path.
    pub detail: String,
    pub failed: bool,
}

/// What one call did and cost. `cost_usd` is for this call alone.
#[derive(Debug, Clone, PartialEq)]
pub struct Outcome {
    pub session_id: String,
    pub stop: Stop,
    pub turns: u32,
    pub cost_usd: f64,
    pub tokens: Tokens,
    pub tools: Vec<ToolCall>,
    /// Tool calls the runtime refused, one line each.
    pub denials: Vec<String>,
    /// The agent's final message.
    pub message: String,
    pub model: String,
    pub runtime_version: String,
}

pub trait AgentRuntime {
    fn run(&self, call: &Call) -> Result<Outcome>;
}

const DETAIL_MAX_CHARS: usize = 120;

/// Reads the runtime's stream of JSON events, one per line, into an
/// [`Outcome`]. Lines that are not JSON are skipped. A stream with no result
/// event ends in [`Stop::Error`].
pub fn parse_stream<I: IntoIterator<Item = String>>(lines: I) -> Outcome {
    let mut outcome = Outcome {
        session_id: String::new(),
        stop: Stop::Error("the runtime ended without a result".to_string()),
        turns: 0,
        cost_usd: 0.0,
        tokens: Tokens::default(),
        tools: Vec::new(),
        denials: Vec::new(),
        message: String::new(),
        model: String::new(),
        runtime_version: String::new(),
    };
    let mut by_id: HashMap<String, usize> = HashMap::new();
    let mut turn = 0;

    for line in lines {
        let Ok(event) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        match event["type"].as_str() {
            Some("system") if event["subtype"] == "init" => {
                outcome.session_id = text(&event["session_id"]);
                outcome.model = text(&event["model"]);
                outcome.runtime_version = text(&event["claude_code_version"]);
            }
            // A subagent's messages carry the id of the call that started
            // it; they are not turns of this session.
            Some("assistant") if event["parent_tool_use_id"].is_null() => {
                turn += 1;
                for block in blocks(&event) {
                    if block["type"] == "tool_use" {
                        by_id.insert(text(&block["id"]), outcome.tools.len());
                        outcome.tools.push(ToolCall {
                            turn,
                            name: text(&block["name"]),
                            detail: detail(&block["input"]),
                            failed: false,
                        });
                    }
                }
            }
            Some("user") => {
                for block in blocks(&event) {
                    if block["type"] == "tool_result"
                        && block["is_error"] == true
                        && let Some(at) = by_id.get(&text(&block["tool_use_id"]))
                    {
                        outcome.tools[*at].failed = true;
                    }
                }
            }
            Some("result") => read_result(&event, turn, &mut outcome),
            _ => {}
        }
    }
    outcome
}

fn read_result(event: &Value, counted_turns: u32, outcome: &mut Outcome) {
    let subtype = event["subtype"].as_str().unwrap_or_default();
    outcome.message = text(&event["result"]);
    outcome.stop = match subtype {
        "success" if event["is_error"] != true => Stop::Completed,
        "error_max_turns" => Stop::MaxTurns,
        "error_max_budget_usd" => Stop::Budget,
        _ => {
            let errors: Vec<String> = event["errors"]
                .as_array()
                .into_iter()
                .flatten()
                .map(text)
                .collect();
            let said = if errors.is_empty() {
                outcome.message.clone()
            } else {
                errors.join("; ")
            };
            Stop::Error(format!("{subtype}: {said}"))
        }
    };
    if let Some(session) = event["session_id"].as_str() {
        outcome.session_id = session.to_string();
    }
    outcome.turns = event["num_turns"]
        .as_u64()
        .map_or(counted_turns, |turns| turns as u32);
    outcome.cost_usd = event["total_cost_usd"].as_f64().unwrap_or_default();
    let usage = &event["usage"];
    let count = |key: &str| usage[key].as_u64().unwrap_or_default();
    outcome.tokens = Tokens {
        input: count("input_tokens"),
        output: count("output_tokens"),
        cache_read: count("cache_read_input_tokens"),
        cache_write: count("cache_creation_input_tokens"),
    };
    outcome.denials = event["permission_denials"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|denial| {
            let what = detail(&denial["tool_input"]);
            format!("{} {what}", text(&denial["tool_name"]))
                .trim()
                .to_string()
        })
        .collect();
}

fn blocks(event: &Value) -> impl Iterator<Item = &Value> {
    event["message"]["content"].as_array().into_iter().flatten()
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_string()
}

/// The one field of a tool's input that says what the call was about.
fn detail(input: &Value) -> String {
    let said = [
        "command",
        "file_path",
        "pattern",
        "path",
        "url",
        "description",
    ]
    .iter()
    .find_map(|key| input[*key].as_str())
    .unwrap_or_default();
    let first_line = said.lines().next().unwrap_or_default();
    if first_line.chars().count() > DETAIL_MAX_CHARS {
        let cut: String = first_line.chars().take(DETAIL_MAX_CHARS).collect();
        format!("{cut}...")
    } else {
        first_line.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &str) -> Vec<String> {
        text.lines().map(str::to_string).collect()
    }

    const RUN: &str = r#"{"type":"system","subtype":"hook_started"}
{"type":"system","subtype":"init","session_id":"s-1","model":"claude-sonnet-5-5","claude_code_version":"2.1.346"}
{"type":"assistant","parent_tool_use_id":null,"message":{"content":[{"type":"text","text":"Looking."},{"type":"tool_use","id":"t1","name":"Read","input":{"file_path":"/repo/src/wrap.rs"}}]}}
{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"t1","content":"..."}]}}
not json at all
{"type":"assistant","parent_tool_use_id":"t9","message":{"content":[{"type":"tool_use","id":"sub","name":"Grep","input":{"pattern":"x"}}]}}
{"type":"assistant","parent_tool_use_id":null,"message":{"content":[{"type":"tool_use","id":"t2","name":"Bash","input":{"command":"cargo test\necho done","description":"Run tests"}}]}}
{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"t2","is_error":true,"content":"exit 101"}]}}
{"type":"assistant","parent_tool_use_id":null,"message":{"content":[{"type":"text","text":"Done."}]}}
{"type":"result","subtype":"success","is_error":false,"num_turns":3,"total_cost_usd":0.1422,"session_id":"s-1","result":"Done.","usage":{"input_tokens":10,"output_tokens":1928,"cache_read_input_tokens":138398,"cache_creation_input_tokens":27268},"permission_denials":[{"tool_name":"Bash","tool_input":{"command":"curl example.com"}}]}"#;

    #[test]
    fn a_finished_run_is_read_from_its_events() {
        let outcome = parse_stream(lines(RUN));

        assert_eq!(outcome.stop, Stop::Completed);
        assert_eq!(outcome.session_id, "s-1");
        assert_eq!(outcome.model, "claude-sonnet-5-5");
        assert_eq!(outcome.runtime_version, "2.1.346");
        assert_eq!(outcome.turns, 3);
        assert_eq!(outcome.cost_usd, 0.1422);
        assert_eq!(outcome.message, "Done.");
        let expected = Tokens {
            input: 10,
            output: 1928,
            cache_read: 138398,
            cache_write: 27268,
        };
        assert_eq!(outcome.tokens, expected);
        assert_eq!(outcome.denials, ["Bash curl example.com"]);
    }

    #[test]
    fn tool_calls_carry_their_turn_a_one_line_detail_and_whether_they_failed() {
        let outcome = parse_stream(lines(RUN));
        let tools: Vec<(u32, &str, &str, bool)> = outcome
            .tools
            .iter()
            .map(|t| (t.turn, t.name.as_str(), t.detail.as_str(), t.failed))
            .collect();
        // The subagent's Grep is not a call of this session.
        assert_eq!(
            tools,
            [
                (1, "Read", "/repo/src/wrap.rs", false),
                (2, "Bash", "cargo test", true),
            ]
        );
    }

    #[test]
    fn the_limits_are_told_apart() {
        let turns = r#"{"type":"result","subtype":"error_max_turns","is_error":true,"num_turns":2,"total_cost_usd":0.005,"session_id":"s-2","errors":["Reached maximum number of turns (1)"]}"#;
        assert_eq!(parse_stream(lines(turns)).stop, Stop::MaxTurns);

        let budget = r#"{"type":"result","subtype":"error_max_budget_usd","is_error":true,"total_cost_usd":0.005,"session_id":"s-3"}"#;
        let outcome = parse_stream(lines(budget));
        assert_eq!(outcome.stop, Stop::Budget);
        assert_eq!(outcome.session_id, "s-3");
        assert_eq!(outcome.cost_usd, 0.005);
    }

    #[test]
    fn another_error_keeps_what_the_runtime_said() {
        let failed = r#"{"type":"result","subtype":"error_during_execution","is_error":true,"errors":["usage limit reached"]}"#;
        let stop = parse_stream(lines(failed)).stop;
        assert_eq!(
            stop,
            Stop::Error("error_during_execution: usage limit reached".to_string())
        );
    }

    #[test]
    fn a_stream_without_a_result_is_an_error() {
        let cut = r#"{"type":"system","subtype":"init","session_id":"s-4","model":"m"}"#;
        let outcome = parse_stream(lines(cut));
        assert!(matches!(outcome.stop, Stop::Error(_)));
        assert_eq!(outcome.session_id, "s-4");
    }

    #[test]
    fn a_long_detail_is_cut() {
        let input = serde_json::json!({ "command": "x".repeat(300) });
        assert_eq!(detail(&input).chars().count(), DETAIL_MAX_CHARS + 3);
    }
}
