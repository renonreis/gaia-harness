//! The first stage: the contract, and the questions that only the person answers.
use crate::record::{Question, Task};
use crate::stage::{self, Contract};
use crate::task::{Ask, Harness, Rules};
use crate::{Result, Stop, cmd, person};

impl Harness {
    /// Writes the contract. It ends without open questions, or waits for the person.
    pub(crate) fn plan(&self, t: &mut Task, rules: &Rules) -> Result<()> {
        let mut feedback = String::new();
        let mut attempt = 0;
        loop {
            let questions = self.ask(t, "contract")?;
            attempt += 1;
            let text = stage::request(&t.title, &t.request, t.contract_text().as_deref(), &questions, &feedback);
            let ask = Ask {
                text: text + &rules.adjusting(),
                instructions: stage::plan_instructions(
                    rules.limits,
                    self.personal.contract_language.as_deref(),
                    &rules.standards,
                    &self.personal.preferences()?,
                ),
                schema: stage::contract_schema(),
                tools: stage::PLAN_TOOLS,
                writes: None,
            };
            let mut contract = None;
            let problems = self.step(t, attempt, rules, |layer, step| {
                let answer = self.agent(layer, step, rules, None, ask)?;
                Ok(match stage::read::<Contract>(answer) {
                    Err(e) => vec![e],
                    Ok(c) => {
                        let mut problems = stage::contract_problems(&c, &questions, rules.records.as_deref());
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
                if attempt == 2 {
                    return Err(Stop::Limit(format!("the contract came out wrong twice: {}", problems.join("; "))));
                }
                feedback = problems.join("\n");
                continue;
            };
            say!("\n{}\n", c.shown());
            t.contract = Some(serde_json::to_string(&c)?);
            self.record.save(t)?;
            for q in &c.questions {
                self.record.ask(t.id, "contract", &q.question, &q.recommendation)?;
            }
            if c.questions.is_empty() {
                t.stage = "execute".into();
                return Ok(());
            }
            (attempt, feedback) = (0, String::new());
        }
    }

    /// Questions of one kind, all answered. If the person is at the terminal, asks now; otherwise, waits.
    pub(crate) fn ask(&self, t: &Task, kind: &str) -> Result<Vec<Question>> {
        for q in self.record.questions(t.id)?.iter().filter(|q| q.kind == kind && q.answer.is_none()) {
            let asks = !self.options.unattended;
            let Some(answer) = asks.then(|| person::ask(q, t.issue)).transpose()?.flatten() else {
                return Err(Stop::Waiting(format!(
                    "{}\n  Recommendation: {}\n{}",
                    q.question,
                    q.recommendation,
                    person::how(q, t.issue)
                )));
            };
            self.record.answer(q.id, &answer)?;
        }
        Ok(self.record.questions(t.id)?.into_iter().filter(|q| q.kind == kind).collect())
    }
}
