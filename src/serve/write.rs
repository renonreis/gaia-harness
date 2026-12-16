//! What the panel may change: add a card, release it, answer it, try it
//! again, remove it. Only what the command line can do, through the same store, so the
//! worker keeps the only hand on a card that is running.
//!
//! The server has no login. Any page open in the browser can send a request
//! to 127.0.0.1, so a write must prove it comes from the panel's own page:
//! it carries the token that page was served with, which another site
//! cannot read, and a browser that names another origin is refused.

use std::io::Read;

use serde::Deserialize;
use serde_json::json;
use tiny_http::Request;

use crate::config::Depth;
use crate::intake::{self, Refusal};
use crate::routing;
use crate::store::{self, State};

use super::{Answer, Panel, json_answer};

/// Far above any card a person writes; the guard refuses long ones anyway.
const MAX_BODY: u64 = 256 * 1024;

/// The header that carries the token.
pub const TOKEN_HEADER: &str = "X-Gaia-Token";

/// A token no other page can guess: 32 bytes from the system's generator.
pub fn fresh_token() -> anyhow::Result<String> {
    let mut bytes = [0u8; 32];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Puts the token in the page, where only a script of the same origin can
/// read it.
pub fn with_token(html: &[u8], token: &str) -> Vec<u8> {
    let html = String::from_utf8_lossy(html);
    let meta = format!("<meta name=\"gaia-token\" content=\"{token}\">");
    match html.find("</head>") {
        Some(at) => format!("{}{meta}{}", &html[..at], &html[at..]).into_bytes(),
        None => format!("{meta}{html}").into_bytes(),
    }
}

/// Why a write is refused before it is read, or `None` when it may go on.
pub fn refusal(request: &Request, port: u16, token: &str) -> Option<Answer> {
    let header = |name: &'static str| {
        request
            .headers()
            .iter()
            .find(|header| header.field.equiv(name))
            .map(|header| header.value.as_str().to_string())
    };
    // A browser says where a request comes from. A page from elsewhere is
    // refused even before its token is looked at.
    if let Some(origin) = header("Origin")
        && origin != format!("http://127.0.0.1:{port}")
        && origin != format!("http://localhost:{port}")
    {
        return Some(error(403, "Only the panel's own page may change cards."));
    }
    if let Some(site) = header("Sec-Fetch-Site")
        && site != "same-origin"
    {
        return Some(error(403, "Only the panel's own page may change cards."));
    }
    let sent = header(TOKEN_HEADER).unwrap_or_default();
    if !same(sent.as_bytes(), token.as_bytes()) {
        return Some(error(
            403,
            "The panel's token is missing or old. Reload the page.",
        ));
    }
    None
}

/// Compares in a time that does not depend on where they differ.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct NewCard {
    #[serde(default)]
    title: Option<String>,
    /// The whole card, or only its description when there is a `title`.
    #[serde(default)]
    text: String,
    #[serde(default)]
    labels: Vec<String>,
    #[serde(default)]
    depth: Option<Depth>,
    #[serde(default)]
    release: bool,
    #[serde(default)]
    accept_flagged: bool,
}

