# obs · Architecture & Design

> 这份文档是 `obs` 库族的总体设计。每个子 crate 还有自己的 `crates/<name>/DESIGN.md`
> 描述具体内部数据结构和算法。

## 1. 设计目标

1. **解耦三层**：capture（数据源） → decode（解析） → render（输出）；三层之间只通过强类型 `Event` 通信。
2. **trait 化数据源**：同一个工具可以用 libpcap / AF_PACKET / eBPF 三种后端，运行时挑最优。
3. **JSON-first**：所有 `Event` 类型实现 `Serialize`；human renderer 是 JSON 的二次格式化结果。这保证不会出现"JSON 输出比 human 输出少字段"的尴尬。
4. **零分配热路径**：capture / decode 主循环里禁止 `String::new()`、`Vec::new()`；用 `bytes::Bytes` 做零拷贝切片。
5. **可测试**：所有 decoder 接受 pcap 文件回放；测试矩阵 = `pcap fixtures × 期望事件流`。

## 2. 数据流

```text
┌───────────┐         ┌───────────┐         ┌───────────┐
│  Capture  │ ──────► │  Decode   │ ──────► │  Render   │
│ (Layer 1) │ RawPkt  │ (Layer 2) │ Event   │ (Layer 3) │
└───────────┘         └───────────┘         └───────────┘
       ▲                    │                     │
       │                    │ Backpressure        │
       │ BPF filter         ▼                     ▼
       │              State machine            human/JSON/
       │              (TCP reassem,            NDJSON/pcapng
       │               L7 parse)
       │
       └─── Capturer trait（libpcap/AF_PACKET/eBPF 三种实现）
```

## 3. crate 依赖图

```text
obs-core   ◄──────────────────────────────────────────┐
   ▲                                                  │
   │                                                  │
obs-capture ─────┐                                    │
                 │                                    │
obs-decode ──────┼───► obs-tls                        │
                 │                                    │
obs-render ──────┘                                    │
                                                      │
obs-tui ────────────────────────────────────────────► obs-core
                                                      │
obs-proc ──────────────────────────────────────────────┤
                                                      │
obs-io-ebpf （独立 target，仅依赖 aya-ebpf）─────────────┘
obs-capture-ebpf （独立 target，仅依赖 aya-ebpf）
```

**规则**：
- `obs-core` 不依赖任何其他 obs 库 —— 它是 leaf 类型库。
- `obs-capture` / `obs-decode` / `obs-render` / `obs-tui` / `obs-proc` 都只依赖 `obs-core`，**不互相依赖**。
- 这避免循环依赖，也允许工具按需挑 crate（例如 `iop` 只用 `obs-core` + `obs-tui` + `obs-proc`）。

## 4. 版本策略

- 整个 `obs` 库族进入 1.0 前，所有 crate 共用 `0.x` 版本。同 phase 内 `obs-* = "0.1"` 互相兼容。
- 一旦某个工具发布 v1.0，对应的 `obs-*` 也升 1.0。后续严格 semver。
- 使用 `release-plz` 自动化：合并 conventional commit → 机器人提 bump PR → 你 review merge → 自动发布到 crates.io。

## 5. 测试策略

- **单元测试**：每个 crate 在 `tests/` 下放纯 Rust 测试。
- **回放测试**：`obs-decode` 有 `tests/fixtures/*.pcap` 测试集，每个 pcap 配一个 `*.expected.yaml`（snapshot 用 insta）。任何 decoder 改动都会被 snapshot 抓住。
- **Fuzz**：`obs-decode` 加 `cargo-fuzz` target 喂随机字节给 TCP reassembly / HTTP parser / TLS record parser。Phase 1 末尾跑 24h。

## 6. 阶段产出

