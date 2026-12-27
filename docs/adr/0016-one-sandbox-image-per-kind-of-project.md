# 16. One sandbox image per kind of project

**Status:** accepted, 2026-12-26

## Context
The first image only had Rust. A web project needs Node, pnpm and a browser, and packages from npm.

## Decision
There are two images, Rust and web, with every tool pinned and already inside, including the browser. The files of the
project at the base commit choose one: `Cargo.toml` means Rust; without it, `package.json` means web. The choice also
decides the package gateway, so each sandbox reaches crates.io or npm, never both.

## Alternatives
| Alternative | Why not |
|---|---|
| One image with everything | Every task would carry the tools of the others and reach both registries |
| An image from the project | Building it would run the project's commands with an open network, before any protection |
| Download the browser during the task | It would need one more domain, on a shared CDN |

## Consequences
- The browser in the image is the one of a single Playwright version. A project with another version fails and says
  which one is missing, until the image is updated.
- A project with both files gets the Rust image, without Node.
- Each new kind of project needs an image, a gateway and its own escape test.
