//! `gaia serve`: the panel of a repository, on this machine only.
//!
//! A local HTTP server over the same store the worker writes, and the page
//! that shows it, built in `web/` and carried inside the binary. It has no
//! login, so it listens on loopback alone, and it answers only requests that
//! name it as loopback: a page elsewhere that points its own hostname at
//! 127.0.0.1 gets nothing from it.

pub mod board;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Result, anyhow};
use rust_embed::RustEmbed;
use tiny_http::{Header, Method, Request, Response, Server};

use crate::config::Config;
use crate::store::Store;

/// What `pnpm build` leaves in `web/`. A build of Gaia without it still
/// works, and its panel says how to get the page.
#[derive(RustEmbed)]
#[folder = "web/dist/"]
#[allow_missing = true]
struct Page;

const NOT_BUILT: &str =
    "The panel is not built. Run `pnpm install && pnpm build` in web/, then build gaia again.\n";

/// The page has no reason to load anything from elsewhere: the fonts come
/// with it, so it works offline.
const POLICY: &str = "default-src 'self'; img-src 'self' data:; frame-ancestors 'none'";

pub struct Panel {
    server: Arc<Server>,
    port: u16,
    root: PathBuf,
    home: PathBuf,
    config: Config,
    store: Store,
}

/// Stops a panel that is serving, from another thread.
pub struct Stop(Arc<Server>);

impl Stop {
    pub fn stop(&self) {
        self.0.unblock();
    }
}

