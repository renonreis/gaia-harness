//! What each sandbox uses of this computer: how the layer reads it, with a Docker that gives the answers of the real one,
//! and how `gaia` records and shows it.
mod common;
mod world;

use common::{Folder, project};
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};
use world::{CONTRACT, REPORT, World, answer};

const RUN: [&str; 2] = ["run", "7"];

fn plain(body: &str) -> String {
    format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}", body.len())
}

/// In two pieces, as Docker sends what is long.
fn pieces(body: &str) -> String {
    let (a, b) = body.split_at(body.len() / 2);
    format!(
        "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n{a}\r\n{:x}\r\n{b}\r\n0\r\n\r\n",
        a.len(),
        b.len()
    )
}

/// The socket of Docker. The connection stays open after each answer, and the first request gets none.
fn docker(mut client: UnixStream, number: usize) {
    let mut line = String::new();
    BufReader::new(client.try_clone().unwrap()).read_line(&mut line).unwrap();
    let path = line.split(' ').nth(1).unwrap_or_default();
    let stats = |cpu: &str, memory: &str| {
        format!(r#"{{"cpu_stats":{{"cpu_usage":{{"total_usage":{cpu}}}}},"memory_stats":{memory}}}"#)
    };
    let answer = match path {
        _ if number == 0 => String::new(),
        // Only the ones of this run.
        "/containers/json?filters=%7B%22label%22%3A%5B%22gaia%3Dr%22%5D%7D" => pieces(
            r#"[{"Id":"a1","Names":["/gaia-r-agent"]},{"Id":"b2","Names":["/gaia-r-agent-proxy"]},
                {"Id":"c3","Names":["/gaia-r-gone"]},{"Id":"d4","Names":["/gaia-r-ending"]}]"#,
        ),
        "/containers/a1/stats?stream=false&one-shot=true" => {
            pieces(&stats("5000000000", r#"{"usage":900,"stats":{"inactive_file":300}}"#))
        }
        "/containers/b2/stats?stream=false&one-shot=true" => plain(&stats("7", r#"{"usage":50,"stats":{}}"#)),
        "/containers/b2/json?size=1" => plain(r#"{"SizeRw":0}"#),
        "/containers/d4/stats?stream=false&one-shot=true" => plain(&stats("0", "{}")),
        _ => "HTTP/1.1 404 Not Found\r\nContent-Length: 2\r\n\r\n{}".into(),
    };
    let _ = client.write_all(answer.as_bytes());
    // Until the other side is done.
    let _ = client.read(&mut [0; 999]);
}

#[test]
fn the_layer_reads_from_outside_and_starts_nothing_in_a_sandbox() {
    // As in a checkout with a long path. The one of a socket has at most about 100 characters, so it stays out of there.
    let folder = Folder::new(&format!("measure-layer-{}", "long".repeat(40)));
    let short = Folder(format!("/tmp/gaia-{}", std::process::id()).into());
    fs::create_dir(&short.0).unwrap();
    let (socket, called) = (short.0.join("s"), folder.0.join("called"));
    let program = format!(
        "#!/bin/bash\necho \"$*\" >> '{}'\n[ \"$1 $2\" = 'context inspect' ] && echo 'unix://{}'\n",
        called.display(),
        socket.display()
    );
    fs::write(folder.0.join("docker"), program).unwrap();
    fs::set_permissions(folder.0.join("docker"), fs::Permissions::from_mode(0o755)).unwrap();
    let server = UnixListener::bind(&socket).unwrap();
    static REQUESTS: AtomicUsize = AtomicUsize::new(0);
    thread::spawn(move || {
        for client in server.incoming().flatten() {
            thread::spawn(|| docker(client, REQUESTS.fetch_add(1, Ordering::Relaxed)));
        }
    });
    let mut child = Command::new("bash")
        .args(["-c", r#". "$0" && measure"#])
        .arg(project().join("sandbox/lib.sh"))
        .env("PATH", format!("{}:{}", folder.0.display(), std::env::var("PATH").unwrap()))
        .env("GAIA_RUN", "r")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines().map(Result::unwrap);
    let mut reading = || lines.by_ref().take_while(|l| !l.starts_with(". ")).collect::<Vec<_>>();
    assert!(reading().is_empty(), "Docker did not answer, and the next reading comes anyway");
    let expected = ["a1 agent 5000000000 600 -", "b2 agent-proxy 7 50 0", "c3 gone - - -", "d4 ending - - -"];
    assert_eq!(reading(), expected, "what Docker does not say is not zero");
    let (asked, mut input) = (Instant::now(), child.stdin.take().unwrap());
    input.write_all(b"\n").unwrap();
    while lines.next().unwrap() != ". 1" {}
    assert!(asked.elapsed() < Duration::from_millis(900), "at once when it is asked for");
    // This is how it ends when `gaia` dies.
    drop(input);
    let output = child.wait_with_output().unwrap();
    assert_eq!(String::from_utf8(output.stderr).unwrap(), "no answer in 3 s\n");
    assert_eq!(fs::read_to_string(called).unwrap(), "context inspect -f {{.Endpoints.docker.Host}}\n");
}

#[test]
fn a_docker_that_is_not_on_this_computer_is_not_asked() {
    let folder = Folder::new("measure-far");
    fs::write(folder.0.join("docker"), "#!/bin/bash\necho ssh://far\n").unwrap();
    fs::set_permissions(folder.0.join("docker"), fs::Permissions::from_mode(0o755)).unwrap();
    let mut c = Command::new("bash");
    c.args(["-c", r#". "$0" && measure"#]).arg(project().join("sandbox/lib.sh"));
    c.env("PATH", format!("{}:{}", folder.0.display(), std::env::var("PATH").unwrap()));
    let o = common::run(&mut c, "");
    let text = String::from_utf8(o.stderr).unwrap();
    assert!(o.status.code() == Some(1) && text.contains("has no socket on this computer") && o.stdout.is_empty());
}

/// Shell line for the agent and the checks: what their sandbox uses from now on.
fn uses(cpu_seconds: &str, mb: &str) -> String {
    format!(
        "echo \"$(({cpu_seconds} * 1000000000)) $(({mb} * 1048576))\" > ../../use.new; mv ../../use.new ../../use\n"
    )
}

/// The lines of `gaia status` about each step, by the beginning of its title.
fn step(text: &str, title: &str) -> String {
    let from = &text[text.find(&format!("\n{title}")).unwrap_or_else(|| panic!("{title}\n{text}"))..];
    from.split_once("\n  Logs: ").unwrap().0.to_string()
}

#[test]
fn two_tasks_at_once_show_each_sandbox_of_each_step_without_mixing() {
    let w = World::new("measure-two");
    // Each one waits for the other, so they are there at the same time.
    let wait = "touch \"$W/at-$MINE\"; for i in $(seq 300); do [ -e \"$W/at-1\" ] && [ -e \"$W/at-2\" ] && break; sleep 0.1; done\nsleep 1.2\n";
    let plan = uses("MINE", "MINE * 100") + &answer(CONTRACT);
    let write = format!(
        "{}{wait}echo 2048 > ../../disk; sleep 1.5; echo hello > hello.txt\n{}",
        uses("MINE * 10", "MINE * 1000"),
        answer(REPORT)
    );
    w.agent(&plan, &write);
    w.reviewer(&(uses("MINE * 7", "MINE * 70") + &world::review("[]")));
    w.write("repo/check.sh", &(uses("MINE * 3", "MINE * 300") + "test \"$(cat hello.txt)\" = hello\n"));
    w.commit("test: a check that uses something");
    thread::scope(|s| {
        for (mine, issue) in [("1", "7"), ("2", "8")] {
            let w = &w;
            s.spawn(move || {
                let o = w.command(&["run", issue]).env("MINE", mine).output().unwrap();
                assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
            });
        }
    });
    for (n, issue) in [(1, "7"), (2, "8")] {
        let (_, text) = w.gaia(&["status", issue]);
        let mb = |n: u64| if n < 1000 { n.to_string() } else { format!("{},{:03}", n / 1000, n % 1000) };
        let proxy = "proxy: CPU 0.2 s, peak memory 10 MB, disk less than 1 MB";
        for (title, name, cpu, memory) in [
            ("plan 1", "agent", n, 100 * n),
            ("execute 1", "agent", 10 * n, 1000 * n),
            ("execute 1", "checks", 3 * n, 300 * n),
            ("review 1", "review", 7 * n, 70 * n),
        ] {
            let step = step(&text, title);
            let used = format!("- {name}: CPU {cpu}.0 s, peak memory {} MB, disk ", mb(memory));
            assert!(step.contains(&used) && step.contains(&format!("- {name}-{proxy}")), "{title} {used}\n{step}");
        }
        let execute = step(&text, "execute 1");
        let agent = execute.lines().find(|l| l.contains("- agent: ")).unwrap();
        assert!(agent.ends_with("disk 2 MB"), "{execute}");
        // The proxies too. The one of the difference is too fast here to be read, which is not the same as nothing.
        assert!(execute.contains(&format!("Sandboxes, all together: CPU at least {}.5 s", 13 * n)), "{execute}");
        assert!(execute.contains(&format!("peak memory at least {} MB", mb(1000 * n + 10))), "{execute}");
        assert!(execute.contains("- agent-diff: CPU unknown, peak memory unknown, disk unknown"), "{execute}");
        let review = step(&text, "review 1");
        assert!(
            review.contains(&format!("all together: CPU {}.2 s, peak memory {} MB", 7 * n, 70 * n + 10)),
            "{review}"
        );
    }
}

#[test]
fn each_check_and_each_long_command_has_its_own_numbers_and_the_rest_says_not_measured() {
    let w = World::new("measure-commands");
    let tool = |id: &str, command: &str| {
        format!(
            "echo '{{\"type\":\"assistant\",\"message\":{{\"content\":[{{\"type\":\"tool_use\",\"id\":\"{id}\",\"name\":\"Bash\",\"input\":{{\"command\":\"{command}\"}}}}]}}}}'\n"
        )
    };
    let end = |id: &str| {
        format!(
            "echo '{{\"type\":\"user\",\"message\":{{\"content\":[{{\"type\":\"tool_result\",\"tool_use_id\":\"{id}\",\"content\":\"\"}}]}}}}'\n"
        )
    };
    let write = [
        uses("1", "900"),
        "sleep 1\n".into(),
        uses("1", "50"),
        "sleep 0.5\n".into(),
        tool("a", "cargo build"),
        uses("2", "400"),
        "sleep 10.5\n".into(),
        end("a"),
        uses("2", "700"),
        tool("b", "ls"),
        end("b"),
        "echo hello > hello.txt\n".into(),
        answer(REPORT),
    ];
    w.agent(&answer(CONTRACT), &write.concat());
    w.write("repo/gaia.toml", "checks = [\"sh check.sh\", \"sh long.sh\", \"true\"]\n");
    w.write("repo/check.sh", &(uses("5", "300") + "echo 3072 > ../../disk; sleep 2.6\n"));
    w.write("repo/long.sh", &(uses("7", "200") + "sleep 1\n"));
    w.commit("test: more checks");
    let (code, text) = w.gaia(&RUN);
    assert_eq!(code, Some(0), "{text}");
    let (_, text) = w.gaia(&["status", "7"]);
    let execute = step(&text, "execute 1");
    let checks = execute.split_once("Each check:\n").unwrap().1.lines().map(str::trim).collect::<Vec<_>>();
    assert!(
        checks[0].starts_with("- sh check.sh: CPU ") && checks[0].ends_with("peak memory 300 MB, disk 3 MB"),
        "{execute}"
    );
    assert!(checks[1].starts_with("- sh long.sh: CPU 2.0 s, peak memory 200 MB"), "only its own: {execute}");
    assert!(checks[2].starts_with("- true: CPU 0.0 s, peak memory unknown, disk unknown"), "{execute}");
    assert!(execute.contains("- 10 s, 400 MB: Bash cargo build\n    - 1 of less than 10 s: not measured"), "{execute}");
}

#[test]
fn a_measurement_that_fails_or_hangs_changes_nothing_and_is_unknown() {
    let mut told = vec![];
    for how in ["fails", "hangs", "works"] {
        let w = World::new(&format!("measure-{how}"));
        w.write(&format!("state/measure-{how}"), "");
        let start = Instant::now();
        let (code, text) = w.gaia(&RUN);
        assert_eq!((code, w.log().as_str(), w.sandboxes()), (Some(0), "plan execute", 0), "{how}: {text}");
        assert!(start.elapsed() < Duration::from_secs(60), "{how}");
        assert!(w.path("gh/pr").exists(), "{how}");
        // The number of each run changes, and the time of each check may.
        told.push(
            text.lines().filter(|l| !l.contains("run ") && !l.contains(" s)")).map(String::from).collect::<Vec<_>>(),
        );
        let (_, text) = w.gaia(&["status", "7"]);
        for (title, name) in [("plan 1", "agent"), ("execute 1", "checks"), ("review 1", "review")] {
            let step = step(&text, title);
            let unknown = format!("- {name}: CPU unknown, peak memory unknown, disk unknown");
            assert!(step.contains(&unknown) && !step.contains("0 MB") && !step.contains("CPU 0"), "{how}: {step}");
        }
        assert!(text.contains("- sh check.sh: CPU unknown, peak memory unknown"), "{how}: {text}");
    }
    assert!(told[0].len() > 5 && told[0].len() == told[2].len() && told[1].len() == told[2].len(), "{told:?}");
}

#[test]
fn what_was_measured_before_gaia_died_is_kept() {
    let w = World::new("measure-died");
    w.agent(&answer(CONTRACT), &(uses("4", "400") + "sleep 7; touch \"$W/writing\"; sleep 60\n"));
    w.kill_while_writing(&RUN);
    let (_, text) = w.gaia(&["status", "7"]);
    assert!(step(&text, "execute 1").contains("- agent: CPU 4.0 s, peak memory 400 MB"), "{text}");
}

#[test]
fn nothing_that_was_measured_goes_to_github_or_to_an_agent() {
    let w = World::new("measure-public");
    w.write("gh/checks", &world::PASS.replace("pass", "fail"));
    w.write("gh/checks-next", world::PASS);
    // Also in the text of a correction after CI, which is another commit and another review.
    let write = format!(
        "{}[ ! -e hello.txt ] || echo x > fix.txt; echo hello > hello.txt\n{}",
        uses("4321", "7654"),
        answer(REPORT)
    );
    w.agent(&answer(&CONTRACT.replace(r#"["hello.txt"]"#, r#"["hello.txt","fix.txt"]"#)), &write);
    let (code, text) = w.gaia(&RUN);
    assert_eq!(code, Some(0), "{text}");
    let (_, status) = w.gaia(&["status", "7"]);
    assert!(status.contains("CPU 72 min 1 s, peak memory 7,654 MB"), "{status}");
    let mut public = w.git("origin.git", &["log", "--all", "--format=%B", "-p"]);
    for file in fs::read_dir(w.path("gh")).unwrap() {
        public += &fs::read_to_string(file.unwrap().path()).unwrap();
    }
    for run in [w.runs(false), w.runs(true)].concat() {
        for file in ["request.md", "request-2.md", "instructions.md"] {
            public += &fs::read_to_string(run.join(file)).unwrap_or_default();
        }
    }
    assert!(public.contains("It says hello now."), "{public}");
    for words in ["7,654", "7654", "72 min", "4321", "peak memory", "Sandboxes", "cpu_ms", "memory_bytes"] {
        assert!(!public.contains(words), "{words}\n{public}");
    }
}

#[test]
fn a_review_of_files_keeps_its_numbers_next_to_its_logs() {
    let w = World::new("measure-review");
    w.write("repo/hello.txt", "hello\n");
    w.git("repo", &["add", "-A"]);
    w.write("in/diff", &format!("{}\n", w.git("repo", &["diff", "--cached", "--binary"])));
    w.git("repo", &["reset", "-q", "--hard"]);
    w.write("in/text", "Say hello.");
    w.reviewer(&(uses("6", "600") + &world::review("[]")));
    let text = "../in/text";
    let (code, said) = w.gaia(&[
        "review",
        "--base",
        "HEAD",
        "--diff",
        "../in/diff",
        "--request",
        text,
        "--contract",
        text,
        "--report",
        text,
        "--output",
        "../out.json",
    ]);
    assert_eq!(code, Some(0), "{said}");
    let file = said.lines().find_map(|l| l.strip_prefix("What it used of this computer: ")).unwrap();
    let measures: serde_json::Value = serde_json::from_str(&fs::read_to_string(file).unwrap()).unwrap();
    let review = &measures["sandboxes"][0];
    assert_eq!((review["name"].as_str(), review["used"]["memory_bytes"].as_u64()), (Some("review"), Some(600 << 20)));
    assert!(!w.read("out.json").contains("memory_bytes"), "that one may be sent to someone");
}
