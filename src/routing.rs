//! Which depth a card deserves, by the rules of `gaia.toml`.
//!
//! Rules only read what a person wrote on the card. They cost nothing, give
//! the same answer every time and can be read to see why. `--depth` on a card
//! goes over them.

use std::path::{Component, Path};

use anyhow::{Context, Result, bail};

use crate::config::{Depth, Routing, Rule};
use crate::{context, guard};

/// The depth for a card, and what chose it.
pub fn route(routing: &Routing, root: &Path, text: &str, labels: &[String]) -> (Depth, String) {
    let words = text.split_whitespace().count();
    let named: Vec<&str> = context::paths(text)
        .into_iter()
        .filter(|path| is_file_of(root, path))
        .collect();
    for (at, rule) in routing.rules.iter().enumerate() {
        if fits(rule, labels, &named, words) {
            return (rule.depth, format!("rule {}", at + 1));
        }
    }
    (routing.default_depth, "default".to_string())
}

/// A word of a card is a path only when there is such a file: `and/or` is
/// not, and a glob such as `**` would match it.
fn is_file_of(root: &Path, path: &str) -> bool {
    let path = Path::new(path);
    let inside = path
        .components()
        .all(|part| matches!(part, Component::Normal(_)));
    inside && root.join(path).is_file()
}

fn fits(rule: &Rule, labels: &[String], named: &[&str], words: usize) -> bool {
    // The globs were read when the config was.
    let matched = |globs: &[String]| {
        let set = guard::globs(globs).unwrap_or_default();
        named.iter().filter(|path| set.is_match(path)).count()
    };
    let same = |label: &String| labels.iter().any(|own| own.eq_ignore_ascii_case(label));
    (rule.labels.is_empty() || rule.labels.iter().any(same))
        && (rule.paths.is_empty() || matched(&rule.paths) > 0)
        && (rule.only_paths.is_empty()
            || !named.is_empty() && matched(&rule.only_paths) == named.len())
        && rule.min_words.is_none_or(|min| words >= min)
        && rule.max_words.is_none_or(|max| words <= max)
}

pub fn validate(rules: &[Rule]) -> Result<()> {
    for (at, rule) in rules.iter().enumerate() {
        let at = at + 1;
        for (key, globs) in [("paths", &rule.paths), ("only_paths", &rule.only_paths)] {
            guard::globs(globs)
                .with_context(|| format!("`{key}` of rule {at} in `routing.rules`"))?;
        }
        let conditions = !rule.labels.is_empty()
            || !rule.paths.is_empty()
            || !rule.only_paths.is_empty()
            || rule.min_words.is_some()
            || rule.max_words.is_some();
        if !conditions {
            bail!(
                "rule {at} in `routing.rules` has no condition: use `routing.default_depth` for \
                 every other card"
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::testing::write;

    const RULES: &str = r#"
        checks = ["true"]
        [[routing.rules]]
        depth = "deep"
        paths = ["src/guard/**"]
        [[routing.rules]]
        depth = "quick"
        labels = ["docs", "typo"]
        [[routing.rules]]
        depth = "quick"
        only_paths = ["**/*.md"]
        max_words = 12
        [[routing.rules]]
        depth = "deep"
        min_words = 20
    "#;

    fn routed(text: &str, labels: &[&str]) -> (Depth, String) {
        let dir = tempfile::tempdir().unwrap();
        for file in ["src/guard/mod.rs", "src/a.rs", "README.md", "docs/a.md"] {
            write(dir.path(), file, "x\n");
        }
        let labels: Vec<String> = labels.iter().map(|label| label.to_string()).collect();
        let routing = Config::parse(RULES).unwrap().routing;
        route(&routing, dir.path(), text, &labels)
    }

    #[test]
    fn the_first_rule_that_fits_chooses_the_depth() {
        let (quick, standard, deep) = (Depth::Quick, Depth::Standard, Depth::Deep);
        let long = "word ".repeat(20);
        for (text, labels, depth, by) in [
            ("Fix `src/a.rs`", vec![], standard, "default"),
            ("Fix `src/guard/mod.rs`", vec![], deep, "rule 1"),
            ("Fix src/guard/mod.rs", vec!["docs"], deep, "rule 1"),
            ("Fix the text", vec!["Typo"], quick, "rule 2"),
            ("Fix README.md and docs/a.md.", vec![], quick, "rule 3"),
            // One of the files is code.
            ("Fix README.md and src/a.rs", vec![], standard, "default"),
            // No file at all is not only documents, and `and/or` is no file.
            ("Fix the text and/or the code", vec![], standard, "default"),
            (long.as_str(), vec![], deep, "rule 4"),
        ] {
            assert_eq!(routed(text, &labels), (depth, by.to_string()), "{text}");
        }
    }

    #[test]
    fn a_word_that_leaves_the_repository_is_not_a_path_of_it() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "out.md", "x\n");
        write(dir.path(), "repo/in.md", "x\n");
        let root = dir.path().join("repo");
        assert!(is_file_of(&root, "in.md"));
        assert!(!is_file_of(&root, "../out.md"));
        assert!(!is_file_of(
            &root,
            &dir.path().join("out.md").to_string_lossy()
        ));
    }

    #[test]
    fn a_rule_without_a_condition_or_with_a_bad_glob_is_refused() {
        let refused = |rule: &str| {
            let text = format!("checks = [\"true\"]\n[[routing.rules]]\ndepth = \"deep\"\n{rule}");
            format!("{:#}", Config::parse(&text).unwrap_err())
        };
        assert!(refused("").contains("rule 1"));
        assert!(refused("paths = [\"a[\"]").contains("`paths` of rule 1"));
        assert!(refused("path = [\"a\"]").contains("unknown field"));
    }
}
