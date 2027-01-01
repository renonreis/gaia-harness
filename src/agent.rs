//! One use of the agent: sends the request, follows the events and returns the structured answer.
use crate::guard::Log;
use crate::layer::Layer;
use crate::record::{Reached, Usage};
use crate::usage::{Answers, Tokens};
use crate::{Kind, Result, Stop, cmd, fail, private, progress};
use serde_json::Value;
use std::io::{BufRead, BufReader, Read};
use std::path::PathBuf;
use std::process::{Child, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub struct Request<'a> {
    pub sandbox: &'a str,
    pub text: &'a str,
    pub instructions: &'a str,
    /// JSON schema of the answer.
    pub schema: &'a str,
    pub model: &'a str,
    pub effort: &'a str,
    pub tools: &'a str,
    /// Session to continue, from an earlier use in the same sandbox.
    pub resume: Option<&'a str>,
}

/// The way out of a refusal while there is no pull request. After that, the issue is not to be touched.
pub const REWRITE: &str = ". Rewrite the issue or do it by hand";

/// What the events have said so far.
#[derive(Default)]
struct Events {
    usage: Usage,
    answers: Answers,
    /// When the agent did. Nothing is known of the time without it.
    started: Option<Instant>,
    answer: Option<Value>,
    /// Limit of the subscription reached, and when it comes back.
    exhausted: Option<Option<u64>>,
    ended: bool,
    error: Option<String>,
    /// It reached a limit of its own, such as the times it may try to answer in the format.
    gave_up: bool,
    /// It never got an answer of the API, or lost the connection in the middle of one.
    unreachable: bool,
    /// The end of what the layer printed as errors.
    errors: Vec<u8>,
}

impl Events {
    /// `Err` ends the agent right away.
    fn read(&mut self, line: &str, model: &str) -> Result<()> {
        let Ok(e) = serde_json::from_str::<Value>(line) else {
            return Ok(());
        };
        let subtype = e["subtype"].as_str().unwrap_or_default();
        if subtype.starts_with("model_refusal") {
            let kind = e["api_refusal_category"].as_str().unwrap_or("no category");
            return Err(Stop::Refused(format!("{model} refused the request ({kind}){REWRITE}")));
        }
        match e["type"].as_str().unwrap_or_default() {
            "system" if subtype == "init" => {
                self.usage.claude = e["claude_code_version"].as_str().map(String::from);
                self.usage.session = e["session_id"].as_str().map(String::from);
            }
            "assistant" => {
                self.answers.add(&e);
                let actual = e["message"]["model"].as_str().unwrap_or_default();
                if !actual.is_empty() && actual != "<synthetic>" && !actual.starts_with(model) {
                    return Err(Stop::Waiting(
                        Kind::Other,
                        format!("the model changed by itself, from {model} to {actual}"),
                    ));
                }
            }
            "rate_limit_event" => {
                let info = &e["rate_limit_info"];
                let now = SystemTime::now().duration_since(UNIX_EPOCH).ok().map(|now| now.as_secs());
                let window = |name: &str| info["unifiedWindows"][name]["utilization"].as_f64();
                // An event may have only one of them, and the other one stays as old as it is.
                if let Some(used) = window("five_hour") {
                    (self.usage.five_hour, self.usage.five_hour_at) = (Some(used), now);
                }
                if let Some(used) = window("seven_day") {
                    (self.usage.seven_day, self.usage.seven_day_at) = (Some(used), now);
                }
                if info["status"] == "rejected" {
                    let (resets_at, window) = (info["resetsAt"].as_u64(), info["rateLimitType"].as_str());
                    self.exhausted = Some(resets_at);
                    self.usage.reached = resets_at.map(|at| Reached { resets_at: at, window: window.map(Into::into) });
                }
            }
            "result" => self.result(&e, subtype),
            _ => (),
        }
        Ok(())
    }

