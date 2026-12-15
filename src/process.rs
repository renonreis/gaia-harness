//! Child processes that can be stopped with everything they started.
//!
//! Each child leads a process group of its own, so a test server left behind
//! by a check, or the tools of an agent, go with it. The price is that a
//! Ctrl-C in the terminal no longer reaches them: [`stop_all`] does that job,
//! called from the signal handler in `main`.

use std::io::Read;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::Result;

/// How long a child has to end by itself once asked to.
pub const GRACE: Duration = Duration::from_secs(10);
const POLL: Duration = Duration::from_millis(20);
/// The same for everything at once, when a person is waiting for the prompt.
const STOP_GRACE: Duration = Duration::from_secs(3);
/// Time for a run whose child just ended to close its log.
const LAST_WORDS: Duration = Duration::from_millis(300);

/// Lets a person go on using the machine: several cards may be compiling at
/// once. Every child inherits it.
const NICENESS: &str = "10";

/// Gives way to whatever else runs here. Work goes on without it when the
/// system refuses.
pub fn yield_to_others() {
    let _ = Command::new("renice")
        .args(["-n", NICENESS, "-p", &std::process::id().to_string()])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// The groups that are running now.
static RUNNING: Mutex<Vec<u32>> = Mutex::new(Vec::new());

fn running() -> std::sync::MutexGuard<'static, Vec<u32>> {
    // A panic while holding the list leaves it whole: it only grows or shrinks.
    RUNNING.lock().unwrap_or_else(|broken| broken.into_inner())
}

fn signal(group: u32, name: &str) {
    // The `kill` command, because the standard library can only kill the child
    // itself, not its group. The target may be gone already.
    let _ = Command::new("kill")
        .args([name, "--", &format!("-{group}")])
        .stderr(Stdio::null())
        .status();
}

/// Set once Gaia was told to stop. From then on no child starts: the run goes
/// on for a moment on its own thread, and would answer a check that was just
/// interrupted with another call to the agent.
static STOPPING: AtomicBool = AtomicBool::new(false);

/// Whether Gaia was told to stop. What fails from then on failed because of
/// that.
pub fn stopping() -> bool {
    STOPPING.load(Ordering::Relaxed)
}

/// Stops every running child, for when Gaia itself is told to stop. Waits a
/// little, so a run can still write to its log how it ended.
pub fn stop_all() {
    let groups = {
        let running = running();
        STOPPING.store(true, Ordering::Relaxed);
        running.clone()
    };
    for group in &groups {
        signal(*group, "-INT");
    }
    let deadline = Instant::now() + STOP_GRACE;
    while !running().is_empty() && Instant::now() < deadline {
        thread::sleep(POLL);
    }
    for group in running().iter() {
        signal(*group, "-KILL");
    }
    thread::sleep(LAST_WORDS);
}

/// A running child and its group. Dropping it kills what is left of both.
pub struct Group {
    pub child: Child,
    id: u32,
}

impl Group {
    pub fn spawn(command: &mut Command) -> std::io::Result<Self> {
        // Held while starting, or a Ctrl-C in between would miss the child.
        let mut running = running();
        if STOPPING.load(Ordering::Relaxed) {
            return Err(std::io::Error::other("Gaia was told to stop"));
        }
        let child = command.process_group(0).spawn()?;
        let id = child.id();
        running.push(id);
        Ok(Self { child, id })
    }

    /// Asks the group to end, as Ctrl-C would.
    pub fn interrupt(&self) {
        signal(self.id, "-INT");
    }

    pub fn kill(&self) {
        signal(self.id, "-KILL");
    }

    /// Waits until `deadline`; `None` when the child is still running then.
    pub fn wait_until(&mut self, deadline: Instant) -> std::io::Result<Option<ExitStatus>> {
        loop {
            if let Some(status) = self.child.try_wait()? {
                return Ok(Some(status));
            }
            if Instant::now() >= deadline {
                return Ok(None);
            }
            thread::sleep(POLL);
        }
    }
}

impl Drop for Group {
    fn drop(&mut self) {
        self.kill();
        let _ = self.child.wait();
        running().retain(|id| *id != self.id);
    }
}

#[derive(Debug)]
pub struct Finished {
    /// What was printed, standard output first.
    pub output: String,
    /// Only what went to standard output, for a program that answers there.
    pub stdout: String,
    pub success: bool,
    /// It did not end in time and was stopped.
    pub timed_out: bool,
}

/// Runs a command to its end, or for as long as `timeout`.
pub fn run(command: &mut Command, timeout: Duration) -> Result<Finished> {
    let mut group = Group::spawn(
        command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped()),
    )?;
    let readers = [
        group.child.stdout.take().map(read),
        group.child.stderr.take().map(read),
    ];
    let status = group.wait_until(Instant::now() + timeout)?;
    // Before reading to the end: something it left in the background would
    // keep the pipes open.
    drop(group);
    let mut printed: Vec<String> = readers
        .into_iter()
        .flatten()
        .map(|reader| reader.join().unwrap_or_default())
        .collect();
    Ok(Finished {
        output: printed.join("\n"),
        stdout: printed.swap_remove(0),
        success: status.is_some_and(|status| status.success()),
        timed_out: status.is_none(),
    })
}

/// Reads a pipe on another thread, so a child that fills one while Gaia waits
/// on the other cannot block.
pub fn read(mut pipe: impl Read + Send + 'static) -> thread::JoinHandle<String> {
    thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = pipe.read_to_end(&mut bytes);
        String::from_utf8_lossy(&bytes).into_owned()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sh(script: &str, timeout: Duration) -> Finished {
        run(Command::new("sh").args(["-c", script]), timeout).unwrap()
    }

    #[test]
    fn a_command_that_ends_gives_its_output_and_result() {
        let good = sh("echo out; echo err >&2", GRACE);
        assert!(good.success && !good.timed_out);
        assert_eq!(good.output, "out\n\nerr\n");
        assert_eq!(good.stdout, "out\n");
        assert!(!sh("exit 3", GRACE).success);
    }

    #[test]
    fn a_command_that_hangs_is_stopped_and_keeps_what_it_printed() {
        let started = Instant::now();
        let hung = sh("echo before; sleep 30", Duration::from_millis(300));
        assert!(hung.timed_out && !hung.success);
        assert_eq!(hung.output.trim(), "before");
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn what_a_command_leaves_in_the_background_goes_with_it() {
        let started = Instant::now();
        let left = sh("sleep 30 & echo $!", GRACE);
        assert!(left.success);
        assert!(started.elapsed() < Duration::from_secs(5));
        // A process that was killed is there until the system collects it.
        let alive = || {
            let found = Command::new("kill")
                .args(["-0", left.output.trim()])
                .stderr(Stdio::null())
                .status();
            found.unwrap().success()
        };
        while alive() {
            assert!(
                started.elapsed() < Duration::from_secs(20),
                "the sleep is still running"
            );
            thread::sleep(POLL);
        }
    }
}
