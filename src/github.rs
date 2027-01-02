//! GitHub, through the `gh` command, with a restricted token or the person's login. The agent has no access to it.
use crate::git::Repo;
use crate::{Kind, Result, Stop, around, cmd, fail, login};
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeSet;
use std::process::{Command, Output};

/// Characters that GitHub accepts in the text of a pull request.
pub const LONGEST_TEXT: usize = 65_536;

#[derive(PartialEq)]
pub struct Issue {
    pub title: String,
    pub body: String,
}

#[derive(Debug, PartialEq, Deserialize)]
pub struct Check {
    pub name: String,
    /// One of `BUCKETS`.
    pub bucket: String,
    pub link: String,
}

const BUCKETS: [&str; 5] = ["pass", "fail", "pending", "skipping", "cancel"];

const ISSUE: &str = "query($owner: String!, $name: String!, $n: Int!) { viewer { login }
  repository(owner: $owner, name: $name) { issue(number: $n) { title body state lastEditedAt
    labels(first: 50) { nodes { name } }
    timelineItems(last: 100, itemTypes: [LABELED_EVENT, RENAMED_TITLE_EVENT]) { nodes { __typename
      ... on LabeledEvent { createdAt actor { login } label { name } }
      ... on RenamedTitleEvent { createdAt } } } } } }";

fn gh(repo: &Repo, args: &[&str]) -> Command {
    let mut c = cmd::new("gh");
    c.args(args).current_dir(&repo.0).env("GH_PROMPT_DISABLED", "1").env("NO_COLOR", "1");
    if let Some(token) = login::token() {
        c.env("GH_TOKEN", token);
    }
    c
}

fn json(command: &mut Command) -> Result<Value> {
    Ok(serde_json::from_slice(&around(cmd::ok(command, b""))?)?)
}

/// `owner/name` and the default branch.
pub fn repository(repo: &Repo) -> Result<(String, String)> {
    let v = json(&mut gh(repo, &["repo", "view", "--json", "nameWithOwner,defaultBranchRef"])).map_err(|e| {
        let hint = "The GitHub token may have expired, or may not reach this repository. See the runbook";
        Stop::Around(if login::token().is_some() { format!("{e}\n{hint}") } else { e.to_string() })
    })?;
    match (v["nameWithOwner"].as_str(), v["defaultBranchRef"]["name"].as_str()) {
        (Some(name), Some(branch)) => Ok((name.into(), branch.into())),
        _ => fail("GitHub did not say which repository this is"),
    }
}

/// What the person should know about the login that is in use.
pub fn login_warning(repo: &Repo, name: &str) -> Result<Option<String>> {
    if login::token().is_none() {
        return Ok(Some(
            "using your own GitHub login, which reaches everything you can. See the runbook to restrict it".into(),
        ));
    }
    let answer = around(cmd::text(&mut gh(repo, &["api", "--include", &format!("repos/{name}")])))?;
    Ok(login::warning(&answer, login::today()?))
}

/// The issue, only if the person marked it as ready and nothing changed after that.
pub fn ready_issue(repo: &Repo, name: &str, number: u64, label: &str) -> Result<Issue> {
    let issue = approved(&read(repo, name, number)?, label).map(|a| a.1);
    issue.map_err(|why| Stop::Waiting(Kind::Other, format!("issue #{number} {why}")))
}

/// The issue, only if it is open and its text is not the one from `before`. The new text needs the same approval.
pub fn changed_issue(repo: &Repo, name: &str, number: u64, label: &str, before: &Issue) -> Result<Option<Issue>> {
    let data = read(repo, name, number)?;
    let issue = &data["repository"]["issue"];
    if issue["state"] != "OPEN" || text(issue) == *before {
        return Ok(None);
    }
    approved(&data, label)
        .map(|a| Some(a.1))
        .map_err(|why| Stop::Waiting(Kind::Other, format!("issue #{number} {why}")))
}

fn read(repo: &Repo, name: &str, number: u64) -> Result<Value> {
    let (owner, name) = name.split_once('/').unwrap_or_default();
    let mut v = json(&mut gh(
        repo,
        &[
            "api",
            "graphql",
            "-f",
            &format!("owner={owner}"),
            "-f",
            &format!("name={name}"),
            "-F",
            &format!("n={number}"),
            "-f",
            &format!("query={ISSUE}"),
        ],
    ))?;
    Ok(v["data"].take())
}

