//! eBPF skb capture program. Compiles to `bpfel-unknown-none` target.
//!
//! Attach point: `tc` (traffic control) ingress hook.
//! Output: `RingBuf` map with raw packet bytes + metadata.
//!
//! See `DESIGN.md`.

#![no_std]
#![no_main]

// TODO P2:
//   - SEC("classifier") fn classifier(ctx: *mut __sk_buff) -> i32
//   - RingBuf output of (timestamp_ns, iface_id, captured_len, data)
//   - BPF filter program loaded separately (libpcap_compile output)
