//! What the agent is doing, one line for each use of a tool, while it works. The events come from the sandbox, so
//! nothing in them may command the terminal, and only the tool and its target are shown: never a content.
use crate::task::REPO;
use crate::usage;
use serde_json::Value;
use std::time::Duration;

/// Columns of a line, at most. The size of the window is not known.
const COLUMNS: usize = 80;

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

/// The tool and its target. Of a tool that is not known, only the name: the rest may be a content.
fn action(part: &Value) -> String {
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
fn clean(text: &str) -> String {
    let invisible = |c: char| {
        matches!(c, '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{fff9}'..='\u{fffb}' | '\u{e0000}'..='\u{e0fff}')
    };
    text.replace('\t', " ").chars().filter(|c| !c.is_control() && !invisible(*c)).collect()
}

fn cut(line: &str) -> String {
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
