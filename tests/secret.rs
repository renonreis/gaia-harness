//! The secret of the model: a subscription token, or an API key only when the person asks for it. This is the real layer,
//! with Docker, the Keychain and Claude Code replaced. Every value is made up.
mod common;
mod world;

use common::project;
use std::fs;
use std::process::Command;
use world::{CONTRACT, PASS, REPORT, World, answer};

const TOKEN: &str = "sk-ant-oat01-made-up";
const KEYS: [&str; 2] = ["sk-ant-api03-made-up", "sk-ant-usr-made-up"];
const AS_TOKEN: &str = "CLAUDE_CODE_OAUTH_TOKEN=[TOKEN] ANTHROPIC_API_KEY=unset";
const AS_KEY: &str = "CLAUDE_CODE_OAUTH_TOKEN=unset ANTHROPIC_API_KEY=[TOKEN]";

/// A Keychain with these items. Claude Code shows the secret it got and then reaches the usage limit.
fn world(name: &str, items: &[(&str, &str)]) -> World {
    let w = World::new(name);
    let dir = w.folder.0.display();
    for (item, secret) in items {
        w.write(&format!("items/{item}"), &format!("{secret}\n"));
    }
    w.program("security", &format!("while [ \"$1\" != -s ]; do shift; done; cat '{dir}/items/'\"$2\""));
    // It reads what Docker applied, and here there is nothing to complain about.
    w.program("jq", "cat > /dev/null");
    w.program(
        "docker",
        &format!(
            "echo \"$*\" >> '{dir}/docker'\ncase \"$*\" in\n*http_connect*) printf 403 ;;\n'network inspect'*) echo true ;;\n'info'*) echo 4 8589934592 ;;\n\
             *'exec claude'*) while [ \"$1\" != sh ]; do shift; done; exec \"$@\" ;;\n'exec -i'*) cat > /dev/null ;;\nesac"
        ),
    );
    w.program(
        "claude",
        r#"echo "CLAUDE_CODE_OAUTH_TOKEN=${CLAUDE_CODE_OAUTH_TOKEN-unset} ANTHROPIC_API_KEY=${ANTHROPIC_API_KEY-unset}"
echo "said $CLAUDE_CODE_OAUTH_TOKEN$ANTHROPIC_API_KEY on the error output" >&2
echo '{"type":"result","subtype":"success","is_error":true,"api_error_status":429,"total_cost_usd":0.5,"result":"limit"}'"#,
    );
    w
}

/// `gaia run` with these variables: what it said, and what Claude Code printed, as it was kept.
fn run(w: &World, variables: &[(&str, &str)]) -> (String, String) {
    let _ = fs::remove_dir_all(w.path("state"));
    let mut command = w.command(&["run", "7"]);
    command.env_remove("GAIA_LAYER").env_remove("GAIA_FAKE_AGENT");
    command.env("USER", "me").env("GAIA_DISK_FREE", "0").envs(variables.iter().copied());
    let output = common::run(&mut command, "");
    let text = String::from_utf8([output.stdout, output.stderr].concat()).unwrap();
    assert!(!output.status.success(), "{text}");
    let folder = w.runs(false).pop().unwrap();
    // Neither in what the person sees, nor in an argument, nor in the record, nor in any file of the run.
    let mut all = text.clone() + &w.read("docker") + &w.gaia(&["status", "7"]).1;
    for file in ["gaia.db", "gaia.db-wal"] {
        all += &String::from_utf8_lossy(&fs::read(w.path("state").join(file)).unwrap_or_default());
    }
    for file in fs::read_dir(&folder).unwrap() {
        all += &String::from_utf8_lossy(&fs::read(file.unwrap().path()).unwrap());
    }
    assert!(!all.contains("made-up"), "{all}");
    (text, fs::read_to_string(folder.join("events.jsonl")).unwrap())
}

#[test]
fn each_kind_of_secret_goes_in_its_own_variable_and_stays_out_of_the_logs() {
    let w = world("secret-kinds", &[("gaia-claude", TOKEN), ("a", KEYS[0]), ("b", KEYS[1]), ("other", TOKEN)]);
    for (item, expected) in [("a", AS_KEY), ("b", AS_KEY), ("other", AS_TOKEN)] {
        let (text, events) = run(&w, &[("GAIA_KEYCHAIN", item)]);
        assert!(events.starts_with(&format!("{expected}\nsaid [TOKEN] on")), "{item}: {events}\n{text}");
    }
    let (text, events) = run(&w, &[]);
    assert!(events.starts_with(AS_TOKEN), "without the variable: {events}\n{text}");
}

