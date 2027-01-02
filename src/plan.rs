//! The first stage: the contract, and the questions that only the person answers.
use crate::record::{Question, Task};
use crate::stage::{self, Contract};
use crate::task::{Ask, Harness, Rules};
use crate::{Kind, Result, Stop, cmd, person};

/// Wrong contracts in a row before the task waits for the person.
const ATTEMPTS: usize = 2;

impl Harness {
    /// Writes the contract. It ends without open questions, or waits for the person.
    pub(crate) fn plan(&self, t: &mut Task, rules: &Rules) -> Result<()> {
        loop {
            // Before the other questions: who splits the task does not need them.
            let size = self.ask(t, "size")?;
            if size.iter().any(Question::splits) {
                // `finish` ends it.
                t.stage = "done".into();
                return Ok(());
            }
            let questions = self.ask(t, "contract")?;
            // The yes is for this contract. If it also asked something else, the answer to that needs another plan.
            if !size.is_empty() && t.contract().is_ok_and(|c| c.questions.is_empty()) {
                t.stage = "execute".into();
                return Ok(());
            }
            let split_above = self.personal.split_above();
            // From the record, so that running it again gives no more attempts.
            let wrong = self.record.wrong_contracts(t.id)?;
            let feedback = wrong.last().cloned().unwrap_or_default();
            if wrong.len() >= ATTEMPTS {
                return Err(self.wrong_twice(t, &feedback)?);
            }
            let text = stage::request(&t.title, &t.request, t.contract_text().as_deref(), &questions, &feedback);
            let ask = Ask {
                text: text + &rules.adjusting(),
                instructions: stage::plan_instructions(
                    rules.limits,
                    split_above,
                    self.personal.contract_language.as_deref(),
                    &rules.standards,
                    &self.personal.preferences()?,
                ),
                schema: stage::contract_schema(),
                tools: stage::PLAN_TOOLS,
                writes: None,
            };
            let mut contract = None;
            let problems = self.step(t, wrong.len() as u64 + 1, rules, |layer, step| {
                let answer = self.agent(layer, step, rules, None, ask)?;
                Ok(match stage::read::<Contract>(answer) {
                    Err(e) => vec![e],
                    Ok(c) => {
                        let mut problems = stage::contract_problems(&c, &questions, rules.records.as_deref());
                        problems.extend(stage::size_problems(&c, size.is_empty().then_some(split_above)));
                        let folder = |d: &&String| d.ends_with('/') || self.repo.is_folder(&t.base_commit, d);
                        problems.extend(c.docs.iter().find(folder).map(|d| {
                            format!("`docs` needs the name of each document, and `{}` is a folder", cmd::name(d))
                        }));
                        contract = Some(c);
                        problems
                    }
                })
            })?;
            let Some(c) = contract.filter(|_| problems.is_empty()) else {
                continue;
            };
            say!("\n{}\n", c.shown());
            t.contract = Some(serde_json::to_string(&c)?);
            let large = size.is_empty() && c.lines.is_none_or(|lines| lines > split_above);
            // Together, so that a crash does not leave a contract that looks as if it had asked nothing.
            self.record.together(|| {
                self.record.save(t)?;
                if large {
                    return self.record.ask(t.id, "size", &c.about_size(split_above), "split");
                }
                person::ask_about_contract(&self.record, t)
            })?;
            if !large && c.questions.is_empty() {
                t.stage = "execute".into();
                return Ok(());
            }
        }
    }

    /// The task waits instead of stopping: one that stopped starts over, with new attempts.
    fn wrong_twice(&self, t: &Task, problems: &str) -> Result<Stop> {
        let why = format!("the contract came out wrong twice: {}", problems.replace('\n', "; "));
        let next = self.way_out(t)?;
        Ok(Stop::Waiting(
            Kind::Gate,
            match &t.pr {
                None => format!("{why}\nMake the issue clearer and approve it again, or {next}"),
                Some(pr) => format!("{why}\nThe pull request stays open: {pr}\nTo go on, {next}"),
            },
        ))
    }

    /// Questions of one kind, all answered. If the person is at the terminal, asks now; otherwise, waits.
    pub(crate) fn ask(&self, t: &Task, kind: &str) -> Result<Vec<Question>> {
        for q in self.record.questions(t.id)?.iter().filter(|q| q.kind == kind && q.answer.is_none()) {
            let visual = person::visual(&self.repo, &self.record, t)?;
            let asks = !self.options.unattended;
            // Also while the question is at the terminal, where the task has not stopped.
            self.record.start_question_wait(t.id)?;
            let Some((answer, images)) = asks.then(|| person::ask(q, t.issue, visual)).transpose()?.flatten() else {
                return Err(Stop::Waiting(
                    Kind::Question,
                    format!(
                        "{}\n  Recommendation: {}\n{}",
                        q.question,
                        q.recommendation,
                        person::how(q, t.issue, visual)
                    ),
                ));
            };
            self.record.together(|| person::settle(&self.record, t, q, &answer, images))?;
        }
        Ok(self.record.questions(t.id)?.into_iter().filter(|q| q.kind == kind).collect())
    }
}
