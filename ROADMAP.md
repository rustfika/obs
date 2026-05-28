# obs Roadmap

> 与 [`TD_NGR_IOP_PLAYBOOK.md`](../TD_NGR_IOP_PLAYBOOK.md) §4 同步。
> 这里只列 `obs` 库族**自身**的演进；工具发布节奏看那份。

## 0.1.x — Phase 1（M2-M4，配合 `ngr` 0.1 发布）

**目标**：可支撑 `ngr` 第一版上线，API 允许破坏性更新。

- [ ] **obs-core 0.1.0**
  - `Timestamp`、`FlowKey`、`L4Proto`、`Direction`、`NetEvent`、`L7Event`、`TcpFlags`、`FlowStats`
  - `IoEvent` / `IoOp`（提前定义即可，`iop` Phase 3 才会用）
  - serde 序列化（`#[serde(tag = "kind")]` 标签型 enum）
  - 错误类型 `obs_core::Error`
- [ ] **obs-capture 0.1.0**
  - `Capturer` trait + `RawPacket` 类型
  - `libpcap_backend`（默认）
  - `auto()` 函数（Phase 1 只返回 libpcap）
  - `set_filter()` 透传到 `pcap::Capture::filter()`
- [ ] **obs-decode 0.1.0**
  - L2-L4 解析（etherparse 包装）
  - TCP reassembler（按 FlowKey 缓存乱序段、合流、超限丢弃）
  - HTTP/1 parser（httparse 包装）
  - HTTP/2 frame parser（剥离 hyper 的 h2 低层）
  - DNS parser（trust-dns-proto 或自己写）
  - `Layer234` 顶层 facade，喂 `RawPacket` 吐 `NetEvent` 流
- [ ] **obs-tls 0.1.0**
  - NSS keylog 文件格式解析（TLS 1.3 全 secret + TLS 1.2 master_secret）
  - HKDF-Expand-Label
  - AEAD 解密（AES-128-GCM / AES-256-GCM / ChaCha20-Poly1305）
  - record reassembly
  - `KeyLog::watch()` 用 `notify` 监听追加
- [ ] **obs-render 0.1.0**
  - `Renderer` trait
  - `HumanRenderer`（ansi color + 列对齐）
  - `JsonRenderer`（pretty-print 和 NDJSON 两种 mode）

## 0.2.x — Phase 2（M5-M7，配合 `td` 0.1 发布）

- [ ] **obs-capture 0.2.0**
  - `af_packet_backend`（TPACKET_v3 mmap ring）—— Linux only
  - `auto()` 升级：root 下默认 AF_PACKET、否则 libpcap
- [ ] **obs-capture-ebpf 0.2.0**
  - eBPF skb capture 程序（aya，no_std）
  - `auto()` 在 5.8+ 内核 + CAP_BPF 下选 eBPF
- [ ] **obs-render 0.2.0**
  - `PcapngRenderer`（写 .pcapng，支持 SHB / IDB / EPB / DSB（TLS keylog 写入 metadata））
- [ ] **obs-tui 0.1.0**
  - 共享组件：flow list、hex dump pane、status bar、keybinding overlay
  - `App` trait
  - 主题（dark/light）

## 0.3.x — Phase 3（M8-M10，配合 `iop` 0.1 发布）

- [ ] **obs-core 0.3.0**
  - 完善 `IoEvent`：补充 cgroup path、device、io_class
- [ ] **obs-proc 0.1.0**
  - `/proc/<pid>/{stat,status,comm,cgroup}` 解析
  - cgroup v2 path → pod/container 推断（K8s 兼容）
- [ ] **obs-io-ebpf 0.1.0**
  - `block_rq_issue` / `block_rq_complete` tracepoint 程序
  - RingBuf 输出 IoEvent 字节流
- [ ] **obs-tui 0.2.0**
  - htop 风格 process list 组件
  - sparkline / sortable column header

## 1.0.0 — Phase 4+

视社区反馈与三个工具实际稳定性而定。1.0 标志着公共 API 锁定。

## 不发布到 crates.io 的成员

- `obs-capture-ebpf` 和 `obs-io-ebpf` 是 eBPF 字节码源，发布意义不大（每个工具会自己 vendoring 编译）。
- 如果有外部贡献者强烈需要，再考虑发布。

## 当 API 需要破坏性更新时怎么办

`obs-* 0.x` 允许破坏性更新。但每次破坏性更新必须：

1. CHANGELOG.md 写出 **MIGRATION** 段，给出新旧对照。
2. 同步更新 `ngr` / `td` / `iop` 工具 repo 的依赖到新版本。
3. 不允许"obs 升了但工具还没升"的状态超过 1 周。
