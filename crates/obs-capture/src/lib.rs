//! `obs-capture` — Layer-1 packet capture for the `obs` library family.
//!
//! Provides a [`Capturer`] trait and pluggable backends:
//! - [`libpcap_backend`] — cross-platform default (Linux/macOS/Windows-Npcap).
//! - [`af_packet_backend`] — Linux only; `TPACKET_v3` mmap ring for line-rate capture.
//! - eBPF backend — see the `obs-capture-ebpf` crate (5.8+ Linux, no_std).
//!
//! Call [`auto`] to get the best backend for the current host.
//!
//! See `DESIGN.md` for the rationale.

#![deny(rust_2018_idioms)]
#![warn(missing_docs)]

use async_trait::async_trait;
use bytes::Bytes;
use std::time::SystemTime;

pub mod libpcap_backend;

#[cfg(target_os = "linux")]
pub mod af_packet_backend;

/// A single captured frame (starting at L2 / Ethernet).
#[derive(Debug, Clone)]
pub struct RawPacket {
    /// Wall-clock time when the kernel timestamped this packet.
    pub ts: SystemTime,
    /// Interface index where the packet was captured (libpcap's `pkthdr.if_index`).
    pub iface_id: u32,
    /// Frame bytes. Zero-copy when possible; truncated to `captured_len`.
    pub data: Bytes,
    /// How many bytes are actually present in `data`.
    pub captured_len: usize,
    /// The full original on-wire length (may exceed `captured_len` if snap-len truncated).
    pub original_len: usize,
}

/// Statistics from a [`Capturer`].
#[derive(Debug, Clone, Copy, Default)]
pub struct CaptureStats {
    /// Packets the capturer has produced to the application.
    pub received: u64,
    /// Packets the kernel dropped before they reached us (insufficient buffer / filter overhead).
    pub dropped_by_kernel: u64,
    /// Packets we received but the application's consumer couldn't keep up with.
    pub dropped_by_app: u64,
}

/// Errors specific to the capture layer.
#[derive(thiserror::Error, Debug)]
pub enum Error {
    /// Failed to open the requested interface.
    #[error("failed to open interface {iface:?}: {source}")]
    Open {
        /// Interface name.
        iface: String,
        /// Underlying error chain.
        #[source]
        source: anyhow::Error,
    },
    /// BPF expression failed to compile.
    #[error("invalid BPF filter {expr:?}: {source}")]
    InvalidFilter {
        /// The original filter expression.
        expr: String,
        /// Underlying error chain.
        #[source]
        source: anyhow::Error,
    },
    /// Generic IO failure.
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    /// Wrapped pcap error.
    #[error("pcap: {0}")]
    Pcap(#[from] pcap::Error),
}

/// Result alias.
pub type Result<T> = std::result::Result<T, Error>;

/// A capturer is an async source of [`RawPacket`]s.
#[async_trait]
pub trait Capturer: Send {
    /// Apply a libpcap-style BPF filter expression (`"tcp port 80"` etc.).
    ///
    /// The expression is the same syntax tcpdump accepts. Implementations compile it
    /// via libpcap_compile() under the hood, even if the data path is AF_PACKET / eBPF.
    fn set_filter(&mut self, expr: &str) -> Result<()>;

    /// Block until the next packet is available, or until the capturer is closed.
    ///
    /// Returns `None` when the source is permanently exhausted (e.g. EOF on a pcap file).
    async fn next_packet(&mut self) -> Result<Option<RawPacket>>;

    /// Snapshot current counters.
    fn stats(&self) -> CaptureStats;
}

/// Open the best available backend for `iface` on the current host.
///
/// Selection logic:
/// 1. On Linux 5.8+ with `CAP_BPF`: prefer eBPF skb capture (see `obs-capture-ebpf`).
/// 2. On Linux with `CAP_NET_RAW`: prefer `AF_PACKET` `TPACKET_v3`.
/// 3. Fallback: libpcap (works on macOS / Windows-Npcap as well).
///
/// `iface = "any"` captures from all interfaces (Linux only; libpcap will reject elsewhere).
pub fn auto(_iface: &str) -> Result<Box<dyn Capturer>> {
    // TODO Phase 2: detect kernel + capabilities, prefer ebpf / af_packet
    // Phase 1: always libpcap
    Ok(Box::new(libpcap_backend::PcapCapturer::open(_iface)?))
}
