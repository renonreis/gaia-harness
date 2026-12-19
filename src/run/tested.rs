//! Whether a change came with tests.
//!
//! A session left to itself writes shallower tests than one held to a
//! workflow, and sometimes none. Gaia cannot judge a test, but it can see
//! that the change has none: the code it changed is named back to the
//! session. A file counts as a test by where it is or what it is called, as
//! most languages keep them; a file of code counts as one too when what the
//! change added to it declares a test, as Rust does inside its modules.

use std::path::Path;

use anyhow::Result;

use crate::git::git;

/// Folders that hold tests.
const TEST_DIRS: [&str; 6] = ["test", "tests", "__tests__", "spec", "e2e", "testing"];

/// What a file of code is, by its extension. A change to anything else, such
/// as a document or a config, needs no test.
const CODE: [&str; 30] = [
    "rs", "py", "js", "jsx", "mjs", "cjs", "ts", "tsx", "mts", "cts", "go", "rb", "java", "kt",
    "kts", "scala", "swift", "c", "h", "cc", "cpp", "hpp", "cs", "php", "ex", "exs", "dart", "vue",
    "svelte", "zig",
];

/// How a line that declares a test starts, in the languages above.
const MARKERS: [&str; 16] = [
    "#[test]",
    "#[cfg(test)]",
    "#[tokio::test",
    "#[rstest",
    "def test_",
    "async def test_",
    "func Test",
    "@Test",
    "[Fact]",
    "[Theory]",
    "[Test]",
    "[TestMethod]",
    "it(",
    "test(",
    "describe(",
    "it.each",
];

/// The files of code the change from `base` to `head` made, when it touched
/// no test. Empty when it did, or when it changed no code.
pub(super) fn untested(dir: &Path, base: &str, head: &str) -> Result<Vec<String>> {
    let listed = git(
        dir,
        &["diff", "--no-renames", "--name-only", "-z", base, head],
    )?;
    let changed: Vec<&str> = listed.split('\0').filter(|path| !path.is_empty()).collect();
    if changed.iter().any(|path| is_test_path(path)) {
        return Ok(Vec::new());
    }
    let code: Vec<&str> = changed.into_iter().filter(|path| is_code(path)).collect();
    for path in &code {
        let pathspec = format!(":(literal){path}");
        let diff = git(
            dir,
            &["diff", "--no-renames", "-U0", base, head, "--", &pathspec],
        )?;
        if declares_a_test(&diff) {
            return Ok(Vec::new());
        }
    }
    Ok(code.into_iter().map(str::to_string).collect())
}

fn is_test_path(path: &str) -> bool {
    let (dirs, file) = path.rsplit_once('/').unwrap_or(("", path));
    let in_test_dir = dirs
        .split('/')
        .any(|dir| TEST_DIRS.contains(&dir.to_ascii_lowercase().as_str()));
    let stem = file.split('.').next().unwrap_or(file);
    let lower = stem.to_ascii_lowercase();
    in_test_dir
        || lower == "test"
        || lower == "tests"
        || lower.starts_with("test_")
        || ["_test", "_tests", "_spec"]
            .iter()
            .any(|end| lower.ends_with(end))
        || stem.ends_with("Test")
        || stem.ends_with("Tests")
        || file.contains(".test.")
        || file.contains(".spec.")
}

fn is_code(path: &str) -> bool {
    let file = path.rsplit('/').next().unwrap_or(path);
    file.rsplit_once('.')
        .is_some_and(|(_, extension)| CODE.contains(&extension.to_ascii_lowercase().as_str()))
}

/// Whether a diff adds a line that declares a test.
fn declares_a_test(diff: &str) -> bool {
    diff.lines()
        .filter(|line| line.starts_with('+') && !line.starts_with("+++"))
        .map(|line| line[1..].trim_start())
        .any(|line| MARKERS.iter().any(|marker| line.starts_with(marker)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{repo_with, write};

    #[test]
    fn files_are_tests_by_their_folder_or_their_name() {
        let tests = [
            "tests/cli.rs",
            "src/run/tests.rs",
            "web/src/__tests__/board.tsx",
            "spec/models/user_spec.rb",
            "pkg/wrap_test.go",
            "test_wrap.py",
            "web/src/board.test.tsx",
            "web/src/board.spec.ts",
            "src/test/java/WrapTest.java",
            "Wrap.Tests/WrapTests.cs",
        ];
        for path in tests {
            assert!(is_test_path(path), "{path}");
        }
        let not = ["src/wrap.rs", "docs/specs/0001-answer.md", "src/latest.rs"];
        for path in not {
            assert!(!is_test_path(path), "{path}");
        }
    }

    #[test]
    fn only_files_of_code_need_a_test() {
        assert!(is_code("src/wrap.rs"));
        assert!(is_code("web/src/Board.TSX"));
        assert!(!is_code("README.md"));
        assert!(!is_code("gaia.toml"));
        assert!(!is_code("Makefile"));
    }

    #[test]
    fn a_test_added_inside_a_module_counts() {
        let diff = "+++ b/src/wrap.rs\n@@ -9,0 +10,3 @@\n+    #[test]\n+    fn wraps() {}\n";
        assert!(declares_a_test(diff));
        assert!(!declares_a_test(
            "+++ b/src/wrap.rs\n+fn wrap() {}\n-#[test]\n"
        ));
    }

    fn change(files: &[(&str, &str)]) -> Vec<String> {
        let repo = repo_with(&[("src/wrap.rs", "pub fn wrap() {}\n"), ("README.md", "x\n")]);
        let base = crate::git::head(repo.path()).unwrap();
        for (path, text) in files {
            write(repo.path(), path, text);
        }
        git(repo.path(), &["add", "-A"]).unwrap();
        git(repo.path(), &["commit", "-qm", "change"]).unwrap();
        let head = crate::git::head(repo.path()).unwrap();
        untested(repo.path(), &base, &head).unwrap()
    }

    #[test]
    fn code_changed_without_a_test_is_named() {
        let untested = change(&[("src/wrap.rs", "pub fn wrap() { todo!() }\n")]);
        assert_eq!(untested, ["src/wrap.rs"]);
    }

    #[test]
    fn code_changed_with_a_test_beside_it_or_inside_it_passes() {
        let beside = [
            ("src/wrap.rs", "pub fn wrap() { todo!() }\n"),
            ("tests/wrap.rs", "#[test]\nfn wraps() {}\n"),
        ];
        assert!(change(&beside).is_empty());
        let inside =
            "pub fn wrap() {}\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn wraps() {}\n}\n";
        assert!(change(&[("src/wrap.rs", inside)]).is_empty());
    }

    #[test]
    fn a_change_to_no_code_needs_no_test() {
        assert!(change(&[("README.md", "y\n")]).is_empty());
    }
}