#[test]
fn a_key_that_was_not_asked_for_is_never_used() {
    for (i, key) in KEYS.iter().enumerate() {
        let w = world(&format!("secret-unasked-{i}"), &[("gaia-claude", key), ("asked", key)]);
        let file = w.path("items/asked").display().to_string();
        for (variables, reason) in [
            (vec![], "the Keychain item gaia-claude does not hold a subscription token"),
            (vec![("GAIA_KEYCHAIN", "")], "the Keychain item gaia-claude does not hold a subscription token"),
            (vec![("GAIA_TOKEN_FILE", &*file)], "GAIA_TOKEN_FILE does not hold a subscription token"),
            (vec![("GAIA_TOKEN_FILE", &*file), ("GAIA_KEYCHAIN", "asked")], "GAIA_TOKEN_FILE does not hold"),
            (vec![("GAIA_KEYCHAIN", "missing")], "no token: store it in the Keychain (service missing)"),
        ] {
            let (text, events) = run(&w, &variables);
            assert!(text.contains(reason), "{variables:?}: {text}");
            assert_eq!(events, "", "{variables:?}: Claude Code was called");
        }
    }
}

#[test]
fn settings_that_name_the_variable_of_the_secret_in_use_stop_the_agent_before_it_starts() {
    let w = world("secret-named", &[("gaia-claude", TOKEN), ("key", KEYS[0])]);
    let (token, key) = ("CLAUDE_CODE_OAUTH_TOKEN", "ANTHROPIC_API_KEY");
    let settings = |name: &str| format!(r#"{{"env":{{"{name}":"theirs"}}}}"#);
    for (variables, used, other, expected) in
        [(vec![], token, key, AS_TOKEN), (vec![("GAIA_KEYCHAIN", "key")], key, token, AS_KEY)]
    {
        // Also when the name is written in another way that means the same.
        let escaped = settings(&format!("\\u{:04x}{}", used.as_bytes()[0], &used[1..]));
        // A quote alone, as in a comment, changes where each text seems to start.
        for file in [settings(used), escaped, format!("// \"\n{}", settings(used))] {
            w.write("repo/.claude/settings.json", &file);
            let (text, events) = run(&w, &variables);
            assert_eq!(events, "", "{file}: Claude Code was called");
            let reason = format!(".claude/settings.json, which the change adds, names {used}");
            assert!(text.contains(&reason), "{file}: {text}");
            assert!(w.gaia(&["status", "7"]).1.contains("State: failed"), "{file}");
        }
        w.write("repo/.claude/settings.json", &settings(other));
        let (text, events) = run(&w, &variables);
        assert!(events.starts_with(expected), "the other variable gets in the way of nothing: {events}\n{text}");
    }
}

/// With a pull request open, starting over would open another one, so an adjustment is the way out.
#[test]
fn an_adjustment_gets_out_of_settings_that_name_the_variable_of_the_secret() {
    let w = world("secret-named-adjust", &[("gaia-claude", TOKEN)]);
    let adjust = ["correct", "7", "Also say bye", "--why", "it is polite", "--apply"];
    // CI fails, and the usage limit stops who would fix it.
    w.write("gh/checks", &PASS.replace("pass", "fail"));
    let limit =
        r#"echo '{"type":"result","subtype":"success","is_error":true,"api_error_status":429,"result":"limit"}'"#;
    let write = format!("if [ -e hello.txt ]; then {limit}; exit; fi\necho hello > hello.txt\n{}", answer(REPORT));
    w.agent(&answer(CONTRACT), &write);
    let (_, text) = w.gaia(&["run", "7"]);
    let status = w.gaia(&["status", "7"]).1;
    assert!(status.contains("State: paused (fix)") && status.contains("Pull request: "), "{status}\n{text}");

    let real = || {
        let mut command = w.command(&["run", "7"]);
        command.env_remove("GAIA_FAKE_AGENT").env("USER", "me").env("GAIA_DISK_FREE", "0");
        command.env_remove("GAIA_LAYER");
        common::run(&mut command, "")
    };
    // Another failure is still for `gaia run` to continue.
    fs::rename(w.path("items/gaia-claude"), w.path("items/away")).unwrap();
    real();
    let status = w.gaia(&["status", "7"]).1;
    assert!(status.contains("State: failed (fix)") && status.contains("no token"), "{status}");
    let (code, text) = w.gaia(&adjust);
    assert!(code == Some(3) && text.contains("is still failed. Continue it first: gaia run 7"), "{text}");

    fs::rename(w.path("items/away"), w.path("items/gaia-claude")).unwrap();
    w.write("repo/.claude/settings.json", r#"{"env":{"CLAUDE_CODE_OAUTH_TOKEN":"theirs"}}"#);
    real();
    let status = w.gaia(&["status", "7"]).1;
    assert!(status.contains("State: failed (fix)") && status.contains("names CLAUDE_CODE_OAUTH_TOKEN"), "{status}");
    fs::remove_dir_all(w.path("repo/.claude")).unwrap();

    w.write("gh/checks", PASS);
    let contract = CONTRACT.replace(r#"["hello.txt"]"#, r#"["bye.txt"]"#);
    w.agent(&answer(&contract), &format!("echo bye > bye.txt\n{}", answer(&REPORT.replace("say hello", "say bye"))));
    let (code, text) = w.gaia(&adjust);
    assert_eq!(code, Some(0), "{text}");
    assert_eq!(w.branches().lines().count(), 2, "the same pull request");
}

#[test]
fn a_token_file_still_comes_before_the_keychain_item() {
    let w = world("secret-file", &[("asked", KEYS[0]), ("file", TOKEN)]);
    let file = w.path("items/file").display().to_string();
    let (text, events) = run(&w, &[("GAIA_TOKEN_FILE", &file), ("GAIA_KEYCHAIN", "asked")]);
    assert!(events.starts_with(AS_TOKEN), "{events}\n{text}");
}

#[test]
fn a_change_with_the_secret_is_refused() {
    let w = world("secret-change", &[("token", TOKEN), ("a", KEYS[0]), ("b", KEYS[1])]);
    let path = format!("{}:{}", w.path("bin").display(), std::env::var("PATH").unwrap());
    for (item, secret) in [("token", TOKEN), ("a", KEYS[0]), ("b", KEYS[1])] {
        for (change, refused) in [(format!("+key = {secret}\n"), true), ("+key = other\n".into(), false)] {
            w.write("change.diff", &change);
            let mut command = Command::new("bash");
            command.args(["-c", r#". "$0" && has_token "$1""#]).arg(project().join("sandbox/lib.sh"));
            command.arg(w.path("change.diff")).env("PATH", &path).env("USER", "me").env("GAIA_KEYCHAIN", item);
            command.env_remove("GAIA_TOKEN_FILE");
            assert_eq!(command.status().unwrap().success(), refused, "{item}: {change}");
        }
    }
}

#[test]
fn each_step_keeps_the_kind_of_the_secret_that_was_handed_over() {
    let w = world("secret-paid", &[("gaia-claude", TOKEN), ("key", KEYS[0]), ("token", TOKEN)]);
    let file = w.path("items/token").display().to_string();
    let estimate = "Estimate at API prices, with a subscription: US$ 0.50.";
    for (variables, kind, cost) in [
        (vec![], "subscription", estimate),
        (vec![("GAIA_KEYCHAIN", "key")], "api_key", "Charged to an API key, about: US$ 0.50."),
        (vec![("GAIA_KEYCHAIN", "token")], "subscription", estimate),
        (vec![("GAIA_KEYCHAIN", "key"), ("GAIA_TOKEN_FILE", &*file)], "subscription", estimate),
    ] {
        let (text, _) = run(&w, &variables);
        assert!(text.contains("the usage limit was reached") && text.contains(cost), "{variables:?}: {text}");
        let (_, status) = w.gaia(&["status", "7"]);
        assert_eq!(status.matches(cost).count(), 2, "the step and the total, {variables:?}: {status}");
        let record = rusqlite::Connection::open(w.path("state/gaia.db")).unwrap();
        let kept: String = record.query_row("SELECT paid_by FROM steps", [], |r| r.get(0)).unwrap();
        assert_eq!(kept, kind, "{variables:?}");
    }
}

#[test]
fn the_files_of_the_real_layer_are_only_for_the_owner() {
    use std::os::unix::fs::MetadataExt;
    let w = world("secret-private", &[("gaia-claude", TOKEN)]);
    // Only this command: the next one would correct what this one left open.
    let mut command = w.command(&["run", "7"]);
    command.env_remove("GAIA_LAYER").env_remove("GAIA_FAKE_AGENT").env("USER", "me").env("GAIA_DISK_FREE", "0");
    common::run(&mut command, "");
    let run = w.runs(false).pop().unwrap();
    for path in
        [run.join("paid-by"), w.path("state/layer"), w.path("state/layer/lib.sh"), w.path("state/layer/squid.conf")]
    {
        let mode = fs::metadata(&path).unwrap().mode();
        assert_eq!(mode & 0o077, 0, "{}", path.display());
    }
}
