//! The agent runtime: whatever runs the model and its tools for one call.
//!
//! Gaia orchestrates around this trait, so a second runtime can be compared
//! with the first on the same tasks.

pub mod claude_cli;

use std::collections::HashMap;
use std::path::Path;
use std::sync::LazyLock;
use std::time::Duration;

use anyhow::Result;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::runlog::unix_ms;
use crate::sandbox::Access;

/// One call to the runtime: a prompt, where to work and how far it may go.
#[derive(Debug, Clone)]
pub struct Call<'a> {
    pub dir: &'a Path,
    /// The folder with the workflow skills.
    pub skills: &'a Path,
    /// The skill the prompt is for; `None` only says the prompt.
    pub skill: Option<&'a str>,
    pub prompt: &'a str,
    /// Added to the runtime's system prompt. Only read when a session starts.
    pub system: Option<&'a str>,
    /// The session to continue, with its context intact.
    pub resume: Option<&'a str>,
    pub model: &'a str,
    pub max_turns: u32,
    pub max_cost_usd: f64,
    /// The longest the call may take.
    pub timeout: Duration,
    /// The longest it may go without printing anything.
    pub idle: Duration,
    /// What the agent may touch.
    pub access: &'a Access,
    /// Whether its shell commands run in a sandbox.
    pub sandbox: bool,
    /// Tool rules the agent may use without anyone approving them.
    pub allowed_tools: &'a [String],
}

/// Why a call ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stop {
    Completed,
    MaxTurns,
    Budget,
    /// The account's usage limit was reached. Nothing is wrong with the task:
    /// the same call works once the limit opens again.
    Limited {
        why: String,
        /// When that is, if the runtime said.
        resets_ms: Option<u64>,
    },
    /// Gaia stopped it: it took too long or went silent. The text says which.
    TimedOut(String),
    /// The session to resume is not there: it expired, or was made where the
    /// runtime does not look now. Nothing ran.
    Lost,
    /// The runtime failed; the text says how.
    Error(String),
}

impl Stop {
    pub fn name(&self) -> &'static str {
        match self {
            Stop::Completed => "completed",
            Stop::MaxTurns => "max_turns",
            Stop::Budget => "budget",
            Stop::Limited { .. } => "limited",
            Stop::TimedOut(_) => "timed_out",
            Stop::Lost => "lost",
            Stop::Error(_) => "error",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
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
    /// What it answered when it failed, cut short.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub error: String,
    pub started_ms: u64,
    pub ended_ms: u64,
}

/// One message of the model: what it read and when.
///
/// There is no output count here on purpose. The runtime reports the one it
/// had when the message started, far below the real one; only the total of
/// the whole call is right.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ModelTurn {
    /// Counted from 1.
    pub turn: u32,
    pub started_ms: u64,
    pub ended_ms: u64,
    pub input: u64,
    pub cache_read: u64,
    pub cache_write: u64,
}

/// What one call did and cost. `cost_usd` is for this call alone.
#[derive(Debug, Clone, PartialEq)]
pub struct Outcome {
    pub session_id: String,
    pub stop: Stop,
    pub turns: u32,
    pub cost_usd: f64,
    /// Whether the runtime reported a cost. One that was killed may not have.
    pub cost_known: bool,
    pub tokens: Tokens,
    pub started_ms: u64,
    pub ended_ms: u64,
    pub model_turns: Vec<ModelTurn>,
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

/// What the runtime prints when the account ran out, for when it reports no
/// state of the limit.
static LIMIT_TEXT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)usage limit|hit your .{0,40}limit|out of (?:extra )?usage")
        .expect("the limit pattern is valid")
});

const DETAIL_MAX_CHARS: usize = 120;
const ERROR_MAX_CHARS: usize = 300;

