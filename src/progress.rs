//! What the agent is doing, one line for each use of a tool, while it works, and for how long anything else that takes
//! time has been going on. The events come from the sandbox, so nothing in them may command the terminal, and only the
//! tool and its target are shown: never a content.
use crate::layer::fake_agent;
use crate::task::REPO;
use crate::usage;
use serde_json::Value;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

/// Columns of a line, at most. The size of the window is not known.
const COLUMNS: usize = 80;
/// Between two lines about the same wait.
const EVERY: Duration = Duration::from_secs(30);
/// For a line that is being written when the wait ends. More than this, and the terminal is not taking any.
const LAST_LINE: Duration = Duration::from_millis(100);
pub(crate) const PREPARING: &str = "Preparing the sandbox";

/// Says from time to time, until it is dropped, what is going on and for how long. The lines come from a thread of their
/// own, which nothing waits for: a terminal that takes no text cannot hold what is going on.
pub(crate) struct Waiting {
    text: Arc<Mutex<String>>,
    /// Nothing is sent: closing it ends the thread.
    going_on: Option<Sender<()>>,
    /// Closed by the thread when it ends.
    ended: Receiver<()>,
}

impl Waiting {
    pub fn on(text: &str) -> Self {
        Self::start(text, None)
    }

    /// The same, when it is known how long it takes.
    pub fn up_to(total: Duration, text: &str) -> Self {
        Self::start(text, Some(total))
    }

    fn start(text: &str, total: Option<Duration>) -> Self {
        let (start, every) = (Instant::now(), every());
        let text = Arc::new(Mutex::new(text.to_string()));
        let ((going_on, over), (alive, ended)) = (channel::<()>(), channel::<()>());
        let latest = text.clone();
        // Without the thread there are no lines, and nothing else changes.
        let _ = thread::Builder::new().spawn(move || {
            let _alive = alive;
            while over.recv_timeout(every) == Err(RecvTimeoutError::Timeout) {
                let Ok(text) = latest.lock().map(|text| text.clone()) else { return };
                let (elapsed, time) = (start.elapsed(), |d: Duration| usage::time(d.as_secs()));
                let left = total.map(|t| format!(", {} left", time(t.saturating_sub(elapsed)))).unwrap_or_default();
                say!("{}", cut(&format!("{}  {}{left}", time(elapsed), clean(&text))));
            }
        });
        Self { text, going_on: Some(going_on), ended }
    }

    /// What the next lines say.
    pub fn now(&self, new: String) {
        if let Ok(mut text) = self.text.lock() {
            *text = new;
        }
    }
}

impl Drop for Waiting {
    fn drop(&mut self) {
        self.going_on.take();
        // So that no line comes after the result.
        let _ = self.ended.recv_timeout(LAST_LINE);
    }
}

/// Only the tests, which have a fake agent, make it shorter.
fn every() -> Duration {
    let set = std::env::var("GAIA_PROGRESS_MS").ok().filter(|_| fake_agent().is_some());
    set.and_then(|v| v.parse().ok()).map_or(EVERY, Duration::from_millis)
}

/// Shows what one event says that the agent does. `elapsed` is the time since the step began.
pub(crate) fn show(event: &str, elapsed: Duration) {
    let Ok(event) = serde_json::from_str::<Value>(event) else { return };
    if event["type"] != "assistant" {
        return;
    }
    let parts = event["message"]["content"].as_array().into_iter().flatten();
    for part in parts.filter(|p| p["type"].as_str().is_some_and(|kind| kind.ends_with("tool_use"))) {
        let line = format!("{}  {}", usage::time(elapsed.as_secs()), action(part));
        say!("{}", cut(line.trim_end()));
    }
}

/// The tool and its target, safe for the terminal. Of a tool that is not known, only the name: the rest may be a content.
pub(crate) fn action(part: &Value) -> String {
    let tool = part["name"].as_str().unwrap_or("unknown tool");
    let field = match tool {
        "Read" | "Edit" | "Write" => "file_path",
        "Bash" => "command",
        "Grep" | "Glob" => "pattern",
        "WebSearch" => "query",
        _ => return clean(tool),
    };
    let target = part["input"][field].as_str().unwrap_or_default();
    // The other lines of a command may be a file that it writes.
    let first = target.trim_start().split(['\n', '\r']).next().unwrap_or_default();
    let inside = first.strip_prefix(REPO).and_then(|path| path.strip_prefix('/')).filter(|_| field == "file_path");
    format!("{tool} {}", clean(inside.unwrap_or(first)))
}

/// Without what commands the terminal, changes the direction of the text or cannot be seen.
pub(crate) fn clean(text: &str) -> String {
    let invisible = |c: char| {
        matches!(c, '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{fff9}'..='\u{fffb}' | '\u{e0000}'..='\u{e0fff}')
    };
    text.replace('\t', " ").chars().filter(|c| !c.is_control() && !invisible(*c)).collect()
}

pub(crate) fn cut(line: &str) -> String {
    // No letter before U+1100 takes two columns. After it some take one, and counting two only cuts earlier.
    let width = |c: char| if c < '\u{1100}' { 1 } else { 2 };
    if line.chars().map(width).sum::<usize>() <= COLUMNS {
        return line.into();
    }
    let mut used = width('…');
    let fits = |c: &char| {
        used += width(*c);
        used <= COLUMNS
    };
    line.chars().take_while(fits).chain(['…']).collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_wait_has_a_line_every_30_seconds() {
        assert_eq!(super::every().as_secs(), 30);
    }
}
