//! Which tests failed, from what a check printed. It reads `cargo test`, Vitest and Playwright. The output belongs to the
//! project, so it may say anything: when it does not add up, the answer is that nothing is known. It never says whether the
//! check passed, which only its exit code does.

/// The layer keeps only this much of the end of an output. One of this size may have lost its beginning.
const KEPT: usize = 1_000_000;

/// The runner whose report is being read. What another one seems to say inside it is only something that a test printed.
enum Runner {
    /// With how many tests it said that it runs.
    Cargo(u64),
    Vitest,
    Playwright,
}

/// The names of the tests that failed in a check that did not pass. `None` if they cannot be read, or not all of them.
pub fn failed_tests(output: &[u8]) -> Option<Vec<String>> {
    if output.len() >= KEPT {
        return None;
    }
    let text = without_colors(&String::from_utf8_lossy(output));
    let lines: Vec<&str> = text.lines().map(str::trim_end).collect();
    let (mut all, mut open) = (Vec::new(), None);
    // Of Vitest, from the title of its failures. Of Cargo, the programs with tests that failed.
    let (mut listed, mut programs) = (None, 0);
    for (i, line) in lines.iter().enumerate() {
        match open {
            None => {
                open = starts(line);
                listed = None;
                // An end without its beginning: what was taken for another end was not one.
                if open.is_none() && (cargo_result(line).is_some() || counted(line, "  ", " failed").is_some()) {
                    return None;
                }
                // One that failed without a list, such as one that crashed.
                if targets(line).is_some_and(|n| n != std::mem::take(&mut programs)) {
                    return None;
                }
            }
            Some(Runner::Cargo(total)) => {
                let Some((failed, _)) = cargo_result(line).filter(|(_, sum)| *sum == total) else { continue };
                if failed > 0 {
                    all.extend(cargo_names(&lines[..i], failed)?);
                    programs += 1;
                }
                open = None;
            }
            Some(Runner::Vitest) => {
                if line.contains("⎯ Failed Suites ") {
                    return None; // A file that did not load: its tests are not known.
                }
                if line.contains("⎯ Failed Tests ") {
                    listed = Some(Vec::new());
                } else if let (Some(names), Some(name)) = (&mut listed, line.strip_prefix(" FAIL  ")) {
                    names.push(name.trim().to_string());
                } else if let Some(counts) = line.trim_start().strip_prefix("Tests  ") {
                    let failed = counts.split(" | ").find_map(|part| counted(part, "", " failed")).unwrap_or(0);
                    all.extend(vitest_names(listed.take().unwrap_or_default(), failed)?);
                    open = None;
                }
            }
            Some(Runner::Playwright) => {
                if let Some(failed) = counted(line, "  ", " failed") {
                    all.extend(playwright_names(&lines[i + 1..], failed)?);
                    open = None;
                } else if line.split_once(" (").is_some_and(|(start, _)| counted(start, "  ", " passed").is_some()) {
                    open = None;
                }
            }
        }
    }
    // Without its end, the report is not whole. Without a name, something else failed.
    (open.is_none() && !all.is_empty()).then_some(all)
}

fn starts(line: &str) -> Option<Runner> {
    if let Some(total) = counted(line, "running ", " tests").or_else(|| counted(line, "running ", " test")) {
        return Some(Runner::Cargo(total));
    }
    if line.starts_with(" RUN  v") {
        return Some(Runner::Vitest);
    }
    let (tests, workers) = line.strip_prefix("Running ")?.split_once(" using ")?;
    let tests = counted(tests, "", " tests").or_else(|| counted(tests, "", " test"));
    (tests.is_some() && workers.contains(" worker")).then_some(Runner::Playwright)
}

/// The number between these two, when there is nothing else in the line.
fn counted(line: &str, before: &str, after: &str) -> Option<u64> {
    line.strip_prefix(before)?.strip_suffix(after)?.parse().ok()
}

/// How many failed and how many there were, without the ones left out by a filter.
fn cargo_result(line: &str) -> Option<(u64, u64)> {
    let (_, counts) = line.strip_prefix("test result: ")?.split_once(". ")?;
    let of = |what: &str| counts.split("; ").find_map(|part| counted(part, "", what));
    let failed = of(" failed")?;
    Some((
        failed,
        [of(" passed")?, of(" ignored")?, of(" measured")?].iter().try_fold(failed, |a, b| a.checked_add(*b))?,
    ))
}