| Phase | 重点 crate | 何时锁版本 |
|---|---|---|
| P1（`ngr` 0.1） | obs-core / obs-capture (libpcap only) / obs-decode (HTTP/1+H2+DNS+TCP reasm) / obs-tls (TLS 1.3 AEAD) / obs-render (human+JSON+NDJSON) | obs-* 0.1.0，可破坏性更新 |
| P2（`td` 0.1） | + obs-capture (AF_PACKET) / obs-capture-ebpf / obs-render (pcapng) / obs-tui | obs-* 0.2.0，开始倾向稳定 |
| P3（`iop` 0.1） | + obs-proc / obs-io-ebpf / obs-tui (htop 风格组件) | obs-* 0.3.0 |
| P4 | 视社区反馈 | obs-* 1.0.0 |

## 7. 跨平台

| 平台 | obs-capture | obs-capture-ebpf | obs-io-ebpf | obs-proc |
|---|---|---|---|---|
| Linux | libpcap + AF_PACKET ✅ | ✅ 全功能 (5.8+) | ✅ | ✅ |
| macOS | libpcap (BPF device) ✅ | ❌ | ❌（用 dtrace 替代，Phase 4） | ⚠️ 部分（`sysctl` 替代 `/proc`） |
| Windows | Npcap ✅ | ❌ | ❌（用 ETW 替代，Phase 4） | ❌ |

## 8. 关键决策记录

### 为什么不用 `pnet` 或 `nom-pdu`？
- `etherparse` 纯 Rust、无 unsafe、L2-L4 解析够用，且 maintainer 活跃。
- `pnet_datalink` 在 Linux/Windows 上有 unsafe 包装层；为了无 unsafe，我们绕过它。
- `nom-pdu` 维护活跃度低于 `etherparse`。

### 为什么 BPF 过滤直接调 libpcap_compile()？
- 自己写 BPF expression parser 是 6 个月的活，且 `tcp port 80` 等语法用户**已经熟**。
- libpcap_compile 把表达式编译成内核 BPF 字节码后，可以同时给 libpcap 后端和 AF_PACKET 后端使用（SO_ATTACH_FILTER）。
- 唯一代价：依赖 libpcap 头文件。可接受。

### 为什么 TLS 解密自己写而不用 rustls？
- rustls 不暴露解密原语 —— 它只允许你建立 TLS 连接、加密发送。我们要的是**已抓到的 TLS record + 已知密钥 → 明文**，这条路径 rustls 没有 API。
- 自己写 NSS keylog 解析 + record 解封约 800 行（参考 Wireshark `packet-tls.c`），可控。

### 为什么 eBPF crate 单独 `exclude` 出 workspace？
- eBPF target 是 `bpfel-unknown-none`，需要 `no_std` + 不同的链接器（bpf-linker）。
- 放在主 workspace 里会让 `cargo check` / `cargo test` 报错。
- 通过 `xtask` 或 `cargo make` 单独构建，最终把 `.bpf.o` 字节码用 `include_bytes_aligned!` 嵌入用户态 binary。

## 9. 不在 obs 库族范围内的东西

明确划清边界，避免范围蔓延：

- ❌ CLI 解析（每个工具自己用 `clap`）
- ❌ 配置文件解析（每个工具自有需求）
- ❌ 业务日志（每个工具用 `tracing` 直接打）
- ❌ 数据持久化（不存盘是设计意图；想存盘的用户用 pcap 输出 + 外部数据库）
- ❌ 网络主动探测（这是 `nmap` / `RustScan` 的事）
- ❌ 流量重放（用 `tcpreplay`）

## 10. 与上游致敬

`obs` 库族在以下知名项目的肩膀上：

- [libpcap / tcpdump](https://www.tcpdump.org/) — 三十年的网络观察基石。
- [Wireshark](https://www.wireshark.org/) — 协议解码教科书；`obs-tls` 大量参考其 `epan/dissectors/packet-tls.c`。
- [aya](https://aya-rs.dev/) — 纯 Rust eBPF。
- [tokio family](https://tokio.rs/) — 我们的工程结构原型。
- [BurntSushi/ripgrep](https://github.com/BurntSushi/ripgrep) — Rust CLI 工艺与品味的范本。
