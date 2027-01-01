//! What each sandbox uses of this computer: CPU time, memory and disk, as the layer reads them from outside, about once a
//! second. A shorter peak may not be seen. Nothing here can fail or hold a task: what was not read is not known, which is
//! never the same as zero. It stays in the record, or next to the logs, and goes to no agent, issue or pull request.
use crate::guard::Log;
use crate::progress;
use crate::usage::{number, time};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

/// A command of the agent that takes less than this has no reliable link to a reading.
const LONG: Duration = Duration::from_secs(10);
/// Without a reading for longer than this, a peak may have been missed, and the numbers say so.
const GAP: Duration = Duration::from_secs(5);
/// For a reading that is asked for now. It takes some milliseconds; more than this, and it goes on without it.
const PATIENCE: Duration = Duration::from_secs(1);
/// Before the layer is started again, when it stopped reading.
const AGAIN: Duration = Duration::from_secs(5);
/// Between two times that the numbers are kept, so that a crash loses little.
pub(crate) const KEEP: Duration = Duration::from_secs(5);

/// The file with the numbers of a `gaia review`, which has no task.
pub const FILE: &str = "measures.json";

/// `None` is what is not known.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Used {
    /// CPU time, so 4 CPUs in use for a second are 4 seconds.
    pub cpu_ms: Option<u64>,
    /// The highest reading.
    pub memory_bytes: Option<u64>,
    pub disk_bytes: Option<u64>,
}

/// Every sandbox that had the same name, such as the one of each copy.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Sandbox {
    pub name: String,
    pub times: u64,
    /// How many of them were read at least once.
    pub measured: u64,
    /// While one was there and nothing was read.
    pub gap_seconds: u64,
    pub used: Used,
}

/// A command of the checks, which has its sandbox for itself.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Check {
    pub command: String,
    pub seconds: u64,
    pub used: Used,
    /// For a part of it, nothing was read, so the peaks may be higher.
    pub gap: bool,
}

/// A long command of the agent, or one that it left in the background.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Long {
    /// Its first line, as the terminal shows it.
    pub command: String,
    pub seconds: u64,
    /// Another one ran at the same time, so the peak is of neither.
    pub together: bool,
    /// Of the whole sandbox, while it ran.
    pub memory_bytes: Option<u64>,
    /// As in `Check`.
    pub gap: bool,
    /// Nothing says when it ended, so it counts until the agent did.
    #[serde(default)]
    pub background: bool,
}

/// What one step used.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Measures {
    /// All the sandboxes. The memory and the disk are the most that they had at the same time.
    pub whole: Used,
    pub sandboxes: Vec<Sandbox>,
    pub checks: Vec<Check>,
    pub commands: Vec<Long>,
    /// Commands of the agent that were too short.
    pub short: u64,
}

fn most(all: &mut Option<u64>, one: Option<u64>) {
    *all = (*all).max(one);
}

/// A number, `unknown`, or `at least` that number when something was not read.
fn shown(value: Option<u64>, whole: bool, words: fn(u64) -> String) -> String {
    let least = if whole { "" } else { "at least " };
    value.map_or("unknown".into(), |v| format!("{least}{}", words(v)))
}

fn cpu(ms: u64) -> String {
    if ms < 60_000 { format!("{:.1} s", ms as f64 / 1000.0) } else { time(ms / 1000) }
}

/// The same MB as the ones of the limits.
fn size(bytes: u64) -> String {
    match bytes {
        1..1_048_576 => "less than 1 MB".into(),
        _ => format!("{} MB", number(bytes / 1_048_576)),
    }
}

impl Used {
    /// Of each number, whether nothing was missed.
    fn text(&self, cpu_whole: bool, memory: bool, disk: bool) -> String {
        format!(
            "CPU {}, peak memory {}, disk {}",
            shown(self.cpu_ms, cpu_whole, cpu),
            shown(self.memory_bytes, memory, size),
            shown(self.disk_bytes, disk, size)
        )
    }
}

impl Sandbox {
    fn whole(&self) -> bool {
        self.measured == self.times && self.gap_seconds == 0
    }