/// The list right before the result, after everything that the tests printed.
fn cargo_names(before: &[&str], failed: u64) -> Option<Vec<String>> {
    let (last, list) = before.split_last()?;
    let start = list.len().checked_sub(usize::try_from(failed).ok()?)?;
    let names = list[start..].iter().map(|line| line.strip_prefix("    ").map(String::from)).collect();
    (last.is_empty() && list[..start].last() == Some(&"failures:")).then_some(names)?
}

/// How many programs failed, which Cargo says at the end when it was told to go on after a failure.
fn targets(line: &str) -> Option<u64> {
    counted(line, "error: ", " targets failed:").or_else(|| counted(line, "error: ", " target failed:"))
}

/// A test that failed for more than one reason has a line for each.
fn vitest_names(names: Vec<String>, failed: u64) -> Option<Vec<String>> {
    let lines = names.len() as u64;
    let mut once: Vec<String> = Vec::new();
    for name in names {
        if !once.contains(&name) {
            once.push(name);
        }
    }
    (lines == failed || once.len() as u64 == failed).then_some(once)
}

fn playwright_names(after: &[&str], failed: u64) -> Option<Vec<String>> {
    let list = after.get(..usize::try_from(failed).ok()?)?;
    let name = |line: &&str| line.strip_prefix("    ").filter(|l| l.contains(" › ")).map(ruled);
    // One more than it said is not its list.
    let more = after.get(list.len()).and_then(name).is_some();
    list.iter().map(name).collect::<Option<_>>().filter(|_| !more)
}

/// Without the line that Playwright draws after a title.
fn ruled(title: &str) -> String {
    title.trim_end_matches('─').trim().to_string()
}

