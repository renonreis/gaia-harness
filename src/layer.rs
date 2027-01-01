//! The sandbox, seen from the program: create, limits, copy in, run in, take the diff out, check the disks, measure and
//! destroy.
//!
//! The work is done by `sandbox/lib.sh`, the layer that the escape tests prove. It goes inside the binary, so the
//! installed command does not depend on this repository.
use crate::config::Size;
use crate::measure::{self, Ending, Measures, Meter};
use crate::usage::PaidBy;
use crate::{Kind, Result, Stop, agent, around, cmd, config, fail, keep, private, stop};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use std::{env, fs, thread};

const FILES: [(&str, &str); 11] = [
    ("lib.sh", include_str!("../sandbox/lib.sh")),
    // The search for keys, for what the layer writes by itself.
    ("rules.sh", include_str!("../scripts/rules.sh")),
    ("Dockerfile.task", include_str!("../sandbox/Dockerfile.task")),
    ("Dockerfile.web", include_str!("../sandbox/Dockerfile.web")),
    ("Dockerfile.proxy", include_str!("../sandbox/Dockerfile.proxy")),
    ("cargo.toml", include_str!("../sandbox/cargo.toml")),
    ("gateway-crates.conf", include_str!("../sandbox/gateway-crates.conf")),
    ("gateway-npm.conf", include_str!("../sandbox/gateway-npm.conf")),
    ("npmrc", include_str!("../sandbox/npmrc")),
    ("nginx.conf", include_str!("../sandbox/nginx.conf")),
    ("squid.conf", include_str!("../sandbox/squid.conf")),
];

pub struct Layer {
    script: PathBuf,
    state: PathBuf,
    run: String,
    /// `rust` or `web`: which image, and where packages come from.
    stack: &'static str,
    /// Destroys everything from this run when `gaia` ends, even if it is killed.
    reaper: Option<Child>,
    /// The agent is writing, or wrote, something that is in no copy yet. `watch` waits for it when asked to stop.
    pub unsaved: AtomicBool,
    /// When the step began.
    pub(crate) started: Instant,
    /// What its sandboxes use, while `watch` works.
    pub meter: Meter,
}

