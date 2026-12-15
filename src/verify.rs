//! The deterministic definition of done: the repository's own commands.
//!
//! When a check fails, the agent gets back only the lines that say what went
//! wrong, not the whole log.

use std::path::Path;
use std::process::Command;
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use anyhow::Result;
use regex::Regex;

use crate::process::{self, Finished};
use crate::runlog::unix_ms;

/// Ceiling of the errors sent back to the agent for one failed check.
const ERRORS_CAP_BYTES: usize = 4000;
/// Lines of one error block: the signal line and what follows it.
const BLOCK_MAX_LINES: usize = 14;
/// What is kept when no line looks like an error.
const TAIL_LINES: usize = 40;

#[derive(Debug, Clone, PartialEq)]
pub struct CheckResult {
    pub command: String,
    pub passed: bool,
    pub started_ms: u64,
    pub secs: f64,
    /// The compressed output of a failed check; empty when it passed.
    pub errors: String,
}

fn shell(dir: &Path, command: &str, timeout: Duration) -> Result<Finished> {
    let mut shell = Command::new("sh");
    shell.arg("-c").arg(command).current_dir(dir);
    process::run(&mut shell, timeout)
}

/// Runs the fix commands. They tidy up before the checks (a formatter, for
/// example), so a failure is not an error.
pub fn run_fixes(dir: &Path, fixes: &[String], timeout: Duration) {
    for fix in fixes {
        let _ = shell(dir, fix, timeout);
    }
}

/// Runs the checks in order and stops at the first that fails. One that takes
/// longer than `timeout` fails: the code under test may never end.
pub fn run_checks(dir: &Path, checks: &[String], timeout: Duration) -> Vec<CheckResult> {
    let mut results = Vec::new();
    for check in checks {
        let (started, started_ms) = (Instant::now(), unix_ms());
        let (passed, errors) = match shell(dir, check, timeout) {
            Ok(finished) if finished.success => (true, String::new()),
            Ok(finished) if finished.timed_out => {
                let secs = timeout.as_secs();
                let printed = compress(&finished.output);
                (
                    false,
                    format!("error: still running after {secs}s\n\n{printed}"),
                )
            }
            Ok(finished) => (false, compress(&finished.output)),
            Err(error) => (false, format!("could not run the command: {error}")),
        };
        results.push(CheckResult {
            command: check.clone(),
            passed,
            started_ms,
            secs: started.elapsed().as_secs_f64(),
            errors,
        });
        if !passed {
            break;
        }
    }
    results
}

static ANSI: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\x1b\[[0-9;?]*[A-Za-z]").expect("the escape pattern is valid"));

/// A line that says something went wrong, across the usual build and test
/// tools.
static SIGNAL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i:^\s*(?:error|warning|fatal)\b)",
        r"|(?i:\berror(?:\[[A-Z0-9]+\])?:)",
        r"|^---- .* ----$",
        r"|panicked at",
        r"|(?i:assertion)",
        r"|^failures:$",
        r"|test result: FAILED",
        r"|\bFAILED\b|\bFAIL\b|^not ok\b",
        r"|Traceback \(most recent call last\)",
        r"|^\s*(?:\S+ )?\S+:\d+(?::\d+)?: ",
    ))
    .expect("the signal pattern is valid")
});

/// Keeps the blocks of `output` that describe a failure: each line that
/// signals an error and the lines after it, up to a blank line. Repeated
/// blocks are kept once. Output with no such line keeps its tail.
pub fn compress(output: &str) -> String {
    let clean = ANSI.replace_all(output, "");
    let lines: Vec<&str> = clean.lines().map(str::trim_end).collect();

    let mut blocks: Vec<String> = Vec::new();
    let mut at = 0;
    while at < lines.len() {
        if !SIGNAL.is_match(lines[at]) {
            at += 1;
            continue;
        }
        let end = lines[at..]
            .iter()
            .take(BLOCK_MAX_LINES)
            .position(|line| line.is_empty())
            .map_or((at + BLOCK_MAX_LINES).min(lines.len()), |blank| at + blank);
        let block = lines[at..end].join("\n");
        if !blocks.contains(&block) {
            blocks.push(block);
        }
        at = end.max(at + 1);
    }

    let text = if blocks.is_empty() {
        let kept: Vec<&str> = lines.iter().copied().filter(|l| !l.is_empty()).collect();
        let from = kept.len().saturating_sub(TAIL_LINES);
        kept[from..].join("\n")
    } else {
        blocks.join("\n\n")
    };
    cap(&text)
}

fn cap(text: &str) -> String {
    if text.len() <= ERRORS_CAP_BYTES {
        return text.to_string();
    }
    let mut end = ERRORS_CAP_BYTES;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let shown = &text[..end];
    let hidden = text[end..].lines().count();
    format!("{shown}\n... ({hidden} more lines)")
}

