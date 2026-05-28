//! `obs-core` — shared event types & primitives for the `obs` library family.
//!
//! This crate is intentionally **leaf**: it depends on nothing from the rest of `obs`.
//! Everyone else depends on it.
//!
//! See `DESIGN.md` for the rationale & full enum catalog.

#![deny(rust_2018_idioms)]
#![warn(missing_docs)]

mod error;
mod event;
mod flow;
mod timestamp;

pub use error::{Error, Result};
pub use event::{Direction, FlowStats, H2FrameKind, IoEvent, IoOp, L7Event, NetEvent, TcpFlags};
pub use flow::{FlowKey, L4Proto};
pub use timestamp::Timestamp;
