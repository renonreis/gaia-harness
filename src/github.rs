//! GitHub, through the `gh` command, with a restricted token or the person's login. The agent has no access to it.
use crate::git::Repo;
use crate::{Result, Stop, cmd, fail, login};
use serde_json::Value;
use std::process::Command;

pub struct Issue {
    pub title: String,
    pub body: String,
}

#[derive(Debug, PartialEq)]
pub struct Check {
    pub name: String,
    /// `pass`, `fail`, `pending`, `skipping` or `cancel`.
    pub bucket: String,
    pub link: String,
}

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
    Ok(serde_json::from_slice(&cmd::ok(command, b"")?)?)
}

/// `owner/name` and the default branch.
pub fn repository(repo: &Repo) -> Result<(String, String)> {
    let v = json(&mut gh(repo, &["repo", "view", "--json", "nameWithOwner,defaultBranchRef"])).map_err(|e| {
        let hint = "The GitHub token may have expired, or may not reach this repository. See the runbook";
        Stop::Failed(if login::token().is_some() { format!("{e}\n{hint}") } else { e.to_string() })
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
    let answer = cmd::text(&mut gh(repo, &["api", "--include", &format!("repos/{name}")]))?;
    Ok(login::warning(&answer, login::today()?))
}

/// The issue, only if the person marked it as ready and nothing changed after that.
pub fn ready_issue(repo: &Repo, name: &str, number: u64, label: &str) -> Result<Issue> {
    let (owner, name) = name.split_once('/').unwrap_or_default();
    let v = json(&mut gh(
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
    approved(&v["data"], label).map_err(|why| Stop::Waiting(format!("issue #{number} {why}")))
}

fn approved(data: &Value, label: &str) -> std::result::Result<Issue, String> {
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
    let text = |k: &str| issue[k].as_str().unwrap_or_default().replace('\r', "");
    Ok(Issue { title: text("title"), body: text("body") })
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

pub fn open_pull_request(repo: &Repo, base: &str, branch: &str, title: &str, body: &str) -> Result<String> {
    let args = ["pr", "create", "--base", base, "--head", branch, "--title", title, "--body-file", "-"];
    let output = cmd::ok(&mut gh(repo, &args), body.as_bytes())?;
    let text = String::from_utf8_lossy(&output).into_owned();
    match text.lines().rev().find(|l| l.starts_with("https://")) {
        Some(url) => Ok(url.trim().to_string()),
        None => fail("GitHub did not return the address of the pull request"),
    }
}

pub fn edit_pull_request(repo: &Repo, url: &str, title: &str, body: &str) -> Result<()> {
    cmd::ok(&mut gh(repo, &["pr", "edit", url, "--title", title, "--body-file", "-"]), body.as_bytes()).map(|_| ())
}

/// The checks that count: the ones the base branch requires. If it requires none, as when it is another pull request,
/// the ones the default branch requires. If nothing is required anywhere, all of them. The ones in `also` always count.
pub fn checks(repo: &Repo, url: &str, name: &str, branches: [&str; 2], also: &[String]) -> Result<Vec<Check>> {
    // The exit code also says that something failed or is pending; what matters is the list.
    let output = cmd::run(&mut gh(repo, &["pr", "checks", url, "--json", "name,bucket,link"]), b"")?;
    let list = serde_json::from_slice::<Value>(&output.stdout).unwrap_or_default();
    let text = |c: &Value, k: &str| c[k].as_str().unwrap_or_default().to_string();
    let all = list.as_array().into_iter().flatten();
    let all: Vec<_> =
        all.map(|c| Check { name: text(c, "name"), bucket: text(c, "bucket"), link: text(c, "link") }).collect();

    let mut names = vec![];
    for branch in branches {
        if names.is_empty() {
            let rules = json(&mut gh(repo, &["api", &format!("repos/{name}/rules/branches/{branch}")]))?;
            let older = json(&mut gh(repo, &["api", &format!("repos/{name}/branches/{branch}")]))?;
            names = required(&rules, &older);
        }
    }
    if names.is_empty() {
        names = all.iter().map(|c| c.name.clone()).collect();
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
pub fn failed_log(repo: &Repo, check: &Check) -> String {
    let job = check.link.rsplit("/job/").next().unwrap_or_default();
    let output = cmd::run(&mut gh(repo, &["run", "view", "--job", job, "--log-failed"]), b"");
    output.map(|o| cmd::tail(&o.stdout, 60)).unwrap_or_default()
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