    /// The layer destroys the ones of a difference and of a copy by itself, so there is no last reading of their CPU.
    fn cpu_whole(&self) -> bool {
        self.whole() && !self.name.ends_with("-diff") && !self.name.ends_with("-copy")
    }
}

impl std::fmt::Display for Measures {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        if self.sandboxes.is_empty() {
            return write!(f, "Sandboxes: none");
        }
        let whole = self.sandboxes.iter().all(Sandbox::whole);
        let cpu = self.sandboxes.iter().all(Sandbox::cpu_whole);
        let disk = whole && self.sandboxes.iter().all(|s| s.used.disk_bytes.is_some());
        write!(f, "Sandboxes, all together: {}", self.whole.text(cpu, whole, disk))?;
        for s in &self.sandboxes {
            write!(f, "\n  - {}: {}", s.name, s.used.text(s.cpu_whole(), s.whole(), s.whole()))?;
            if s.times > 1 {
                write!(f, ", {}x", s.times)?;
            }
            if s.measured > 0 && s.measured < s.times {
                write!(f, ", {} of them not measured", s.times - s.measured)?;
            }
            if s.gap_seconds > 0 {
                write!(f, ", without a reading for {}", time(s.gap_seconds))?;
            }
        }
        if !self.checks.is_empty() {
            write!(f, "\nEach check:")?;
        }
        for c in &self.checks {
            let line = c.command.lines().next().unwrap_or_default();
            write!(f, "\n  - {}: {}", progress::cut(&progress::clean(line)), c.used.text(true, !c.gap, !c.gap))?;
        }
        if self.commands.is_empty() && self.short == 0 {
            return Ok(());
        }
        write!(f, "\nCommands of the agent, with the peak memory of its whole sandbox while each one ran:")?;
        for c in &self.commands {
            if c.background {
                write!(f, "\n  - in the background, not measured: {}", progress::cut(&c.command))?;
                continue;
            }
            let peak = match c.together {
                true => "not measured, because another one ran at the same time".into(),
                false => shown(c.memory_bytes, !c.gap, size),
            };
            write!(f, "\n  - {}, {peak}: {}", time(c.seconds), progress::cut(&c.command))?;
        }
        if self.short > 0 {
            write!(f, "\n  - {} of less than {} s: not measured", self.short, LONG.as_secs())?;
        }
        Ok(())
    }
}

/// One sandbox, or one proxy.
#[derive(Default)]
struct Container {
    name: String,
    /// The one of Docker, once it was read.
    id: Option<String>,
    /// Since when a reading is expected, or when the last one came.
    since: Option<Instant>,
    /// It may still be there for a moment.
    closed: bool,
    measured: bool,
    gap: Duration,
    cpu_ns: Option<u64>,
}

impl Container {
    fn until(&mut self, now: Instant) {
        let gap = self.since.map_or(Duration::ZERO, |since| now.saturating_duration_since(since));
        if gap > GAP {
            self.gap += gap;
        }
    }
}

/// A command that is running.
struct Running {
    /// The one that the agent gave it. Empty for a check.
    id: String,
    sandbox: String,
    command: String,
    since: Instant,
    together: bool,
    background: bool,
    memory: Option<u64>,
    disk: Option<u64>,
    /// When its sandbox was last read.
    read: Instant,
    gap: bool,
}

impl Running {
    fn new(id: &str, sandbox: &str, command: String, now: Instant) -> Self {
        let (id, sandbox) = (id.into(), sandbox.into());
        let (together, background, gap) = (false, false, false);
        Self { id, sandbox, command, since: now, together, background, memory: None, disk: None, read: now, gap }
    }

    fn until(&mut self, now: Instant) {
        self.gap |= now.saturating_duration_since(self.read) > GAP;
        self.read = now;
    }
}

/// What one line of the layer says.
struct Line {
    id: String,
    name: String,
    cpu_ns: Option<u64>,
    memory: Option<u64>,
    disk: Option<u64>,
}

