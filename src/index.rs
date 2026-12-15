//! A hash index of the repository and the compact map rendered from it.
//!
//! The map goes into the agent's first prompt so it does not spend turns on
//! `ls`, `grep` and `cat` to find what the map already shows. Building is
//! incremental: a file whose hash is unchanged keeps its stored entry.

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::LazyLock;

use anyhow::{Context, Result, bail};
use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::git::git;

/// Larger files are left out: they are rarely source, and reading them costs.
const MAX_FILE_BYTES: u64 = 1 << 20;
const MAX_SYMBOLS: usize = 40;
/// Ceiling of the rendered map.
pub const MAP_CAP_BYTES: usize = 32 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub hash: String,
    pub size: u64,
    pub lines: usize,
    pub symbols: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Index {
    pub files: BTreeMap<String, Entry>,
}

/// How much work a build did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Built {
    pub read: usize,
    pub reused: usize,
}

impl Index {
    /// The stored index, or `None` when there is none or it cannot be read.
    pub fn load(path: &Path) -> Option<Index> {
        serde_json::from_str(&fs::read_to_string(path).ok()?).ok()
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(path, serde_json::to_string(self)?)
            .with_context(|| format!("could not write {}", path.display()))
    }

    /// Indexes every tracked file and every untracked file that is not
    /// ignored, skipping binaries, links and files over 1 MiB.
    pub fn build(dir: &Path, previous: Option<&Index>) -> Result<(Index, Built)> {
        let listed = git(dir, &["ls-files", "-co", "--exclude-standard", "-z"])?;
        let mut paths: Vec<&str> = listed
            .split('\0')
            .filter(|path| !path.is_empty() && !path.contains('\n'))
            .filter(|path| {
                fs::symlink_metadata(dir.join(path))
                    .is_ok_and(|meta| meta.is_file() && meta.len() <= MAX_FILE_BYTES)
            })
            .collect();
        paths.sort_unstable();
        paths.dedup();

        let hashes = hash_objects(dir, &paths)?;
        let mut index = Index::default();
        let mut built = Built { read: 0, reused: 0 };
        for (path, hash) in paths.into_iter().zip(hashes) {
            let stored = previous
                .and_then(|index| index.files.get(path))
                .filter(|entry| entry.hash == hash);
            if let Some(entry) = stored {
                index.files.insert(path.to_string(), entry.clone());
                built.reused += 1;
                continue;
            }
            let Ok(bytes) = fs::read(dir.join(path)) else {
                continue;
            };
            if bytes.iter().take(8192).any(|byte| *byte == 0) {
                continue;
            }
            let text = String::from_utf8_lossy(&bytes);
            let entry = Entry {
                hash,
                size: bytes.len() as u64,
                lines: text.lines().count(),
                symbols: symbols(path, &text),
            };
            index.files.insert(path.to_string(), entry);
            built.read += 1;
        }
        Ok((index, built))
    }

    /// One line per file: path, line count and symbols. When the map is over
    /// `cap` bytes, symbol lists are dropped from the last files first, and
    /// then whole files, so the result always fits.
    pub fn render(&self, cap: usize) -> String {
        let mut lines: Vec<String> = self
            .files
            .iter()
            .map(|(path, entry)| line(path, entry, true))
            .collect();
        let mut size: usize = lines.iter().map(|line| line.len() + 1).sum();

        for (slot, (path, entry)) in lines.iter_mut().zip(&self.files).rev() {
            if size <= cap {
                break;
            }
            let bare = line(path, entry, false);
            size -= slot.len() - bare.len();
            *slot = bare;
        }

        let total = lines.len();
        while size > cap && !lines.is_empty() {
            let dropped = lines.pop().unwrap_or_default();
            size -= dropped.len() + 1;
        }
        let mut map = lines.join("\n");
        if lines.len() < total {
            map.push_str(&format!("\n... and {} more files", total - lines.len()));
        }
        map
    }
}

/// Rebuilds the index of the repository at `root` and stores it, with the
/// rendered map beside it, under `.gaia/`.
pub fn refresh(root: &Path) -> Result<(Index, Built)> {
    crate::workspace::exclude_state_dir(root)?;
    let state = root.join(crate::workspace::STATE_DIR);
    let stored = Index::load(&state.join("index.json"));
    let (index, built) = Index::build(root, stored.as_ref())?;
    index.save(&state.join("index.json"))?;
    fs::write(state.join("index.md"), index.render(MAP_CAP_BYTES))?;
    Ok((index, built))
}

