//! Lattice's workspace tools and the local MCP host a native CLI in the
//! terminal reaches them through (lattice#1454), as the native app has them.
//!
//! Everything that needs no window lives in the shared `lattice-mcp` crate
//! (`src-tauri/lattice-mcp`, Apache-2.0), which the classic app serves too:
//! the server and its transports, the session file, the protocol, the world
//! a call reads, the 19 tools that read and write a project and its
//! annotation list, the agent table and the stdio bridge. What stays here is
//! what only this app's windows can do: the interface and panel tools
//! ([`tools::interface`], [`tools::panel`]), which the Agent's panel runs
//! through the same registry (`agent/surface/interface.rs`), so the registry
//! builds on every system and the host runs on all of them.

pub use lattice_mcp::{
    agents, annotations, discussion, protocol, resource_wire, resources, server, session, sheet,
    world,
};

pub mod tools;
