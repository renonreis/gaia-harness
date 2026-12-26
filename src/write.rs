//! The second stage: the code, compared with the contract and checked in a clean sandbox.
use crate::layer::Layer;
use crate::record::Task;
use crate::stage::{self, Contract, Report};
use crate::task::{Ask, Harness, Rules};
use crate::{Result, Stop, cmd, guard, keep};
use std::fs;
use std::time::Instant;

impl Harness {
    /// Writes the code until the checks pass or the attempts run out.
    pub(crate) fn execute(&self, t: &mut Task, rules: &Rules) -> Result<()> {
        let contract = t.contract()?;
        let questions = self.record.questions(t.id)?;
        // After CI there is one round of correction, besides the attempts of the first version.
        let limit = if t.stage == "fix" { 1 } else { rules.limits.attempts };
        loop {
            let done = self.record.attempts(t.id, &t.stage)?;
            if done >= limit {
                let text = format!("{done} attempt(s) were not enough. What was still wrong:\n{}", t.feedback);
                return Err(Stop::Limit(text));
            }
            let change = t.change(&self.state)?;
            let ask = Ask {
                text: stage::request(&t.title, &t.request, Some(&contract.contract), &questions, &t.feedback),
                instructions: stage::execute_instructions(
                    rules.project.language.as_deref().unwrap_or("English"),
                    rules.limits,
                    &rules.project.checks,
                    &rules.standards,
                ),
                schema: stage::report_schema(),
                tools: stage::EXECUTE_TOOLS,
            };
            let mut new = None;
            let problems = self.step(t, done + 1, rules, |layer, step| {
                let answer = self.agent(layer, step, &rules.domains, change.as_deref(), ask)?;
                let report = match stage::read::<Report>(answer) {
                    Ok(r) => r,
                    Err(e) => return Ok(vec![e]),
                };
                let file = layer.folder().join("change.diff");
                fs::write(&file, layer.get_diff("agent", &layer.folder().join("original.tar"))?)?;
                layer.destroy("agent")?;
                if layer.has_token(&file)? {
                    fs::remove_file(&file)?;
                    return Err(Stop::Waiting(
                        "the model token showed up in the change. Revoke it and look at the logs".into(),
                    ));
                }
                let mut problems = self.review(t, rules, &contract, &report, &fs::read(&file)?)?;
                new = Some((layer.folder(), report));
                problems.extend(self.checks(layer, step, rules, &fs::read(&file)?)?);
                Ok(problems)
            })?;
            if let Some((folder, report)) = new {
                t.change_run = folder.file_name().map(|n| n.to_string_lossy().into_owned());
                t.report = Some(serde_json::to_string(&report)?);
            }
            t.feedback = problems.join("\n");
            if problems.is_empty() {
                t.stage = "publish".into();
                return Ok(());
            }
            println!("Still wrong:\n{}\n", cmd::tail(t.feedback.as_bytes(), 15));
            self.record.save(t)?;
        }
    }

    /// Compares what was written with what was promised. Everything here reads the change, without running it.
    fn review(&self, t: &Task, rules: &Rules, c: &Contract, r: &Report, diff: &[u8]) -> Result<Vec<String>> {
        if diff.is_empty() {
            return Ok(vec!["nothing changed".into()]);
        }
        let worktree = self.repo.worktree(&keep::worktree(&self.state, t), &t.branch, &t.base_commit)?;
        let files = worktree.apply(&t.base_commit, diff)?;
        let lines = guard::lines(&files);
        if lines > rules.limits.lines {
            return Err(Stop::Limit(format!(
                "the change has {lines} lines and the limit is {}. Split the issue",
                rules.limits.lines
            )));
        }
        let mut problems = stage::change_problems(c, r, &files);
        let text = stage::pull_request(t.issue, c, r, guard::Risk::High, &[]);
        for (what, kind, text) in [
            ("the pull request", "text", &text),
            ("the pull request", "secrets", &text),
            ("the change", "secrets", &worktree.added(&t.base_commit)?),
        ] {
            problems.extend(guard::rule(kind, text).err().map(|e| format!("{what}: {e}")));
        }
        Ok(problems)
    }

    /// The project's checks, in a clean copy, without the token and without access to the model.
    fn checks(&self, layer: &Layer, step: i64, rules: &Rules, diff: &[u8]) -> Result<Vec<String>> {
        let mut problems = Vec::new();
        if diff.is_empty() {
            return Ok(problems);
        }
        const REPO: &str = "/work/repo";
        layer.create("checks", Some(""))?;
        layer.copy_in("checks", REPO, &fs::read(layer.folder().join("original.tar"))?)?;
        // A repository of its own: inside another one, `git apply` would silently skip files.
        layer.must("checks", REPO, &["git", "init", "-q"], b"")?;
        layer.must("checks", REPO, &["git", "apply", "--whitespace=nowarn", "-"], diff)?;
        for (i, check) in rules.project.checks.iter().enumerate() {
            let start = Instant::now();
            let output = layer.run_in("checks", REPO, &["sh", "-c", check], b"")?;
            let (passed, seconds) = (output.status.success(), start.elapsed().as_secs());
            println!("{} {check} ({seconds} s)", if passed { "ok  " } else { "FAIL" });
            self.record.add_check(step, check, passed, seconds)?;
            let log = [output.stdout, output.stderr].concat();
            fs::write(layer.folder().join(format!("check-{}.log", i + 1)), &log)?;
            if !passed {
                problems.push(format!("the check `{check}` failed:\n{}", cmd::tail(&log, 60)));
            }
        }
        Ok(problems)
    }
}
