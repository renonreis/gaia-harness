//! The context pack: what the agent is told about the repository up front.
//!
//! Three parts, each capped so the pack stays small: the repository's rules,
//! the map of its files, and the files the task names.

use std::fs;
use std::path::Path;

use crate::index::{Index, MAP_CAP_BYTES};

/// The rules file every workflow skill reads. `CLAUDE.md` is left to the
/// runtime, which loads it on its own.
const RULES_FILE: &str = "AGENTS.md";
const RULES_CAP_BYTES: usize = 16 * 1024;
const NAMED_FILE_CAP_BYTES: usize = 8 * 1024;
const NAMED_TOTAL_CAP_BYTES: usize = 32 * 1024;

pub fn pack(dir: &Path, task: &str, index: &Index) -> String {
    let mut sections = Vec::new();

    if let Ok(rules) = fs::read_to_string(dir.join(RULES_FILE)) {
        sections.push(format!(
            "# Repository rules ({RULES_FILE})\n\n{}",
            clip(rules.trim(), RULES_CAP_BYTES)
        ));
    }

    let map = index.render(MAP_CAP_BYTES);
    if !map.is_empty() {
        sections.push(format!(
            "# Repository map\n\nEvery file, with its line count and the names it defines. \
             Use it to go straight to the right file.\n\n{map}"
        ));
    }

    let mut named = String::new();
    for path in named_files(task, index) {
        let Ok(content) = fs::read_to_string(dir.join(path)) else {
            continue;
        };
        let part = format!("\n\n## {path}\n\n{}", clip(&content, NAMED_FILE_CAP_BYTES));
        if named.len() + part.len() > NAMED_TOTAL_CAP_BYTES {
            break;
        }
        named.push_str(&part);
    }
    if !named.is_empty() {
        sections.push(format!("# Files named in the task{named}"));
    }

    sections.join("\n\n")
}

/// The words of a text that could be a path, in the order they appear,
/// whether or not there is such a file.
pub fn paths(text: &str) -> Vec<&str> {
    let mut paths: Vec<&str> = Vec::new();
    for word in text.split(|c: char| c.is_whitespace() || "`'\"()[]<>,;".contains(c)) {
        let word = word.trim_end_matches(['.', ':', '!', '?']);
        let word = word.strip_prefix("./").unwrap_or(word);
        if !word.is_empty() && !paths.contains(&word) {
            paths.push(word);
        }
    }
    paths
}

/// Paths of the index that appear in a text.
fn named_files<'a>(task: &str, index: &'a Index) -> Vec<&'a str> {
    let known = |path: &str| index.files.get_key_value(path);
    let found = paths(task).into_iter().filter_map(known);
    found.map(|(path, _)| path.as_str()).collect()
}

/// `text` cut to at most `cap` bytes, at a character boundary, saying so.
fn clip(text: &str, cap: usize) -> String {
    if text.len() <= cap {
        return text.to_string();
    }
    let mut end = cap;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!(
        "{}\n... (cut: {} of {} bytes shown)",
        &text[..end],
        end,
        text.len()
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::repo_with;

    fn packed(files: &[(&str, &str)], task: &str) -> String {
        let repo = repo_with(files);
        let (index, _) = Index::build(repo.path(), None).unwrap();
        pack(repo.path(), task, &index)
    }

    #[test]
    fn the_pack_holds_rules_map_and_named_files_in_that_order() {
        let pack = packed(
            &[
                ("AGENTS.md", "No dependencies.\n"),
                ("src/wrap.rs", "pub fn wrap() {}\n"),
                ("src/slug.rs", "pub fn slugify() {}\n"),
            ],
            "Fix `src/wrap.rs`, it counts bytes.",
        );

        let rules = pack.find("# Repository rules (AGENTS.md)").unwrap();
        let map = pack.find("# Repository map").unwrap();
        let named = pack.find("# Files named in the task").unwrap();
        assert!(rules < map && map < named, "{pack}");
        assert!(pack.contains("No dependencies."));
        assert!(pack.contains("src/slug.rs (1): slugify"));
        assert!(pack.contains("## src/wrap.rs\n\npub fn wrap() {}"));
        assert!(!pack.contains("## src/slug.rs"));
    }

    #[test]
    fn a_repository_without_rules_and_a_task_naming_no_file_get_only_the_map() {
        let pack = packed(&[("a.rs", "fn a() {}\n")], "Make it faster");
        assert!(pack.starts_with("# Repository map"), "{pack}");
        assert!(!pack.contains("# Files named in the task"));
    }

    #[test]
    fn a_named_file_is_listed_once_and_punctuation_is_ignored() {
        let repo = repo_with(&[("a.rs", "fn a() {}\n"), ("b.rs", "fn b() {}\n")]);
        let (index, _) = Index::build(repo.path(), None).unwrap();
        let named = named_files("Change (b.rs), then a.rs. Check b.rs: again", &index);
        assert_eq!(named, ["b.rs", "a.rs"]);
    }

    #[test]
    fn long_text_is_cut_at_a_character_boundary() {
        assert_eq!(clip("short", 10), "short");
        let cut = clip("ação ação", 4);
        assert!(
            cut.starts_with("aç\n... (cut: 3 of 13 bytes shown)"),
            "{cut}"
        );
    }
}