/// `POST /api/cards`
pub fn add(panel: &Panel, request: &mut Request) -> Answer {
    let new: NewCard = match read_json(request) {
        Ok(new) => new,
        Err(answer) => return answer,
    };
    let card = intake::Card {
        title: new.title.as_deref(),
        text: &new.text,
        labels: &new.labels,
        depth: new.depth,
        accept_flagged: new.accept_flagged,
        release: new.release,
    };
    match intake::add(&panel.store, &panel.config, &panel.root, &card) {
        Ok(Ok((task, routed_by))) => json_answer(
            201,
            &json!({
                "id": task.id,
                "state": task.state.name(),
                "depth": task.depth.name(),
                "routed_by": routed_by,
            }),
        ),
        Ok(Err(refusal)) => {
            let kind = match refusal {
                Refusal::Empty => "empty",
                Refusal::Untitled(_) => "untitled",
                Refusal::Refused(_) => "refused",
                Refusal::Flagged(_) => "flagged",
            };
            json_answer(
                422,
                &json!({ "error": refusal.to_string(), "refusal": kind }),
            )
        }
        Err(why) => error(500, &format!("{why:#}")),
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Draft {
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    text: String,
    #[serde(default)]
    labels: Vec<String>,
}

/// `POST /api/route`: what depth the rules would choose for a card being
/// written, and why. It changes nothing, but it carries the card's text,
/// so it goes behind the same token as a write.
pub fn preview(panel: &Panel, request: &mut Request) -> Answer {
    let draft: Draft = match read_json(request) {
        Ok(draft) => draft,
        Err(answer) => return answer,
    };
    // A preview stores nothing, so a title that would be refused is still
    // routed with the rest.
    let text = match &draft.title {
        Some(title) => intake::compose(title, &draft.text)
            .unwrap_or_else(|_| format!("{title}\n\n{}", draft.text)),
        None => draft.text,
    };
    let (depth, why) = routing::route(&panel.config.routing, &panel.root, &text, &draft.labels);
    json_answer(200, &json!({ "depth": depth.name(), "routed_by": why }))
}

/// What can be done to a card that is already there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    Release,
    Retry,
    Remove,
}

/// `POST /api/cards/<id>/release`, `POST /api/cards/<id>/retry` and
/// `DELETE /api/cards/<id>`. The store refuses what the state of the card
/// does not allow, as it does for the command line.
pub fn act(panel: &mut Panel, id: i64, act: Act) -> Answer {
    if panel.store.get(id).is_err() {
        return error(404, &format!("There is no card #{id}."));
    }
    let done = match act {
        Act::Release => panel.store.release(id).map(|task| task.state),
        Act::Retry => intake::retry(&mut panel.store, &panel.root, id).map(|task| task.state),
        Act::Remove => panel.store.remove(id).map(|()| State::Backlog),
    };
    match (done, act) {
        (Ok(_), Act::Remove) => json_answer(200, &json!({ "id": id, "removed": true })),
        (Ok(state), _) => json_answer(200, &json!({ "id": id, "state": state.name() })),
        (Err(why), _) => error(409, &format!("{why:#}")),
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Reply {
    text: String,
    #[serde(default)]
    accept_flagged: bool,
}

/// `POST /api/cards/<id>/approve`, and `POST /api/cards/<id>/reply` with
/// the words of the reply, judged as a card's are.
pub fn answer(panel: &mut Panel, request: &mut Request, id: i64, approves: bool) -> Answer {
    if panel.store.get(id).is_err() {
        return error(404, &format!("There is no card #{id}."));
    }
    let (answer, accept_flagged) = match approves {
        true => (store::Answer::Approve, false),
        false => match read_json::<Reply>(request) {
            Ok(reply) => (store::Answer::Reply(reply.text), reply.accept_flagged),
            Err(answer) => return answer,
        },
    };
    match intake::answer(&mut panel.store, id, &answer, accept_flagged) {
        Ok(Ok(task)) => json_answer(200, &json!({ "id": id, "state": task.state.name() })),
        Ok(Err(refusal)) => {
            let (kind, message) = match &refusal {
                Refusal::Empty => ("empty", "The reply is empty.".to_string()),
                Refusal::Untitled(why) => ("untitled", why.to_string()),
                Refusal::Refused(detail) => {
                    ("refused", format!("The reply was refused: {detail}."))
                }
                Refusal::Flagged(detail) => {
                    ("flagged", format!("The reply was refused: {detail}."))
                }
            };
            json_answer(422, &json!({ "error": message, "refusal": kind }))
        }
        Err(why) => error(409, &format!("{why:#}")),
    }
}

/// The JSON body of a request, or the answer that refuses it.
fn read_json<T: serde::de::DeserializeOwned>(request: &mut Request) -> Result<T, Answer> {
    let is_json = request.headers().iter().any(|header| {
        header.field.equiv("Content-Type") && header.value.as_str().starts_with("application/json")
    });
    if !is_json {
        return Err(error(415, "A card comes as JSON."));
    }
    let mut body = Vec::new();
    let read = request
        .as_reader()
        .take(MAX_BODY + 1)
        .read_to_end(&mut body);
    if read.is_err() {
        return Err(error(400, "The card could not be read."));
    }
    if body.len() as u64 > MAX_BODY {
        return Err(error(413, "The card is too long."));
    }
    serde_json::from_slice(&body)
        .map_err(|why| error(400, &format!("The card is not well formed: {why}.")))
}

fn error(status: u16, message: &str) -> Answer {
    json_answer(status, &json!({ "error": message }))
}

/// The route of a write, from its method and path.
pub fn route(method: &str, path: &str) -> Option<Route> {
    if path == "/api/route" {
        return (method == "POST").then_some(Route::Preview);
    }
    let rest = path.strip_prefix("/api/cards")?;
    if rest.is_empty() {
        return (method == "POST").then_some(Route::Add);
    }
    let rest = rest.strip_prefix('/')?;
    let (id, verb) = match rest.split_once('/') {
        Some((id, verb)) => (id, Some(verb)),
        None => (rest, None),
    };
    let id: i64 = id.parse().ok()?;
    match (method, verb) {
        ("POST", Some("release")) => Some(Route::Act(id, Act::Release)),
        ("POST", Some("retry")) => Some(Route::Act(id, Act::Retry)),
        ("POST", Some("approve")) => Some(Route::Answer(id, true)),
        ("POST", Some("reply")) => Some(Route::Answer(id, false)),
        ("DELETE", None) => Some(Route::Act(id, Act::Remove)),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    Add,
    Preview,
    Act(i64, Act),
    /// An approval when `true`, else a reply.
    Answer(i64, bool),
}
