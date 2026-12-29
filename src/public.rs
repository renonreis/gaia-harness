//! What of a review goes to the pull request. The reviewer wrote it, so it is shown as data, never as text that GitHub
//! or whoever reads it could act on. What is about security is taken out before anything else, also from the counts.
use crate::cmd;
use crate::guard;
use crate::record::Question;
use crate::review::Review;

/// Characters of each text, and items. The record has everything.
const LONG: usize = 400;
const ITEMS: usize = 20;

/// What it is, in our words, and the texts of the reviewer or of the person about it.
struct Item(String, Vec<(&'static str, String)>);

/// The section, with the title at `level`. `questions` are the ones of the task, and `secret` is what `secret` gives.
pub fn section(review: &Review, questions: &[Question], secret: &[String], level: &str) -> String {
    let mut all = items(review, questions);
    all.retain(|item| !item.1.iter().any(|(_, text)| secret.iter().any(|s| visible(text).to_lowercase().contains(s))));
    let whole: Vec<_> = all.iter().flat_map(|i| &i.1).map(|(_, text)| visible(text)).collect();
    let more = all.len().saturating_sub(ITEMS);
    let mut shown = String::from("What a review of this change found, and did not stop it.\n\n");
    shown += &all.iter().take(ITEMS).map(Item::shown).collect::<String>();
    if more > 0 {
        shown += &format!("- And {more} more.\n");
    }
    // The whole texts, because half of a secret has no known format, and what is shown, because it is in other lines.
    let refused = [whole.join("\n"), shown.clone()]
        .iter()
        .find_map(|text| ["text", "secrets"].iter().find_map(|kind| guard::rule(kind, text).err()));
    if let Some(why) = refused {
        say!("What the review found does not go to the pull request: {why}");
        shown = "What the review found cannot be shown here.\n".into();
    } else if all.is_empty() {
        shown = "The review found nothing to report.\n".into();
    }
    format!("\n{level} Review\n{shown}")
}

/// What gives away something about security: the words and the files of all that any review of the task marked. A later
/// review may say the same in other words and without the mark, so whatever has one of these stays out, without a sign.
pub fn secret(reviews: &[Review], questions: &[Question]) -> Vec<String> {
    let mut all = Vec::new();
    for r in reviews {
        for x in r.findings.iter().filter(|x| x.security) {
            all.extend([x.problem.clone(), last_name(&x.file)]);
        }
        for d in r.decisions.iter().filter(|d| d.security) {
            all.push(d.decision.clone());
            all.extend(files(&d.place));
        }
        for c in r.false_claims.iter().filter(|c| c.security) {
            all.push(c.claim.clone());
            all.extend(files(&format!("{} {}", c.claim, c.evidence)));
        }
    }
    all.extend(questions.iter().filter(|q| q.kind == "security").flat_map(|q| files(&q.question)));
    all.iter().map(|text| visible(text).trim().to_lowercase()).filter(|text| !text.is_empty()).collect()
}

fn last_name(path: &str) -> String {
    path.rsplit('/').next().unwrap_or(path).to_string()
}

/// The names of the files that a text points at, such as `a.rs` in "see src/a.rs:10".
fn files(text: &str) -> Vec<String> {
    let words = text.split(|c: char| c.is_whitespace() || ",;()`'\"".contains(c));
    let words = words.map(|w| w.trim_end_matches(['.', ':', '?', '!']));
    let named = words.filter_map(|w| {
        let (path, line) = w.split_once(':').unwrap_or((w, ""));
        let (name, numbered) = (last_name(path), line.starts_with(|c: char| c.is_ascii_digit()));
        // Of "n/a", the last part alone would be in almost any text.
        let name = if numbered || name.contains('.') { name } else { path.to_string() };
        (numbered || path.contains(['/', '.'])).then_some(name)
    });
    named.collect()
}

fn items(review: &Review, questions: &[Question]) -> Vec<Item> {
    let mut all = Vec::new();
    // Only some fit, so what was for the person comes first.
    let asked: Vec<_> = questions.iter().filter(|q| q.kind == "review").collect();
    for (d, n) in review.decisions.iter().zip(1..).filter(|(d, _)| !d.security) {
        let left = d.person && !asked.iter().any(|q| q.question == d.question());
        let what = match (left, review.undeclared.contains(&n)) {
            (true, true) => "Decision for the person, not asked and not in the text above",
            (true, false) => "Decision for the person, not asked",
            (false, true) => "Decision that is not in the text above",
            (false, false) => continue,
        };
        all.push(Item(what.into(), vec![("", d.decision.clone()), ("Where", d.place.clone())]));
    }
    for q in asked {
        if let Some(answer) = &q.answer {
            all.push(Item("Asked to the person".into(), vec![("", q.question.clone()), ("Answer", answer.clone())]));
        }
    }
    for (x, n) in review.findings.iter().zip(1..).filter(|(x, _)| !x.security) {
        let place = format!("{}:{}", cmd::name(&x.file), x.line);
        let mut texts = vec![("", x.problem.clone()), ("Where", place), ("Case", x.case.clone())];
        texts.push(("Evidence", x.evidence.clone()));
        texts.extend(review.withdrawn.iter().filter(|w| w.finding == n).map(|w| ("Withdrawn", w.reason.clone())));
        all.push(Item(format!("Finding, {}", review.level(n)), texts));
    }
    for c in review.false_claims.iter().filter(|c| !c.security) {
        let texts = vec![("", c.claim.clone()), ("Evidence", c.evidence.clone())];
        all.push(Item("Not true, in the text above".into(), texts));
    }
    all
}

impl Item {
    fn shown(&self) -> String {
        let mut all = format!("- **{}:**", self.0);
        for (name, text) in self.1.iter().filter(|(_, text)| !text.trim().is_empty()) {
            let name = if name.is_empty() { String::new() } else { format!("\n  - {name}:") };
            all += &format!("{name} {}", inert(text));
        }
        all + "\n"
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
    fn a_text_gives_the_names_of_its_files() {
        let text = "See src/a.rs:10-12, `Makefile:3` (docs/b.md) or c.sh. Not here: n/a.";
        assert_eq!(files(text), ["a.rs", "Makefile", "b.md", "c.sh", "n/a"]);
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
