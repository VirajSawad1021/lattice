//! A generic language-server client over Zed's `lsp` crate, and the editor
//! features built on it. Python (`ty`) is its first server.
//!
//! The pure parts, each with its tests, are what a server's numbers and
//! edits mean in a buffer: [`position`], [`completion`], [`diagnostics`],
//! [`sync`] and [`watch`]. [`host`] runs the process.

pub mod completion;
pub mod diagnostics;
pub mod document;
pub mod format;
pub mod host;
pub mod hover;
pub mod position;
pub mod signature;
pub mod sync;
pub mod watch;
