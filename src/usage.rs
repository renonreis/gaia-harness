//! What a task consumed, in words. The numbers are the ones Claude Code reports. It gives no tokens per tool, so a tool
//! shows how many times it was used, how long it took and how much it returned. What is not known is shown as unknown.
use crate::cmd;
use serde_json::Value;
use std::path::Path;

/// What paid for a use of the agent: the secret that the layer handed to it, and not what was asked for.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PaidBy {
    Subscription,
    ApiKey,
}

impl PaidBy {
    /// As the layer and the record write it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Subscription => "subscription",
            Self::ApiKey => "api_key",
        }
    }

    pub fn of(name: &str) -> Option<Self> {
        [Self::Subscription, Self::ApiKey].into_iter().find(|p| p.name() == name)
    }

    /// Several uses as one. With both kinds, none of them is right for all.
    pub fn one(uses: impl IntoIterator<Item = Self>) -> Option<Self> {
        let mut uses = uses.into_iter();
        let first = uses.next()?;
        uses.all(|p| p == first).then_some(first)
    }
}

/// An amount, and whether it is a charge or an estimate.
pub fn cost(paid_by: Option<PaidBy>, usd: Option<f64>) -> String {
    let what = match paid_by {
        Some(PaidBy::ApiKey) => "Charged to an API key, about",
        Some(PaidBy::Subscription) => "Estimate at API prices, with a subscription",
        None => "Unknown if charged or an estimate, at API prices",
    };
    format!("{what}: {}.", usd.map_or("unknown".into(), |v| format!("US$ {v:.2}")))
}

/// The amounts of a whole task, one for each kind and never added together.
pub fn costs(all: &[(Option<PaidBy>, Option<f64>)]) -> String {
    // Without a kind and without an amount, the agent was not even called or did not say, which is counted apart.
    let says = |(paid_by, usd): &&(Option<PaidBy>, Option<f64>)| paid_by.is_some() || usd.is_some_and(|v| v != 0.0);
    let shown: Vec<_> = all.iter().filter(says).map(|(paid_by, usd)| cost(*paid_by, *usd)).collect();
    if shown.is_empty() { cost(None, all.first().and_then(|c| c.1)) } else { shown.join(" ") }
}

/// Tokens and cost, of one use of the agent or of several.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize)]
pub struct Tokens {
    pub input: Option<u64>,
    pub output: Option<u64>,
    pub cache_written: Option<u64>,
    pub cache_read: Option<u64>,
    /// At API prices: what an API key is charged, about, and only an estimate with a subscription.
    pub api_equivalent_usd: Option<f64>,
}

impl std::fmt::Display for Tokens {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let [input, output, written, read] =
            [self.input, self.output, self.cache_written, self.cache_read].map(|v| v.map_or("unknown".into(), number));
        write!(f, "Tokens: {input} in, {output} out; cache: {written} written, {read} read")
    }
}

/// One tool, command, MCP tool, skill or web search, added up over one use of the agent.
#[derive(Debug, PartialEq)]
pub struct Tool {
    pub name: String,
    pub uses: u64,
    /// Added up, so tools used at the same time may go over the time of the agent.
    pub millis: Option<u64>,
    pub bytes: Option<u64>,
}

impl std::fmt::Display for Tool {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let seconds = self.millis.map_or("unknown time".into(), |ms| format!("{:.1} s", ms as f64 / 1000.0));
        let size = self.bytes.map_or("unknown size".into(), |b| format!("{:.1} kB returned", b as f64 / 1000.0));
        write!(f, "{}: {}x, {seconds}, {size}", self.name, self.uses)
    }
}