fn line(path: &str, entry: &Entry, with_symbols: bool) -> String {
    if with_symbols && !entry.symbols.is_empty() {
        format!("{path} ({}): {}", entry.lines, entry.symbols.join(", "))
    } else {
        format!("{path} ({})", entry.lines)
    }
}

/// The git blob hash of each path, in the same order, from one process.
fn hash_objects(dir: &Path, paths: &[&str]) -> Result<Vec<String>> {
    if paths.is_empty() {
        return Ok(Vec::new());
    }
    let mut child = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["hash-object", "--stdin-paths"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("could not run git hash-object")?;
    let mut stdin = child.stdin.take().context("git hash-object has no stdin")?;
    let input = paths.join("\n") + "\n";
    // Written from another thread: git prints hashes while it still reads
    // paths, and both pipes would fill up if this one waited to finish.
    let writer = std::thread::spawn(move || stdin.write_all(input.as_bytes()));
    let output = child.wait_with_output()?;
    let written = writer.join();
    if !output.status.success() {
        let message = String::from_utf8_lossy(&output.stderr);
        bail!("git hash-object failed: {}", message.trim());
    }
    if !matches!(written, Ok(Ok(()))) {
        bail!("could not send the paths to git hash-object");
    }
    let hashes: Vec<String> = String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(str::to_string)
        .collect();
    if hashes.len() != paths.len() {
        bail!(
            "git hash-object returned {} hashes for {} paths",
            hashes.len(),
            paths.len()
        );
    }
    Ok(hashes)
}

static RUST: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^\s*(?:pub(?:\([^)]*\))?\s+)?(?:(?:async|unsafe|const)\s+)*(fn|struct|enum|trait|mod|type|const|static)\s+([A-Za-z_][A-Za-z0-9_]*)",
    )
    .expect("the Rust symbol pattern is valid")
});
static SCRIPT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^(?:export\s+)?(?:default\s+)?(?:async\s+)?(?:function\*?|class|interface|type|enum|const|let)\s+([A-Za-z_$][A-Za-z0-9_$]*)",
    )
    .expect("the JavaScript symbol pattern is valid")
});
static PYTHON: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\s{0,4}(?:async\s+)?(?:def|class)\s+([A-Za-z_][A-Za-z0-9_]*)")
        .expect("the Python symbol pattern is valid")
});
static GO: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:func\s+(?:\([^)]*\)\s*)?|type\s+)([A-Za-z_][A-Za-z0-9_]*)")
        .expect("the Go symbol pattern is valid")
});