#[cfg(test)]
mod tests {
    use super::*;

    const CARGO_TEST: &str = "\
   Compiling textkit v0.1.0 (/tmp/x)
    Finished `test` profile [unoptimized + debuginfo] target(s) in 0.31s
     Running unittests src/lib.rs (target/debug/deps/textkit-1)

running 2 tests
test stats::tests::chars_are_not_bytes ... ok
test wrap::tests::breaks_between_words ... ok

test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out

     Running tests/stats_lines.rs (target/debug/deps/stats_lines-2)

running 2 tests
test blank_lines_count ... ok
test empty_text_has_no_lines ... FAILED

failures:

---- empty_text_has_no_lines stdout ----

thread 'empty_text_has_no_lines' panicked at tests/stats_lines.rs:5:5:
assertion `left == right` failed
  left: 1
 right: 0
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace


failures:
    empty_text_has_no_lines

test result: FAILED. 1 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out

error: test failed, to rerun pass `--test stats_lines`
";

    #[test]
    fn a_failed_test_run_keeps_the_failure_and_drops_the_passing_noise() {
        let errors = compress(CARGO_TEST);
        assert!(errors.contains("test empty_text_has_no_lines ... FAILED"));
        assert!(errors.contains("panicked at tests/stats_lines.rs:5:5"));
        assert!(errors.contains("left: 1") && errors.contains("right: 0"));
        assert!(errors.contains("test result: FAILED. 1 passed; 1 failed"));
        assert!(!errors.contains("Compiling"), "{errors}");
        assert!(!errors.contains("chars_are_not_bytes"), "{errors}");
        assert!(errors.len() < CARGO_TEST.len() / 2, "{errors}");
    }

    #[test]
    fn a_compile_error_keeps_its_location_and_snippet() {
        let output = "\
   Compiling textkit v0.1.0 (/tmp/x)
\u{1b}[1m\u{1b}[38;5;9merror[E0425]\u{1b}[0m: cannot find function `slugify_max` in module `slug`
 --> tests/accept_slug_max.rs:1:20
  |
1 | use textkit::slug::slugify_max;
  |                    ^^^^^^^^^^^ not found in `slug`

error: could not compile `textkit` (test \"accept_slug_max\") due to 1 previous error
";
        let errors = compress(output);
        assert!(
            errors.starts_with("error[E0425]: cannot find function"),
            "{errors}"
        );
        assert!(errors.contains("--> tests/accept_slug_max.rs:1:20"));
        assert!(errors.contains("^^^^^^^^^^^ not found in `slug`"));
        assert!(!errors.contains('\u{1b}'));
    }

    #[test]
    fn a_repeated_block_is_kept_once() {
        let block = "error: unused variable `x`\n --> src/a.rs:1:1\n";
        let errors = compress(&format!("{block}\n{block}\n{block}"));
        assert_eq!(errors.matches("unused variable").count(), 1, "{errors}");
    }

    #[test]
    fn output_without_an_error_line_keeps_its_tail() {
        let output: String = (1..=100).map(|n| format!("step {n}\n")).collect();
        let errors = compress(&output);
        assert!(errors.starts_with("step 61\n") && errors.ends_with("step 100"));
    }

    #[test]
    fn long_errors_are_capped() {
        let output: String = (1..=2000)
            .map(|n| format!("error: problem number {n}\n\n"))
            .collect();
        let errors = compress(&output);
        assert!(errors.len() < ERRORS_CAP_BYTES + 60, "{}", errors.len());
        assert!(errors.contains("more lines)"));
    }

    #[test]
    fn checks_stop_at_the_first_failure() {
        let dir = tempfile::tempdir().unwrap();
        let checks = [
            "true".to_string(),
            "echo 'error: broken' >&2; exit 3".to_string(),
            "touch never-ran".to_string(),
        ];
        let results = run_checks(dir.path(), &checks, process::GRACE);

        assert_eq!(results.len(), 2);
        assert!(results[0].passed && results[0].errors.is_empty());
        assert!(!results[1].passed);
        assert_eq!(results[1].errors, "error: broken");
        assert!(!dir.path().join("never-ran").exists());
    }

    #[test]
    fn checks_and_fixes_run_inside_the_given_folder() {
        let dir = tempfile::tempdir().unwrap();
        run_fixes(
            dir.path(),
            &["echo fixed > note.txt".into(), "exit 1".into()],
            process::GRACE,
        );
        let results = run_checks(
            dir.path(),
            &["grep -q fixed note.txt".to_string()],
            process::GRACE,
        );
        assert!(results[0].passed);
    }
}
