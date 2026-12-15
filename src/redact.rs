//! Removes secrets from text before it is written to a log.
//!
//! This is the first of two layers; the telemetry collector redacts again.
//! Only what is stored is redacted: what the agent reads is left whole.

use std::sync::LazyLock;

use regex::{Captures, Regex};
use serde_json::Value;

const MARK: &str = "[REDACTED]";

/// Tokens that are secrets by their shape alone.
static SHAPED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"sk-[A-Za-z0-9_\-]{20,}",
        r"|gh[pousr]_[A-Za-z0-9]{20,}",
        r"|github_pat_[A-Za-z0-9_]{20,}",
        r"|AKIA[0-9A-Z]{16}",
        r"|xox[abprs]-[A-Za-z0-9\-]{10,}",
        r"|-----BEGIN [A-Z ]*PRIVATE KEY-----[\s\S]*?-----END [A-Z ]*PRIVATE KEY-----",
        r"|(?i:bearer)\s+[A-Za-z0-9._~+/=\-]{16,}",
    ))
    .expect("the secret pattern is valid")
});

/// `name = value` where the name says it is a secret. The value is judged
/// in code, since a name like `max_tokens` is not one.
static ASSIGNED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?i)\b([a-z0-9_.\-]*(?:password|passwd|secret|token|api[_\-]?key)[a-z0-9_.\-]*["']?\s*[:=]\s*["']?)([A-Za-z0-9+/_=.\-]{12,})"#,
    )
    .expect("the assignment pattern is valid")
});

/// Whether a name, such as that of an environment variable, says that what it
/// holds is a secret.
pub fn names_a_secret(name: &str) -> bool {
    static NAMES: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?i)(?:^|_)(?:password|passwd|secrets?|token|credentials?|api_?key|(?:access|private|secret)_key)(?:_|$)",
        )
        .expect("the name pattern is valid")
    });
    NAMES.is_match(name)
}

/// The secrets in `text` that are beyond doubt, for decisions and not for
/// hiding: stricter than [`redact`], which may remove too much at no cost.
pub fn secrets(text: &str) -> Vec<&str> {
    let mixed = |found: &str| {
        found.chars().any(|c| c.is_ascii_digit()) && found.chars().any(|c| c.is_ascii_alphabetic())
    };
    SHAPED
        .find_iter(text)
        .filter(|found| {
            let before = text[..found.start()].chars().next_back();
            mixed(found.as_str()) && !before.is_some_and(|c| c.is_alphanumeric() || c == '-')
        })
        .map(|found| found.as_str())
        .collect()
}

pub fn redact(text: &str) -> String {
    let shaped = SHAPED.replace_all(text, MARK);
    ASSIGNED
        .replace_all(&shaped, |hit: &Captures| {
            let value = &hit[2];
            let random_looking = value.chars().any(|c| c.is_ascii_digit())
                && value.chars().any(|c| c.is_ascii_alphabetic());
            if random_looking {
                format!("{}{MARK}", &hit[1])
            } else {
                hit[0].to_string()
            }
        })
        .into_owned()
}

/// Redacts every string inside a JSON value, keys included in objects' values
/// only: keys are names written by Gaia itself.
pub fn redact_value(value: &mut Value) {
    match value {
        Value::String(text) => *text = redact(text),
        Value::Array(items) => items.iter_mut().for_each(redact_value),
        Value::Object(fields) => fields.values_mut().for_each(redact_value),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::fake_secret;
    use serde_json::json;

    #[test]
    fn tokens_with_a_known_shape_are_removed() {
        for secret in [
            fake_secret("sk-ant-api03-", 28),
            fake_secret("ghp_", 36),
            fake_secret("github_pat_", 36),
            fake_secret("AKIA", 16).to_uppercase(),
            fake_secret("xoxb-", 20),
        ] {
            let line = format!("export KEY={secret} # note");
            let clean = redact(&line);
            assert!(!clean.contains(&secret), "{clean}");
            assert!(clean.contains(MARK) && clean.ends_with("# note"), "{clean}");
        }
    }

    #[test]
    fn a_private_key_block_is_removed_whole() {
        let kind = "OPENSSH PRIVATE KEY";
        let body = fake_secret("", 32);
        let text =
            format!("before\n-----BEGIN {kind}-----\n{body}\n{body}\n-----END {kind}-----\nafter");
        assert_eq!(redact(&text), format!("before\n{MARK}\nafter"));
    }

    #[test]
    fn a_bearer_header_keeps_only_its_name() {
        let token = fake_secret("", 24);
        let clean = redact(&format!("Authorization: Bearer {token}"));
        assert_eq!(clean, format!("Authorization: {MARK}"));
    }

    #[test]
    fn a_value_assigned_to_a_secret_name_is_removed() {
        let value = fake_secret("", 16);
        assert_eq!(
            redact(&format!("DB_PASSWORD={value}")),
            format!("DB_PASSWORD={MARK}")
        );
        assert_eq!(
            redact(&format!(r#""api_key": "{value}""#)),
            format!(r#""api_key": "{MARK}""#)
        );
    }

    #[test]
    fn code_that_only_mentions_tokens_is_left_alone() {
        for line in [
            "max_tokens = 4096",
            "let tokens: Tokens = Tokens::default();",
            "token_count: usize,",
            "password = settings.password_from_env()",
            "error[E0425]: cannot find value `secret` in this scope",
        ] {
            assert_eq!(redact(line), line);
        }
    }

    #[test]
    fn only_what_is_surely_a_secret_counts_as_one() {
        let key = fake_secret("ghp_", 36);
        assert_eq!(secrets(&format!("token: {key}\n")), [key.as_str()]);
        for harmless in [
            "task-management-system-overview-2",
            "sk-loading-indicator-wrapper",
            "bearer authentication-mechanisms",
        ] {
            assert!(secrets(harmless).is_empty(), "{harmless}");
        }
    }

    #[test]
    fn a_variable_is_secret_by_its_name() {
        for name in [
            "GITHUB_TOKEN",
            "AWS_SECRET_ACCESS_KEY",
            "DB_PASSWORD",
            "OPENAI_API_KEY",
        ] {
            assert!(names_a_secret(name), "{name}");
        }
        for name in ["PATH", "MAX_TOKENS", "KEYBOARD", "TOKENIZERS_PARALLELISM"] {
            assert!(!names_a_secret(name), "{name}");
        }
    }

    #[test]
    fn every_string_in_a_json_value_is_redacted() {
        let secret = fake_secret("", 20);
        let mut event = json!({
            "command": format!("curl -H 'Authorization: Bearer {secret}'"),
            "nested": [{"note": format!("token={secret}")}, 3, null],
        });
        redact_value(&mut event);
        let text = event.to_string();
        assert!(!text.contains(&secret), "{text}");
        assert_eq!(text.matches(MARK).count(), 2, "{text}");
        assert_eq!(event["nested"][1], 3);
    }
}
