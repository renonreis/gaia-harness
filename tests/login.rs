//! The GitHub token is the only login that `gaia` uses when there is one, and nobody else sees it.
mod common;
mod world;

use std::fs;
use std::path::Path;
use world::{CONTRACT, REPORT, World, answer};

const TOKEN: &str = "restricted-token-1";

/// Lets the real Git do everything, except leave the computer. Before that, it asks Git where it would go and with which
/// password, and writes it down.
const GIT: &str = r#"git=$(PATH=${PATH#*:} command -v git); W=$(cd "$(dirname "$0")/.."; pwd); args=(); options=(); server=
case "$*" in *restricted-token*) echo "$*" >> "$W/leaked" ;; esac
for a in "$@"; do
  case $a in
    https://*) server=1; url=$a; args+=("$W/origin.git") ;;
    fetch | push | ls-remote) [ -n "${command:-}" ] || { command=$a; options=("${args[@]}"); }; args+=("$a") ;;
    *) args+=("$a") ;;
  esac
done
[ -z "$server" ] || {
  "$git" "${options[@]}" ls-remote --get-url "$url"
  printf 'url=%s\n\n' "$url" | "$git" "${options[@]}" credential fill | grep password
  echo "$command allows ${GIT_ALLOW_PROTOCOL:-anything}"
} >> "$W/server"
[ -z "$server" ] || unset GIT_ALLOW_PROTOCOL
exec "$git" "${args[@]}""#;

/// `origin` uses SSH, and the person's configuration sends HTTPS through SSH and has a saved password.
fn world(name: &str) -> World {
    let w = World::new(name);
    w.program("git", GIT);
    w.program("ssh", "touch \"$(dirname \"$0\")/../ssh-used\"; exit 1");
    w.write(
        "gitconfig",
        "[url \"git@github.com:\"]\n insteadOf = https://github.com/\n insteadOf = https://x-access-token@github.com/\n\
         [credential]\n helper = \"!echo password=personal; :\"\n",
    );
    w.git("repo", &["remote", "set-url", "origin", "git@github.com:o/r.git"]);
    w.agent(&answer(CONTRACT), &format!("env > \"$W/agent-env\"; echo hello > hello.txt\n{}", answer(REPORT)));
    w
}

fn gaia(w: &World, variables: &[(&str, &str)]) -> (Option<i32>, String) {
    let mut c = w.command(&["run", "7"]);
    c.env("GIT_CONFIG_GLOBAL", w.path("gitconfig")).env("USER", "me").envs(variables.iter().copied());
    let output = common::run(&mut c, "");
    (output.status.code(), String::from_utf8([output.stdout, output.stderr].concat()).unwrap())
}

fn holds(folder: &Path, text: &str) -> bool {
    fs::read_dir(folder).unwrap().flatten().any(|e| {
        let path = e.path();
        if path.is_dir() {
            holds(&path, text)
        } else {
            String::from_utf8_lossy(&fs::read(&path).unwrap()).contains(text)
        }
    })
}

#[test]
fn with_a_token_nothing_uses_ssh_or_the_saved_password() {
    let w = world("login-token");
    w.write("bin/keychain", &format!("{TOKEN}\n"));
    let (code, text) = gaia(&w, &[]);
    assert_eq!(code, Some(0), "{text}");
    assert!(!w.path("ssh-used").exists());
    let server = w.read("server");
    for command in ["fetch", "ls-remote", "push"] {
        let expected = format!("https://x-access-token@github.com/o/r.git\npassword={TOKEN}\n{command} allows https\n");
        assert!(server.contains(&expected), "{command}: {server}");
    }
    assert!(!server.contains("git@") && !server.contains("personal"), "{server}");
    assert!(w.read("gh/tokens").lines().all(|t| t == TOKEN));
    assert_eq!(w.git("repo", &["remote", "get-url", "origin"]), "git@github.com:o/r.git");

    // Where it must not be: the output, an argument, the sandbox, the record, the logs, the project.
    assert!(!text.contains(TOKEN) && !w.path("leaked").exists(), "{text}");
    assert!(!w.read("agent-env").contains(TOKEN));
    assert!(!holds(&w.path("state"), TOKEN) && !holds(&w.path("repo"), TOKEN) && !holds(&w.path("origin.git"), TOKEN));
    assert!(!text.contains("your own GitHub login"), "{text}");
}

#[test]
fn a_token_from_the_environment_comes_first_and_stays_out_of_the_sandbox() {
    let w = world("login-environment");
    w.write("bin/keychain", "other");
    w.write("gh/expires", "2020-01-01 00:00:00 UTC");
    let (code, text) = gaia(&w, &[("GH_TOKEN", TOKEN)]);
    assert_eq!(code, Some(0), "{text}");
    assert!(w.read("gh/tokens").lines().all(|t| t == TOKEN));
    assert!(!w.read("agent-env").contains(TOKEN) && !holds(&w.path("state"), TOKEN));
    assert!(text.contains("the GitHub token expires on 2020-01-01"), "{text}");
}

#[test]
fn without_a_token_it_says_that_the_login_is_the_persons() {
    let w = world("login-none");
    // Git may call `ssh` here because it is the fake one, above.
    let (code, text) = gaia(&w, &[("GIT_ALLOW_PROTOCOL", "file:ssh")]);
    assert_eq!(code, Some(1), "{text}");
    assert!(text.contains("using your own GitHub login"), "{text}");
    assert!(w.path("ssh-used").exists(), "the control: this is how it goes without a token");
    assert!(!w.path("server").exists());
}
