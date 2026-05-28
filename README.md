# obs

> Shared library family for Rust-based packet & system observation tools.

`obs` is a Cargo workspace hosting a set of independently-versioned library crates that
power [`td`](https://github.com/rustfika/td), [`ngr`](https://github.com/rustfika/ngr),
and [`iop`](https://github.com/rustfika/iop). Each crate is published to crates.io
under its own semver; this repository is the shared development home.

## Crates

| Crate | Purpose | Phase |
|---|---|---|
| [`obs-core`](./crates/obs-core)         | Event types, error types, shared serde wrappers | P1 |
| [`obs-capture`](./crates/obs-capture)   | Layer-1: packet capture trait + libpcap / AF_PACKET backends | P1 |
| [`obs-capture-ebpf`](./crates/obs-capture-ebpf) | eBPF skb capture program (`aya`, no_std) | P2 |
| [`obs-decode`](./crates/obs-decode)     | Layer-2: protocol decoding + TCP reassembly + HTTP/1, HTTP/2, DNS | P1 |
| [`obs-tls`](./crates/obs-tls)           | TLS 1.2/1.3 decryption via `SSLKEYLOGFILE` | P1 |
| [`obs-render`](./crates/obs-render)     | Layer-3: human / JSON / NDJSON / pcapng output | P1 |
| [`obs-tui`](./crates/obs-tui)           | Shared `ratatui` widgets | P1.5 |
| [`obs-proc`](./crates/obs-proc)         | `/proc` and cgroup helpers | P3 |
| [`obs-io-ebpf`](./crates/obs-io-ebpf)   | `block_rq_*` tracepoint eBPF program | P3 |

## Status

🚧 Pre-1.0. API is allowed to break across minor versions until 0.x → 1.0.

## License

MIT OR Apache-2.0 at your option.

## Where to file issues

- General architecture / decode bugs / library-level features → here.
- Tool-specific behavior / CLI bugs → file in the respective tool repo
  ([`td`](https://github.com/rustfika/td) /
   [`ngr`](https://github.com/rustfika/ngr) /
   [`iop`](https://github.com/rustfika/iop)).
