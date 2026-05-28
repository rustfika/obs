//! `libpcap` capture backend. Cross-platform default.
//!
//! Uses the `pcap` crate. Async-friendly via a background thread feeding a
//! tokio `mpsc::channel`. See `DESIGN.md §2.1`.

use crate::{CaptureStats, Capturer, Error, RawPacket, Result};
use async_trait::async_trait;
use bytes::Bytes;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::mpsc;

/// Default tokio channel depth between the capture thread and async consumer.
const DEFAULT_CHANNEL_DEPTH: usize = 4096;

/// Live `libpcap` capturer.
pub struct PcapCapturer {
    rx: mpsc::Receiver<RawPacket>,
    received: Arc<AtomicU64>,
    dropped_kernel: Arc<AtomicU64>,
    dropped_app: Arc<AtomicU64>,
    // Hold-on to the join handle for clean shutdown; capture thread exits when rx is dropped.
    _thread: std::thread::JoinHandle<()>,
}

impl PcapCapturer {
    /// Open a live capture on `iface` (or a pcap file path).
    pub fn open(iface: &str) -> Result<Self> {
        // TODO: distinguish "iface" vs "path to .pcap" — heuristic: if path exists, file.
        let cap = pcap::Capture::from_device(iface)
            .map_err(|e| Error::Open { iface: iface.into(), source: e.into() })?
            .promisc(true)
            .snaplen(65535)
            .timeout(100) // ms; allow async to wake up regularly
            .open()
            .map_err(|e| Error::Open { iface: iface.into(), source: e.into() })?;

        let (tx, rx) = mpsc::channel(DEFAULT_CHANNEL_DEPTH);
        let received = Arc::new(AtomicU64::new(0));
        let dropped_kernel = Arc::new(AtomicU64::new(0));
        let dropped_app = Arc::new(AtomicU64::new(0));

        let r = received.clone();
        let dk = dropped_kernel.clone();
        let da = dropped_app.clone();
        let thread = std::thread::Builder::new()
            .name("obs-capture/libpcap".into())
            .spawn(move || pump(cap, tx, r, dk, da))
            .map_err(Error::Io)?;

        Ok(Self { rx, received, dropped_kernel, dropped_app, _thread: thread })
    }
}

fn pump(
    mut cap: pcap::Capture<pcap::Active>,
    tx: mpsc::Sender<RawPacket>,
    received: Arc<AtomicU64>,
    dropped_kernel: Arc<AtomicU64>,
    dropped_app: Arc<AtomicU64>,
) {
    loop {
        match cap.next_packet() {
            Ok(pkt) => {
                let ts = UNIX_EPOCH
                    + Duration::from_secs(pkt.header.ts.tv_sec as u64)
                    + Duration::from_micros(pkt.header.ts.tv_usec as u64);
                let raw = RawPacket {
                    ts,
                    iface_id: 0, // TODO Phase 2: track interface IDs when -i any
                    data: Bytes::copy_from_slice(pkt.data),
                    captured_len: pkt.header.caplen as usize,
                    original_len: pkt.header.len as usize,
                };
                received.fetch_add(1, Ordering::Relaxed);
                if tx.blocking_send(raw).is_err() {
                    // Consumer dropped; exit thread.
                    return;
                }
                // Periodically sample libpcap stats and update our atomics.
                if received.load(Ordering::Relaxed) % 1024 == 0 {
                    if let Ok(s) = cap.stats() {
                        dropped_kernel.store(s.dropped as u64, Ordering::Relaxed);
                        dropped_app.store(s.if_dropped as u64, Ordering::Relaxed);
                    }
                }
            }
            Err(pcap::Error::TimeoutExpired) => continue,
            Err(_) => return,
        }
    }
}

#[async_trait]
impl Capturer for PcapCapturer {
    fn set_filter(&mut self, _expr: &str) -> Result<()> {
        // TODO: filter must be set *before* the capture thread starts (libpcap restriction).
        // Refactor `open()` to take an optional filter, or restart the thread.
        unimplemented!("set_filter must be set at open-time; pending refactor")
    }

    async fn next_packet(&mut self) -> Result<Option<RawPacket>> {
        Ok(self.rx.recv().await)
    }

    fn stats(&self) -> CaptureStats {
        CaptureStats {
            received: self.received.load(Ordering::Relaxed),
            dropped_by_kernel: self.dropped_kernel.load(Ordering::Relaxed),
            dropped_by_app: self.dropped_app.load(Ordering::Relaxed),
        }
    }
}