/// `None` when the log of the agent cannot be read.
pub fn tools(events: &Path) -> Option<Vec<Tool>> {
    let text = std::fs::read(events).ok()?;
    let mut uses: Vec<(String, String, Option<u64>, Option<u64>)> = Vec::new(); // id, name, start or duration, size
    for line in String::from_utf8_lossy(&text).lines() {
        let Ok(event) = serde_json::from_str::<Value>(line) else { continue };
        let time = event["timestamp"].as_str().and_then(millis);
        for part in event["message"]["content"].as_array().into_iter().flatten() {
            let kind = part["type"].as_str().unwrap_or_default();
            let id = |field: &str| part[field].as_str().unwrap_or_default().to_string();
            if kind.ends_with("tool_use") {
                uses.push((id("id"), name(part), time, None));
            } else if kind.ends_with("tool_result")
                && let Some(u) = uses.iter_mut().find(|u| u.0 == id("tool_use_id") && u.3.is_none())
            {
                // Only the time of the day: no use of the agent comes close to a whole day.
                let day = 86_400_000;
                u.2 = u.2.zip(time).map(|(start, end)| (end + day - start) % day);
                u.3 = Some(size(&part["content"]));
            }
        }
    }
    let mut all: Vec<Tool> = Vec::new();
    for (_, name, time, bytes) in uses {
        // Without an answer, as when it was interrupted, the time is not known either.
        let millis = time.filter(|_| bytes.is_some());
        match all.iter_mut().find(|t| t.name == name) {
            Some(t) => {
                t.uses += 1;
                t.millis = t.millis.zip(millis).map(|(a, b)| a + b);
                t.bytes = t.bytes.zip(bytes).map(|(a, b)| a + b);
            }
            None => all.push(Tool { name, uses: 1, millis, bytes }),
        }
    }
    all.sort_by(|a, b| b.uses.cmp(&a.uses).then_with(|| a.name.cmp(&b.name)));
    Some(all)
}

/// Commands are grouped by their first program, although one line may run several. Skills go by their name.
fn name(part: &Value) -> String {
    let tool = part["name"].as_str().unwrap_or("unknown tool");
    let input = |field: &str| part["input"][field].as_str().unwrap_or("unknown");
    let name = match tool {
        "Bash" => format!("Command lines starting with {}", program(input("command")).unwrap_or("unknown")),
        "Skill" => format!("Skill {}", input("skill")),
        _ => match tool.strip_prefix("mcp__").and_then(|t| t.split_once("__")) {
            Some((server, tool)) => format!("MCP {server}, {tool}"),
            None => tool.to_string(),
        },
    };
    cmd::plain(&name).replace(['\n', '\t'], " ").chars().take(60).collect()
}

/// The first program of a command line, after what only prepares the shell for it.
fn program(command: &str) -> Option<&str> {
    let assigns = |w: &str| w.split_once('=').is_some_and(|(n, _)| n.chars().all(|c| c.is_alphanumeric() || c == '_'));
    command.split([';', '\n', '&', '|']).find_map(|part| {
        let mut words = part.split_whitespace().skip_while(|w| assigns(w) && !w.contains("$("));
        words
            .next()
            .filter(|w| !assigns(w) && !["cd", "set", "export", "#"].contains(w))
            .map(|w| w.trim_start_matches('('))
    })
}

fn size(content: &Value) -> u64 {
    match content {
        Value::Null => 0,
        Value::String(text) => text.len() as u64,
        Value::Array(parts) => {
            parts.iter().map(|p| p["text"].as_str().map_or(p.to_string().len(), str::len) as u64).sum()
        }
        other => other.to_string().len() as u64,
    }
}

/// Time of the day of a date such as `2026-12-26T23:10:11.372Z`.
fn millis(date: &str) -> Option<u64> {
    let mut parts = date.split_once('T')?.1.trim_end_matches('Z').splitn(3, ':');
    let (hours, minutes): (u64, u64) = (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?);
    let seconds: f64 = parts.next()?.parse().ok()?;
    Some((hours * 60 + minutes) * 60_000 + (seconds * 1000.0).round() as u64)
}

/// `19428` as `19,428`.
fn number(n: u64) -> String {
    let digits = n.to_string();
    let mut text = String::new();
    for (i, d) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            text.push(',');
        }
        text.push(d);
    }
    text
}