/// Reads the runtime's stream of JSON events, one per line, into an
/// [`Outcome`]. Lines that are not JSON are skipped. A stream with no result
/// event ends in [`Stop::Error`].
///
/// Times are when each line arrives, so `lines` must be read as the runtime
/// prints them.
pub fn parse_stream<I: IntoIterator<Item = String>>(lines: I) -> Outcome {
    let mut outcome = Outcome {
        session_id: String::new(),
        stop: Stop::Error("the runtime ended without a result".to_string()),
        turns: 0,
        cost_usd: 0.0,
        cost_known: false,
        tokens: Tokens::default(),
        started_ms: unix_ms(),
        ended_ms: 0,
        model_turns: Vec::new(),
        tools: Vec::new(),
        denials: Vec::new(),
        message: String::new(),
        model: String::new(),
        runtime_version: String::new(),
    };
    let mut by_id: HashMap<String, usize> = HashMap::new();
    let mut message_id = String::new();
    let mut limit = Value::Null;
    // When the model last got something to answer.
    let mut asked_ms = outcome.started_ms;

    for line in lines {
        let now = unix_ms();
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
                // A message arrives as one event per content block, all with
                // its id.
                let id = text(&event["message"]["id"]);
                let turns = &mut outcome.model_turns;
                match turns.last_mut() {
                    Some(last) if !id.is_empty() && id == message_id => last.ended_ms = now,
                    _ => {
                        let usage = &event["message"]["usage"];
                        turns.push(ModelTurn {
                            turn: turns.len() as u32 + 1,
                            started_ms: asked_ms,
                            ended_ms: now,
                            input: count(usage, "input_tokens"),
                            cache_read: count(usage, "cache_read_input_tokens"),
                            cache_write: count(usage, "cache_creation_input_tokens"),
                        });
                    }
                }
                let turn = turns.len() as u32;
                message_id = id;
                for block in blocks(&event) {
                    if block["type"] == "tool_use" {
                        by_id.insert(text(&block["id"]), outcome.tools.len());
                        outcome.tools.push(ToolCall {
                            turn,
                            name: text(&block["name"]),
                            detail: detail(&block["input"]),
                            failed: false,
                            error: String::new(),
                            started_ms: now,
                            ended_ms: now,
                        });
                    }
                }
            }
            Some("user") => {
                if event["parent_tool_use_id"].is_null() {
                    asked_ms = now;
                }
                for block in blocks(&event) {
                    if block["type"] == "tool_result"
                        && let Some(at) = by_id.get(&text(&block["tool_use_id"]))
                    {
                        let tool = &mut outcome.tools[*at];
                        tool.failed = block["is_error"] == true;
                        tool.ended_ms = now;
                        if tool.failed {
                            tool.error = one_line(&answer(&block["content"]), ERROR_MAX_CHARS);
                        }
                    }
                }
            }
            Some("rate_limit_event") => limit = event["rate_limit_info"].clone(),
            Some("result") => {
                read_result(&event, &mut outcome);
                if let Stop::Error(why) = &outcome.stop
                    && let Some(stop) = limited(why, &event, &limit)
                {
                    outcome.stop = stop;
                }
            }
            _ => {}
        }
    }
    outcome.ended_ms = unix_ms();
    outcome
}

/// Whether a call that failed with `why` met the usage limit. `limit` is the
/// last state of it the runtime reported.
fn limited(why: &str, result: &Value, limit: &Value) -> Option<Stop> {
    let rejected = limit["status"] == "rejected";
    if !rejected && result["api_error_status"] != 429 && !LIMIT_TEXT.is_match(why) {
        return None;
    }
    // The time of a window that is still open is not the one to wait for.
    let resets = limit["resetsAt"].as_u64().filter(|_| rejected);
    Some(Stop::Limited {
        why: why.to_string(),
        resets_ms: resets.map(|secs| secs * 1000),
    })
}

