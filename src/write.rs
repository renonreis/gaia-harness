//! The second stage: the code, compared with the contract and checked in a clean sandbox.
use crate::layer::Layer;
use crate::progress::{PREPARING, Waiting};
use crate::record::{Check, Question, Task};
use crate::stage::{self, Contract, Report};
use crate::task::{Ask, Harness, REPO, Rules, Writes};
use crate::{Kind, Result, Stop, checks, cmd, guard, keep};
use std::fs;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

/// Endings of the files that count as images, in lower case. The architecture document has the same list.
const IMAGES: [&str; 15] = [
    ".png", ".apng", ".jpg", ".jpeg", ".webp", ".gif", ".svg", ".avif", ".bmp", ".ico", ".tif", ".tiff", ".heic",
    ".heif", ".jxl",
];

impl Harness {
    /// Writes the code until the checks pass or the attempts run out.
    pub(crate) fn execute(&self, t: &mut Task, rules: &Rules) -> Result<()> {
        let contract = t.contract()?;
        let questions = self.record.questions(t.id)?;
        // After CI, or after the review, there is one round of correction, besides the attempts of the first version.
        let limit = if ["fix", "rework", "revise"].contains(&t.stage.as_str()) { 1 } else { rules.limits.attempts };
        loop {
            let done = self.record.attempts(t.id, &t.stage)?;
            if done >= limit {
                let mut text = format!("{done} attempt(s) were not enough. What was still wrong:\n{}", t.feedback);
                // Since then, CI may have passed without the correction. If it did not, nothing else is tried.
                if t.stage == "fix" && self.continuing.get() {
                    match self.ci(t, &rules.project) {
                        Err(Stop::Waiting(Kind::Ci, why)) => text = format!("{why}\n{text}"),
                        result => return result,
                    }
                }
                return Err(Stop::Limit(Kind::Gate, text));
            }
            if self.outdated(t)? {
                return Ok(());
            }
            let change = t.change(&self.state)?;
            if let Some(change) = &change {
                // One from a version that still showed them to the author. It does not apply where they are missing.
                keep::seen(&self.repo, &t.base_commit, change, &self.edit_yourself(t)?)?;
            }
            let told = contract.to_carry_out();
            let runs = self.record.cut(t)?.into_iter();
            let mut copies = runs.map(|run| self.state.join("runs").join(run).join(keep::UNFINISHED));
            let writes = Writes { base: t.base_commit.clone(), unfinished: copies.find(|file| file.is_file()) };
            let mut feedback = t.feedback.clone();
            // What failed in CI already comes with this. An answer of the person may seem to ask for an image.
            if t.stage != "fix" && self.keeps_images(t, rules)? {
                feedback += "\nDo not add, change or remove an image, even if an answer mentions one: the person did not allow it.";
            }
            let ask = Ask {
                text: stage::request(&t.title, &t.request, Some(&told), &questions, &feedback) + &rules.adjusting(),
                instructions: stage::execute_instructions(
                    rules.project.language.as_deref().unwrap_or("English"),
                    rules.limits,
                    &rules.project.checks,
                    &rules.standards,
                ),
                schema: stage::report_schema(),
                tools: stage::EXECUTE_TOOLS,
                writes: Some(writes),
            };
            let result = self.step(t, done + 1, rules, |layer, step| {
                let answer = self.agent(layer, step, rules, change.as_deref(), ask)?;
                let report = match stage::read::<Report>(answer) {
                    Ok(r) => r,
                    Err(e) => return Ok(vec![e]),
                };
                let diff = layer.get_diff("agent")?;
                let next = format!("Nothing of this attempt was used. {}", self.edit_yourself(t)?);
                keep::seen(&self.repo, &t.base_commit, &diff, &next)?;
                // Before the sandbox is gone: after that, a crash would lose it. If it is refused, the worktree stays: this
                // change never got there, and the person may have worked in it.
                let clean = keep::save_change(&self.repo, &t.base_commit, layer, &diff)?;
                layer.destroy("agent")?;
                if !clean {
                    let why = "the model token showed up in the change. Revoke it and look at the logs";
                    return Err(Stop::Refused(why.into()));
                }
                let (mut problems, others) = self.compare(t, rules, &contract, &report, &diff)?;
                if problems.is_empty() {
                    problems = self.checks(layer, step, rules, &diff)?;
                } else {
                    // They take minutes, and what is missing may change what they have to test.
                    problems.push("the checks did not run: they wait for a change that matches the contract".into());
                }
                problems.extend(others);
                // Written before the end of the attempt is: a crash in between must not lose finished work.
                let mut new = t.clone();
                new.change_run = layer.folder().file_name().map(|n| n.to_string_lossy().into_owned());
                new.report = Some(serde_json::to_string(&report)?);
                new.feedback = problems.join("\n");
                if problems.is_empty() {
                    new.stage = "review".into();
                }
                // What the review saw had passed the checks, so only something that passes them too takes its place.
                if problems.is_empty() || !["rework", "revise"].contains(&t.stage.as_str()) {
                    self.record.save(&new)?;
                    let _ = fs::remove_file(layer.folder().join(keep::UNFINISHED));
                }
                Ok(problems)
            });
            // Also when it was cut right after the change was saved: what is in memory is older than that.
            if let Some(saved) = self.record.latest(&t.repo, t.issue)? {
                *t = saved;
            }
            let problems = result?;
            if problems.is_empty() {
                return Ok(());
            }
            t.feedback = problems.join("\n");
            self.record.save(t)?;
            say!("Still wrong:\n{}\n", cmd::tail(t.feedback.as_bytes(), 15));
        }
    }

