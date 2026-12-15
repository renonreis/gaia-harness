//! The way out of the sandbox: a proxy on this machine that opens HTTPS
//! connections to the hosts of a list and refuses everything else.
//!
//! It sees the host a program asks for and not what it then says, so a listed
//! host is trusted with whatever the checks can read.

use std::io::{BufRead, BufReader, Write};
use std::net::{Ipv4Addr, Shutdown, TcpListener, TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use anyhow::Result;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
const REQUEST_CAP_BYTES: u64 = 16 * 1024;

pub struct Proxy {
    port: u16,
    stop: Arc<AtomicBool>,
}

impl Proxy {
    pub fn start(hosts: Vec<String>) -> Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let port = listener.local_addr()?.port();
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let hosts = Arc::new(hosts);
        thread::spawn(move || {
            for client in listener.incoming().map_while(Result::ok) {
                if stopped.load(Ordering::Relaxed) {
                    break;
                }
                let hosts = hosts.clone();
                // A client that goes away mid-request is its own problem.
                thread::spawn(move || serve(client, &hosts).ok());
            }
        });
        Ok(Self { port, stop })
    }

    pub fn port(&self) -> u16 {
        self.port
    }
}

impl Drop for Proxy {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // Wakes the listener so it sees the flag.
        let _ = TcpStream::connect((Ipv4Addr::LOCALHOST, self.port));
    }
}

/// Whether `host` is on the list. `*.name` covers the subdomains of `name`,
/// not `name` itself.
pub fn allowed(hosts: &[String], host: &str) -> bool {
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    hosts.iter().any(|listed| {
        let listed = listed.to_ascii_lowercase();
        match listed.strip_prefix('*') {
            Some(suffix) => host.len() > suffix.len() && host.ends_with(suffix),
            None => host == listed,
        }
    })
}

fn serve(mut client: TcpStream, hosts: &[String]) -> std::io::Result<()> {
    client.set_read_timeout(Some(REQUEST_TIMEOUT))?;
    let mut reader = BufReader::new(std::io::Read::take(client.try_clone()?, REQUEST_CAP_BYTES));
    let mut request = String::new();
    reader.read_line(&mut request)?;
    loop {
        let mut header = String::new();
        if reader.read_line(&mut header)? == 0 || header.trim().is_empty() {
            break;
        }
    }
    // A client waits for the answer before it speaks, so nothing meant for
    // the other side is left in the reader.
    drop(reader);

    let mut words = request.split_whitespace();
    let target = match (words.next(), words.next()) {
        (Some("CONNECT"), Some(target)) => target,
        _ => return refuse(&mut client, "405 Method Not Allowed", "only HTTPS goes out"),
    };
    let host = match target.rsplit_once(':') {
        Some((host, "443")) if allowed(hosts, host) => host,
        _ => {
            let why = format!("{target} is not in `sandbox.allow_hosts`");
            return refuse(&mut client, "403 Forbidden", &why);
        }
    };
    let Some(server) = connect(host) else {
        return refuse(&mut client, "502 Bad Gateway", "could not reach the host");
    };
    client.write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")?;
    client.set_read_timeout(None)?;

    let (mut from, mut to) = (client.try_clone()?, server.try_clone()?);
    let upload = thread::spawn(move || {
        let _ = std::io::copy(&mut from, &mut to);
        let _ = to.shutdown(Shutdown::Write);
    });
    let mut server = server;
    let _ = std::io::copy(&mut server, &mut client);
    let _ = client.shutdown(Shutdown::Both);
    let _ = upload.join();
    Ok(())
}

fn connect(host: &str) -> Option<TcpStream> {
    (host, 443)
        .to_socket_addrs()
        .ok()?
        .find_map(|address| TcpStream::connect_timeout(&address, CONNECT_TIMEOUT).ok())
}

fn refuse(client: &mut TcpStream, status: &str, why: &str) -> std::io::Result<()> {
    write!(
        client,
        "HTTP/1.1 {status}\r\nX-Gaia-Reason: {why}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    fn ask(proxy: &Proxy, request: &str) -> String {
        let mut client = TcpStream::connect((Ipv4Addr::LOCALHOST, proxy.port())).unwrap();
        write!(client, "{request}\r\n\r\n").unwrap();
        let mut answer = String::new();
        client.read_to_string(&mut answer).unwrap();
        answer
    }

    #[test]
    fn a_wildcard_covers_subdomains_and_nothing_that_only_looks_alike() {
        let hosts = ["index.crates.io".to_string(), "*.npmjs.org".to_string()];
        assert!(allowed(&hosts, "index.crates.io"));
        assert!(allowed(&hosts, "INDEX.crates.io."));
        assert!(allowed(&hosts, "registry.npmjs.org"));
        assert!(!allowed(&hosts, "npmjs.org"));
        assert!(!allowed(&hosts, "evilnpmjs.org"));
        assert!(!allowed(&hosts, "index.crates.io.evil.com"));
        assert!(!allowed(&[], "index.crates.io"));
    }

    #[test]
    fn what_is_not_https_to_a_listed_host_is_refused() {
        let proxy = Proxy::start(vec!["allowed.invalid".to_string()]).unwrap();
        for target in [
            "example.com:443",
            "allowed.invalid:22",
            "169.254.169.254:80",
        ] {
            let answer = ask(&proxy, &format!("CONNECT {target} HTTP/1.1"));
            assert!(answer.starts_with("HTTP/1.1 403"), "{answer}");
            assert!(answer.contains("sandbox.allow_hosts"), "{answer}");
        }
        let plain = ask(&proxy, "GET http://allowed.invalid/ HTTP/1.1");
        assert!(plain.starts_with("HTTP/1.1 405"), "{plain}");
        let listed = ask(&proxy, "CONNECT allowed.invalid:443 HTTP/1.1");
        assert!(listed.starts_with("HTTP/1.1 502"), "{listed}");
    }
}
