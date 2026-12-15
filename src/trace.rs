//! Turns a run log into OpenTelemetry spans and sends them to a collector.
//!
//! The spans are built from the JSONL log, after the run, and not while it
//! happens: the log is already free of secrets, a collector that is down
//! costs the run nothing, and an old run can be sent again. Ids are derived
//! from the run's id, so sending twice gives the same trace.
//!
//! The encoding is OTLP over HTTP with JSON, written by hand: the official
//! SDK would bring an async runtime for one request per run.

use std::fs;
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

use crate::config::Config;

/// Overrides `telemetry.otlp_endpoint`: where the collector listens depends
/// on the machine more than on the repository.
pub const ENDPOINT_VAR: &str = "GAIA_OTLP_ENDPOINT";
const TIMEOUT: Duration = Duration::from_secs(5);

/// Where to send traces; `None` when the export is off.
pub fn endpoint(config: &Config) -> Option<String> {
    let chosen =
        std::env::var(ENDPOINT_VAR).unwrap_or_else(|_| config.telemetry.otlp_endpoint.clone());
    let chosen = chosen.trim().trim_end_matches('/');
    (!chosen.is_empty()).then(|| chosen.to_string())
}

/// Sends the run recorded in `log` to the collector at `endpoint`.
pub fn export(endpoint: &str, log: &Path) -> Result<()> {
    let text =
        fs::read_to_string(log).with_context(|| format!("could not read {}", log.display()))?;
    let events = text
        .lines()
        .map(serde_json::from_str)
        .collect::<Result<Vec<Value>, _>>()
        .with_context(|| format!("{} is not a run log", log.display()))?;
    let spans = spans(&events);
    if spans.is_empty() {
        bail!("{} holds no run", log.display());
    }
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(TIMEOUT))
        .build()
        .into();
    agent
        .post(format!("{endpoint}/v1/traces"))
        .header("content-type", "application/json")
        .send(encode(&spans).to_string())
        .with_context(|| format!("could not send the trace to {endpoint}"))?;
    Ok(())
}

#[derive(Debug, Clone, PartialEq)]
struct Span {
    trace: String,
    id: String,
    parent: Option<String>,
    name: String,
    start_ms: u64,
    end_ms: u64,
    attributes: Vec<(&'static str, Value)>,
    /// Why the step failed; `None` when it did not.
    error: Option<String>,
}

/// The tree of one run: the run, each agent call and check in it, each model
/// turn of a call, and the tools that turn used.
fn spans(events: &[Value]) -> Vec<Span> {
    let find = |name: &str| events.iter().find(|event| event["event"] == name);
    let Some(start) = find("run_start") else {
        return Vec::new();
    };
    let run = text(&start["id"]);
    let last_ms = events.iter().map(|event| millis(&event["ts_ms"])).max();
    let tree = Tree {
        trace: format!("{:016x}{:016x}", hash(&run), hash(&format!("{run}/trace"))),
        run,
    };

    let mut root = tree.span("run", None, "gaia run".to_string());
    root.start_ms = millis(&start["ts_ms"]);
    root.attributes = vec![
        ("langfuse.observation.input", start["task"].clone()),
        ("gaia.run.id", start["id"].clone()),
        ("gaia.branch", start["branch"].clone()),
        ("gaia.model", start["model"].clone()),
        ("gaia.depth", start["depth"].clone()),
        ("gaia.max_cost_usd", start["max_cost_usd"].clone()),
    ];
    match find("run_end") {
        Some(end) => {
            root.end_ms = millis(&end["ts_ms"]);
            // Not as `gen_ai.usage.*`: the agent calls below carry those, and
            // a backend that sums spans would count them twice.
            root.attributes.extend([
                ("langfuse.observation.output", end["status"].clone()),
                ("gaia.status", end["status"].clone()),
                ("gaia.attempts", end["attempts"].clone()),
                ("gaia.turns", end["turns"].clone()),
                ("gaia.cost_usd", end["cost_usd"].clone()),
            ]);
            if end["status"] != "passed" {
                root.error = Some(text(&end["reason"]));
            }
        }
        None => {
            root.end_ms = last_ms.unwrap_or(root.start_ms);
            root.error = Some("the run was interrupted".to_string());
        }
    }
    let root_id = root.id.clone();
    let mut spans = vec![root];

    for event in events.iter().filter(|event| event["event"] == "attempt") {
        tree.attempt(event, start, &root_id, &mut spans);
    }
    let guards = events.iter().filter(|event| event["event"] == "guard");
    for (at, event) in guards.enumerate() {
        spans.push(tree.guard(event, at, &root_id));
    }
    for event in events.iter().filter(|event| event["event"] == "grade") {
        spans.push(tree.grade(event, &root_id));
    }
    spans
}

struct Tree {
    trace: String,
    run: String,
}

impl Tree {
    /// A span with no times yet. `key` is its place in the run, unique in it.
    fn span(&self, key: &str, parent: Option<&str>, name: String) -> Span {
        Span {
            trace: self.trace.clone(),
            id: format!("{:016x}", hash(&format!("{}/{key}", self.run))),
            parent: parent.map(str::to_string),
            name,
            start_ms: 0,
            end_ms: 0,
            attributes: Vec::new(),
            error: None,
        }
    }

