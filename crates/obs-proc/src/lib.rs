//! `obs-proc` — Linux `/proc` and cgroup helpers.
//!
//! Phase 3 deliverable. Mostly a skeleton during Phase 1/2.

#![deny(rust_2018_idioms)]
#![warn(missing_docs)]

// TODO P3:
//   - ProcessInfo::for_pid(pid) -> { comm, cmdline, cgroup, uid, gid, ... }
//   - CgroupV2::resolve(path) -> { kind: Container/Pod/System, name }
//   - Iter all PIDs with caching (refresh every N ms)