fn without_colors(text: &str) -> String {
    let mut parts = text.split("\u{1b}[");
    let first = parts.next().unwrap_or_default().to_string();
    parts.fold(first, |all, part| {
        // The sequence ends in its first letter.
        let rest = part.find(|c: char| ('@'..='~').contains(&c)).map_or("", |end| &part[end + 1..]);
        all + rest
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const CARGO: &str = "   Compiling a v0.1.0 (/work/repo)
     Running unittests src/lib.rs (target/debug/deps/a-1)

running 3 tests
test tests::good ... ok
test tests::bad ... FAILED
test tests::worse ... FAILED

failures:

---- tests::bad stdout ----

thread 'tests::bad' (9) panicked at src/lib.rs:9:9:
no

---- tests::worse stdout ----
PRINTED

failures:
    tests::bad
    tests::worse

test result: FAILED. 1 passed; 2 failed; 0 ignored; 0 measured; 4 filtered out; finished in 0.00s

";
    const CARGO_ENDS: &str = "error: test failed, to rerun pass `--lib`\n";

    const VITEST: &str = "
 RUN  v3.2.4 /work/repo

 ✓ src/a.test.ts (2 tests) 3ms
 ❯ src/sum.test.ts (3 tests | 2 failed) 8ms
   ✓ adds 1ms
   × math > subtracts 5ms
     → expected 3 to be 4 // Object.is equality

⎯⎯⎯⎯⎯⎯⎯ Failed Tests 2 ⎯⎯⎯⎯⎯⎯⎯

 FAIL  src/sum.test.ts > math > subtracts
 FAIL  |unit| src/sum.test.ts > math > divides
AssertionError: expected 3 to be 4 // Object.is equality

 ❯ src/sum.test.ts:9:17

⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯⎯[1/2]⎯

 FAIL  src/sum.test.ts > math > subtracts
Error: a second reason

 Test Files  1 failed | 1 passed (2)
      Tests  2 failed | 3 passed (5)
   Start at  10:00:00
   Duration  300ms
";

    const PLAYWRIGHT: &str = "
Running 4 tests using 2 workers

  ✓  1 [chromium] › a.spec.ts:3:5 › works (1.0s)
  ✘  2 [chromium] › a.spec.ts:7:5 › cart › breaks (5.0s)


  1) [chromium] › a.spec.ts:7:5 › cart › breaks ────────────────────────────────

    Error: expect(received).toBe(expected)

  2 failed
    [chromium] › a.spec.ts:7:5 › cart › breaks ─────────────────────────────────
    [webkit] › a.spec.ts:7:5 › cart › breaks ───────────────────────────────────
  1 flaky
    [webkit] › a.spec.ts:3:5 › works ───────────────────────────────────────────
  1 passed (10.2s)
";

    fn read(text: &str) -> Option<Vec<String>> {
        failed_tests(text.as_bytes())
    }

    #[test]
    fn each_runner_says_which_tests_failed() {
        let cargo = ["tests::bad", "tests::worse"];
        let vitest = ["src/sum.test.ts > math > subtracts", "|unit| src/sum.test.ts > math > divides"];
        let playwright = ["[chromium] › a.spec.ts:7:5 › cart › breaks", "[webkit] › a.spec.ts:7:5 › cart › breaks"];
        assert_eq!(read(&format!("{CARGO}{CARGO_ENDS}")).unwrap(), cargo);
        assert_eq!(read(VITEST).unwrap(), vitest);
        assert_eq!(read(PLAYWRIGHT).unwrap(), playwright);
        // One after the other, in the same check.
        assert_eq!(read(&[CARGO, VITEST, PLAYWRIGHT].concat()).unwrap(), [&cargo[..], &vitest, &playwright].concat());
        // With colors, and the ends of line of a terminal.
        let colors = VITEST.replace(" FAIL ", "\u{1b}[1m\u{1b}[41m FAIL \u{1b}[49m\u{1b}[22m").replace('\n', "\r\n");
        assert_eq!(read(&colors).unwrap(), vitest);
    }

    #[test]
    fn every_program_of_cargo_is_read_and_one_that_crashed_is_noticed() {
        let passed = "running 1 test\ntest a ... ok\n\ntest result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n\n";
        let two = CARGO.replace("tests::", "more::");
        let ends = |n| format!("error: {n} targets failed:\n    `--lib`\n    `--test more`\n");
        let all = read(&[passed, CARGO, CARGO_ENDS, passed, &two, &ends(2)].concat()).unwrap();
        assert_eq!(all, ["tests::bad", "tests::worse", "more::bad", "more::worse"]);
        assert_eq!(read(&[CARGO, &two, &ends(3)].concat()), None);
        let crashed = "running 2 tests\nerror: test failed, to rerun pass `--test more`\n\nCaused by:\n  (signal: 6)\n";
        assert_eq!(read(&[CARGO, crashed].concat()), None);
    }

    #[test]
    fn what_a_test_printed_is_not_taken_for_a_test_that_failed() {
        // The report of another run inside the one that counts, as a test of a test runner prints.
        let inner = CARGO.replace("running 3", "running 1").replace("1 passed; 2 failed", "0 passed; 1 failed");
        for printed in [inner.as_str(), VITEST, PLAYWRIGHT] {
            assert_eq!(read(&CARGO.replace("PRINTED", printed)).unwrap(), ["tests::bad", "tests::worse"]);
        }
        // With as many tests, nobody knows which of them is the real one.
        assert_eq!(read(&CARGO.replace("PRINTED", &CARGO.replace("tests::", "fake::"))), None);
    }

    #[test]
    fn an_output_that_cannot_be_read_or_is_not_whole_is_unknown() {
        for text in ["", "error[E0308]: mismatched types\nerror: could not compile `a`\n", "FAIL a\n1 failed\n"] {
            assert_eq!(read(text), None, "{text}");
        }
        assert_eq!(failed_tests(&[0xff, 0x1b, b'[', 0xc3, b'\n', 0x1b]), None);
        // Cut before the end of what counts, or without the beginning.
        for (text, end) in [(CARGO, "test result"), (VITEST, "      Tests"), (PLAYWRIGHT, "    [webkit] › a.spec.ts:7")]
        {
            let lines = |t: &str| t.lines().count();
            for n in 0..=lines(text.split_once(end).unwrap().0) {
                let cut = text.lines().take(n).collect::<Vec<_>>().join("\n");
                assert_eq!(read(&cut), None, "{cut}");
            }
        }
        assert_eq!(read(CARGO.split_once("running 3 tests\n").unwrap().1), None);
        assert_eq!(read(VITEST.split_once("/work/repo\n").unwrap().1), None);
        assert_eq!(read(PLAYWRIGHT.split_once("workers\n").unwrap().1), None);
        // The numbers and the names do not match.
        assert_eq!(read(&CARGO.replace("    tests::bad\n", "")), None);
        assert_eq!(read(&VITEST.replace("2 failed | 3", "4 failed | 1")), None);
        for other in ["3 failed", "1 failed", "99999999999999999999 failed"] {
            assert_eq!(read(&PLAYWRIGHT.replace("2 failed", other)), None, "{other}");
        }
        assert_eq!(read(&VITEST.replace("Failed Tests", "Failed Suites")), None);
        // The layer keeps only the end of a long one, so the tests of another program may be missing.
        assert_eq!(read(&("x".repeat(KEPT) + "\n" + CARGO)), None);
    }
}