/// Names found by simple line patterns. Good enough to tell an agent where
/// things are; not a parser.
fn symbols(path: &str, text: &str) -> Vec<String> {
    let extension = path.rsplit('.').next().unwrap_or_default();
    let mut found: Vec<String> = Vec::new();
    for line in text.lines() {
        let name = match extension {
            "rs" => match RUST.captures(line) {
                // Test helpers are noise in a map of where things are.
                Some(hit) if &hit[1] == "mod" && &hit[2] == "tests" => break,
                Some(hit) => Some(hit[2].to_string()),
                None => None,
            },
            "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" => {
                SCRIPT.captures(line).map(|hit| hit[1].to_string())
            }
            "py" => PYTHON.captures(line).map(|hit| hit[1].to_string()),
            "go" => GO.captures(line).map(|hit| hit[1].to_string()),
            _ => None,
        };
        if let Some(name) = name
            && !found.contains(&name)
        {
            found.push(name);
            if found.len() == MAX_SYMBOLS {
                break;
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{repo_with, write};

    #[test]
    fn rust_symbols_stop_at_the_test_module() {
        let source = "pub struct Stats {}\n\
                      pub(crate) async fn load() {}\n\
                      const LIMIT: usize = 1;\n\
                      impl Stats { pub fn total(&self) {} }\n\
                      #[cfg(test)]\nmod tests {\n    fn helper() {}\n}\n";
        assert_eq!(symbols("src/a.rs", source), ["Stats", "load", "LIMIT"]);
    }

    #[test]
    fn other_languages_are_matched_at_the_top_level() {
        let ts = "export async function run() {}\nexport const LIMIT = 1\n  const inner = 2\nclass Board {}\n";
        assert_eq!(symbols("web/a.ts", ts), ["run", "LIMIT", "Board"]);

        let py = "class Queue:\n    def push(self):\n        def inner(): pass\nasync def main(): pass\n";
        assert_eq!(symbols("a.py", py), ["Queue", "push", "main"]);

        let go = "func (q *Queue) Push() {}\nfunc main() {}\ntype Queue struct {}\n";
        assert_eq!(symbols("a.go", go), ["Push", "main", "Queue"]);

        assert!(symbols("README.md", "# fn not_code()").is_empty());
    }

    #[test]
    fn tracked_and_new_files_are_indexed_and_ignored_ones_are_not() {
        let repo = repo_with(&[
            ("src/lib.rs", "pub fn one() {}\n"),
            (".gitignore", "/target\n"),
        ]);
        write(
            repo.path(),
            "src/new.rs",
            "pub fn two() {}\npub fn three() {}\n",
        );
        write(repo.path(), "target/out.rs", "pub fn built() {}\n");
        fs::write(repo.path().join("logo.bin"), [0u8, 159, 146, 150]).unwrap();

        let (index, built) = Index::build(repo.path(), None).unwrap();

        let paths: Vec<&str> = index.files.keys().map(String::as_str).collect();
        assert_eq!(paths, [".gitignore", "src/lib.rs", "src/new.rs"]);
        assert_eq!(index.files["src/new.rs"].lines, 2);
        assert_eq!(index.files["src/new.rs"].symbols, ["two", "three"]);
        assert_eq!(built, Built { read: 3, reused: 0 });
    }

    #[test]
    fn an_unchanged_file_keeps_its_stored_entry() {
        let repo = repo_with(&[("a.rs", "fn a() {}\n"), ("b.rs", "fn b() {}\n")]);
        let (first, _) = Index::build(repo.path(), None).unwrap();
        write(repo.path(), "b.rs", "fn b() {}\nfn c() {}\n");

        let (second, built) = Index::build(repo.path(), Some(&first)).unwrap();

        assert_eq!(built, Built { read: 1, reused: 1 });
        assert_eq!(second.files["a.rs"], first.files["a.rs"]);
        assert_eq!(second.files["b.rs"].symbols, ["b", "c"]);
    }

    #[test]
    fn the_index_survives_a_round_trip_to_disk() {
        let repo = repo_with(&[("a.rs", "fn a() {}\n")]);
        let (index, _) = Index::build(repo.path(), None).unwrap();
        let path = repo.path().join(".gaia/index.json");
        index.save(&path).unwrap();
        assert_eq!(Index::load(&path), Some(index));
        assert_eq!(Index::load(&repo.path().join("missing.json")), None);
    }

    #[test]
    fn refreshing_stores_the_index_and_the_map_out_of_git_sight() {
        let repo = repo_with(&[("a.rs", "fn a() {}\n")]);
        let (_, first) = refresh(repo.path()).unwrap();
        let (index, second) = refresh(repo.path()).unwrap();

        assert_eq!(first, Built { read: 1, reused: 0 });
        assert_eq!(second, Built { read: 0, reused: 1 });
        let map = fs::read_to_string(repo.path().join(".gaia/index.md")).unwrap();
        assert_eq!(map, "a.rs (1): a");
        assert_eq!(
            Index::load(&repo.path().join(".gaia/index.json")),
            Some(index)
        );
        assert!(!crate::git::is_dirty(repo.path()).unwrap());
    }

    fn index_of(files: &[(&str, usize, &[&str])]) -> Index {
        let mut index = Index::default();
        for (path, lines, symbols) in files {
            let entry = Entry {
                hash: String::new(),
                size: 0,
                lines: *lines,
                symbols: symbols.iter().map(|s| s.to_string()).collect(),
            };
            index.files.insert(path.to_string(), entry);
        }
        index
    }

    #[test]
    fn the_map_has_one_line_per_file() {
        let index = index_of(&[("src/a.rs", 10, &["one", "two"]), ("README.md", 3, &[])]);
        assert_eq!(
            index.render(MAP_CAP_BYTES),
            "README.md (3)\nsrc/a.rs (10): one, two"
        );
    }

    #[test]
    fn a_map_over_the_cap_loses_symbols_from_the_last_files_first() {
        let index = index_of(&[("a.rs", 1, &["alpha"]), ("b.rs", 2, &["beta"])]);
        let full = index.render(MAP_CAP_BYTES);
        assert_eq!(full, "a.rs (1): alpha\nb.rs (2): beta");

        let tight = index.render(full.len());
        assert_eq!(tight, "a.rs (1): alpha\nb.rs (2)");
    }

    #[test]
    fn a_map_still_over_the_cap_drops_files_and_says_how_many() {
        let index = index_of(&[("a.rs", 1, &[]), ("b.rs", 2, &[]), ("c.rs", 3, &[])]);
        assert_eq!(index.render(10), "a.rs (1)\n... and 2 more files");
        assert!(Index::default().render(10).is_empty());
    }
}
