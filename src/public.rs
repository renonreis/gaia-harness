//! What of a review goes to the pull request. The reviewer wrote it, so it is shown as data, never as text that GitHub
//! or whoever reads it could act on. With something about security in a review, nothing of it is shown.
use crate::cmd;
use crate::guard;
use crate::record::Question;
use crate::review::Review;

/// Characters of each text, and items. The record has everything.
const LONG: usize = 400;
const ITEMS: usize = 20;

/// How the name of a decision for the top of the text starts.
const NOT_ASKED: &str = "Decision for the person, not asked";

/// What it is, in our words, and the texts of the reviewer or of the person about it.
struct Item(String, Vec<(&'static str, String)>);

/// What the pull request shows of a review, in its two places.
pub struct Shown {
    /// The decisions for the person that nobody asked about, one text each, to go before the ones of the agent.
    pub first: Vec<String>,
    /// The section with the rest, for the end of the text.
    pub section: String,
}

/// Both places, with the title of the section at `level` and as many items, counted together, as `fits` accepts; the
/// section counts the rest. Who sends it still has to see if it fits, because it may not even without items.
/// `questions` are the ones of the task. With something about security in any review, nothing is shown: another review may
/// say the same without the mark, and no rule finds it in other words. The line is the same as with nothing to show, so
/// it gives no sign.
pub fn shown(
    review: &Review,
    questions: &[Question],
    security: bool,
    level: &str,
    fits: impl Fn(&Shown) -> bool,
) -> Shown {
    let all = if security { Vec::new() } else { items(review, questions) };
    let whole: Vec<_> = all.iter().flat_map(|i| &i.1).map(|(_, text)| visible(text)).collect();
    let titled = |text: &str| format!("\n{level} Review\n{text}");
    let with = |items: usize| {
        let (first, rest): (Vec<_>, Vec<_>) = all.iter().take(items).partition(|i| i.0.starts_with(NOT_ASKED));
        let mut text = String::from("What a review of this change found, and did not stop it.\n\n");
        text += &rest.iter().map(|i| format!("- {}\n", i.shown())).collect::<String>();
        if all.len() > items {
            text += &format!("- And {} more.\n", all.len() - items);
        } else if rest.is_empty() {
            text = "Nothing else from the review to show here.\n".into();
        }
        Shown { first: first.into_iter().map(Item::shown).collect(), section: titled(&text) }
    };
    let most = all.len().min(ITEMS);
    let mut shown = (1..=most).rev().map(with).find(&fits).unwrap_or_else(|| with(0));
    // The whole texts, because half of a secret has no known format, and what is shown, because it is in other lines.
    let refused = [whole.join("\n"), shown.first.join("\n") + &shown.section]
        .iter()
        .find_map(|text| ["text", "secrets"].iter().find_map(|kind| guard::rule(kind, text).err()));
    if let Some(why) = &refused {
        say!("What the review found does not go to the pull request: {why}");
    }
    if refused.is_some() || all.is_empty() {
        let section = titled("Nothing from the review to show here.\n");
        shown = Shown { first: Vec::new(), section };
    }
    shown
}

fn items(review: &Review, questions: &[Question]) -> Vec<Item> {
    let mut all = Vec::new();
    // Only some fit, so what the person answered comes first.
    let asked: Vec<_> = questions.iter().filter(|q| q.kind == "review").collect();
    for q in &asked {
        if let Some(answer) = &q.answer {
            all.push(Item("Asked to the person".into(), vec![("", q.question.clone()), ("Answer", answer.clone())]));
        }
    }
    for (d, n) in review.decisions.iter().zip(1..) {
        let left = d.person && !asked.iter().any(|q| q.question == d.question());
        let what = match (left, review.undeclared.contains(&n)) {
            (true, true) => &format!("{NOT_ASKED} and not in the rest of the text"),
            (true, false) => NOT_ASKED,
            (false, true) => "Decision that is not in the text above",
            (false, false) => continue,
        };
        all.push(Item(what.into(), vec![("", d.decision.clone()), ("Where", d.place.clone())]));
    }
    for (x, n) in review.findings.iter().zip(1..) {
        let place = format!("{}:{}", cmd::name(&x.file), x.line);
        let mut texts = vec![("", x.problem.clone()), ("Where", place), ("Case", x.case.clone())];
        texts.push(("Evidence", x.evidence.clone()));
        texts.extend(review.withdrawn.iter().filter(|w| w.finding == n).map(|w| ("Withdrawn", w.reason.clone())));
        all.push(Item(format!("Finding, {}", review.level(n)), texts));
    }
    for c in &review.false_claims {
        let texts = vec![("", c.claim.clone()), ("Evidence", c.evidence.clone())];
        all.push(Item("Not true, in the text above".into(), texts));
    }
    all
}

impl Item {
    /// As an item of a list, without its mark.
    fn shown(&self) -> String {
        let mut all = format!("**{}:**", self.0);
        for (name, text) in self.1.iter().filter(|(_, text)| !text.trim().is_empty()) {
            let name = if name.is_empty() { String::new() } else { format!("\n  - {name}:") };
            all += &format!("{name} {}", inert(text));
        }
        all
    }
}

/// Without what nobody sees, such as a mark that changes the direction of the text.
fn visible(text: &str) -> String {
    let hidden = |c: char| {
        matches!(c, '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}')
            || matches!(c, '\u{feff}' | '\u{e0000}'..='\u{e007f}')
    };
    text.chars().filter(|c| !hidden(*c)).collect()
}

/// A text of someone else as code, in one line. There GitHub sees no mention, link, image or HTML. The same text may
/// become the message of a commit, where code does not exist, so what means something there is also broken apart, with
/// a space that nobody sees. That goes for the comments that mark our own sections too.
fn inert(text: &str) -> String {
    let text = visible(text);
    let text = text.split(|c: char| c.is_whitespace() || c.is_control()).filter(|w| !w.is_empty());
    let text = text.collect::<Vec<_>>().join(" ");
    let mut all: String = text.chars().take(LONG).collect();
    if all.len() < text.len() {
        all.push('…');
    }
    let mut broken = String::new();
    let mut next = all.chars().skip(1);
    for c in all.chars() {
        broken.push(c);
        let next = next.next().unwrap_or(' ');
        let issue = c == '#' || (c == '-' && broken.to_ascii_lowercase().ends_with("gh-"));
        if (issue && next.is_ascii_digit()) || matches!((c, next), ('@', _) | (':', '/') | ('<', '!')) {
            broken.push('\u{200b}');
        }
    }
    // Longer than any sequence inside, so that nothing there ends it.
    let longest = broken.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let mark = "`".repeat(longest + 1);
    format!("{mark} {broken} {mark}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_section_that_only_had_decisions_for_the_top_says_that_nothing_else_is_left() {
        let review: Review = serde_json::from_value(serde_json::json!({
            "findings": [], "undeclared": [], "false_claims": [], "withdrawn": [],
            "decisions": [{"decision": "D", "where": "a:1", "person": true, "recommendation": "R", "security": false}]
        }))
        .unwrap();
        let all = shown(&review, &[], false, "##", |_| true);
        assert_eq!(all.first, ["**Decision for the person, not asked:** ` D `\n  - Where: ` a:1 `"]);
        assert_eq!(all.section, "\n## Review\nNothing else from the review to show here.\n");
        // Without room for it, it is counted.
        let none = shown(&review, &[], false, "##", |_| false);
        assert!(none.first.is_empty() && none.section.ends_with("\n- And 1 more.\n"), "{}", none.section);
    }

    #[test]
    fn a_text_of_the_reviewer_does_nothing() {
        for (text, shown) in [
            ("plain  text\nin\r\ntwo lines", "` plain text in two lines `"),
            ("ask @me", "` ask @\u{200b}me `"),
            (
                "Closes #7, fixes o/r#8 and closes GH-9",
                "` Closes #\u{200b}7, fixes o/r#\u{200b}8 and closes GH-\u{200b}9 `",
            ),
            ("closes https://github.com/o/r/issues/7", "` closes https:\u{200b}//github.com/o/r/issues/7 `"),
            ("![a](//x.y/z.png)<img src=x>", "` ![a](//x.y/z.png)<img src=x> `"),
            ("a `b` ``` c", "```` a `b` ``` c ````"),
            ("a\n\n## Risk\n<!-- end of adjustment -->", "` a ## Risk <\u{200b}!-- end of adjustment --> `"),
            ("a\u{202e}b\u{200b}c\u{7}", "` abc `"),
        ] {
            assert_eq!(inert(text), shown);
        }
        let long = inert(&"é".repeat(LONG + 1));
        assert!(long.ends_with("é… `") && long.matches('é').count() == LONG, "{long}");
    }
}