fn read_result(event: &Value, outcome: &mut Outcome) {
    let subtype = event["subtype"].as_str().unwrap_or_default();
    outcome.message = text(&event["result"]);
    outcome.stop = match subtype {
        "success" if event["is_error"] != true => Stop::Completed,
        "error_max_turns" => Stop::MaxTurns,
        "error_max_budget_usd" => Stop::Budget,
        _ if event["startup_failure_reason"] == "resume_target_not_found" => Stop::Lost,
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
        .map_or(outcome.model_turns.len() as u32, |turns| turns as u32);
    outcome.cost_usd = event["total_cost_usd"].as_f64().unwrap_or_default();
    outcome.cost_known = event["total_cost_usd"].is_number();
    let usage = &event["usage"];
    outcome.tokens = Tokens {
        input: count(usage, "input_tokens"),
        output: count(usage, "output_tokens"),
        cache_read: count(usage, "cache_read_input_tokens"),
        cache_write: count(usage, "cache_creation_input_tokens"),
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

/// The text of a tool's answer, which comes plain or in parts.
fn answer(content: &Value) -> String {
    match content {
        Value::Array(parts) => {
            let texts: Vec<String> = parts.iter().map(|part| text(&part["text"])).collect();
            texts.join(" ")
        }
        _ => text(content),
    }
}

fn one_line(text: &str, max_chars: usize) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    words.join(" ").chars().take(max_chars).collect()
}

fn blocks(event: &Value) -> impl Iterator<Item = &Value> {
    event["message"]["content"].as_array().into_iter().flatten()
}

fn count(usage: &Value, key: &str) -> u64 {
    usage[key].as_u64().unwrap_or_default()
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
    fn a_message_split_over_several_events_is_one_turn() {
        let split = r#"{"type":"assistant","parent_tool_use_id":null,"message":{"id":"m1","usage":{"input_tokens":2,"cache_read_input_tokens":100,"cache_creation_input_tokens":7,"output_tokens":6},"content":[{"type":"thinking"}]}}
{"type":"assistant","parent_tool_use_id":null,"message":{"id":"m1","usage":{"input_tokens":2,"cache_read_input_tokens":100,"cache_creation_input_tokens":7,"output_tokens":6},"content":[{"type":"tool_use","id":"t1","name":"Read","input":{}}]}}
{"type":"user","parent_tool_use_id":null,"message":{"content":[{"type":"tool_result","tool_use_id":"t1"}]}}
{"type":"assistant","parent_tool_use_id":null,"message":{"id":"m2","usage":{"input_tokens":2,"cache_read_input_tokens":107},"content":[{"type":"tool_use","id":"t2","name":"Edit","input":{}}]}}"#;
        let outcome = parse_stream(lines(split));

        let read: Vec<(u32, u64, u64)> = outcome
            .model_turns
            .iter()
            .map(|turn| (turn.turn, turn.cache_read, turn.cache_write))
            .collect();
        assert_eq!(read, [(1, 100, 7), (2, 107, 0)]);
        let tools: Vec<(u32, &str)> = outcome
            .tools
            .iter()
            .map(|tool| (tool.turn, tool.name.as_str()))
            .collect();
        assert_eq!(tools, [(1, "Read"), (2, "Edit")]);
    }

    #[test]
    fn times_follow_the_arrival_of_the_events() {
        // A tool that takes a while: its result arrives later than its call.
        let slow = lines(RUN).into_iter().inspect(|line| {
            if line.contains("tool_result") {
                std::thread::sleep(std::time::Duration::from_millis(15));
            }
        });
        let outcome = parse_stream(slow);

        let (first, read) = (&outcome.model_turns[0], &outcome.tools[0]);
        assert!(outcome.started_ms > 0 && outcome.started_ms <= first.started_ms);
        assert!(read.started_ms >= first.started_ms);
        assert!(read.ended_ms >= read.started_ms + 10);
        // The next turn starts when the model gets the result.
        assert_eq!(outcome.model_turns[1].started_ms, read.ended_ms);
        assert!(outcome.ended_ms >= outcome.model_turns[2].ended_ms);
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
    fn a_session_that_is_not_there_is_told_apart_from_a_failure() {
        // As Claude Code 2.1 answers `--resume` with an unknown session.
        let lost = r#"{"type":"result","subtype":"error_during_execution","is_error":true,"num_turns":0,"total_cost_usd":0,"session_id":"s-9","errors":["No conversation found with session ID: s-9"],"startup_failure_reason":"resume_target_not_found"}"#;
        assert_eq!(parse_stream(lines(lost)).stop, Stop::Lost);
    }

    #[test]
    fn another_error_keeps_what_the_runtime_said() {
        let failed = r#"{"type":"result","subtype":"error_during_execution","is_error":true,"errors":["no such model"]}"#;
        let stop = parse_stream(lines(failed)).stop;
        assert_eq!(
            stop,
            Stop::Error("error_during_execution: no such model".to_string())
        );
    }

    #[test]
    fn the_usage_limit_is_not_an_error_and_says_when_it_opens() {
        let state = |status: &str| {
            format!(
                r#"{{"type":"rate_limit_event","rate_limit_info":{{"status":"{status}","resetsAt":1797348600}}}}"#
            )
        };
        let ended = |text: &str| {
            format!(
                r#"{{"type":"result","subtype":"success","is_error":true,"result":"{text}","total_cost_usd":0.1}}"#
            )
        };
        let stop = |lines: Vec<String>| parse_stream(lines).stop;

        let hit = ended("You've hit your session limit");
        let Stop::Limited { resets_ms, .. } = stop(vec![state("rejected"), hit.clone()]) else {
            panic!("not told apart");
        };
        assert_eq!(resets_ms, Some(1_797_348_600_000));
        // Known by its text alone, there is no time to go by.
        for before in [vec![], vec![state("allowed")]] {
            let lines = before.into_iter().chain([hit.clone()]).collect();
            assert!(matches!(
                stop(lines),
                Stop::Limited {
                    resets_ms: None,
                    ..
                }
            ));
        }
        // Being near the limit explains no other failure.
        let other = vec![state("allowed_warning"), ended("no such model")];
        assert!(matches!(stop(other), Stop::Error(_)));
        let fine = r#"{"type":"result","subtype":"success","is_error":false,"result":"The usage limit is tested"}"#;
        assert_eq!(stop(vec![fine.to_string()]), Stop::Completed);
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