    /// What was used until now. The agent only says everything at its end, and then this is what it said.
    fn so_far(&self) -> Usage {
        if self.ended {
            return self.usage.clone();
        }
        let (turns, tokens) = self.answers.so_far();
        let seconds = self.started.map(|start| start.elapsed().as_secs());
        Usage { seconds, turns, tokens, cut: true, ..self.usage.clone() }
    }

    fn result(&mut self, e: &Value, subtype: &str) {
        self.ended = true;
        let tokens = |name: &str| e["usage"][name].as_u64();
        self.usage.turns = e["num_turns"].as_u64();
        self.usage.seconds = e["duration_ms"].as_u64().map(|ms| ms / 1000);
        self.usage.tokens = Tokens {
            input: tokens("input_tokens"),
            output: tokens("output_tokens"),
            cache_written: tokens("cache_creation_input_tokens"),
            cache_read: tokens("cache_read_input_tokens"),
            api_equivalent_usd: e["total_cost_usd"].as_f64(),
        };
        self.answer = Some(e["structured_output"].clone()).filter(|v| !v.is_null());
        self.answer.iter_mut().for_each(plain);
        if e["is_error"] == true || subtype != "success" {
            let text = e["result"].as_str().unwrap_or_default();
            self.gave_up = subtype.starts_with("error_max_");
            self.unreachable = unreachable(e);
            self.error = Some(format!("{subtype} {}", cmd::tail(text.as_bytes(), 5)));
            if e["api_error_status"] == 429 && self.exhausted.is_none() {
                self.exhausted = Some(None);
            }
        } else {
            // It got to the end, so an earlier warning about the subscription did not stop it.
            (self.exhausted, self.usage.reached) = (None, None);
        }
    }
}

/// Whether Claude Code got no answer of the API, or only a part of one, in its last event. It is told by the kind of the
/// error, not by its text, which may quote the API. What the API answered has a status or another kind.
fn unreachable(e: &Value) -> bool {
    let kind = &e["api_error"];
    // A response that stops in the middle has no kind, so there it is this whole text and nothing else.
    let idle = |text: &str| {
        let ms = text.strip_prefix("API Error: stream idle: no bytes for ").and_then(|t| t.strip_suffix("ms"));
        ms.is_some_and(|ms| ms.parse::<u64>().is_ok())
    };
    e["api_error_status"].is_null()
        && (kind == "connection_failed"
            || kind == "request_timeout"
            || kind.is_null() && e["result"].as_str().is_some_and(idle))
}

fn plain(v: &mut Value) {
    match v {
        Value::String(text) => *text = cmd::plain(text),
        Value::Array(items) => items.iter_mut().for_each(plain),
        Value::Object(fields) => fields.values_mut().for_each(plain),
        _ => (),
    }
}

/// Returns the answer and what it cost. The usage comes even when the agent fails or is cut, with what was known until then.
/// `so_far` receives it from time to time.
pub fn run(layer: &Layer, r: &Request, so_far: impl FnMut(&Usage) + Send) -> (Usage, Result<Value>) {
    if let Err(stop) = layer.space() {
        return (Usage::nothing(), Err(stop));
    }
    let mut events = Events::default();
    let earlier = layer.paid_by().len();
    let result = follow(layer, r, &mut events, so_far);
    let mut usage = events.so_far();
    layer.meter.agent_ended();
    usage.paid_by = layer.paid_by().get(earlier).copied();
    let result = result.and_then(|()| {
        if let Some(resumes_at) = events.exhausted {
            return Err(Stop::Paused(resumes_at));
        }
        match (events.error.take(), events.answer.take()) {
            (Some(error), _) if events.gave_up => Err(Stop::GaveUp(format!("the agent failed: {error}"))),
            // As with Docker or GitHub, it says nothing about the task.
            (Some(error), _) if events.unreachable => Err(Stop::Around(format!(
                "the agent could not reach the API: {}",
                error.trim_start_matches("success ")
            ))),
            (Some(error), _) => fail(format!("the agent failed: {error}")),
            (None, Some(answer)) => Ok(answer),
            (None, None) if events.ended => Err(Stop::GaveUp("the agent did not answer in the expected format".into())),
            (None, None) => {
                // The layer may have refused to start it, and says why there.
                fail(format!("the agent ended without a result. {}", cmd::tail(&events.errors, 1)).trim_end())
            }
        }
    });
    (usage, result)
}