impl Line {
    fn of(text: &str) -> Option<Self> {
        let mut words = text.split(' ');
        let (id, name) = (words.next()?.to_string(), words.next()?.to_string());
        let mut number = || words.next().and_then(|w| w.parse().ok());
        Some(Self { id, name, cpu_ns: number(), memory: number(), disk: number() })
    }
}

#[derive(Default)]
struct State {
    containers: Vec<Container>,
    /// Peaks by name, in the order in which they came.
    peaks: Vec<(String, Used)>,
    whole: Used,
    /// The last reading, by name.
    cpu_now: HashMap<String, u64>,
    /// The last disk of each one that is there. It comes apart from the rest.
    disk_now: HashMap<String, u64>,
    running: Vec<Running>,
    /// Commands of the agent that were already seen: an event may come more than once.
    seen: HashSet<String>,
    checks: Vec<Check>,
    commands: Vec<Long>,
    short: u64,

    /// Where the layer is asked for a reading right now. `None` while it is not reading.
    ask: Option<ChildStdin>,
    asked: u64,
    answered: u64,
    child: Option<Child>,
    /// How many are still writing why it could not read.
    writing: u32,
    over: bool,
}

impl State {
    fn peak(&mut self, name: &str) -> &mut Used {
        let at = self.peaks.iter().position(|p| p.0 == name).unwrap_or_else(|| {
            self.peaks.push((name.into(), Used::default()));
            self.peaks.len() - 1
        });
        &mut self.peaks[at].1
    }

    /// One is about to be created.
    fn made(&mut self, name: &str) {
        // One with a name from before has a disk of its own.
        self.disk_now.remove(name);
        self.peak(name);
        self.containers.push(Container { name: name.into(), ..Container::default() });
    }

    /// From now on, each reading should have it.
    fn ready(&mut self, name: &str, now: Instant) {
        if let Some(b) = self.containers.iter_mut().rev().find(|b| b.name == name) {
            b.since = b.since.or(Some(now));
        }
    }

    fn closed(&mut self, name: Option<&str>, now: Instant) {
        for b in self.containers.iter_mut().filter(|b| name.is_none_or(|name| b.name == name)) {
            b.until(now);
            (b.since, b.closed) = (None, true);
        }
    }

    fn read(&mut self, lines: &[Line], now: Instant) {
        self.cpu_now = HashMap::new();
        let (mut memory, mut disk) = (None, None);
        let add = |all: &mut Option<u64>, one: Option<u64>| *all = one.map(|n| all.unwrap_or(0) + n).or(*all);
        for l in lines {
            let known = self.containers.iter().position(|b| b.id.as_ref() == Some(&l.id));
            let at = known.unwrap_or_else(|| {
                let waiting = self.containers.iter().rposition(|b| b.name == l.name && b.id.is_none());
                waiting.unwrap_or_else(|| {
                    self.made(&l.name);
                    self.containers.len() - 1
                })
            });
            let b = &mut self.containers[at];
            b.id = Some(l.id.clone());
            b.cpu_ns = b.cpu_ns.max(l.cpu_ns);
            if l.cpu_ns.is_some() && l.memory.is_some() {
                if !b.closed {
                    b.until(now);
                    b.since = Some(now);
                }
                b.measured = true;
            }
            if let Some(cpu) = l.cpu_ns {
                self.cpu_now.insert(l.name.clone(), cpu);
            }
            if let Some(bytes) = l.disk {
                self.disk_now.insert(l.name.clone(), bytes);
            }
            let peak = self.peak(&l.name);
            most(&mut peak.memory_bytes, l.memory);
            most(&mut peak.disk_bytes, l.disk);
            for r in self.running.iter_mut().filter(|r| r.sandbox == l.name) {
                if l.memory.is_some() {
                    r.until(now);
                }
                most(&mut r.memory, l.memory);
            }
            add(&mut memory, l.memory);
            add(&mut disk, self.disk_now.get(&l.name).copied());
        }
        most(&mut self.whole.memory_bytes, memory);
        most(&mut self.whole.disk_bytes, disk);
    }

