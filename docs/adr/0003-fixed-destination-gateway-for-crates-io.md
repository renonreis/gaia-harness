# 3. Gateway with a fixed destination for crates.io

**Status:** accepted, 2026-12-26

## Context
The agent needs Rust packages. The proxy only sees the name of the requested site, not what goes inside the
encrypted connection, and crates.io is on a CDN shared with other sites. In the escape tests, allowing crates.io in
the proxy also made an unrelated site reachable.

## Decision
crates.io is not on the proxy list. An nginx gateway accepts only reads and always forwards to crates.io, passing on
nothing from the request except the path. **Any domain on a shared CDN follows the same rule.**

## Alternatives
| Alternative | Why not |
|---|---|
| Allow the domain in the proxy | It allowed other sites on the same CDN |
| Inspect the encrypted traffic in Squid | Tried and dropped: a blocked site answered 200 with the proxy's own certificate, instead of an explicit refusal |

## Consequences
- Each new package registry needs its own gateway and its own escape test.
- The model's domain is also on shared servers and remains in the proxy, as an accepted risk.