impl Layer {
    /// Prepares the layer for one run. Nothing is created until `create`.
    pub fn new(state: &Path, run: &str, stack: &'static str) -> Result<Self> {
        let script = script(state)?;
        let (state, run, unsaved) = (state.to_path_buf(), run.to_string(), AtomicBool::new(false));
        let (started, meter) = (Instant::now(), Meter::default());
        let mut layer = Self { script, state, run, stack, reaper: None, unsaved, started, meter };
        private::folder(&layer.folder())?;
        // It waits for the end of its input, which the system closes when `gaia` dies for any reason. It is in its
        // own process group so that Ctrl-C does not reach it.
        // It holds a lock while it lives, for `gaia stop` to wait for it.
        let alive = keep::open(&layer.state.join("locks/cleanup of the sandboxes"))?;
        alive.lock_shared()?;
        let mut reaper = layer.command(&[]);
        reaper.args(["-c", r#". "$0" && cat >/dev/null; destroy_all >/dev/null"#]).arg(&layer.script);
        reaper.process_group(0).stdin(Stdio::piped()).stdout(alive).stderr(Stdio::null());
        layer.reaper = Some(reaper.spawn()?);
        Ok(layer)
    }

    /// Logs of this run.
    pub fn folder(&self) -> PathBuf {
        self.state.join("runs").join(&self.run)
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut c = cmd::new("bash");
        if !args.is_empty() {
            c.args(["-c", r#". "$0" && "$@""#]).arg(&self.script).args(args);
        }
        // For the messages that say what the person can change.
        c.env("GAIA_CALLER", "gaia");
        c.env("GAIA_RUN", &self.run).env("GAIA_STATE", &self.state).env("GAIA_STACK", self.stack);
        // The ones that this process started with, which another one counts on.
        sized(&mut c, &stop::work().size);
        c
    }

    pub fn build(&self) -> Result<()> {
        around(cmd::ok(&mut self.command(&["build_images"]), b"")).map(|_| ())
    }

    /// `domains`: `None` for no network at all; empty for the package gateway only.
    pub fn create(&self, name: &str, domains: Option<&str>) -> Result<()> {
        let proxy = domains.map(|_| proxy(name));
        let all = || [name].into_iter().chain(proxy.as_deref());
        all().for_each(|one| self.meter.made(one));
        around(cmd::ok(&mut self.command(&["create", name, domains.unwrap_or("no-network")]), b""))?;
        all().for_each(|one| self.meter.ready(one));
        Ok(())
    }

    pub fn copy_in(&self, name: &str, folder: &str, tar: &[u8]) -> Result<()> {
        cmd::ok(&mut self.command(&["copy_in", name, folder]), tar).map(|_| ())
    }

    pub fn run_in(&self, name: &str, folder: &str, command: &[&str], input: &[u8]) -> Result<Output> {
        cmd::run(&mut self.command(&[&["run_in", name, folder], command].concat()), input)
    }

    /// The same, for commands that cannot fail.
    pub fn must(&self, name: &str, folder: &str, command: &[&str], input: &[u8]) -> Result<()> {
        cmd::ok(&mut self.command(&[&["run_in", name, folder], command].concat()), input).map(|_| ())
    }

    /// A command line of the project. Only the end of what it prints is kept: it may print without stopping, and the
    /// output stays in memory here.
    pub fn shell(&self, name: &str, folder: &str, line: &str) -> Result<Output> {
        let keep = "sh -c \"$1\" 2>&1 | tail -c 1000000";
        self.run_in(name, folder, &["bash", "-o", "pipefail", "-c", keep, "_", line], b"")
    }

    pub fn get_diff(&self, name: &str) -> Result<Vec<u8>> {
        self.diff(name, "diff")
    }

    /// The same, in a sandbox that may end without ending the run: the work goes on without this copy.
    pub fn get_copy(&self, name: &str) -> Result<Vec<u8>> {
        self.diff(name, "copy")
    }

    fn diff(&self, name: &str, kind: &str) -> Result<Vec<u8>> {
        let own = format!("{name}-{kind}");
        self.meter.made(&own);
        let diff = self.limited(&["get_diff", name, &self.folder().join("original.tar").to_string_lossy(), kind]);
        self.meter.closed(Some(&own));
        diff
    }

    /// Whether the sandboxes of this run are within their limit of disk.
    pub fn disk(&self) -> Result<()> {
        let since = Instant::now();
        let output = cmd::run(&mut self.command(&["disk"]), b"")?;
        // Also when it is over the limit.
        self.meter.disks(&String::from_utf8_lossy(&output.stdout), since);
        within_limits("disk", output).map(|_| ())
    }

    /// For just before the agent is called: Docker may keep the sandboxes on another disk than the one of `host_disk`.
    /// Without an answer, it is `watch` that decides.
    pub fn space(&self) -> Result<()> {
        match self.disk() {
            Err(Stop::Limit(_, why)) => Err(full(why)),
            _ => Ok(()),
        }
    }

    /// Whether this computer still has enough free disk. It does not depend on Docker.
    pub fn host_disk(&self) -> Result<()> {
        self.limited(&["host_disk"]).map(|_| ())
    }

    fn limited(&self, args: &[&str]) -> Result<Vec<u8>> {
        within_limits(args[0], cmd::run(&mut self.command(args), b"")?)
    }

    /// CPUs, memory and MB of disk of a sandbox, as the layer sets them.
    pub fn limits(&self) -> Result<[String; 3]> {
        let text = cmd::text(&mut self.command(&["limits"]))?;
        let all: Vec<_> = text.split(' ').map(String::from).collect();
        all.try_into().or_else(|_| fail(format!("the layer did not say its limits: {text:?}")))
    }

    pub fn destroy(&self, name: &str) -> Result<()> {
        self.meter.closing(name);
        self.meter.closed(Some(&proxy(name)));
        cmd::ok(&mut self.command(&["destroy", name]), b"").map(|_| ())
    }

    pub fn destroy_all(&self) -> Result<()> {
        around(cmd::ok(&mut self.command(&["destroy_all"]), b"")).map(|_| ())
    }

    /// Starts the agent. The caller reads the events from its output.
    pub fn agent(&self, r: &agent::Request, files: [&Path; 3]) -> Command {
        let [request, instructions, schema] = files.map(|f| f.to_string_lossy().into_owned());
        let mut c = self.command(&["agent", r.sandbox, &request, &instructions, &schema]);
        c.env("GAIA_MODEL", r.model).env("GAIA_EFFORT", r.effort).env("GAIA_TOOLS", r.tools);
        c.env("GAIA_RESUME", r.resume.unwrap_or_default());
        // The time limit is `watch`; this one only has to be larger.
        c.env("GAIA_TIMEOUT", "86400").env_remove("GAIA_MODEL_SWITCH");
        c
    }

    /// What paid for each use of the agent in this run, in order. The layer writes it just before it hands over the secret.
    pub fn paid_by(&self) -> Vec<PaidBy> {
        let text = fs::read_to_string(self.folder().join("paid-by")).unwrap_or_default();
        text.lines().filter_map(PaidBy::of).collect()
    }

    pub fn has_token(&self, file: &Path) -> Result<bool> {
        // The fake agent never has the real one. Only the layer of the tests knows another.
        if fake_agent().is_some() && env::var_os("GAIA_LAYER").is_none() {
            return Ok(false);
        }
        Ok(cmd::run(&mut self.command(&["has_token", &file.to_string_lossy()]), b"")?.status.success())
    }

    /// Has the sandboxes measured until the meter ends. Why it could not goes next to the logs.
    fn measure(&self) {
        self.meter.start(self.command(&["measure"]), self.folder().join("measure-errors.txt"));
    }

    /// Runs `work` while watching the disk and the time already spent on the task. Over a limit, everything in this
    /// run is destroyed, which ends whatever was running. `save` receives the total time from time to time, and `measured`
    /// what the sandboxes used until then.
    pub fn watch<T>(
        &self,
        before: Duration,
        limit: Duration,
        save: impl Fn(u64) + Send,
        measured: impl Fn(&Measures) + Send,
        work: impl FnOnce() -> Result<T>,
    ) -> Result<T> {
        let start = Instant::now();
        let most = config::step_time(fake_agent().is_some()).unwrap_or(Duration::MAX);
        let (done, reached) = (AtomicBool::new(false), OnceLock::new());
        let (over, reason, patience) = (&done, &reached, config::disk_patience());
        self.measure();
        let result = thread::scope(|s| {
            // Apart, so that nothing about the numbers delays the limits.
            s.spawn(move || {
                let mut last = Instant::now();
                while !over.load(Ordering::Relaxed) {
                    thread::sleep(Duration::from_millis(100));
                    if last.elapsed() >= measure::KEEP {
                        measured(&self.meter.measures());
                        last = Instant::now();
                    }
                }
                measured(&self.meter.measures());
            });
            s.spawn(move || {
                let mut last = before.as_secs();
                while !over.load(Ordering::Relaxed) {
                    let total = before + start.elapsed();
                    let asked = stop::asked();
                    let saving = asked && self.unsaved.load(Ordering::Relaxed);
                    if asked && !saving {
                        let _ = reason.set(Stop::Asked);
                    } else if !asked && (total >= limit || start.elapsed() >= most) {
                        let _ = reason.set(no_time(limit));
                    }
                    if reason.get().is_some() && !saving {
                        self.meter.closed(None);
                        // Again and again: a sandbox may have been in the middle of being created.
                        let _ = self.destroy_all();
                    }
                    if total.as_secs() >= last + 5 {
                        last = total.as_secs();
                        save(last);
                    }
                    thread::sleep(Duration::from_millis(100));
                }
                save((before + start.elapsed()).as_secs());
            });
            // Apart, so that a slow answer about a sandbox does not delay the check of this computer.
            for check in [Self::host_disk, Self::disk] {
                s.spawn(move || {
                    let mut good = Instant::now();
                    while !over.load(Ordering::Relaxed) && reason.get().is_none() {
                        match check(self) {
                            Ok(()) => good = Instant::now(),
                            Err(Stop::Limit(_, why)) => drop(reason.set(full(why))),
                            // A sandbox may be starting or ending, or too busy to answer.
                            Err(_) if good.elapsed() < patience => {}
                            // Not a limit: the task can continue from this stage.
                            Err(e) => {
                                let seconds = good.elapsed().as_secs();
                                let text = format!(
                                    "the disk could not be checked for {seconds} s, so the sandbox was \
                                                    destroyed to be safe. Run it again to continue. {e}"
                                );
                                drop(reason.set(Stop::Around(text)));
                            }
                        }
                        for _ in 0..10 {
                            if !over.load(Ordering::Relaxed) {
                                thread::sleep(Duration::from_millis(100));
                            }
                        }
                    }
                });
            }
            let _done = Done(over);
            let _ending = Ending(&self.meter);
            work()
        });
        match reached.into_inner() {
            // It ended by itself just before: only what fails without its sandbox was cut by the request.
            Some(Stop::Asked) if !matches!(result, Err(Stop::Failed(_) | Stop::Around(_))) => result,
            reached => reached.map_or(result, Err),
        }
    }
}

/// The name of what lets a sandbox reach the network.
fn proxy(name: &str) -> String {
    format!("{name}-proxy")
}

/// An operation that ends with 3 when what it found is over a limit, and with 4 when it is what did not fit in one.
fn within_limits(name: &str, output: Output) -> Result<Vec<u8>> {
    match output.status.code() {
        Some(0) => Ok(output.stdout),
        Some(3) => {
            let kind = if name == "get_diff" { Kind::Limit } else { Kind::Disk };
            Err(Stop::Limit(kind, cmd::tail(&output.stderr, 1)))
        }
        Some(4) => fail(cmd::tail(&output.stderr, 1)),
        _ => fail(format!("{name} failed ({}): {}", output.status, cmd::tail(&output.stderr, 15))),
    }
}

/// Where the layer is, with its files in place.
fn script(state: &Path) -> Result<PathBuf> {
    match env::var_os("GAIA_LAYER") {
        // Another layer has not been proven to isolate anything, so it never gets the real agent or the token.
        Some(_) if fake_agent().is_none() => {
            fail("GAIA_LAYER replaces the sandbox and only works together with GAIA_FAKE_AGENT")
        }
        Some(path) => Ok(PathBuf::from(path)),
        None => {
            let folder = state.join("layer");
            private::folder(&folder)?;
            for (name, content) in FILES {
                write_whole(&folder.join(name), content)?;
            }
            Ok(folder.join("lib.sh"))
        }
    }
}

fn sized(c: &mut Command, size: &Size) {
    for (name, value) in [("GAIA_CPUS", &size.cpus), ("GAIA_MEMORY", &size.memory)] {
        if let Some(value) = value {
            c.env(name, value);
        }
    }
}

/// An error if this computer cannot take one more task of this size at the same time as the `other`, even in the worst case.
pub fn fits(state: &Path, size: &Size, other: &Size) -> Result<()> {
    let mut c = cmd::new("bash");
    c.args(["-c", r#". "$0" && fits "$1""#]).arg(script(state)?).arg(other.memory.as_deref().unwrap_or_default());
    sized(&mut c, size);
    let output = cmd::run(&mut c, b"")?;
    if output.status.success() {
        return Ok(());
    }
    fail(format!("a second task does not fit now, and nothing was started: {}", cmd::tail(&output.stderr, 5)))
}

/// Another task may be reading this file, so it changes only if it has to, and at once.
fn write_whole(path: &Path, content: &str) -> Result<()> {
    if fs::read(path).is_ok_and(|now| now == content.as_bytes()) {
        return Ok(());
    }
    let new = path.with_extension(format!("new-{}", std::process::id()));
    private::write(&new, content)?;
    Ok(fs::rename(new, path)?)
}

/// Both checks of the disk also say it when the one of this computer, or of Docker, is what ran out.
fn full(why: String) -> Stop {
    if why.ends_with("free on this computer") { Stop::NoSpace(why) } else { Stop::Limit(Kind::Disk, why) }
}

/// Says that the work is over also when it panics; otherwise a thread that goes along with it would never end.
pub(crate) struct Done<'a>(pub &'a AtomicBool);

impl Drop for Done<'_> {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

impl Drop for Layer {
    fn drop(&mut self) {
        if let Some(mut reaper) = self.reaper.take() {
            drop(reaper.stdin.take());
            let _ = reaper.wait();
        }
    }
}

pub fn no_time(limit: Duration) -> Stop {
    Stop::Time(format!("the limit of {} minute(s) for this task was reached", limit.as_secs() / 60))
}

/// A script in place of the model, to test the path without spending the subscription.
pub fn fake_agent() -> Option<PathBuf> {
    env::var_os("GAIA_FAKE_AGENT").map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::FILES;

    /// The installed command only has these files. One missing would break only there, and not in the scripts.
    #[test]
    fn the_images_find_every_file_they_copy() {
        for (image, text) in FILES.iter().filter(|(name, _)| name.starts_with("Dockerfile")) {
            for line in text.lines().filter_map(|l| l.strip_prefix("COPY ")) {
                let words: Vec<_> = line.split_whitespace().filter(|w| !w.starts_with("--")).collect();
                for source in &words[..words.len() - 1] {
                    assert!(FILES.iter().any(|(name, _)| name == source), "{image} copies {source}");
                }
            }
        }
    }
}
