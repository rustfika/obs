# obs-core · Design

> Leaf crate. Depends on nothing in `obs`.
> Everyone in `obs` depends on **this** crate's types.
>
> Design principle: **shrink the public surface to the minimum required to express
> "a packet/event that's been decoded"**. Anything fancier (formatting, business logic)
> belongs in higher layers.

## 类型清单

### Timestamp
单调时间戳。内部 `std::time::SystemTime`。
- 序列化为 RFC 3339 字符串（人眼可读）+ 旁路 `_unix_ns` 字段（机器友好）。
- 提供 `from_pcap_ts(sec: u32, usec: u32)` 方便从 libpcap 头转换。

### L4Proto
```rust
pub enum L4Proto { Tcp, Udp, Icmp, Icmpv6, Other(u8) }
```
`Other(u8)` 保住前向兼容；不轻易加新 variant。

### FlowKey
五元组。**注意**：方向通过 `Direction` 表示，不嵌入 FlowKey；FlowKey 是双向 canonical 形式（按 ip:port 字典序排小的那侧当 "a 端"）。这样无论看到哪个方向的包，都能 hash 到同一个 flow。

```rust
pub struct FlowKey {
    pub a_ip: IpAddr,
    pub a_port: u16,
    pub b_ip: IpAddr,
    pub b_port: u16,
    pub proto: L4Proto,
}
```
- 实现 `Hash + Eq` 用于 reassembler 的 HashMap。
- 提供 `canonical(src, src_port, dst, dst_port, proto) -> (FlowKey, Direction)` 构造方法。

### Direction
```rust
pub enum Direction { AtoB, BtoA }
```
配合 canonical FlowKey 使用。

### NetEvent（最重要的类型）
```rust
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum NetEvent {
    Packet      { ts, flow, dir, bytes_total, tcp_flags, l7 },
    Reassembled { ts, flow, dir, payload: Bytes, l7 },
    FlowOpened  { ts, flow },
    FlowClosed  { ts, flow, stats: FlowStats },
    /// 解码层主动通知：因为缓冲超限，这条 flow 的某个方向被放弃了
    FlowDropped { ts, flow, dir, reason },
}
```

设计原则：
- `Packet` 是 raw level；适合 `td`（tcpdump 替代）的默认输出。
- `Reassembled` 是已经过 TCP 重组、按"语义边界"切片的；适合 `ngr` 的正则匹配。
- `FlowOpened` / `Closed` 用于流统计 TUI。
- `FlowDropped` 显式存在 —— 不要默默吞包，那是 ngrep 的祖传 bug。

### L7Event
```rust
#[serde(tag = "proto", rename_all = "snake_case")]
pub enum L7Event {
    HttpRequest    { method, path, host: Option<String>, headers: Vec<(String,String)> },
    HttpResponse   { status: u16, headers: Vec<(String,String)>, body_preview: Option<Bytes> },
    Http2Frame     { stream_id: u32, kind: H2FrameKind },
    Dns            { qname, qtype: u16, answers: Vec<String> },
    TlsClientHello { sni: Option<String>, ja3: String, alpns: Vec<String> },
    TlsHandshakeDone,
    /// 已经被 obs-tls 解密的明文 application_data
    TlsDecrypted   { content_type: u8, payload: Bytes },
}
```

`body_preview` 默认前 1024 字节，可配置（在 obs-decode 配置中）。

### IoEvent / IoOp（Phase 3 才用，但提前定义避免后期 churn）
```rust
pub struct IoEvent {
    pub ts: Timestamp,
    pub pid: u32,
    pub comm: String,           // process name, 16 bytes max in kernel
    pub cgroup: Option<String>, // cgroup v2 path
    pub op: IoOp,
    pub bytes: u64,
    pub latency_us: u64,
    pub device: Option<String>, // e.g. "nvme0n1"
}
pub enum IoOp { Read, Write, Sync, Discard }
```

### Error
```rust
#[derive(thiserror::Error, Debug)]
pub enum Error {
    #[error("invalid packet: {0}")]
    InvalidPacket(String),
    #[error("decode failed: {0}")]
    Decode(String),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("other: {0}")]
    Other(#[from] anyhow::Error),
}
pub type Result<T> = std::result::Result<T, Error>;
```

故意保持窄；具体错误细节在子 crate 的 Error 类型里。

## 序列化策略

- 所有 `serde(tag = ...)` 用 `kind` 或 `proto` 等业务字段名，**不要**用 Rust 默认的 `type`。这样 JSON 输出读起来像协议。
- `Bytes` 不直接 `Serialize`；用 `#[serde(with = "...")]` 转 base64 字符串 + 长度字段。理由：流量里有 0x00 / 不合法 UTF-8 是常态，base64 安全。
- Timestamp 输出 RFC3339；同时 emit 旁路字段 `ts_unix_ns` 给程序读。

## JSON Schema 示例

```json
{
  "kind": "reassembled",
  "ts": "2026-05-28T10:11:12.345678Z",
  "ts_unix_ns": 1748426972345678000,
  "flow": {
    "a_ip": "10.0.0.5", "a_port": 42312,
    "b_ip": "10.0.0.10", "b_port": 443,
    "proto": "tcp"
  },
  "dir": "AtoB",
  "payload": "R0VUIC9hcGkvdXNlcnMgSFRUUC8xLjEK",
  "payload_b64": true,
  "payload_len": 28,
  "l7": {
    "proto": "http_request",
    "method": "GET",
    "path": "/api/users",
    "host": "example.com",
    "headers": [["host","example.com"],["user-agent","curl/8.5"]]
  }
}
```

## 测试要点

- 每个 enum 写 round-trip serde test：构造 → JSON → 解析回 → 等值。
- snapshot test：构造典型事件 → `insta::assert_yaml_snapshot!()`。
- 不写 fuzz —— 这是纯类型库。

## 不在本 crate 范围内

- ❌ 任何 IO（不读 socket、不写文件）
- ❌ 任何解码逻辑（那是 obs-decode 的事）
- ❌ 任何输出格式化（那是 obs-render 的事）
- ❌ async（这里全 sync；上层异步用 owned event 传递）

## TODO checklist（按写作顺序）

- [ ] `timestamp.rs`：`Timestamp` + serde + `from_pcap_ts`
- [ ] `flow.rs`：`L4Proto` + `FlowKey` + `canonical()` 构造 + `Direction`
- [ ] `event.rs`：`NetEvent` + `L7Event` + `H2FrameKind` + `TcpFlags` + `FlowStats` + `IoEvent` + `IoOp`
- [ ] `error.rs`：`Error` + `Result` 别名
- [ ] `tests/serde.rs`：所有公开类型 round-trip
- [ ] `tests/snapshot.rs`：典型事件的 yaml snapshot
- [ ] 文档：每个公开类型必须有 `//!` 顶层 + `///` 字段级 doc