    /// Something a guard found, as a moment in the run.
    fn guard(&self, event: &Value, at: usize, root: &str) -> Span {
        let name = format!("guard {}", text(&event["stage"]));
        let mut span = self.span(&format!("guard-{at}"), Some(root), name);
        span.start_ms = millis(&event["ts_ms"]);
        span.end_ms = span.start_ms;
        span.attributes = vec![
            ("gaia.guard.rule", event["rule"].clone()),
            ("gaia.guard.action", event["action"].clone()),
            ("langfuse.observation.output", event["detail"].clone()),
        ];
        if event["action"] == "barred" {
            span.error = Some(text(&event["detail"]));
        }
        span
    }

    fn attempt(&self, event: &Value, start: &Value, root: &str, spans: &mut Vec<Span>) {
        let agent = &event["agent"];
        // Logs from before there were phases count attempts only, and name
        // one model for the whole run.
        let number = match &event["call"] {
            Value::Null => &event["attempt"],
            call => call,
        };
        let requested = match &agent["requested_model"] {
            Value::Null => &start["model"],
            model => model,
        };
        let key = format!("attempt-{number}");
        let phase = text(&event["phase"]);

        let mut call = self.span(&key, Some(root), format!("{phase} {number}"));
        call.start_ms = millis(&agent["started_ms"]);
        call.end_ms = millis(&agent["ended_ms"]);
        let tokens = &agent["tokens"];
        let all_input = ["input", "cache_read", "cache_write"]
            .iter()
            .map(|kind| tokens[kind].as_u64().unwrap_or_default())
            .sum::<u64>();
        let usage = json!({
            "input": tokens["input"],
            "output": tokens["output"],
            "cache_read_input_tokens": tokens["cache_read"],
            "cache_creation_input_tokens": tokens["cache_write"],
        });
        call.attributes = vec![
            // No `gen_ai.operation.name`: the right value is `invoke_agent`,
            // and Langfuse drops the model, usage and cost of such a span.
            ("gen_ai.provider.name", json!("anthropic")),
            ("gen_ai.agent.name", json!(phase)),
            ("gen_ai.conversation.id", agent["session_id"].clone()),
            ("gen_ai.request.model", requested.clone()),
            ("gen_ai.response.model", agent["model"].clone()),
            ("gen_ai.usage.input_tokens", json!(all_input)),
            ("gen_ai.usage.output_tokens", tokens["output"].clone()),
            (
                "gen_ai.usage.cache_read.input_tokens",
                tokens["cache_read"].clone(),
            ),
            (
                "gen_ai.usage.cache_creation.input_tokens",
                tokens["cache_write"].clone(),
            ),
            // Langfuse prices only generations. The call is one because it is
            // the only level whose cost and output tokens are exact.
            ("langfuse.observation.type", json!("generation")),
            (
                "langfuse.observation.usage_details",
                json!(usage.to_string()),
            ),
            (
                "langfuse.observation.cost_details",
                json!(json!({ "total": agent["cost_usd"] }).to_string()),
            ),
            ("langfuse.observation.output", agent["message"].clone()),
            ("gaia.attempt", event["attempt"].clone()),
            ("gaia.stop", agent["stop"].clone()),
            ("gaia.turns", agent["turns"].clone()),
            ("gaia.cost_usd", agent["cost_usd"].clone()),
            ("gaia.runtime_version", agent["runtime_version"].clone()),
        ];
        call.error = agent["error"].as_str().map(str::to_string);
        let call_id = call.id.clone();
        spans.push(call);

        for turn in items(&agent["model_turns"]) {
            let number = &turn["turn"];
            let model = text(&agent["model"]);
            let turn_key = format!("{key}/turn-{number}");
            let mut chat = self.span(&turn_key, Some(&call_id), format!("chat {model}"));
            chat.start_ms = millis(&turn["started_ms"]);
            chat.end_ms = millis(&turn["ended_ms"]);
            chat.attributes = vec![
                ("gen_ai.operation.name", json!("chat")),
                ("gen_ai.provider.name", json!("anthropic")),
                ("gen_ai.request.model", requested.clone()),
                ("gen_ai.response.model", agent["model"].clone()),
                // A plain span, or Langfuse would price it on top of the call.
                ("langfuse.observation.type", json!("span")),
                ("gaia.turn", number.clone()),
                ("gaia.turn.input_tokens", turn["input"].clone()),
                ("gaia.turn.cache_read_tokens", turn["cache_read"].clone()),
                ("gaia.turn.cache_write_tokens", turn["cache_write"].clone()),
            ];
            let chat_id = chat.id.clone();
            spans.push(chat);

            let used = items(&agent["tools"]).enumerate();
            for (at, tool) in used.filter(|(_, tool)| &tool["turn"] == number) {
                let name = text(&tool["name"]);
                let key = format!("{key}/tool-{at}");
                let mut step = self.span(&key, Some(&chat_id), format!("execute_tool {name}"));
                step.start_ms = millis(&tool["started_ms"]);
                step.end_ms = millis(&tool["ended_ms"]);
                step.attributes = vec![
                    ("gen_ai.operation.name", json!("execute_tool")),
                    ("gen_ai.tool.name", tool["name"].clone()),
                    ("langfuse.observation.type", json!("tool")),
                    ("langfuse.observation.input", tool["detail"].clone()),
                ];
                if tool["failed"] == true {
                    step.error = Some("the tool call failed".to_string());
                }
                spans.push(step);
            }
        }

        for (at, check) in items(&event["checks"]).enumerate() {
            let command = text(&check["command"]);
            let key = format!("{key}/check-{at}");
            let mut step = self.span(&key, Some(root), format!("check {command}"));
            step.start_ms = millis(&check["started_ms"]);
            let took_ms = check["secs"].as_f64().unwrap_or_default() * 1000.0;
            step.end_ms = step.start_ms + took_ms as u64;
            step.attributes = vec![
                ("langfuse.observation.type", json!("span")),
                ("gaia.attempt", event["attempt"].clone()),
                ("gaia.check.passed", check["passed"].clone()),
            ];
            if check["passed"] != true {
                step.error = Some(text(&check["errors"]));
            }
            spans.push(step);
        }
    }

