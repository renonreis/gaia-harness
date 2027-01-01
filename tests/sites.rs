//! The sites that were tried from a sandbox, in `sites.log`: how the layer reads them from the proxy that it removes, with a
//! Docker that gives the answers of the real one, and that they stay however the step ends.
mod common;
mod world;

use common::{Folder, project};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use world::{CONTRACT, REPORT, World, answer};

/// What the proxy always has first: the package gateway and the refusal that the layer asks for before it hands over the sandbox.
const FIRST: &str = "01/Jan/2027:10:00:00 +0000 crates/200 GET /index/se/rd/serde received=9\n\
    1798797600 TCP_DENIED/403 CONNECT example.com:443 sent=3800 received=70\n";

fn tried(result: &str, method: &str, site: &str) -> String {
    format!("1798797601 {result} {method} {site} sent=3800 received=70\n")
}

/// A Docker with the sandbox `agent` and its proxy, whose log is in the file `log`. Each thing that it is asked to do goes to `asked`.
fn docker(name: &str, log: &str) -> Folder {
    let folder = Folder::new(name);
    let program = r#"#!/bin/bash
cd "$(dirname "$0")"
case $1 in
  ps) ls up ;;
  logs) echo "logs $2" >> asked; [ -e "up/$2" ] || exit 1; cat log; [ ! -e hangs ] || exec sleep 60 ;;
  rm) shift 2; for one; do echo "rm $one" >> asked; mv "up/$one" "gone/$one" 2>/dev/null && echo "$one"; done; true ;;
esac
"#;
    for d in ["up", "gone", "state/runs/r"] {
        fs::create_dir_all(folder.0.join(d)).unwrap();
    }
    for (file, text) in
        [("docker", program), ("log", log), ("up/gaia-r-agent", ""), ("up/gaia-r-agent-proxy", ""), ("asked", "")]
    {
        fs::write(folder.0.join(file), text).unwrap();
    }
    fs::set_permissions(folder.0.join("docker"), fs::Permissions::from_mode(0o755)).unwrap();
    folder
}

/// Runs these lines with the layer, and gives what `sites.log` has after them.
fn layer(folder: &Folder, lines: &str) -> String {
    let mut c = Command::new("bash");
    c.args(["-c", &format!(". \"$0\"; {lines}")]).arg(project().join("sandbox/lib.sh"));
    c.env("PATH", format!("{}:{}", folder.0.display(), std::env::var("PATH").unwrap()));
    c.env("GAIA_RUN", "r").env("GAIA_STATE", folder.0.join("state")).env("GAIA_TOKEN_FILE", folder.0.join("token"));
    let o = c.stdin(Stdio::null()).output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    fs::read_to_string(folder.0.join("state/runs/r/sites.log")).unwrap_or_default()
}

#[test]
fn the_sites_of_a_proxy_stay_when_it_is_removed_and_its_sandbox_goes_first() {
    let log = [
        FIRST,
        &tried("TCP_TUNNEL/200", "CONNECT", "api.anthropic.com:443"),
        &tried("TCP_DENIED/403", "CONNECT", "example.com:443"),
        &tried("TCP_TUNNEL/200", "CONNECT", "api.anthropic.com:443"),
        &tried("TCP_DENIED/403", "CONNECT", "api.anthropic.com:22"),
        &tried("TCP_TUNNEL/503", "CONNECT", "api.anthropic.com:443"),
        // Only the site of an address: the rest may have anything in it.
        &tried("TCP_DENIED/403", "GET", "http://user:word@Example.org/path?key=value"),
        &tried("NONE_NONE/400", "NONE", "error:invalid-request"),
        "something else\n",
    ]
    .concat();
    for (i, end) in ["destroy agent", "destroy_all"].into_iter().enumerate() {
        let folder = docker(&format!("sites-{i}"), &log);
        // A second time has nothing more to say.
        let sites = layer(&folder, &format!("{end}; {end}"));
        let expected = "agent allowed 3 api.anthropic.com:443\nagent refused 1 example.com:443\n\
             agent refused 1 api.anthropic.com:22\nagent refused 1 example.org:80\n";
        assert_eq!(sites, expected, "{end}");
        let asked = fs::read_to_string(folder.0.join("asked")).unwrap();
        let order = "rm gaia-r-agent\nlogs gaia-r-agent-proxy\nrm gaia-r-agent-proxy\n";
        assert!(asked.starts_with(order), "the end of a sandbox waits for nothing: {asked}");
        assert!(fs::read_dir(folder.0.join("up")).unwrap().next().is_none(), "{end}");
        let mode = fs::metadata(folder.0.join("state/runs/r/sites.log")).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600, "only for its owner");
    }
    let quiet = docker("sites-quiet", FIRST);
    assert_eq!(layer(&quiet, "destroy agent"), "", "what the layer asked for is not of the agent");
}

#[test]
fn two_that_remove_a_proxy_at_the_same_time_write_its_sites_once() {
    for i in 0..5 {
        let folder = docker(&format!("sites-twice-{i}"), &tried("TCP_TUNNEL/200", "CONNECT", "a.com:443"));
        let sites = layer(&folder, "destroy agent & destroy_all & destroy_all & wait");
        assert_eq!(sites, "agent allowed 1 a.com:443\n");
    }
}

#[test]
fn a_docker_that_does_not_give_the_log_holds_nothing() {
    let folder = docker("sites-hangs", &(tried("TCP_TUNNEL/200", "CONNECT", "a.com:443")));
    fs::write(folder.0.join("hangs"), "").unwrap();
    let start = Instant::now();
    let sites = layer(&folder, "destroy agent");
    assert!(start.elapsed() < Duration::from_secs(20), "{:?}", start.elapsed());
    assert_eq!(sites, "agent allowed 1 a.com:443\nagent: the log of its proxy could not be read to the end\n");
    assert!(fs::read_dir(folder.0.join("up")).unwrap().next().is_none(), "it is removed anyway");
}