impl Panel {
    /// Listens on 127.0.0.1 at `port`; 0 takes any free one.
    pub fn bind(root: &Path, home: &Path, config: Config, port: u16) -> Result<Self> {
        let store = Store::open(root)?;
        let server = Server::http(("127.0.0.1", port))
            .map_err(|error| anyhow!("could not listen on 127.0.0.1:{port}: {error}"))?;
        let port = server
            .server_addr()
            .to_ip()
            .map(|address| address.port())
            .ok_or_else(|| anyhow!("the panel is not listening on an IP address"))?;
        Ok(Self {
            server: Arc::new(server),
            port,
            root: root.to_path_buf(),
            home: home.to_path_buf(),
            config,
            store,
        })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn stopper(&self) -> Stop {
        Stop(Arc::clone(&self.server))
    }

    /// Answers requests one at a time until it is stopped.
    pub fn serve(&self) -> Result<()> {
        for request in self.server.incoming_requests() {
            let response = self.answer(&request);
            // A browser that left before the answer is no error of the panel.
            let _ = request.respond(response);
        }
        Ok(())
    }

    fn answer(&self, request: &Request) -> Answer {
        if !addressed_to_loopback(request, self.port) {
            return text(403, "The panel answers only on 127.0.0.1 and localhost.\n");
        }
        if !matches!(request.method(), Method::Get | Method::Head) {
            return text(405, "The panel only reads.\n");
        }
        let path = request.url().split(['?', '#']).next().unwrap_or("/");
        if path == "/api/board" {
            return match board::read(&self.root, &self.home, &self.config, &self.store) {
                Ok(board) => match serde_json::to_vec(&board) {
                    Ok(body) => with_type(Response::from_data(body), "application/json"),
                    Err(error) => text(500, &format!("{error}\n")),
                },
                Err(error) => text(500, &format!("{error:#}\n")),
            };
        }
        if path.starts_with("/api/") {
            return text(404, "No such thing in the panel's API.\n");
        }
        page(path)
    }
}

/// A browser always says which host it meant. One that means another name,
/// even one that resolves to this machine, is not talking to the panel.
fn addressed_to_loopback(request: &Request, port: u16) -> bool {
    let host = request
        .headers()
        .iter()
        .find(|header| header.field.equiv("Host"))
        .map(|header| header.value.as_str());
    host.is_some_and(|host| names_loopback(host, port))
}

fn names_loopback(host: &str, port: u16) -> bool {
    host == format!("127.0.0.1:{port}") || host == format!("localhost:{port}")
}

/// A file of the page. A path that is not a file is a view of the page, so
/// it gets the page itself.
fn page(path: &str) -> Answer {
    let name = path.trim_start_matches('/');
    if name.split('/').any(|part| part == "..") {
        return text(404, "Not found.\n");
    }
    if let Some(file) = Page::get(name).filter(|_| !name.is_empty()) {
        let cache = match name.starts_with("assets/") {
            // Vite puts a hash of the content in these names.
            true => "public, max-age=31536000, immutable",
            false => "no-cache",
        };
        let response = set(
            Response::from_data(file.data.into_owned()),
            "Cache-Control",
            cache,
        );
        return with_type(response, content_type(name));
    }
    let looks_like_a_file = name
        .rsplit('/')
        .next()
        .is_some_and(|last| last.contains('.'));
    match Page::get("index.html") {
        Some(index) if !looks_like_a_file => {
            let response = Response::from_data(index.data.into_owned());
            with_type(
                set(response, "Cache-Control", "no-cache"),
                "text/html; charset=utf-8",
            )
        }
        Some(_) => text(404, "Not found.\n"),
        None => text(503, NOT_BUILT),
    }
}

fn content_type(name: &str) -> &'static str {
    match name.rsplit('.').next().unwrap_or_default() {
        "html" => "text/html; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "txt" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

type Answer = Response<std::io::Cursor<Vec<u8>>>;

fn with_type(response: Answer, kind: &str) -> Answer {
    let response = set(response, "Content-Type", kind);
    let response = set(response, "X-Content-Type-Options", "nosniff");
    set(response, "Content-Security-Policy", POLICY)
}

fn text(status: u16, body: &str) -> Answer {
    with_type(
        Response::from_string(body).with_status_code(status),
        "text/plain; charset=utf-8",
    )
}

/// Every header the panel sends is a fixed ASCII string of this module, which
/// `Header` always takes.
fn set(response: Answer, field: &str, value: &str) -> Answer {
    match Header::from_bytes(field.as_bytes(), value.as_bytes()) {
        Ok(header) => response.with_header(header),
        Err(()) => response,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpStream;
    use std::thread;

    /// A panel on a free port, serving in a thread until the guard drops.
    struct Running {
        port: u16,
        stop: Stop,
        thread: Option<thread::JoinHandle<()>>,
        _home: tempfile::TempDir,
        _repo: crate::testing::Repo,
    }

    impl Drop for Running {
        fn drop(&mut self) {
            self.stop.stop();
            if let Some(thread) = self.thread.take() {
                thread.join().unwrap();
            }
        }
    }

    fn running() -> Running {
        let repo = crate::testing::repo_with(&[("AGENTS.md", "rules")]);
        let home = tempfile::tempdir().unwrap();
        let config = Config::parse("checks = [\"true\"]").unwrap();
        let panel = Panel::bind(repo.path(), home.path(), config, 0).unwrap();
        let (port, stop) = (panel.port(), panel.stopper());
        let thread = thread::spawn(move || panel.serve().unwrap());
        Running {
            port,
            stop,
            thread: Some(thread),
            _home: home,
            _repo: repo,
        }
    }

    /// Sends a raw request, so the test chooses every header.
    fn ask(port: u16, method: &str, path: &str, host: &str) -> (u16, String) {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let request =
            format!("{method} {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n");
        stream.write_all(request.as_bytes()).unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        let status = answer[9..12].parse().unwrap();
        let body = answer.split_once("\r\n\r\n").unwrap().1.to_string();
        (status, body)
    }

    #[test]
    fn the_board_is_served_as_json() {
        let panel = running();
        let host = format!("127.0.0.1:{}", panel.port);
        let (status, body) = ask(panel.port, "GET", "/api/board", &host);
        assert_eq!(status, 200);
        let board: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(board["cards"], serde_json::json!([]));
        assert_eq!(board["ceiling_usd"], 20.0);
    }

    #[test]
    fn a_request_for_another_hostname_gets_nothing() {
        let panel = running();
        let host = format!("attacker.example:{}", panel.port);
        let (status, body) = ask(panel.port, "GET", "/api/board", &host);
        assert_eq!(status, 403);
        assert!(!body.contains("cards"));
    }

    #[test]
    fn the_panel_changes_nothing() {
        let panel = running();
        let host = format!("localhost:{}", panel.port);
        let (status, _) = ask(panel.port, "POST", "/api/board", &host);
        assert_eq!(status, 405);
    }

    #[test]
    fn only_loopback_names_with_the_panels_port_are_accepted() {
        assert!(names_loopback("127.0.0.1:7070", 7070));
        assert!(names_loopback("localhost:7070", 7070));
        assert!(!names_loopback("127.0.0.1:7071", 7070));
        assert!(!names_loopback("127.0.0.1", 7070));
        assert!(!names_loopback("gaia.localhost:7070", 7070));
        assert!(!names_loopback("192.168.0.2:7070", 7070));
    }

    #[test]
    fn a_path_out_of_the_page_is_not_found() {
        let response = page("/../Cargo.toml");
        assert_eq!(response.status_code().0, 404);
    }

    #[test]
    fn the_page_files_say_what_they_are() {
        assert_eq!(
            content_type("assets/index-3f2a.js"),
            "text/javascript; charset=utf-8"
        );
        assert_eq!(content_type("assets/geist.woff2"), "font/woff2");
        assert_eq!(content_type("index.html"), "text/html; charset=utf-8");
    }
}