    fn grade(&self, event: &Value, root: &str) -> Span {
        let name = text(&event["name"]);
        let mut grade = self.span(
            &format!("grade-{name}"),
            Some(root),
            format!("grade {name}"),
        );
        grade.start_ms = millis(&event["ts_ms"]);
        grade.end_ms = grade.start_ms;
        let passed = event["passed"] == true;
        grade.attributes = vec![
            ("langfuse.observation.type", json!("evaluator")),
            ("gen_ai.evaluation.name", json!(name)),
            (
                "gen_ai.evaluation.score.value",
                json!(if passed { 1.0 } else { 0.0 }),
            ),
            (
                "gen_ai.evaluation.score.label",
                json!(if passed { "pass" } else { "fail" }),
            ),
            ("gen_ai.evaluation.explanation", event["detail"].clone()),
        ];
        grade
    }
}

/// The OTLP request. Its JSON form writes 64-bit integers as strings and ids
/// in hexadecimal.
fn encode(spans: &[Span]) -> Value {
    let spans: Vec<Value> = spans
        .iter()
        .map(|span| {
            let status = match &span.error {
                Some(message) => json!({ "code": 2, "message": message }),
                None => json!({}),
            };
            let mut encoded = json!({
                "traceId": span.trace,
                "spanId": span.id,
                "name": span.name,
                "kind": 1,
                "startTimeUnixNano": nanos(span.start_ms),
                "endTimeUnixNano": nanos(span.end_ms.max(span.start_ms)),
                "attributes": attributes(&span.attributes),
                "status": status,
            });
            if let Some(parent) = &span.parent {
                encoded["parentSpanId"] = json!(parent);
            }
            encoded
        })
        .collect();
    let version = env!("CARGO_PKG_VERSION");
    json!({
        "resourceSpans": [{
            "resource": { "attributes": attributes(&[
                ("service.name", json!("gaia")),
                ("service.version", json!(version)),
            ]) },
            "scopeSpans": [{
                "scope": { "name": "gaia", "version": version },
                "spans": spans,
            }],
        }],
    })
}

/// Empty and missing values are left out.
fn attributes(pairs: &[(&'static str, Value)]) -> Vec<Value> {
    pairs
        .iter()
        .filter_map(|(key, value)| {
            let value = match value {
                Value::String(text) if !text.is_empty() => json!({ "stringValue": text }),
                Value::Bool(flag) => json!({ "boolValue": flag }),
                Value::Number(number) => match number.as_i64() {
                    Some(whole) => json!({ "intValue": whole.to_string() }),
                    None => json!({ "doubleValue": number }),
                },
                _ => return None,
            };
            Some(json!({ "key": key, "value": value }))
        })
        .collect()
}

fn items(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_string()
}

fn millis(value: &Value) -> u64 {
    value.as_u64().unwrap_or_default()
}

fn nanos(ms: u64) -> String {
    (u128::from(ms) * 1_000_000).to_string()
}

/// FNV-1a. The standard library's hasher may change between Rust versions,
/// and then an old run sent again would become a second trace.
fn hash(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    fn run_events() -> Vec<Value> {
        vec![
            json!({"event": "run_start", "ts_ms": 1000, "id": "7-task", "task": "Fix it", "model": "sonnet"}),
            json!({"event": "attempt", "ts_ms": 5000, "attempt": 1, "phase": "develop",
                "agent": {
                    "session_id": "s-1", "model": "claude-sonnet", "stop": "completed", "error": null,
                    "turns": 2, "cost_usd": 0.25, "started_ms": 1100, "ended_ms": 4000,
                    "tokens": {"input": 10, "output": 20, "cache_read": 30, "cache_write": 40},
                    "model_turns": [
                        {"turn": 1, "started_ms": 1100, "ended_ms": 2000, "input": 4},
                        {"turn": 2, "started_ms": 3000, "ended_ms": 4000, "input": 6},
                    ],
                    "tools": [
                        {"turn": 1, "name": "Read", "detail": "a.rs", "failed": false, "started_ms": 1900, "ended_ms": 2500},
                        {"turn": 1, "name": "Bash", "detail": "cargo test", "failed": true, "started_ms": 2000, "ended_ms": 3000},
                    ],
                },
                "checks": [{"command": "cargo test", "passed": false, "started_ms": 4100, "secs": 0.5, "errors": "boom"}],
            }),
            json!({"event": "run_end", "ts_ms": 5001, "status": "checks_failed", "reason": "`cargo test` failed", "attempts": 1, "cost_usd": 0.25}),
            json!({"event": "grade", "ts_ms": 6000, "name": "acceptance", "passed": false, "detail": "not run"}),
        ]
    }

    fn named<'a>(spans: &'a [Span], name: &str) -> &'a Span {
        let found = spans.iter().find(|span| span.name == name);
        found.unwrap_or_else(|| panic!("no span {name}"))
    }

    fn attribute<'a>(span: &'a Span, key: &str) -> &'a Value {
        let found = span.attributes.iter().find(|(name, _)| *name == key);
        &found.unwrap_or_else(|| panic!("no attribute {key}")).1
    }

    #[test]
    fn what_a_guard_barred_is_a_failed_step_of_the_run() {
        let mut events = run_events();
        for action in ["barred", "accepted"] {
            events.push(json!({"event": "guard", "ts_ms": 4500, "stage": "output",
                "action": action, "rule": "secret", "detail": "`a.rs` gains 1 secret(s)"}));
        }
        let spans = spans(&events);
        let guards: Vec<&Span> = spans
            .iter()
            .filter(|span| span.name == "guard output")
            .collect();
        assert_eq!(guards.len(), 2);
        assert_ne!(guards[0].id, guards[1].id);
        assert_eq!(guards[0].parent.as_deref(), Some(spans[0].id.as_str()));
        assert!(guards[0].error.as_deref().unwrap().contains("a.rs"));
        assert_eq!(guards[1].error, None);
    }

    #[test]
    fn a_run_becomes_a_tree_of_call_turn_and_tool() {
        let spans = spans(&run_events());

        let parent_of = |name: &str| {
            let parent = named(&spans, name).parent.as_deref();
            let found = spans.iter().find(|span| Some(span.id.as_str()) == parent);
            found.map(|span| span.name.as_str())
        };
        assert_eq!(parent_of("gaia run"), None);
        assert_eq!(parent_of("develop 1"), Some("gaia run"));
        assert_eq!(parent_of("chat claude-sonnet"), Some("develop 1"));
        assert_eq!(parent_of("execute_tool Read"), Some("chat claude-sonnet"));
        assert_eq!(parent_of("check cargo test"), Some("gaia run"));
        assert_eq!(parent_of("grade acceptance"), Some("gaia run"));
        assert_eq!(spans.len(), 8);

        let mut ids: Vec<&str> = spans.iter().map(|span| span.id.as_str()).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), spans.len(), "every span has its own id");
        let bash = named(&spans, "execute_tool Bash");
        assert_eq!((bash.start_ms, bash.end_ms), (2000, 3000));
        let check = named(&spans, "check cargo test");
        assert_eq!((check.start_ms, check.end_ms), (4100, 4600));
    }

    #[test]
    fn two_phases_of_the_same_attempt_are_two_calls_each_with_its_model() {
        let mut events = run_events();
        events[1]["call"] = json!(1);
        let mut verify = events[1].clone();
        verify["call"] = json!(2);
        verify["phase"] = json!("check_verify");
        verify["agent"]["requested_model"] = json!("haiku");
        events.insert(2, verify);
        let spans = spans(&events);
        let model = |name: &str| attribute(named(&spans, name), "gen_ai.request.model").clone();
        assert_eq!(model("develop 1"), "sonnet");
        assert_eq!(model("check_verify 2"), "haiku");
        let mut ids: Vec<&str> = spans.iter().map(|span| span.id.as_str()).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), spans.len(), "every span has its own id");
    }

    #[test]
    fn only_the_agent_call_carries_cost_and_usage() {
        let spans = spans(&run_events());

        let call = named(&spans, "develop 1");
        assert_eq!(*attribute(call, "gen_ai.usage.input_tokens"), json!(80));
        assert_eq!(*attribute(call, "gen_ai.usage.output_tokens"), json!(20));
        let cost = attribute(call, "langfuse.observation.cost_details");
        assert_eq!(*cost, json!(r#"{"total":0.25}"#));
        let operation = |(key, _): &(&str, Value)| *key == "gen_ai.operation.name";
        assert!(!call.attributes.iter().any(operation));
        for span in spans.iter().filter(|span| span.id != call.id) {
            let counted = span
                .attributes
                .iter()
                .any(|(key, _)| key.starts_with("gen_ai.usage") || key.ends_with("_details"));
            assert!(!counted, "{} would be counted twice", span.name);
        }
    }

    #[test]
    fn what_failed_is_marked_with_its_reason() {
        let spans = spans(&run_events());
        let error = |name: &str| named(&spans, name).error.clone();
        assert_eq!(error("gaia run").unwrap(), "`cargo test` failed");
        assert_eq!(error("check cargo test").unwrap(), "boom");
        assert!(error("execute_tool Bash").is_some());
        assert!(error("execute_tool Read").is_none());
    }

    #[test]
    fn an_interrupted_run_still_has_a_trace() {
        let mut events = run_events();
        events.truncate(2);
        let spans = spans(&events);
        assert_eq!(spans[0].end_ms, 5000);
        assert_eq!(spans[0].error.as_deref(), Some("the run was interrupted"));
    }

    #[test]
    fn the_same_run_always_has_the_same_ids() {
        assert_eq!(spans(&run_events()), spans(&run_events()));
        let mut other = run_events();
        other[0]["id"] = json!("8-task");
        assert_ne!(spans(&run_events())[0].trace, spans(&other)[0].trace);
        // The value is fixed: a trace sent today must match one sent later.
        assert_eq!(hash("a"), 0xaf63_dc4c_8601_ec8c);
    }

    #[test]
    fn the_request_follows_the_otlp_json_encoding() {
        let request = encode(&spans(&run_events()));
        let spans = &request["resourceSpans"][0]["scopeSpans"][0]["spans"];
        let root = &spans[0];
        assert_eq!(root["traceId"].as_str().unwrap().len(), 32);
        assert_eq!(root["spanId"].as_str().unwrap().len(), 16);
        assert_eq!(root["startTimeUnixNano"], "1000000000");
        assert!(root.get("parentSpanId").is_none());
        assert_eq!(root["status"]["code"], 2);
        let attributes = root["attributes"].as_array().unwrap();
        assert!(attributes.contains(&json!({"key": "gaia.attempts", "value": {"intValue": "1"}})));
        assert!(
            attributes.contains(&json!({"key": "gaia.cost_usd", "value": {"doubleValue": 0.25}}))
        );
        // The log above has no branch.
        assert!(!request.to_string().contains("gaia.branch"));
    }

    #[test]
    fn a_log_is_posted_to_the_traces_path_of_the_collector() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut seen = String::new();
            let mut buffer = [0; 4096];
            while !seen.contains("resourceSpans") || !seen.ends_with('}') {
                let read = stream.read(&mut buffer).unwrap();
                seen.push_str(&String::from_utf8_lossy(&buffer[..read]));
            }
            let reply = "HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\n{}";
            stream.write_all(reply.as_bytes()).unwrap();
            seen
        });
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("7-task.jsonl");
        let lines: Vec<String> = run_events().iter().map(Value::to_string).collect();
        fs::write(&log, lines.join("\n")).unwrap();

        export(&endpoint, &log).unwrap();

        let seen = server.join().unwrap();
        assert!(seen.starts_with("POST /v1/traces HTTP/1.1"), "{seen}");
    }

    #[test]
    fn a_collector_that_is_down_is_an_error_not_a_hang() {
        // Bound and dropped, so nothing listens on the port.
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr();
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("7-task.jsonl");
        fs::write(&log, run_events()[0].to_string()).unwrap();
        assert!(export(&format!("http://{}", port.unwrap()), &log).is_err());
    }
}
