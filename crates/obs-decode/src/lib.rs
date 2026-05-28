//! `obs-decode` — Layer-2 decoding for the `obs` library family.
//!
//! Takes [`RawPacket`](obs_capture::RawPacket)s in, emits [`NetEvent`](obs_core::NetEvent)s out.
//!
//! The top-level entrypoint is [`Layer234`], a facade that wires up L2-L4 parsing,
//! TCP reassembly, and an L7 dispatcher.
//!
//! See `DESIGN.md` for the data flow and state machine details.

#![deny(rust_2018_idioms)]
#![warn(missing_docs)]

pub mod l234;
pub mod l7;
pub mod tcp_reassembler;

pub use l234::Layer234;
pub use tcp_reassembler::TcpReassembler;

/// Configuration for the decode pipeline.
#[derive(Debug, Clone)]
pub struct DecodeConfig {
    /// Per-direction byte cap for TCP reassembly. Beyond this, `FlowDropped` is emitted.
    pub max_reasm_buf_bytes: usize,
    /// How many bytes of HTTP body to keep as `body_preview`.
    pub body_preview_bytes: usize,
    /// Whether to attempt L7 detection on each reassembled segment.
    pub l7_detect: bool,
}

impl Default for DecodeConfig {
    fn default() -> Self {
        Self {
            max_reasm_buf_bytes: 4 * 1024 * 1024, // 4 MiB per direction per flow
            body_preview_bytes: 1024,
            l7_detect: true,
        }
    }
}