    /// What the check of the disk said, which began at `since`.
    fn disks(&mut self, text: &str, since: Instant) {
        for (name, kb) in text.lines().filter_map(|l| l.split_once(' ')) {
            let Ok(bytes) = kb.parse::<u64>().map(|kb| kb * 1024) else { continue };
            self.disk_now.insert(name.into(), bytes);
            most(&mut self.peak(name).disk_bytes, Some(bytes));
            for r in self.running.iter_mut().filter(|r| r.sandbox == name && r.since <= since) {
                most(&mut r.disk, Some(bytes));
            }
        }
    }

    /// Follows the commands of the agent.
    fn event(&mut self, sandbox: &str, event: &Value, now: Instant) {
        for part in event["message"]["content"].as_array().into_iter().flatten() {
            let (kind, id) = (part["type"].as_str().unwrap_or_default(), |name: &str| part[name].as_str());
            if kind == "tool_use" && part["name"] == "Bash" {
                let Some(id) = id("id").filter(|id| self.seen.insert(id.to_string())) else { continue };
                let together = !self.running.is_empty();
                self.running.iter_mut().for_each(|r| r.together = true);
                let running = Running::new(id, sandbox, progress::action(part), now);
                let background = part["input"]["run_in_background"] == true;
                self.running.push(Running { together, background, ..running });
            } else if kind == "tool_result"
                && let Some(at) = self.running.iter().position(|r| Some(r.id.as_str()) == id("tool_use_id"))
            {
                // The answer of one in the background only says that it started. Claude Code may also put one there by itself.
                let r = &mut self.running[at];
                r.background |= event["tool_use_result"]["backgroundTaskId"].is_string();
                r.background &= part["is_error"] != true;
                if !r.background {
                    let r = self.running.remove(at);
                    self.ended(r, now);
                }
            }
        }
    }

    fn ended(&mut self, mut r: Running, now: Instant) {
        let took = now.saturating_duration_since(r.since);
        if took < LONG && !r.background {
            self.short += 1;
            return;
        }
        let memory_bytes = r.memory.filter(|_| !r.together && !r.background);
        r.until(now);
        let (seconds, together, gap, background) = (took.as_secs(), r.together, r.gap, r.background);
        self.commands.push(Long { command: r.command, seconds, together, memory_bytes, gap, background });
    }

    fn measures(&self) -> Measures {
        let sandboxes = self.peaks.iter().map(|(name, peak)| {
            let all: Vec<_> = self.containers.iter().filter(|b| b.name == *name).collect();
            let cpu = all.iter().filter_map(|b| b.cpu_ns).reduce(|a, b| a + b);
            Sandbox {
                name: name.clone(),
                times: all.len() as u64,
                measured: all.iter().filter(|b| b.measured).count() as u64,
                gap_seconds: all.iter().map(|b| b.gap).sum::<Duration>().as_secs(),
                used: Used { cpu_ms: cpu.map(|ns| ns / 1_000_000), ..*peak },
            }
        });
        let sandboxes: Vec<_> = sandboxes.collect();
        let cpu_ms = sandboxes.iter().filter_map(|s| s.used.cpu_ms).reduce(|a, b| a + b);
        Measures {
            whole: Used { cpu_ms, ..self.whole },
            sandboxes,
            checks: self.checks.clone(),
            commands: self.commands.clone(),
            short: self.short,
        }
    }
}

/// Follows the sandboxes of one run.
#[derive(Clone, Default)]
pub struct Meter(Arc<(Mutex<State>, Condvar)>);

/// What a check has used when it starts.
pub struct Started(Option<u64>);