fn text(issue: &Value) -> Issue {
    let text = |k: &str| issue[k].as_str().unwrap_or_default().replace('\r', "");
    Issue { title: text("title"), body: text("body") }
}

/// An open issue with the label, when it got it and what `ready_issue` says of it. The date is empty if that is no.
pub struct Ready {
    pub at: String,
    pub repo: String,
    pub number: u64,
    pub folder: std::path::PathBuf,
    pub issue: std::result::Result<Issue, String>,
}

pub fn ready_issues(repo: &Repo, label: &str) -> Result<Vec<Ready>> {
    const ALL: &str = "issues(first: 100, after: $endCursor, labels: [$label], states: OPEN) {
        pageInfo { hasNextPage endCursor } nodes { number";
    // The same query, so that both see the same of an issue.
    let query = ISSUE.replace("$n: Int!", "$label: String!, $endCursor: String") + " }";
    let query = query.replace("issue(number: $n) {", ALL);
    let name = repository(repo)?.0;
    let (owner, short) = name.split_once('/').unwrap_or_default();
    let fields = [("owner", owner), ("name", short), ("label", label), ("query", &query)];
    let fields = fields.map(|(field, value)| format!("-f{field}={value}"));
    let pages = json(gh(repo, &["api", "graphql", "--paginate", "--slurp"]).args(fields))?;
    let mut all = vec![];
    for page in pages.as_array().into_iter().flatten() {
        for issue in page["data"]["repository"]["issues"]["nodes"].as_array().into_iter().flatten() {
            let data = serde_json::json!({"viewer": page["data"]["viewer"], "repository": {"issue": issue}});
            let (number, approval) = (issue["number"].as_u64().unwrap_or_default(), approved(&data, label));
            let at = approval.as_ref().map_or(String::new(), |a| a.0.clone());
            all.push(Ready { at, repo: name.clone(), number, folder: repo.0.clone(), issue: approval.map(|a| a.1) });
        }
    }
    Ok(all)
}

/// The text and when it was approved, or why it is not.
fn approved(data: &Value, label: &str) -> std::result::Result<(String, Issue), String> {
    let issue = &data["repository"]["issue"];
    let me = data["viewer"]["login"].as_str().unwrap_or_default();
    if issue["state"] != "OPEN" {
        return Err("does not exist or is closed".into());
    }
    let none = Vec::new();
    let labels = issue["labels"]["nodes"].as_array().unwrap_or(&none);
    let events = issue["timelineItems"]["nodes"].as_array().unwrap_or(&none);
    let marked = events.iter().rfind(|e| e["__typename"] == "LabeledEvent" && e["label"]["name"] == label);
    let Some(marked) = marked.filter(|_| labels.iter().any(|l| l["name"] == label)) else {
        return Err(format!("is not marked as ready. Add the label `{label}` to it"));
    };
    if me.is_empty() || marked["actor"]["login"] != me {
        return Err(format!("was marked as ready by someone else. Remove the label `{label}` and add it yourself"));
    }
    // Dates come in the same format, so comparing the text compares the time.
    let at = marked["createdAt"].as_str().unwrap_or_default();
    let renamed = events.iter().filter(|e| e["__typename"] == "RenamedTitleEvent").map(|e| &e["createdAt"]);
    if renamed.chain([&issue["lastEditedAt"]]).filter_map(Value::as_str).any(|t| t >= at) {
        return Err(format!("changed after being marked as ready. Read it, then remove and add the label `{label}`"));
    }
    Ok((at.into(), text(issue)))
}

/// Address of the latest pull request of a branch, and its state. The branch name is public, so someone else may use it
/// in a copy of the repository: those do not count.
pub fn pull_request(repo: &Repo, branch: &str) -> Result<Option<(String, String)>> {
    let v = json(&mut gh(
        repo,
        &["pr", "list", "--state", "all", "--head", branch, "--json", "url,state,number,isCrossRepository"],
    ))?;
    let latest = v
        .as_array()
        .and_then(|l| l.iter().filter(|p| p["isCrossRepository"] == false).max_by_key(|p| p["number"].as_u64()));
    Ok(latest.and_then(|p| Some((p["url"].as_str()?.into(), p["state"].as_str()?.into()))))
}

/// What GitHub says of a pull request that was merged.
#[derive(Debug, Clone, PartialEq)]
pub struct Merge {
    /// `None` if GitHub did not say it.
    pub commit: Option<String>,
    /// In UTC, as GitHub writes it.
    pub at: String,
}

/// Only the state says that it was merged.
fn merge(pr: &Value) -> Option<Merge> {
    let text = |v: &Value| v.as_str().map(String::from);
    let at = text(&pr["mergedAt"]).filter(|_| pr["state"] == "MERGED")?;
    Some(Merge { commit: text(&pr["mergeCommit"]["oid"]), at })
}

/// How a pull request ended.
#[derive(Debug, Clone, PartialEq)]
pub enum End {
    Merged(Merge),
    /// Without a merge. The person may still open it again.
    Closed,
}

/// `None` if the pull request is open. The address is whole, so any folder is good.
pub fn end(repo: &Repo, url: &str) -> Result<Option<End>> {
    let pr = json(&mut gh(repo, &["pr", "view", url, "--json", "state,mergeCommit,mergedAt"]))?;
    Ok(merge(&pr).map(End::Merged).or((pr["state"] == "CLOSED").then_some(End::Closed)))
}

pub struct PullRequest {
    /// `OPEN`, `MERGED` or `CLOSED`.
    pub state: String,
    /// `MERGEABLE`, `CONFLICTING` or `UNKNOWN`.
    pub mergeable: String,
    /// Branch it goes to now. The person may have changed it.
    pub base: String,
    pub head: String,
    pub title: String,
    pub body: String,
    pub merge: Option<Merge>,
}

/// `keep::view` is the one that also keeps the merge.
pub fn view(repo: &Repo, url: &str) -> Result<PullRequest> {
    const FIELDS: &str = "state,mergeable,baseRefName,headRefOid,title,body,mergeCommit,mergedAt";
    let v = json(&mut gh(repo, &["pr", "view", url, "--json", FIELDS]))?;
    let text = |k: &str| match v[k].as_str() {
        Some(text) => Ok(text.replace('\r', "")),
        None => fail(format!("GitHub did not say the `{k}` of {url}")),
    };
    Ok(PullRequest {
        state: text("state")?,
        mergeable: text("mergeable")?,
        base: text("baseRefName")?,
        head: text("headRefOid")?,
        title: text("title")?,
        body: text("body")?,
        merge: merge(&v),
    })
}

pub fn open_pull_request(repo: &Repo, base: &str, branch: &str, title: &str, body: &str) -> Result<String> {
    let args = ["pr", "create", "--base", base, "--head", branch, "--title", title, "--body-file", "-"];
    let output = around(cmd::ok(&mut gh(repo, &args), body.as_bytes()))?;
    let text = String::from_utf8_lossy(&output).into_owned();
    match text.lines().rev().find(|l| l.starts_with("https://")) {
        Some(url) => Ok(url.trim().to_string()),
        None => fail("GitHub did not return the address of the pull request"),
    }
}

pub fn edit_pull_request(repo: &Repo, url: &str, title: &str, body: &str) -> Result<()> {
    let args = ["pr", "edit", url, "--title", title, "--body-file", "-"];
    around(cmd::ok(&mut gh(repo, &args), body.as_bytes())).map(|_| ())
}

/// The checks in the answer of `gh pr checks`. No list means that there are none only when `gh` says exactly that: anything
/// else that is not a list is an error, and never looks like a pull request without checks.
fn reported(output: &Output) -> Result<Vec<Check>> {
    let said = String::from_utf8_lossy(&output.stderr);
    let none = said.trim().strip_prefix("no checks reported on the '").and_then(|s| s.strip_suffix("' branch"));
    if output.status.code() == Some(1) && output.stdout.is_empty() && none.is_some_and(|b| !b.contains('\n')) {
        return Ok(vec![]);
    }
    let failed = || format!("gh pr checks failed ({}): {}", output.status, cmd::tail(&output.stderr, 20));
    let all = match serde_json::from_slice::<Vec<Check>>(&output.stdout) {
        Ok(all) => all,
        Err(_) if !output.status.success() => return fail(failed()),
        Err(why) => return fail(format!("the answer of gh pr checks could not be read: {why}")),
    };
    if let Some(c) = all.iter().find(|c| !BUCKETS.contains(&c.bucket.as_str())) {
        return fail(format!("gh pr checks gave a result that gaia does not know: {:?}", c.bucket));
    }
    // The exit code may also say that a check failed or is pending. If none did, it is about the command.
    if !output.status.success() && all.iter().all(|c| c.bucket == "pass" || c.bucket == "skipping") {
        return fail(failed());
    }
    Ok(all)
}

/// The checks that count: the ones the base branch requires. If it requires none, as when it is another pull request,
/// the ones the default branch requires. If nothing is required anywhere, all of them. The ones in `also` always count.
/// The one named `approval` says nothing about the code, so requiring only that one is the same as requiring none.
pub fn checks(
    repo: &Repo,
    url: &str,
    name: &str,
    branches: [&str; 2],
    also: &[String],
    approval: Option<&str>,
) -> Result<Vec<Check>> {
    let output = cmd::run(&mut gh(repo, &["pr", "checks", url, "--json", "name,bucket,link"]), b"");
    let all = around(output.and_then(|o| reported(&o)))?;

    let mut names: Vec<String> = vec![];
    let none = |names: &[String]| names.iter().all(|n| Some(n.as_str()) == approval);
    for branch in branches {
        if none(&names) {
            let rules = json(&mut gh(repo, &["api", &format!("repos/{name}/rules/branches/{branch}")]))?;
            let older = json(&mut gh(repo, &["api", &format!("repos/{name}/branches/{branch}")]))?;
            names.extend(required(&rules, &older));
        }
    }
    if none(&names) {
        names.extend(all.iter().map(|c| c.name.clone()));
    }
    names.extend_from_slice(also);
    Ok(only(all, &names))
}

/// GitHub has two kinds of protection, and a branch may have both: the rules, and the older one, which comes with it.
fn required(rules: &Value, branch: &Value) -> Vec<String> {
    let rules = rules.as_array().into_iter().flatten().filter(|r| r["type"] == "required_status_checks");
    let lists = rules.filter_map(|r| r["parameters"]["required_status_checks"].as_array());
    let older = branch["protection"]["required_status_checks"]["contexts"].as_array().into_iter().flatten();
    let names = lists.flatten().map(|c| &c["context"]).chain(older);
    names.filter_map(|n| n.as_str().map(String::from)).collect()
}

/// A required check that did not show up counts as pending, even if none did.
fn only(all: Vec<Check>, names: &[String]) -> Vec<Check> {
    let missing = names.iter().filter(|n| !all.iter().any(|c| c.name == **n));
    let missing: Vec<Check> =
        missing.map(|n| Check { name: n.to_string(), bucket: "pending".into(), link: String::new() }).collect();
    all.into_iter().filter(|c| names.contains(&c.name)).chain(missing).collect()
}

/// End of the log of a job that failed. It is text produced by the project: data, not instructions.
pub fn failed_log(repo: &Repo, check: &Check) -> Result<Vec<u8>> {
    let job = check.link.rsplit("/job/").next().unwrap_or_default();
    cmd::ok(&mut gh(repo, &["run", "view", "--job", job, "--log-failed"]), b"")
}

/// The images in the log of a visual check, as Playwright writes them, for the person who will approve them. The names and
/// the paths are not matched, because any rule for that hides an image in some case.
pub fn changed_images(log: &str) -> String {
    const SHOWN: usize = 20;
    let after = |start: &str| -> BTreeSet<_> {
        log.lines().filter_map(|l| Some(l.split_once(start)?.1.split_once(".png")?.0)).collect()
    };
    let (new, differ) = (after("snapshot doesn't exist at "), after("  Snapshot: "));
    let compared = after("  Expected: ");
    if [&new, &differ, &compared].iter().all(|names| names.is_empty()) {
        return "The log does not say which images are new and which ones changed.".into();
    }
    let line = |title: &str, names: &BTreeSet<&str>| {
        let list: Vec<_> = names.iter().take(SHOWN).map(|n| format!("{}.png", cmd::name(n))).collect();
        let more = names.len().saturating_sub(SHOWN);
        let more = if more > 0 { format!(" and {more} more") } else { String::new() };
        let list = if list.is_empty() { "none".into() } else { list.join(", ") };
        format!("{title} ({}): {list}{more}", names.len())
    };
    let mut all = vec![line("New images", &new), line("Images that differ", &differ)];
    if !compared.is_empty() {
        all.push(line("Files compared", &compared));
    }
    if !new.is_empty() && !differ.is_empty() {
        all.push("A new image may be in both lists, because another attempt compares it.".into());
    }
    all.join("\n")
}

/// What the logs of the visual checks that failed say. One that says nothing must not look like one without images.
pub fn images_of(repo: &Repo, failed: &[&Check]) -> String {
    let about = |c: &&Check| match failed_log(repo, c) {
        Ok(log) => changed_images(&String::from_utf8_lossy(&log)),
        Err(why) => format!("Its images are not known, because the log could not be read: {why}"),
    };
    match failed {
        [one] => about(one),
        all => all.iter().map(|c| format!("{}:\n{}", c.name, about(c))).collect::<Vec<_>>().join("\n"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn data(actor: &str, edited: Option<&str>, renamed: Option<&str>) -> Value {
        let mut events = vec![json!({"__typename": "LabeledEvent", "createdAt": "2026-01-02T00:00:00Z",
            "actor": {"login": actor}, "label": {"name": "ready"}})];
        events.extend(renamed.map(|t| json!({"__typename": "RenamedTitleEvent", "createdAt": t})));
        json!({"viewer": {"login": "me"}, "repository": {"issue": {"title": "T", "body": "B", "state": "OPEN",
            "lastEditedAt": edited, "labels": {"nodes": [{"name": "ready"}]}, "timelineItems": {"nodes": events}}}})
    }

    #[test]
    fn only_a_clear_answer_says_that_there_are_no_checks() {
        use std::os::unix::process::ExitStatusExt;
        let read = |code: i32, stdout: &str, stderr: &str| {
            let status = std::process::ExitStatus::from_raw(code << 8);
            reported(&Output { status, stdout: stdout.into(), stderr: stderr.into() }).map(|all| all.len())
        };
        let one = |bucket: &str| format!(r#"[{{"name":"a","bucket":"{bucket}","link":""}}]"#);
        const NONE: &str = "no checks reported on the 'gaia/7' branch\n";
        assert_eq!(read(1, "", NONE).unwrap(), 0);
        assert_eq!(read(0, "[]", "").unwrap(), 0);
        for (code, bucket) in [(0, "pass"), (0, "skipping"), (0, "fail"), (1, "fail"), (1, "cancel"), (8, "pending")] {
            assert_eq!(read(code, &one(bucket), "").unwrap(), 1, "{code} {bucket}");
        }
        for (code, stdout, stderr) in [
            (1, "", "HTTP 502"),
            (1, "", ""),
            (1, "", "HTTP 502\nno checks reported on the 'gaia/7' branch"),
            (1, "", "no checks reported on the 'gaia/7' branch\nerror on the 'x' branch"),
            (4, "", NONE),
            (1, "{", NONE),
            (1, "[]", "HTTP 502"),
            (1, &one("pass"), "HTTP 502"),
            (0, "", ""),
            (0, "null", ""),
            (0, "{}", ""),
            (0, "<html>", ""),
            (0, r#"[{"name":"a"}]"#, ""),
            (0, &one("new"), ""),
        ] {
            assert!(matches!(read(code, stdout, stderr), Err(Stop::Failed(_))), "{code} {stdout:?} {stderr:?}");
        }
    }

    #[test]
    fn only_the_state_says_that_a_pull_request_was_merged() {
        let says = |state: &str, commit: Value, at: Value| {
            merge(&json!({"state": state, "mergeCommit": commit, "mergedAt": at}))
        };
        let (commit, at) = (json!({"oid": "abc"}), json!("2026-01-05T10:00:00Z"));
        let kept =
            |commit: Option<&str>| Some(Merge { commit: commit.map(String::from), at: "2026-01-05T10:00:00Z".into() });
        assert_eq!(says("MERGED", commit.clone(), at.clone()), kept(Some("abc")));
        assert_eq!(says("MERGED", Value::Null, at.clone()), kept(None), "the commit is not known");
        for state in ["OPEN", "CLOSED"] {
            assert_eq!(says(state, commit.clone(), at.clone()), None, "{state}");
        }
        assert_eq!(merge(&json!({})), None);
    }

    #[test]
    fn no_image_of_the_log_is_left_out() {
        // As in a real log, where each image also shows up in the steps and in the results.
        let start = "Visual regression\tRun pnpm exec playwright test\t2026-01-01T00:00:00.0000000Z ";
        let new = |path: &str| format!("{start}    Error: A snapshot doesn't exist at {path}.png, writing actual.\n");
        let name =
            |n: &str| format!("{start}      Snapshot: {n}.png\n{start}  - Expect \"toHaveScreenshot({n}.png)\"\n");
        let path = |p: &str| format!("{start}    Expected: {p}.png\n");
        let both = "\nA new image may be in both lists, because another attempt compares it.";
        for (log, expected) in [
            (vec![new("/w/menu"), new("/w/menu")], "New images (1): /w/menu.png\nImages that differ (0): none".into()),
            (vec![name("a\u{1b}[2K")], "New images (0): none\nImages that differ (1): a\\u{1b}[2K.png".into()),
            // The same name in another folder, inside the first one or not, with the path and without it.
            (
                vec![new("/w/mobile/shots/icon"), name("icon"), path("shots/icon")],
                format!(
                    "New images (1): /w/mobile/shots/icon.png\nImages that differ (1): icon.png\n\
                     Files compared (1): shots/icon.png{both}"
                ),
            ),
            (
                vec![new("/w/a/icon"), name("icon")],
                format!("New images (1): /w/a/icon.png\nImages that differ (1): icon.png{both}"),
            ),
            // All the names of a test first, and then all the paths.
            (
                vec![name("header"), name("footer"), path("s/header-linux"), path("s/footer-linux")],
                "New images (0): none\nImages that differ (2): footer.png, header.png\n\
                 Files compared (2): s/footer-linux.png, s/header-linux.png"
                    .into(),
            ),
            (
                vec![name("mobile"), path("a/mobile-mobile-linux"), name("mobile"), path("b/mobile-mobile-linux")],
                "New images (0): none\nImages that differ (1): mobile.png\n\
                 Files compared (2): a/mobile-mobile-linux.png, b/mobile-mobile-linux.png"
                    .into(),
            ),
        ] {
            assert_eq!(changed_images(&log.concat()), expected);
        }
        assert!(changed_images(&path("a")).ends_with("Files compared (1): a.png"));
        let text = changed_images(&(10..35).map(|n| new(&format!("i{n}"))).collect::<String>());
        assert!(text.starts_with("New images (25): i10.png,") && text.contains("i29.png and 5 more\n"), "{text}");
        assert!(changed_images("the browser did not start").contains("does not say"));
    }

    #[test]
    fn only_an_issue_the_person_marked_and_nobody_changed_is_ready() {
        let (before, after) = (Some("2026-01-01T00:00:00Z"), Some("2026-01-03T00:00:00Z"));
        assert!(approved(&data("me", before, before), "ready").is_ok());
        assert!(approved(&data("me", None, None), "ready").is_ok());
        assert!(approved(&data("me", None, None), "go").is_err(), "without the label");
        assert!(approved(&data("stranger", None, None), "ready").is_err(), "marked by someone else");
        assert!(approved(&data("me", after, None), "ready").is_err(), "text changed later");
        assert!(approved(&data("me", None, after), "ready").is_err(), "title changed later");
        let mut closed = data("me", None, None);
        closed["repository"]["issue"]["state"] = "CLOSED".into();
        assert!(approved(&closed, "ready").is_err());
    }

    #[test]
    fn only_required_checks_hold_the_task_and_a_missing_one_is_pending() {
        let check = |name: &str, bucket: &str| Check { name: name.into(), bucket: bucket.into(), link: String::new() };
        let list = json!([{"context": "test"}, {"context": "late"}]);
        let rules = json!([{"type": "deletion"}, {"type": "required_status_checks", "parameters": {"required_status_checks": list}}]);
        let older = json!({"protection": {"required_status_checks": {"contexts": ["test", "late"]}}});
        let names = required(&rules, &json!({}));
        assert_eq!(names, ["test", "late"]);
        assert_eq!(required(&json!([]), &older), names, "the older protection");
        assert_eq!(required(&rules, &older).len(), 4, "both");
        let all = vec![check("test", "pass"), check("optional", "pending")];
        assert_eq!(only(all, &names), [check("test", "pass"), check("late", "pending")]);
        assert_eq!(only(vec![], &names), [check("test", "pending"), check("late", "pending")]);
    }
}
