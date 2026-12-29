//! The second stage: the code, compared with the contract and checked in a clean sandbox.
use crate::layer::Layer;
use crate::record::{Question, Task};
use crate::stage::{self, Contract, Report};
use crate::task::{Ask, Harness, REPO, Rules, Writes};
use crate::{Result, Stop, cmd, guard, keep};
use std::fs;
use std::time::Instant;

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
                let text = format!("{done} attempt(s) were not enough. What was still wrong:\n{}", t.feedback);
                return Err(Stop::Limit(text));
            }
            if self.outdated(t)? {
                return Ok(());
            }
            let change = t.change(&self.state)?;
            let told = contract.to_carry_out();
            let runs = self.record.cut(t)?.into_iter();
            let mut copies = runs.map(|run| self.state.join("runs").join(run).join(keep::UNFINISHED));
            let writes = Writes { base: t.base_commit.clone(), unfinished: copies.find(|file| file.is_file()) };
            let ask = Ask {
                text: stage::request(&t.title, &t.request, Some(&told), &questions, &t.feedback) + &rules.adjusting(),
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
                let file = layer.folder().join("change.diff");
                let diff = layer.get_diff("agent")?;
                fs::write(&file, &diff)?;
                // The checks take minutes, and a crash in the middle of them must not lose it either.
                let _ = keep::save_copy(&self.repo, &t.base_commit, layer, &diff);
                layer.destroy("agent")?;
                let (mut problems, others) = self.compare(t, layer, rules, &contract, &report, &diff)?;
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

    /// Compares what was written with what was promised. Everything here reads the change, without running it.
    fn compare(
        &self,
        t: &Task,
        layer: &Layer,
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
        let saved = ["added.txt", "change.diff"].map(|name| layer.folder().join(name));
        fs::write(&saved[0], &added)?;
        if layer.has_token(&saved[0])? || layer.has_token(&saved[1])? {
            for file in saved {
                fs::remove_file(file)?;
            }
            keep::forget(&self.state, t)?;
            return Err(Stop::Refused(
                "the model token showed up in the change. Revoke it and look at the logs".into(),
            ));
        }
        let lines = guard::lines(&files);
        if lines > rules.limits.lines {
            return Err(Stop::Limit(format!(
                "the change has {lines} lines and the limit is {}. Split the issue",
                rules.limits.lines
            )));
        }
        let mut others = stage::report_problems(r);
        let text = stage::pull_request(t.issue, c, r, guard::Risk::High, &[]);
        for (what, kind, text) in [
            ("the pull request", "text", &text),
            ("the pull request", "secrets", &text),
            ("the change", "secrets", &added),
        ] {
            others.extend(guard::rule(kind, text).err().map(|e| format!("{what}: {e}")));
        }
        let instead = self.record.questions(t.id)?.iter().any(Question::instead);
        // Whether an image should change is for the person, who sees it in the visual check. A new one there would pass.
        // What they asked for in the place of a decision may be exactly an image.
        let after_ci = t.stage == "fix" || self.record.attempts(t.id, "fix")? > 0;
        let theirs = after_ci && !instead && !rules.project.visual_checks.is_empty();
        if let Some(sent) = t.head.as_ref().filter(|_| theirs) {
            const IMAGES: [&str; 7] = [".png", ".jpg", ".jpeg", ".webp", ".gif", ".svg", ".avif"];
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
        layer.create("checks", Some(""))?;
        // A repository of its own: inside another one, `git apply` would silently skip files.
        self.repository(layer, "checks", REPO, &rules.releases)?;
        layer.must("checks", REPO, &["git", "apply", "--whitespace=nowarn", "-"], diff)?;
        let checks = rules.install.into_iter().chain(rules.project.checks.iter().map(String::as_str));
        for (i, check) in checks.enumerate() {
            let start = Instant::now();
            let output = layer.shell("checks", REPO, check)?;
            let (passed, seconds) = (output.status.success(), start.elapsed().as_secs());
            say!("{} {check} ({seconds} s)", if passed { "ok  " } else { "FAIL" });
            self.record.add_check(step, check, passed, seconds)?;
            let log = output.stdout;
            fs::write(layer.folder().join(format!("check-{}.log", i + 1)), &log)?;
            if !passed {
                // A check that ended because its sandbox did says nothing about the change.
                layer.must("checks", REPO, &["true"], b"")?;
                problems.push(format!("the check `{check}` failed:\n{}", cmd::tail(&log, 60)));
                if rules.install == Some(check) {
                    break; // Without the packages, every other check would only repeat it.
                }
            }
        }
        Ok(problems)
    }
}