impl Meter {
    /// Also after a panic of another thread: numbers are not worth a task.
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.0.lock().unwrap_or_else(|broken| broken.into_inner())
    }

    /// Has the layer read until `end`. Nothing waits for this thread, so an answer that never comes holds nobody.
    pub(crate) fn start(&self, mut layer: Command, errors: PathBuf) {
        let meter = self.clone();
        layer.stdin(Stdio::piped()).stdout(Stdio::piped());
        // Without the thread there are no numbers, and nothing else changes.
        let _ = thread::Builder::new().spawn(move || {
            while let Some(output) = meter.spawn(&mut layer, &errors) {
                meter.follow(output);
                thread::sleep(AGAIN);
            }
        });
    }

    /// `None` when it is over.
    fn spawn(&self, layer: &mut Command, errors: &Path) -> Option<Option<std::process::ChildStdout>> {
        let mut state = self.state();
        if state.over {
            return None;
        }
        let log = Log::open(errors).ok();
        layer.stderr(if log.is_some() { Stdio::piped() } else { Stdio::null() });
        let Ok(mut child) = layer.spawn() else { return Some(None) };
        if let (Some(log), Some(errors)) = (log, child.stderr.take()) {
            let meter = self.clone();
            let writes = thread::Builder::new().spawn(move || {
                let _ = log.copy(errors);
                meter.state().writing -= 1;
                meter.0.1.notify_all();
            });
            // It cannot be done before this: the state is locked.
            state.writing += u32::from(writes.is_ok());
        }
        (state.ask, state.asked, state.answered) = (child.stdin.take(), 0, 0);
        let output = child.stdout.take();
        state.child = Some(child);
        Some(output)
    }

    fn follow(&self, output: Option<std::process::ChildStdout>) {
        let mut lines = vec![];
        for text in output.into_iter().flat_map(|o| BufReader::new(o).lines()).map_while(Result::ok) {
            if let Some(answered) = text.strip_prefix(". ") {
                let mut state = self.state();
                if !state.over {
                    state.read(&lines, Instant::now());
                }
                state.answered = answered.parse().unwrap_or(state.answered);
                lines.clear();
                self.0.1.notify_all();
            } else {
                lines.extend(Line::of(&text));
            }
        }
        let mut state = self.state();
        state.ask = None;
        if let Some(mut child) = state.child.take() {
            // It closed its output, so there is nothing more to get from it.
            let _ = child.kill();
            let _ = child.wait();
        }
        self.0.1.notify_all();
    }

    /// A reading from now, or `false` without one. While the last one asked for did not come, it does not wait again.
    fn fresh(&self) -> bool {
        let mut state = self.state();
        if state.asked > state.answered || state.ask.as_mut().is_none_or(|ask| ask.write_all(b"\n").is_err()) {
            return false;
        }
        state.asked += 1;
        let waiting = |s: &mut State| s.ask.is_some() && s.asked > s.answered;
        let waited = self.0.1.wait_timeout_while(state, PATIENCE, waiting);
        let (state, _) = waited.unwrap_or_else(|broken| broken.into_inner());
        state.ask.is_some() && state.answered >= state.asked
    }

    pub(crate) fn made(&self, name: &str) {
        self.state().made(name);
    }

    pub(crate) fn ready(&self, name: &str) {
        self.state().ready(name, Instant::now());
    }

    /// Just before this one is destroyed.
    pub(crate) fn closing(&self, name: &str) {
        self.fresh();
        self.closed(Some(name));
    }

    /// `None` for all of them.
    pub(crate) fn closed(&self, name: Option<&str>) {
        self.state().closed(name, Instant::now());
    }

    pub(crate) fn disks(&self, text: &str, since: Instant) {
        self.state().disks(text, since);
    }

    pub(crate) fn event(&self, sandbox: &str, event: &str) {
        let Ok(event) = serde_json::from_str::<Value>(event) else { return };
        self.state().event(sandbox, &event, Instant::now());
    }

    /// The agent ended, and with it the commands that did not get to their end.
    pub(crate) fn agent_ended(&self) {
        let mut state = self.state();
        for r in std::mem::take(&mut state.running) {
            state.ended(r, Instant::now());
        }
    }

    /// Nothing else runs in the sandbox of the checks.
    pub(crate) fn check_starts(&self, sandbox: &str) -> Started {
        let fresh = self.fresh();
        let mut state = self.state();
        let cpu = state.cpu_now.get(sandbox).copied().filter(|_| fresh);
        state.running = vec![Running::new("", sandbox, String::new(), Instant::now())];
        Started(cpu)
    }

    pub(crate) fn check_ended(&self, sandbox: &str, command: &str, seconds: u64, before: Started) {
        // The peaks only count while it ran: a short one may have none, and what came after it is not its own.
        let mut ran = self.state().running.pop();
        ran.iter_mut().for_each(|r| r.until(Instant::now()));
        let fresh = self.fresh();
        let mut state = self.state();
        let after = state.cpu_now.get(sandbox).copied().filter(|_| fresh);
        let cpu_ms = before.0.zip(after).and_then(|(a, b)| b.checked_sub(a)).map(|ns| ns / 1_000_000);
        let (memory_bytes, disk_bytes, gap) = ran.map_or((None, None, false), |r| (r.memory, r.disk, r.gap));
        let used = Used { cpu_ms, memory_bytes, disk_bytes };
        state.checks.push(Check { command: command.into(), seconds, used, gap });
    }

    pub fn measures(&self) -> Measures {
        self.state().measures()
    }

    /// Stops reading.
    pub(crate) fn end(&self) {
        self.fresh();
        let mut state = self.state();
        state.closed(None, Instant::now());
        (state.over, state.ask) = (true, None);
        if let Some(child) = &mut state.child {
            let _ = child.kill();
        }
        // What it already said is not lost if `gaia` ends now.
        drop(self.0.1.wait_timeout_while(state, PATIENCE, |s| s.writing > 0));
    }
}

