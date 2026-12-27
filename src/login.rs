//! The GitHub token, restricted to the repositories the person chose. Only `gh` and the Git commands that reach GitHub
//! receive it, in an environment variable: never in an argument, a log, the record or a sandbox.
use crate::{Result, cmd};
use std::process::Command;
use std::sync::OnceLock;
use std::{env, fs};

/// Names that `gh` accepts. Whoever called `gaia` may have set them, and no other program needs to see them.
pub const VARIABLES: [&str; 4] = ["GH_TOKEN", "GITHUB_TOKEN", "GH_ENTERPRISE_TOKEN", "GITHUB_ENTERPRISE_TOKEN"];

/// Days left when the warnings start.
const SOON: i64 = 14;

/// Without a token, `gh` and Git use the person's own login.
pub fn token() -> Option<&'static str> {
    static TOKEN: OnceLock<Option<String>> = OnceLock::new();
    TOKEN.get_or_init(read).as_deref()
}

fn read() -> Option<String> {
    let set = VARIABLES[..2].iter().find_map(|name| env::var(name).ok().filter(|v| !v.trim().is_empty()));
    let file = || env::var_os("GAIA_GITHUB_TOKEN_FILE").and_then(|path| fs::read_to_string(path).ok());
    let text = set.or_else(file).or_else(keychain)?;
    Some(text.trim().to_string()).filter(|t| !t.is_empty())
}

fn keychain() -> Option<String> {
    let mut c = cmd::new("security");
    c.args(["find-generic-password", "-s", "gaia-github", "-w"]);
    if let Some(user) = env::var_os("USER") {
        c.arg("-a").arg(user);
    }
    // Other systems do not have this program.
    let output = c.output().ok().filter(|o| o.status.success())?;
    String::from_utf8(output.stdout).ok()
}

/// The arguments and the environment that make Git reach this repository with the token and nothing else: over HTTPS,
/// without the SSH key or the saved passwords. Neither `origin` nor the person's configuration changes.
pub fn git(command: &mut Command, token: &str, url: &str) {
    // The last word is of the command line: an empty list of helpers drops the ones configured before.
    let helper = r#"!f() { [ "$1" != get ] || { echo username=x-access-token; echo "password=$GH_TOKEN"; }; }; f"#;
    for option in ["credential.helper=", &format!("credential.helper={helper}"), "http.extraHeader="] {
        command.args(["-c", option]);
    }
    // A rule that turns HTTPS into SSH loses to a longer one, and this one is the whole address.
    for rule in ["insteadOf", "pushInsteadOf"] {
        command.args(["-c", &format!("url.{url}.{rule}={url}")]);
    }
    command.env("GH_TOKEN", token).env("GIT_ALLOW_PROTOCOL", "https").env("GIT_TERMINAL_PROMPT", "0");
}

/// The user in the address is not a secret. With it, a password saved for another user in `.netrc` is not used.
pub fn url(repository: &str) -> String {
    format!("https://x-access-token@github.com/{repository}.git")
}

/// What the person should know about the login, if anything. `answer` is a response from GitHub, headers first.
pub fn warning(answer: &str, today: i64) -> Option<String> {
    let value = answer.lines().take_while(|l| !l.trim().is_empty()).find_map(|l| {
        let (name, value) = l.split_once(':')?;
        name.eq_ignore_ascii_case("github-authentication-token-expiration").then(|| value.trim())
    })?;
    let date = value.split_whitespace().next()?;
    let mut parts = date.splitn(3, '-').map(|p| p.parse::<i64>().ok());
    let left = days(parts.next()??, parts.next()??, parts.next()??) - today;
    (left <= SOON)
        .then(|| format!("the GitHub token expires on {date}, in {left} day(s). See the runbook to change it"))
}

/// Today, in days since 1970.
pub fn today() -> Result<i64> {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?;
    Ok((now.as_secs() / 86_400) as i64)
}

/// Days since 1970. The year starts in March, so that the leap day is the last one.
fn days(year: i64, month: i64, day: i64) -> i64 {
    let (year, month) = if month > 2 { (year, month - 3) } else { (year - 1, month + 9) };
    year * 365 + year / 4 - year / 100 + year / 400 + (month * 153 + 2) / 5 + day - 719_469
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warns_only_when_the_token_is_about_to_expire() {
        assert_eq!((days(1970, 1, 1), days(2000, 3, 1), days(2027, 3, 26)), (0, 11_017, 20_903));
        let answer =
            |date: &str| format!("HTTP/2.0 200 OK\r\nGithub-Authentication-Token-Expiration: {date}\r\n\r\n{{}}");
        let today = days(2027, 3, 12);
        let soon = warning(&answer("2027-03-26 23:59:59 UTC"), today).unwrap();
        assert!(soon.contains("2027-03-26, in 14 day(s)"), "{soon}");
        assert_eq!(warning(&answer("2027-03-27 00:00:00 -0300"), today), None);
        assert_eq!(warning("HTTP/2.0 200 OK\r\n\r\n", today), None, "a token may not expire");
    }
}