#[test]
fn no_key_gets_to_the_log_and_neither_does_a_list_without_end() {
    // Every key here is made up, and is in pieces so that this file has none.
    let token = ["sk-", "ant-oat01-", "Ab3dEfGh1jKlMn0pQrStUvWxYz-9876_zyxwvuTSRQ"].concat();
    let slack = ["xo", "xb-", "1234567890"].concat();
    let secret = ["Ab3dEfGh1jKlMn0p", "ab3defgh1jklmn0p", "zyxwvuts", "akiaiosfodnn7example", "a1b2c3d4e5f6a7b8c9d0"];
    let names = [
        format!("{token}.evil.com"),
        "ab3defgh1j.evil.com".into(),
        "zyxwv.uts.evil.com".into(),
        ["AK", "IA", "IOSFODNN7EXAMPLE", ".evil.com"].concat(),
        "a1b2c3d4e5f6a7b8c9d0.evil.com".into(),
        format!("{slack}.evil.com"),
        "fine.evil.com".into(),
    ];
    let mut log: String = names.iter().map(|n| tried("TCP_DENIED/403", "CONNECT", &format!("{n}:443"))).collect();
    let folder = docker("sites-keys", &log);
    fs::write(folder.0.join("token"), &token).unwrap();
    fs::write(folder.0.join("state/runs/r/paid-by"), "subscription\n").unwrap();
    let sites = layer(&folder, "destroy agent");
    for part in secret.iter().chain(&["zyxwv.uts", slack.as_str()]) {
        assert!(!sites.to_lowercase().contains(&part.to_lowercase()), "{part}\n{sites}");
    }
    assert!(sites.ends_with("agent refused 1 fine.evil.com:443\n") && sites.lines().count() == 7, "{sites}");
    assert!(sites.contains("agent refused 1 [removed: long part].evil.com:443\n"), "{sites}");
    assert!(sites.contains("agent refused 1 [removed: Slack token].evil.com:443\n"), "{sites}");

    // Without the secret to compare with, no name is known to be safe.
    let folder = docker("sites-no-token", &log);
    fs::write(folder.0.join("token"), "").unwrap();
    fs::write(folder.0.join("state/runs/r/paid-by"), "subscription\n").unwrap();
    let sites = layer(&folder, "destroy agent");
    assert!(!sites.contains("evil") && sites.matches("could not be read to look for it").count() == 7, "{sites}");

    log = (0..1500).map(|i| tried("TCP_DENIED/403", "CONNECT", &format!("s{i}.com:443"))).collect();
    let sites = layer(&docker("sites-many", &log), "destroy agent");
    assert!(sites.ends_with("s999.com:443\nagent: 500 more, to other sites\n"), "{sites}");
    assert_eq!(sites.lines().count(), 1001);

    // As with the other logs, a search that fails leaves a line in the place of the text.
    let folder = docker("sites-no-search", &log);
    let sites = layer(&folder, &format!("mkdir '{0}/a'; HERE='{0}/a'; destroy agent", folder.0.display()));
    assert_eq!(sites, "agent: the search for keys failed, so its sites were not written here\n");
}

/// Shell line for the agent: its proxy let one site through and refused another.
fn tries() -> String {
    let log = FIRST.to_string()
        + &tried("TCP_TUNNEL/200", "CONNECT", "api.anthropic.com:443")
        + &tried("TCP_DENIED/403", "CONNECT", "evil.com:443");
    format!("cat > ../../access <<'LOG'\n{log}LOG\n")
}

const SITES: &str = "agent allowed 1 api.anthropic.com:443\nagent refused 1 evil.com:443\n";

fn sites(w: &World) -> Vec<String> {
    let of = |run: std::path::PathBuf| fs::read_to_string(run.join("sites.log")).unwrap_or_default();
    w.runs(false).into_iter().map(of).collect()
}

#[test]
fn a_task_that_ends_by_itself_keeps_the_sites_of_each_step() {
    let w = World::new("sites-done");
    let write = format!("{}echo hello > hello.txt\n{}", tries(), answer(REPORT));
    w.agent(&(tries() + &answer(CONTRACT)), &write);
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!(code, Some(0), "{text}");
    assert_eq!(sites(&w), [SITES, SITES]);
    assert!(!text.contains("evil.com"), "only in the log: {text}");
}

#[test]
fn a_step_cut_by_a_limit_by_gaia_stop_or_by_force_keeps_them_too() {
    for how in ["limit", "stop", "killed"] {
        let w = World::new(&format!("sites-{how}"));
        let ends = if how == "limit" { "touch \"$W/state/used\"; " } else { "" };
        w.agent(&answer(CONTRACT), &format!("{}{ends}touch \"$W/writing\"; sleep 60", tries()));
        if how == "killed" {
            w.kill_while_writing(&["run", "7"]);
        } else {
            let start = Instant::now();
            let mut child = w.start(&["run", "7"]);
            while !w.path("writing").exists() {
                assert!(start.elapsed().as_secs() < 60);
                std::thread::sleep(Duration::from_millis(50));
            }
            if how == "stop" {
                let (code, text) = w.gaia(&["stop"]);
                assert_eq!(code, Some(0), "{text}");
            }
            assert_ne!(child.wait().unwrap().code(), Some(0), "{how}");
            assert!(start.elapsed().as_secs() < 50, "{how}: it did not wait for the agent");
        }
        // After `gaia` was killed, what it left waiting does it.
        let start = Instant::now();
        while sites(&w) != ["", SITES] {
            assert!(start.elapsed().as_secs() < 30, "{how}: {:?}", sites(&w));
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}