    /// Whether an image should change is for the person, who sees it in the visual check. A new one there would pass. After
    /// CI, only `--images` allows it: nothing guesses it from what they wrote.
    fn keeps_images(&self, t: &Task, rules: &Rules) -> Result<bool> {
        let after_ci = t.stage == "fix" || self.record.attempts(t.id, "fix")? > 0;
        Ok(after_ci && !rules.project.visual_checks.is_empty() && !self.record.images_asked(t.id)?)
    }

    /// For the last message: why an image that the person asked for may be missing, and how to ask for it. Nothing guesses
    /// if they asked for one, so it comes after any other thing they wanted, once the author had the round to do it.
    pub(crate) fn without_images(&self, t: &Task, rules: &Rules) -> Result<String> {
        let questions = self.record.questions(t.id)?;
        let done = questions.iter().any(Question::instead) && self.record.attempts(t.id, "revise")? > 0;
        // With an open question, it is not the last message. A merged pull request gets no adjustment.
        let goes_on = questions.iter().any(|q| q.answer.is_none()) || t.merge.is_some();
        if !done || goes_on || !self.keeps_images(t, rules)? {
            return Ok(String::new());
        }
        Ok(format!(
            "\nIf you asked for an image and it is missing: no answer had --images, and without it a correction after CI changes \
             no image. To ask for it, from what the pull request has now: gaia correct {} \"...\" --why \"...\" --apply",
            t.issue
        ))
    }

    /// Compares what was written with what was promised. Everything here reads the change, without running it.
    fn compare(
        &self,
        t: &Task,
        rules: &Rules,
        c: &Contract,
        r: &Report,
        diff: &[u8],
    ) -> Result<(Vec<String>, Vec<String>)> {
        if diff.is_empty() {
            return Ok((vec!["nothing changed".into()], vec![]));
        }
        let (worktree, files) = keep::prepare(&self.state, &self.record, t, diff)?;
        // In plain text: in the change itself, which has the file names, a file marked as binary would be encoded.
        let added = worktree.added(&t.base_commit)?;
        let lines = guard::lines(&files);
        if lines > rules.limits.lines {
            return Err(Stop::Limit(
                Kind::Limit,
                format!("the change has {lines} lines and the limit is {}. Split the issue", rules.limits.lines),
            ));
        }
        let mut others = stage::report_problems(r);
        if let Err(e) = guard::rule("secrets", &r.title) {
            // The other rule about the title quotes what it refuses, and the secret could be in it.
            others.retain(|problem| !problem.starts_with("`title`"));
            others.push(format!("`title`: {e}"));
        }
        let text = stage::pull_request(t.issue, c, r, guard::Risk::High, &[]);
        for (what, kind, text) in [
            ("the pull request", "text", &text),
            ("the pull request", "secrets", &text),
            ("the change", "secrets", &added),
        ] {
            others.extend(guard::rule(kind, text).err().map(|e| format!("{what}: {e}")));
        }
        let instead = self.record.questions(t.id)?.iter().any(Question::instead);
        let keeps = self.keeps_images(t, rules)?;
        if let Some(sent) = t.head.as_ref().filter(|_| keeps) {
            let image = |path: &str| IMAGES.iter().any(|e| path.to_lowercase().ends_with(e));
            for f in worktree.changed(sent)?.iter().filter(|f| image(&f.path)) {
                others.push(format!("`{}` is an image: leave it as it was, the person decides", cmd::name(&f.path)));
            }
        }
        Ok((stage::change_problems(c, r, &files, instead), others))
    }

    /// The project's checks, in a clean copy, without the token and without access to the model.
    fn checks(&self, layer: &Layer, step: i64, rules: &Rules, diff: &[u8]) -> Result<Vec<String>> {
        let mut problems = Vec::new();
        let preparing = Waiting::on(PREPARING);
        layer.create("checks", Some(""))?;
        // A repository of its own: inside another one, `git apply` would silently skip files.
        self.repository(layer, "checks", REPO, &rules.releases)?;
        layer.must("checks", REPO, &["git", "apply", "--whitespace=nowarn", "-"], diff)?;
        drop(preparing);
        let commands = rules.install.into_iter().chain(rules.project.checks.iter().map(String::as_str));
        for (i, check) in commands.enumerate() {
            say!("run  {check}");
            let started = SystemTime::now().duration_since(UNIX_EPOCH).ok().map(|d| d.as_secs());
            let measured = layer.meter.check_starts("checks");
            let (start, running) = (Instant::now(), Waiting::on(&format!("Running {check}")));
            let output = layer.shell("checks", REPO, check)?;
            let (passed, seconds) = (output.status.success(), start.elapsed().as_secs());
            drop(running);
            layer.meter.check_ended("checks", check, seconds, measured);
            say!("{} {check} ({seconds} s)", if passed { "ok  " } else { "FAIL" });
            let log = output.stdout;
            // A check that ended because its sandbox did says nothing about the change.
            let alive = if passed { Ok(()) } else { layer.must("checks", REPO, &["true"], b"") };
            let cut = alive.is_err();
            let failed_tests = if passed || cut { None } else { checks::failed_tests(&log) };
            let (command, exit_code) = (check.to_string(), output.status.code().filter(|_| !cut));
            self.record.add_check(step, &Check { command, passed, seconds, started, exit_code, failed_tests, cut })?;
            guard::Log::whole(&layer.folder().join(format!("check-{}.log", i + 1)), &log)?;
            alive?;
            if !passed {
                problems.push(format!("the check `{check}` failed:\n{}", cmd::tail(&log, 60)));
                if rules.install == Some(check) {
                    break; // Without the packages, every other check would only repeat it.
                }
            }
        }
        Ok(problems)
    }
}
