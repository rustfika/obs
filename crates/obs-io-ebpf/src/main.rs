//! eBPF `block_rq_*` tracepoint program. Powers `iop`.
//!
//! Attach points:
//!   - `tracepoint:block:block_rq_issue` — request submitted to driver
//!   - `tracepoint:block:block_rq_complete` — request completed (with bytes + sectors)
//!
//! Pair them by request ptr; compute latency; output (pid, comm, bytes, latency, op).
//!
//! See `DESIGN.md`.

#![no_std]
#![no_main]

// TODO P3:
//   - HashMap<u64, u64> IN_FLIGHT (req_ptr -> issue_ts)
//   - block_rq_issue: insert IN_FLIGHT
//   - block_rq_complete: lookup + emit to RingBuf
//   - get current pid_tgid + comm
