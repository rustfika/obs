//! `obs-render` — Layer-3 output rendering.
//!
//! Takes [`NetEvent`](obs_core::NetEvent) in, writes formatted output to a writer.
//!
//! Renderers:
//! - [`HumanRenderer`] — ANSI-colored, column-aligned, human-readable.
//! - [`JsonRenderer`] — single-line JSON per event (NDJSON) or pretty-printed.
//! - `PcapngRenderer` (Phase 2) — writes a .pcapng file with optional TLS keylog block.

#![deny(rust_2018_idioms)]
#![warn(missing_docs)]

use obs_core::NetEvent;
use std::io::Write;

mod human;
mod json;

pub use human::HumanRenderer;
pub use json::JsonRenderer;

/// Output target abstraction. Implementors emit one event at a time.
pub trait Renderer: Send {
    /// Render a single event.
    fn emit(&mut self, ev: &NetEvent) -> anyhow::Result<()>;
    /// Flush any buffered output.
    fn flush(&mut self) -> anyhow::Result<()>;
}

/// Convenience: detect whether stdout supports color.
pub fn detect_color() -> bool {
    supports_color::on(supports_color::Stream::Stdout).is_some()
}
