//! Lattice's MCP host, shared by the native and the classic app: the workspace
//! tools declared once, and the local server a coding agent in the terminal
//! reaches them through (lattice#1454).
//!
//! The Agent's own path to these tools is Synara's: the panel's page asks the
//! app's commands and Synara declares what the model sees. A native CLI
//! (`claude`, `codex`, `agy`) runs its own agent loop and its own TUI, so it
//! cannot be handed Synara's tool catalog; it speaks MCP instead. [`tools`] is
//! where a tool is described — its name, description, input schema and what it
//! does — and [`protocol`] serves a [`tools::Catalog`] of them as an MCP
//! server over the local socket [`server`] binds (a Unix socket, or a named
//! pipe on Windows), for several clients at once. The stdio bridge a CLI
//! launches (`src/bin/lattice-mcp-bridge.rs`) only carries bytes between its
//! stdin/stdout and that socket, and finds the socket through the session file
//! [`session`] writes, so one registration outlives a restart.
//!
//! Nothing here touches a window. A host adds what only its windows can do
//! (the native app's interface and panel tools) by extending the catalog it
//! serves, and answers the [`tools::Answer::Host`] those tools return.
//!
//! What a call can see is a [`world::World`]: every window, the projects in
//! each, and for the one on screen its document, caret and selections
//! ([`sheet`] reads a sheet's). Every tool takes an optional `project`;
//! [`annotations`] answers `list_annotations` from the project's file, which
//! a background tab has as much as the one on screen.
//!
//! What is *not* shared yet: Synara's tool declarations live in the fork's
//! TypeScript (`scripts/synara-runtime.json`). The three bibliography tools
//! reuse lattice-core's implementation (`agent_literature::LiteratureRequest`)
//! rather than a second copy of it, but their declarations are still written
//! twice — once in Synara's catalog and once here. `docs/guide/agent-cli.md`
//! says so.

pub mod agents;
pub mod annotations;
pub mod discussion;
// The bridge includes this file by path as well; only the classic app reads it.
#[allow(dead_code)]
pub mod hostfile;
pub mod notes;
pub mod protocol;
// The bridge includes this file by path as well, to answer for the resource
// while Lattice is not running.
#[allow(dead_code)]
pub mod resource_wire;
pub mod resources;
pub mod server;
// The bridge binary includes this file as well and is the one that reads it:
// the half it uses is dead code in the app, and the app's half in the bridge.
#[allow(dead_code)]
pub mod session;
pub mod sheet;
pub mod tools;
pub mod world;

/// The name a client registers Lattice under.
pub const SERVER_NAME: &str = "lattice";