/// Also when what was being measured panics.
pub(crate) struct Ending<'a>(pub &'a Meter);

impl Drop for Ending<'_> {
    fn drop(&mut self) {
        self.0.end();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const MB: u64 = 1 << 20;

    fn read(s: &mut State, now: Instant, lines: &[&str]) {
        let lines: Vec<_> = lines.iter().filter_map(|l| Line::of(l)).collect();
        s.read(&lines, now);
    }

    fn sandbox(s: &State, name: &str) -> Sandbox {
        s.measures().sandboxes.into_iter().find(|s| s.name == name).unwrap()
    }

    #[test]
    fn peaks_are_by_sandbox_and_the_whole_is_what_they_had_at_the_same_time() {
        let (mut s, start) = (State::default(), Instant::now());
        let at = |seconds| start + Duration::from_secs(seconds);
        s.made("agent");
        s.made("agent-proxy");
        s.ready("agent", at(0));
        s.disks("agent 2048\nagent 1024\n", at(0));
        read(
            &mut s,
            at(1),
            &[&format!("a agent 1000000000 {} -", 300 * MB), &format!("p agent-proxy 5000000 {} 0", MB)],
        );
        // The proxy has its own peak at another moment, and Docker did not say the memory of the other one.
        read(&mut s, at(2), &["a agent 3000000000 - -", &format!("p agent-proxy 6000000 {} 0", 9 * MB)]);
        s.closed(None, at(3));
        let agent = sandbox(&s, "agent");
        assert_eq!(agent.used, Used { cpu_ms: Some(3000), memory_bytes: Some(300 * MB), disk_bytes: Some(2 * MB) });
        assert_eq!(sandbox(&s, "agent-proxy").used.disk_bytes, Some(0), "zero is known when Docker says it");
        let whole = Used { cpu_ms: Some(3006), memory_bytes: Some(301 * MB), disk_bytes: Some(MB) };
        assert_eq!(s.measures().whole, whole);
    }

    #[test]
    fn what_was_not_read_is_unknown_or_at_least_and_never_zero() {
        let (mut s, start) = (State::default(), Instant::now());
        let at = |seconds| start + Duration::from_secs(seconds);
        s.made("agent");
        s.closed(Some("agent"), at(9));
        let text = s.measures().to_string();
        assert!(text.contains("- agent: CPU unknown, peak memory unknown, disk unknown"), "{text}");
        assert!(text.starts_with("Sandboxes, all together: CPU unknown, peak memory unknown, disk unknown"), "{text}");
        // Of two copies one was seen, and the two that were count each on its own.
        for (id, cpu) in [("x", 2), ("y", 3)] {
            s.made("agent-copy");
            read(&mut s, at(10), &[&format!("{id} agent-copy {cpu}000000000 1048576 -")]);
            s.closed(Some("agent-copy"), at(11));
        }
        s.made("agent-copy");
        s.closed(Some("agent-copy"), at(12));
        let copy = sandbox(&s, "agent-copy");
        assert_eq!((copy.times, copy.measured, copy.used.cpu_ms), (3, 2, Some(5000)));
        let text = s.measures().to_string();
        let line =
            "agent-copy: CPU at least 5.0 s, peak memory at least 1 MB, disk unknown, 3x, 1 of them not measured";
        assert!(text.contains(line), "{text}");
        assert_eq!(Measures::default().to_string(), "Sandboxes: none");
        assert_eq!((size(0), size(4096)), ("0 MB".into(), "less than 1 MB".into()));
    }

    #[test]
    fn the_cpu_of_a_difference_and_of_a_copy_is_at_least_and_so_is_the_whole() {
        for name in ["agent-diff", "agent-copy"] {
            let (mut s, now) = (State::default(), Instant::now());
            s.made("agent");
            read(&mut s, now, &["a agent 1000000000 1048576 0"]);
            let text = s.measures().to_string();
            assert!(text.contains("all together: CPU 1.0 s, ") && text.contains("- agent: CPU 1.0 s, "), "{text}");
            s.made(name);
            read(
                &mut s,
                now,
                &["a agent 1000000000 1048576 0", "b x 0 0 0", &format!("c {name} 2000000000 1048576 0")],
            );
            s.closed(None, now);
            let text = s.measures().to_string();
            // Only the CPU goes on after the last reading.
            assert!(text.contains("all together: CPU at least 3.0 s, peak memory 2 MB, disk 0 MB"), "{text}");
            assert!(text.contains(&format!("- {name}: CPU at least 2.0 s, peak memory 1 MB, disk 0 MB")), "{text}");
            assert!(text.contains("- agent: CPU 1.0 s, "), "the others say what they used: {text}");
        }
    }

    #[test]
    fn a_command_in_the_background_goes_on_until_the_agent_ends() {
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        let bash = |id: &str, background: bool| {
            let input = json!({"command": id, "run_in_background": background});
            json!({"message": {"content": [{"type": "tool_use", "id": id, "name": "Bash", "input": input}]}})
        };
        let end = |id: &str, error: bool| json!({"message": {"content": [{"type": "tool_result", "tool_use_id": id, "is_error": error}]}});
        // Claude Code also puts one there by itself, when it takes too long, and says so next to the answer.
        let moved = |id: &str| {
            let mut event = end(id, false);
            event["tool_use_result"] = json!({"backgroundTaskId": "b1"});
            event
        };
        for (asked, answer) in [(true, end("server", false)), (false, moved("server"))] {
            let meter = Meter::default();
            let mut s = meter.state();
            s.event("agent", &bash("server", asked), at(0));
            s.event("agent", &answer, at(1));
            s.event("agent", &bash("build", false), at(2));
            read(&mut s, at(9), &["a agent 1 1048576 -"]);
            s.event("agent", &end("build", false), at(20));
            drop(s);
            let m = meter.measures();
            let only: Vec<_> = m.commands.iter().map(|c| (c.command.as_str(), c.together, c.memory_bytes)).collect();
            assert_eq!((only, m.short), (vec![("Bash build", true, None)], 0));
            meter.agent_ended();
            let m = meter.measures();
            assert!(m.short == 0 && m.commands[1].background && !m.commands[0].background, "{m:?}");
            assert!(m.commands[1].memory_bytes.is_none());
            let shown = m.to_string();
            assert!(shown.contains("- in the background, not measured: Bash server"), "{shown}");
            assert!(!shown.contains("of less than"), "{shown}");
        }
        // One that did not even start is not there for the next.
        let mut s = State::default();
        s.event("agent", &bash("refused", true), at(0));
        s.event("agent", &end("refused", true), at(1));
        s.event("agent", &bash("build", false), at(2));
        s.event("agent", &end("build", false), at(20));
        let m = s.measures();
        assert_eq!((m.short, m.commands.len(), m.commands[0].together), (1, 1, false));
        // From before the background was known.
        let old = r#"{"command":"Bash x","seconds":12,"together":false,"memory_bytes":1,"gap":false}"#;
        assert!(!serde_json::from_str::<Long>(old).unwrap().background);
    }

    #[test]
    fn a_time_without_readings_is_said() {
        let (mut s, start) = (State::default(), Instant::now());
        let at = |seconds| start + Duration::from_secs(seconds);
        s.made("agent");
        s.ready("agent", at(0));
        read(&mut s, at(1), &["a agent 1000000000 1048576 -"]);
        read(&mut s, at(3), &["a agent 1000000000 1048576 -"]);
        assert_eq!(sandbox(&s, "agent").gap_seconds, 0);
        read(&mut s, at(43), &["a agent 1000000000 1048576 -"]);
        s.closed(Some("agent"), at(63));
        // It is still there for a moment, and that is not a time without readings.
        read(&mut s, at(80), &["a agent 1000000000 1048576 -"]);
        s.closed(None, at(99));
        let text = s.measures().to_string();
        assert!(text.contains("CPU at least 1.0 s") && text.contains("without a reading for 1 min 0 s"), "{text}");
    }

    #[test]
    fn only_a_long_command_that_ran_alone_gets_the_peak() {
        let (mut s, start) = (State::default(), Instant::now());
        let at = |seconds| start + Duration::from_secs(seconds);
        let bash = |id: &str, command: &str| json!({"type": "tool_use", "id": id, "name": "Bash", "input": {"command": command}});
        let event = |parts: &[Value]| json!({"message": {"content": parts}});
        let end = |id: &str| event(&[json!({"type": "tool_result", "tool_use_id": id})]);
        let mut second = 0;
        let mut goes_on = |s: &mut State, seconds: u64, memory: u64| {
            for _ in 0..seconds {
                second += 1;
                read(s, at(second), &[&format!("a agent 1 {} -", memory * MB), "c agent-copy 1 9999999999 -"]);
            }
            at(second)
        };
        let now = goes_on(&mut s, 1, 900);
        s.event("agent", &event(&[bash("1", "long\nsecret line")]), now);
        s.event("agent", &event(&[bash("1", "long\nsecret line")]), now);
        let now = goes_on(&mut s, 10, 700);
        s.event("agent", &end("1"), now);
        let now = goes_on(&mut s, 1, 800);
        s.event("agent", &event(&[bash("2", "short")]), now);
        let now = goes_on(&mut s, 9, 100);
        s.event("agent", &end("2"), now);
        // Asked for together: the second may only have waited for the first.
        s.event("agent", &event(&[bash("3", "one"), bash("4", "two")]), now);
        let now = goes_on(&mut s, 12, 100);
        s.event("agent", &end("3"), now);
        s.event("agent", &end("4"), now);
        // Nothing was read while this one ran.
        s.event("agent", &event(&[bash("5", "blind")]), now);
        s.event("agent", &end("5"), now + Duration::from_secs(20));
        let m = s.measures();
        let peaks: Vec<_> = m.commands.iter().map(|c| (c.command.as_str(), c.together, c.memory_bytes)).collect();
        let expected = [
            ("Bash long", false, Some(700 * MB)),
            ("Bash one", true, None),
            ("Bash two", true, None),
            ("Bash blind", false, None),
        ];
        assert_eq!((peaks.as_slice(), m.short), (expected.as_slice(), 1));
        let text = m.to_string();
        for line in [
            "- 10 s, 700 MB: Bash long\n",
            "- 12 s, not measured, because another one ran at the same time: Bash one\n",
            "- 20 s, unknown: Bash blind\n",
            "- 1 of less than 10 s: not measured",
        ] {
            assert!(text.contains(line), "{line}\n{text}");
        }
    }
}
