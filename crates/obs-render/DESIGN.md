# obs-render · Design

## 1. 目标

把 `NetEvent` 流量变成人类 / 机器可消费的输出。三种主要形态：

| 格式 | 用户 | 状态 |
|---|---|---|
| `human` | 终端人眼 | P1 |
| `json` (pretty) | 调试 / 一次性脚本 | P1 |
| `ndjson` | 管道到 jq / 数据库 / Vector | P1 |
| `pcapng` | 喂给 Wireshark / tshark / tcpreplay | P2 |
| `otlp` | 接 OpenTelemetry collector | P4 |

## 2. Renderer trait

```rust
pub trait Renderer: Send {
    fn emit(&mut self, ev: &NetEvent) -> anyhow::Result<()>;
    fn flush(&mut self) -> anyhow::Result<()>;
}
```

Trait 故意小。复杂的格式化逻辑在具体 renderer 内部。

## 3. HumanRenderer

设计原则：**让一个事件占一行（尽量）**。tcpdump 行风格但加现代化的色彩：

```
10:11:12.345  10.0.0.5:42312 → 10.0.0.10:443  TCP  PSH,ACK  len=1452  [TLS handshake: ClientHello sni=example.com alpn=h2]
```

颜色分配：
- ts：暗灰（不抢戏）
- IPs：青
- ports：黄
- proto：粗体白
- flags：洋红
- 协议 hint（方括号内）：绿

`Reassembled` 事件附加 hex dump（可配置）：

```
10:11:12.347  10.0.0.5 → 10.0.0.10  HTTP/2  stream=1  GET /api/users
              host: example.com
              user-agent: curl/8.5
              ────────────────────────────────────────────────────────
              00000000  47 45 54 20 2f 61 70 69  2f 75 73 65 72 73 20 48  |GET /api/users H|
              00000010  54 54 50 2f 32 0d 0a 68  6f 73 74 3a 20 65 78 61  |TTP/2..host: exa|
```

hex dump 用 `hexdump-rs` 或自己写（~50 行）。

### 配置

```rust
pub struct HumanConfig {
    pub color: bool,
    pub hex_dump: bool,
    pub hex_dump_max_bytes: usize,
    pub timestamp_fmt: TimestampFmt,  // None / Relative / Absolute / Iso8601
}
```

## 4. JsonRenderer

NDJSON（一行一事件）和 pretty（多行缩进）两种 mode。

```rust
pub struct JsonRenderer<W: Write> {
    w: W,
    pretty: bool,
}

impl<W: Write> Renderer for JsonRenderer<W> {
    fn emit(&mut self, ev: &NetEvent) -> Result<()> {
        if self.pretty {
            serde_json::to_writer_pretty(&mut self.w, ev)?;
        } else {
            serde_json::to_writer(&mut self.w, ev)?;
        }
        self.w.write_all(b"\n")?;
        Ok(())
    }
    ...
}
```

JSON Schema 见 `obs-core` 的 DESIGN.md §JSON Schema 示例。

## 5. PcapngRenderer（P2）

写入 RFC pcapng 文件格式。三类 block：

| Block | 何时写 |
|---|---|
| `Section Header Block (SHB)` | 文件起头一次 |
| `Interface Description Block (IDB)` | 每个 capture interface 一次 |
| `Enhanced Packet Block (EPB)` | 每个 raw packet 一次 |
| `Decryption Secrets Block (DSB)` | 当 TLS keylog 启用时，把 keylog 嵌入 pcapng（Wireshark 能直接解密！） |

用 `pcap-file` crate 处理 block 编码。

**DSB 的杀手锏**：用户跑 `ngr ... --tls -o pcapng -w session.pcapng`，得到的 .pcapng **自带 keylog**，分享给同事时直接 `wireshark session.pcapng` 就能看明文。竞品没有这个功能。

## 6. 颜色策略

用 `nu-ansi-term`（轻量、好用）。

- 默认：用 `supports-color` 检测 stdout 是否是 TTY 且支持 color。
- `--color=always` / `--color=never` / `--color=auto`（默认 auto）。
- 全套色调走 cool theme（青绿紫）和 warm theme（黄橙红）两套，用户可选。

NO_COLOR 环境变量遵守（无论 stdout 支持与否都禁色）。

## 7. 测试

snapshot test：

```
tests/fixtures/
└── render/
    ├── http1_request.event.json    # 输入：一个 NetEvent
    ├── http1_request.human.snap    # 预期 human 输出
    └── http1_request.json.snap     # 预期 JSON 输出
```

颜色测试棘手 —— 用 `--color=never` 输出做 snapshot；color 输出用 visual 测试（人肉过一次）。

## 8. Phase checklist

### P1
- [ ] `Renderer` trait
- [ ] `HumanRenderer` 基础版（ts + flow + proto + 简短信息）
- [ ] `JsonRenderer` 两种 mode
- [ ] `detect_color()` + NO_COLOR
- [ ] hex dump
- [ ] 10+ snapshot tests

### P2
- [ ] `PcapngRenderer` + DSB（TLS keylog 嵌入）
- [ ] `--theme cool/warm`
- [ ] 流统计 summary（在 stream 结束时打统计）

### P3+
- [ ] OTLP exporter（喂 OpenTelemetry collector）
- [ ] Prometheus metrics endpoint

## 9. 不在范围内

- ❌ TUI（那是 obs-tui）
- ❌ pcap 旧格式（直接走 pcapng，需要 pcap 1.0 的工具自己转）