/// The events are kept on this computer and each line is read into memory. Real runs print a few MB.
const OUTPUT: u64 = 100 << 20;

/// Between two times that the usage is given while nothing new is known but the time.
const EVERY: Duration = Duration::from_secs(1);

/// Gives each usage that comes, and the last one again as time goes by. In a thread of its own, so that the events are
/// read without waiting for the record.
fn tell(news: Receiver<Usage>, start: Instant, mut so_far: impl FnMut(&Usage)) {
    let mut last = Usage { cut: true, ..Usage::default() };
    loop {
        match news.recv_timeout(EVERY) {
            Ok(usage) => last = usage,
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        if last.cut {
            last.seconds = Some(start.elapsed().as_secs());
        }
        so_far(&last);
    }
}

fn follow(layer: &Layer, r: &Request, events: &mut Events, so_far: impl FnMut(&Usage) + Send) -> Result<()> {
    let folder = layer.folder();
    let write = |name: &str, text: &str| -> Result<PathBuf> {
        let path = folder.join(name);
        private::write(&path, text)?;
        Ok(path)
    };
    // One run may use the agent twice, in the same session. The events of both stay in one file.
    let log = Log::events(&folder.join("events.jsonl"))?;
    let errors = Log::open(&folder.join("agent-errors.txt"))?;
    let request = write(if r.resume.is_some() { "request-2.md" } else { "request.md" }, r.text)?;
    let instructions = write("instructions.md", r.instructions)?;
    let schema = write("schema.json", r.schema)?;
    let mut child = layer
        .agent(r, [&request, &instructions, &schema])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    // Not in the scope below, which would wait for it also when the log fails and the agent goes on.
    let errors = child.stderr.take().map(|output| thread::spawn(move || errors.copy(output)));
    let start = Instant::now();
    events.started = Some(start);
    thread::scope(|s| {
        // It ends when this scope does, also after an error.
        let (news, received) = channel();
        s.spawn(move || tell(received, start, so_far));
        read(layer, r, events, &mut child, (log, errors), |usage| drop(news.send(usage)))
    })
}

/// Keeps the errors of the layer while the agent works.
type Errors = JoinHandle<(Vec<u8>, Result<()>)>;

/// Until the agent ends. `news` receives what was used each time that it changes.
fn read(
    layer: &Layer,
    r: &Request,
    events: &mut Events,
    child: &mut Child,
    (mut log, errors): (Log, Option<Errors>),
    news: impl Fn(Usage),
) -> Result<()> {
    let mut stop = Ok(());
    let mut known = (true, None, Tokens::default());
    if let Some(output) = child.stdout.take() {
        let mut output = BufReader::new(output.take(OUTPUT));
        let mut line = Vec::new();
        while output.read_until(b'\n', &mut line)? > 0 {
            log.write(&line)?;
            if stop.is_ok() {
                let event = String::from_utf8_lossy(&line);
                stop = events.read(&event, r.model);
                let usage = events.so_far();
                let now = (usage.cut, usage.turns, usage.tokens.clone());
                if known != now {
                    known = now;
                    news(usage);
                }
                if stop.is_ok() {
                    progress::show(&event, layer.started.elapsed());
                    layer.meter.event(r.sandbox, &event);
                } else {
                    layer.destroy(r.sandbox)?;
                }
            }
            line.clear();
        }
        if output.get_ref().limit() == 0 {
            stop = Err(Stop::Limit(Kind::Limit, format!("the agent printed more than {} MB", OUTPUT >> 20)));
            layer.destroy(r.sandbox)?;
        }
    }
    child.wait()?;
    let mut kept = log.close();
    if let Some((last, result)) = errors.and_then(|errors| errors.join().ok()) {
        events.errors = last;
        kept = kept.and(result);
    }
    stop.and(kept)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MODEL: &str = "claude-opus-5-6";

    fn read(lines: &[&str]) -> (Events, Result<()>) {
        let mut e = Events::default();
        let r = lines.iter().try_for_each(|l| e.read(l, MODEL));
        (e, r)
    }

    #[test]
    fn another_model_or_a_refusal_ends_the_agent() {
        let changed = r#"{"type":"assistant","message":{"model":"claude-sonnet-5"}}"#;
        assert!(matches!(read(&[changed]).1, Err(Stop::Waiting(..))));
        for line in [
            r#"{"type":"system","subtype":"model_refusal_no_fallback","api_refusal_category":"cyber"}"#,
            r#"{"type":"system","subtype":"model_refusal_fallback","fallback_model":"claude-sonnet-5"}"#,
        ] {
            assert!(matches!(read(&[line]).1, Err(Stop::Refused(_))), "{line}");
        }
        for model in [MODEL, "claude-opus-5-6-20261201", "<synthetic>"] {
            let line = format!(r#"{{"type":"assistant","message":{{"model":"{model}"}}}}"#);
            assert!(read(&[&line]).1.is_ok(), "{model}");
        }
    }

    #[test]
    fn an_exhausted_subscription_is_a_pause_only_if_it_stopped_the_agent() {
        let rejected = r#"{"type":"rate_limit_event","rate_limit_info":{"status":"rejected","resetsAt":99}}"#;
        let failed = r#"{"type":"result","subtype":"success","is_error":true,"api_error_status":429,"result":"limit"}"#;
        let finished = r#"{"type":"result","subtype":"success","is_error":false,"structured_output":{}}"#;
        assert_eq!(read(&[rejected, failed]).0.exhausted, Some(Some(99)));
        assert_eq!(read(&[failed]).0.exhausted, Some(None));
        assert_eq!(read(&[rejected, finished]).0.exhausted, None);
        // What the record keeps says the same.
        let weekly = rejected.replace("99", r#"99,"rateLimitType":"seven_day""#);
        let reached = |lines: &[&str]| read(lines).0.usage.reached.map(|r| (r.resets_at, r.window));
        assert_eq!(reached(&[rejected, failed]), Some((99, None)));
        assert_eq!(reached(&[&weekly, failed]), Some((99, Some("seven_day".into()))));
        assert_eq!((reached(&[failed]), reached(&[&weekly, finished])), (None, None));
    }

    #[test]
    fn only_what_the_api_did_not_answer_is_a_lost_connection() {
        let unreachable = |more: &str| {
            let line = format!(r#"{{"type":"result","subtype":"success","is_error":true,"result":"API Error"{more}}}"#);
            let e = read(&[&line]).0;
            assert!(e.error.is_some(), "{line}");
            e.unreachable
        };
        // As the version of Claude Code in the sandbox says it, also when it is the proxy that does not connect.
        assert!(unreachable(r#","api_error":"connection_failed","api_error_status":null"#));
        assert!(unreachable(r#","api_error":"request_timeout","api_error_status":null"#));
        assert!(unreachable(r#","api_error_status":null,"result":"API Error: stream idle: no bytes for 10000ms""#));
        // The API answered, or something else failed, and the text does not change that.
        for more in [
            "",
            r#","api_error_status":503,"result":"API Error: 503 Unable to connect to API""#,
            r#","api_error_status":503,"api_error":"connection_failed""#,
            r#","api_error_status":null,"api_error":"unexpected_response""#,
            r#","api_error_status":null,"result":"API Error: Unable to connect to API""#,
            r#","api_error_status":null,"result":"API Error: x stream idle: no bytes for 10000ms""#,
            r#","api_error_status":500,"result":"API Error: stream idle: no bytes for 10000ms""#,
        ] {
            assert!(!unreachable(more), "{more}");
        }
        let finished = r#"{"type":"result","subtype":"success","is_error":false,"structured_output":{}}"#;
        assert!(!read(&[finished]).0.unreachable);
    }

    #[test]
    fn keeps_what_the_run_cost() {
        let (e, _) = read(&[
            r#"{"type":"rate_limit_event","rate_limit_info":{"status":"allowed","unifiedWindows":{"five_hour":{"utilization":0.18},"seven_day":{"utilization":0.24}}}}"#,
            "not json",
            r#"{"type":"result","subtype":"success","is_error":false,"num_turns":4,"duration_ms":17538,"total_cost_usd":0.5,"usage":{"output_tokens":1900},"structured_output":{"a":["x\u001b[2Jy\n"]}}"#,
        ]);
        assert_eq!((e.usage.turns, e.usage.seconds, e.usage.tokens.output), (Some(4), Some(17), Some(1900)));
        assert_eq!(e.usage.tokens.input, None, "what was not reported is not zero");
        assert_eq!((e.usage.five_hour, e.usage.seven_day), (Some(0.18), Some(0.24)));
        assert!(e.usage.five_hour_at.is_some() && e.usage.five_hour_at <= e.usage.seven_day_at);
        assert_eq!(e.answer.unwrap()["a"][0], "x[2Jy\n", "without codes for the terminal");
    }

    #[test]
    fn a_reading_of_one_window_does_not_make_the_other_one_newer() {
        let event = |windows: &str| {
            format!(r#"{{"type":"rate_limit_event","rate_limit_info":{{"unifiedWindows":{{{windows}}}}}}}"#)
        };
        let mut e = read(&[&event(r#""five_hour":{"utilization":0.9},"seven_day":{"utilization":0.2}"#)]).0;
        (e.usage.five_hour_at, e.usage.seven_day_at) = (Some(1), Some(1));
        e.read(&event(r#""seven_day":{"utilization":0.3}"#), MODEL).unwrap();
        assert_eq!((e.usage.five_hour, e.usage.five_hour_at), (Some(0.9), Some(1)));
        assert!(e.usage.seven_day == Some(0.3) && e.usage.seven_day_at > Some(1));
    }

    #[test]
    fn without_a_result_each_answer_counts_once_and_what_was_not_said_is_unknown() {
        let said =
            |id: &str, usage: &str| format!(r#"{{"type":"assistant","message":{{"id":"{id}","usage":{usage}}}}}"#);
        let usage =
            r#"{"input_tokens":3,"cache_read_input_tokens":40,"cache_creation_input_tokens":5,"output_tokens":9}"#;
        let (one, two) = (said("m1", usage), said("m2", usage));
        // Not an answer of the model.
        let error = one.replace(r#""id":"m1""#, r#""id":"e1","model":"<synthetic>""#);
        let so_far = |lines: &[&str]| read(lines).0.so_far();
        let known = so_far(&[&one, &one, &two, &one, &error]);
        let input = |u: &Usage| (u.tokens.input, u.tokens.cache_read, u.tokens.cache_written);
        assert_eq!((known.turns, input(&known), known.cut), (Some(2), (Some(6), Some(80), Some(10)), true));
        assert_eq!((known.tokens.output, known.tokens.api_equivalent_usd), (None, None), "only said at the end");

        let nothing = so_far(&[&error]);
        assert_eq!((nothing.turns, nothing.seconds, nothing.tokens), (None, None, Tokens::default()));
        let missing = so_far(&[&one, &said("m2", r#"{"input_tokens":3}"#)]);
        assert_eq!((missing.turns, input(&missing)), (Some(2), (Some(6), None, None)));
        let unnamed = so_far(&[&one, &one.replace(r#""id":"m1","#, "")]);
        assert_eq!((unnamed.turns, unnamed.tokens), (None, Tokens::default()), "it may be a repetition");

        let result =
            r#"{"type":"result","subtype":"success","num_turns":7,"duration_ms":9000,"usage":{"input_tokens":1}}"#;
        let ended = so_far(&[&one, &one, result, &two]);
        assert_eq!((ended.turns, ended.seconds, input(&ended)), (Some(7), Some(9), (Some(1), None, None)));
        assert!(!ended.cut);
    }
}