pub fn time(seconds: u64) -> String {
    if seconds < 60 { format!("{seconds} s") } else { format!("{} min {} s", seconds / 60, seconds % 60) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(name: &str, lines: &[&str]) -> Vec<String> {
        let file = std::env::temp_dir().join(format!("gaia-usage-{name}-{}", std::process::id()));
        std::fs::write(&file, lines.join("\n")).unwrap();
        let all = tools(&file).unwrap();
        std::fs::remove_file(file).unwrap();
        all.iter().map(Tool::to_string).collect()
    }

    #[test]
    fn adds_up_each_tool_command_skill_and_mcp_tool() {
        let used = |id: &str, time: &str, name: &str, input: &str| {
            format!(
                r#"{{"type":"assistant","timestamp":"2026-12-26T{time}Z","message":{{"content":[{{"type":"tool_use","id":"{id}","name":"{name}","input":{input}}}]}}}}"#
            )
        };
        let returned = |id: &str, time: &str, content: &str| {
            format!(
                r#"{{"type":"user","timestamp":"2026-12-26T{time}Z","message":{{"content":[{{"type":"tool_result","tool_use_id":"{id}","content":{content}}}]}}}}"#
            )
        };
        let lines = [
            used("a", "23:59:59.500", "Bash", r#"{"command":"cd /work && CI=1 cargo test"}"#),
            returned("a", "00:00:01.000", r#""1234567890""#),
            used("b", "10:00:00.000", "Bash", r#"{"command":"cargo fmt"}"#),
            returned("b", "10:00:00.500", r#"[{"type":"text","text":"1234567890"}]"#),
            used("c", "10:00:00.000", "Skill", r#"{"skill":"review"}"#),
            returned("c", "10:00:01.000", r#""""#),
            used("d", "10:00:00.000", "mcp__docs__search", "{}"),
            returned("d", "10:00:01.000", r#""""#),
            "not json".into(),
            used("e", "10:00:00.000", "WebSearch", "{}"),
        ];
        assert_eq!(
            read("tools", &lines.iter().map(String::as_str).collect::<Vec<_>>()),
            [
                "Command lines starting with cargo: 2x, 2.0 s, 0.0 kB returned",
                "MCP docs, search: 1x, 1.0 s, 0.0 kB returned",
                "Skill review: 1x, 1.0 s, 0.0 kB returned",
                "WebSearch: 1x, unknown time, unknown size",
            ]
        );
        assert_eq!(tools(Path::new("/nonexistent")), None);
    }

    #[test]
    fn a_command_is_named_after_its_first_program() {
        for (command, name) in [
            ("cargo test | tail", "cargo"),
            ("cd /work; set -e\nCI=1 cargo fmt", "cargo"),
            ("D=$(mktemp -d) && cp a $D", "cp"),
            ("(git status)", "git"),
        ] {
            assert_eq!(program(command), Some(name), "{command}");
        }
        assert_eq!(program("cd /work"), None);
    }

    #[test]
    fn unknown_is_not_zero() {
        assert_eq!(
            Tokens::default().to_string(),
            "Tokens: unknown in, unknown out; cache: unknown written, unknown read"
        );
        let known =
            Tokens { input: Some(0), output: Some(19_428), cache_written: Some(1_000_000), ..Tokens::default() };
        assert!(known.to_string().contains("0 in, 19,428 out; cache: 1,000,000 written"), "{known}");
    }

    #[test]
    fn a_charge_an_estimate_and_what_is_not_known_are_never_added_together() {
        let (key, subscription) = (Some(PaidBy::ApiKey), Some(PaidBy::Subscription));
        assert_eq!(
            costs(&[(key, Some(0.5)), (subscription, Some(1.0)), (None, Some(2.0))]),
            "Charged to an API key, about: US$ 0.50. Estimate at API prices, with a subscription: US$ 1.00. \
             Unknown if charged or an estimate, at API prices: US$ 2.00."
        );
        assert_eq!(costs(&[(key, None), (None, None)]), "Charged to an API key, about: unknown.");
        assert_eq!(costs(&[(subscription, Some(1.0)), (None, Some(0.0))]), cost(subscription, Some(1.0)));
        assert_eq!((costs(&[]), costs(&[(None, Some(0.0))])), (cost(None, None), cost(None, Some(0.0))));
        assert_eq!(PaidBy::one([PaidBy::ApiKey, PaidBy::ApiKey]), key);
        assert_eq!((PaidBy::one([PaidBy::ApiKey, PaidBy::Subscription]), PaidBy::one([])), (None, None));
    }
}
