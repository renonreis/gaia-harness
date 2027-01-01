//! What paid for each step: a charge is never shown as an estimate, and what is not known is said.
mod common;
mod world;

use world::{CONTRACT, REPORT, World, answer, review};

const CHARGED: &str = "Charged to an API key, about: US$ 0.50.";
const ESTIMATE: &str = "Estimate at API prices, with a subscription: US$ 0.50.";
const UNKNOWN: &str = "Unknown if charged or an estimate, at API prices: US$ 0.50.";

/// From now on, each of these pays for its stage. The reviewer goes with the one that writes, and costs nothing.
fn pays(w: &World, plan: &str, execute: &str) {
    let write = format!("{}echo hello > hello.txt\n{}", World::paid_by(execute), answer(REPORT));
    w.agent(&format!("{}{}", World::paid_by(plan), answer(CONTRACT)), &write);
    w.reviewer(&format!("{}{}", World::paid_by(execute), review("[]")));
}

/// Step of the status whose title starts like this.
fn step(status: &str, title: &str) -> String {
    let all = status.split_once(&format!("\n{title}")).unwrap_or_else(|| panic!("{title}: {status}")).1;
    all.split("\n\n").next().unwrap().to_string()
}

#[test]
fn the_amount_is_a_charge_or_an_estimate_in_the_terminal_and_not_in_the_pull_request() {
    for (kind, expected, other) in
        [("api_key", "Charged to an API key, about:", "stimate"), ("subscription", "Estimate at API prices", "harged")]
    {
        let w = World::new(&format!("paid-{kind}"));
        pays(&w, kind, kind);
        let (code, text) = w.gaia(&["run", "7"]);
        assert_eq!(code, Some(0), "{text}");
        let (_, status) = w.gaia(&["status", "7"]);
        for text in [&text, &status] {
            assert!(text.contains(expected) && text.contains("US$ 1.00.") && !text.contains(other), "{kind}: {text}");
        }
        assert_eq!(status.matches(expected).count(), 4, "three steps and the total: {status}");
        let body = w.read("gh/body");
        assert!(!body.contains("US$") && !body.contains("harged") && !body.contains("stimate"), "{body}");
    }
}

#[test]
fn a_task_with_both_shows_the_two_amounts_apart() {
    let w = World::new("paid-both");
    pays(&w, "subscription", "api_key");
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!(code, Some(0), "{text}");
    let (_, status) = w.gaia(&["status", "7"]);
    for text in [&text, &status] {
        assert!(text.contains(&format!("of agent and checks. {CHARGED} {ESTIMATE} Tokens:")), "{text}");
        assert!(!text.contains("US$ 1.00"), "never as one: {text}");
    }
    assert!(step(&status, "plan 1").contains(ESTIMATE) && step(&status, "execute 1").contains(CHARGED), "{status}");
}

#[test]
fn a_review_paid_in_two_ways_has_an_unknown_cost_and_never_a_sum() {
    for (name, first, second, cost) in [
        ("both", "api_key", "subscription", "Unknown if charged or an estimate, at API prices: unknown."),
        ("half", "api_key", "", "Unknown if charged or an estimate, at API prices: unknown."),
        ("same", "api_key", "api_key", "Charged to an API key, about: US$ 0.75."),
    ] {
        let w = World::new(&format!("paid-review-{name}"));
        pays(&w, "subscription", "subscription");
        // The second cost is of the whole session.
        let says = |kind: &str, usd: &str| {
            let paid = if kind.is_empty() { String::new() } else { World::paid_by(kind) };
            paid + &review("[]").replace("usd\":0", &format!("usd\":{usd}"))
        };
        let (one, two) = (says(first, "0.5"), says(second, "0.75"));
        w.reviewer(&format!("if [ -z \"$GAIA_RESUME\" ]; then\n{one}else\n{two}fi"));
        let (code, text) = w.gaia(&["run", "7"]);
        assert_eq!(code, Some(0), "{name}: {text}");
        let (_, status) = w.gaia(&["status", "7"]);
        assert!(step(&status, "review 1").contains(cost), "{name}: {status}");
        let same = name == "same";
        for text in [&text, &status] {
            assert!(text.contains("with a subscription: US$ 1.00."), "the other steps: {name}: {text}");
            assert_eq!(
                (text.contains("0.75"), text.contains("Not included: 1 use(s)")),
                (same, !same),
                "{name}: {text}"
            );
        }
    }
}

#[test]
fn a_killed_step_still_says_what_paid_for_it() {
    let w = World::new("paid-killed");
    let slow = format!("{}touch \"$W/writing\"; sleep 60", World::paid_by("api_key"));
    w.agent(&format!("{}{}", World::paid_by("subscription"), answer(CONTRACT)), &slow);
    w.kill_while_writing(&["run", "7"]);
    pays(&w, "subscription", "subscription");
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!(code, Some(0), "{text}");
    let (killed, (_, status)) = ("Charged to an API key, about: unknown.", w.gaia(&["status", "7"]));
    assert!(step(&status, "execute 1: interrupted").contains(killed), "{status}");
    assert!(text.contains(killed) && text.contains("with a subscription: US$ 1.00."), "{text}");
}

#[test]
fn a_record_of_the_previous_version_opens_and_its_steps_are_unknown() {
    let w = World::new("paid-before");
    w.agent(&format!("{}{}", World::paid_by("api_key"), answer(CONTRACT)), "exit 1");
    assert_ne!(w.gaia(&["run", "7"]).0, Some(0));
    // The only difference between the two formats.
    let record = rusqlite::Connection::open(w.path("state/gaia.db")).unwrap();
    record.execute_batch("DELETE FROM steps WHERE stage != 'plan'; ALTER TABLE steps DROP COLUMN paid_by").unwrap();
    drop(record);
    let (code, status) = w.gaia(&["status", "7"]);
    assert_eq!(code, Some(0), "{status}");
    assert_eq!(status.matches(UNKNOWN).count(), 2, "the step and the total: {status}");

    pays(&w, "subscription", "subscription");
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!(code, Some(0), "{text}");
    assert!(text.contains(&format!("{ESTIMATE} {UNKNOWN} Tokens:")), "{text}");
    // A rollback still opens it: the previous version refuses any other number.
    let record = rusqlite::Connection::open(w.path("state/gaia.db")).unwrap();
    assert_eq!(record.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), 2);
}

#[test]
fn a_total_with_tokens_that_are_not_known_says_so_even_with_every_cost() {
    let w = World::new("paid-tokens");
    let usage = r#""usage":{"input_tokens":70,"output_tokens":800,"cache_creation_input_tokens":90,"cache_read_input_tokens":1000}"#;
    let says = |text: String| text.replace("\"total_cost_usd\"", &format!("{usage},\"total_cost_usd\""));
    let execute = |answer: String| format!("echo hello > hello.txt\n{answer}");
    w.reviewer(&says(review("[]")));
    w.agent(&says(answer(CONTRACT)), &execute(says(answer(REPORT))));
    let (code, text) = w.gaia(&["run", "7"]);
    assert_eq!(code, Some(0), "{text}");
    assert!(text.contains("Tokens: 280 in, 3,200 out") && !text.contains("ncluded: "), "{text}");

    w.agent(&says(answer(CONTRACT)), &execute(answer(REPORT)));
    let (code, text) = w.gaia(&["run", "8"]);
    assert_eq!(code, Some(0), "{text}");
    assert!(text.contains("Tokens: 210 in") && text.contains("Not all the tokens are included: 1 step(s)"), "{text}");
    assert!(!text.contains("Not included: "), "{text}");
}
