# obs-decode · Design

> 这是 `obs` 库族里最复杂的 crate。慢慢来。

## 1. 总体数据流

```text
RawPacket  ────►  L2 parse (etherparse)  ────►  drop / pass
                            │
                            ▼ (TCP / UDP / ICMP)
                       FlowKey + payload
                            │
                            ▼
              ┌──── TcpReassembler ─────┐
              │  per-flow state         │
              │  out-of-order buffer    │
              │  payload coalescing     │
              └─────────────────────────┘
                            │
                            ▼  reassembled stream segments
                    L7Dispatcher
              ┌─────────────────────────┐
              │ HTTP/1 │ HTTP/2 │ DNS │
              │  TLS handshake │ raw  │
              └─────────────────────────┘
                            │
                            ▼
                     NetEvent::Reassembled / NetEvent::Packet
```

## 2. 模块结构

```text
src/
├── lib.rs              # 顶层 API：Layer234 + DecodeConfig
├── l234.rs             # facade：把 capture → reassembler → l7 串起来
├── tcp_reassembler.rs  # TCP 流重组核心
└── l7/
    ├── mod.rs          # L7Dispatcher trait + 注册表
    ├── http1.rs        # HTTP/1.x（httparse）
    ├── http2.rs        # HTTP/2 frame parser
    ├── dns.rs          # DNS query / response
    ├── tls_handshake.rs # ClientHello / ServerHello / extensions（不含解密）
    └── raw.rs          # 兜底：emit raw bytes
```

## 3. TcpReassembler 详解

### 3.1 状态机

每个 `FlowKey` 维护两个 `DirectionBuf`（A→B 和 B→A）：

```rust
struct DirectionBuf {
    /// 期望的下一个序列号
    next_seq: u32,
    /// 收到但不是 next_seq 的乱序段，按 seq 排序
    out_of_order: BTreeMap<u32, Bytes>,
    /// 已经按序排列好的连续 payload，待消费
    contiguous: BytesMut,
    /// FIN 标志：本方向已结束
    fin_seen: bool,
    /// 累计已 emit 字节数（用于 stats）
    emitted_bytes: u64,
}
```

### 3.2 核心算法

```rust
fn ingest(&mut self, flow, dir, seq, payload, fin) -> Vec<NetEvent> {
    let d = self.flows.entry(flow).or_default()[dir as usize];

    // 1. SYN 处理：seq 是 ISN，next_seq = ISN + 1（SYN 占 1 字节）
    //    Phase 1 简化：第一次见到这个 dir 时，next_seq = seq

    // 2. payload 处理
    let advance = if seq == d.next_seq {
        // 顺序到达
        d.contiguous.extend_from_slice(&payload);
        let mut total = payload.len() as u32;
        // 看 out_of_order 里有没有续上的
        while let Some((&peek_seq, _)) = d.out_of_order.iter().next() {
            if peek_seq == d.next_seq.wrapping_add(total) {
                let buf = d.out_of_order.remove(&peek_seq).unwrap();
                let n = buf.len() as u32;
                d.contiguous.extend_from_slice(&buf);
                total += n;
            } else {
                break;
            }
        }
        total
    } else if seq_is_future(seq, d.next_seq) {
        // 未来包：缓存
        d.out_of_order.insert(seq, payload);
        if d.total_buffered() > config.max_reasm_buf_bytes {
            return vec![NetEvent::FlowDropped { ... }];
        }
        0
    } else {
        // 重传 / 历史包：忽略
        0
    };
    d.next_seq = d.next_seq.wrapping_add(advance);

    // 3. 切片输出
    self.try_emit(flow, dir)
}
```

### 3.3 切片策略（关键设计点）

`contiguous` 里的 payload 应该按什么"语义边界"切？三种选择：

| 策略 | 时机 | 适用 |
|---|---|---|
| **按 L7 分帧** | L7 dispatcher 知道一个完整消息何时结束（HTTP request 完整、HTTP/2 frame 完整、DNS message 完整） | 推荐 |
| **按行** | 每收到 `\n` emit 一次 | 简单但碎片化 |
| **按时间窗口** | 每 100ms emit 一次 | 适合压力测试 |

**默认走 L7 分帧**。L7 dispatcher 通过 `Decoder::poll(&[u8]) -> Option<(consumed, event)>` 告诉重组器"我消费了 N 字节、产生了一个事件"。`contiguous.advance(consumed)` 后继续。

### 3.4 关键边界情况

- **wraparound**：TCP seq 是 u32，会回绕。比较时用 `seq.wrapping_sub(next_seq) < (1 << 31)` 判断"未来"。
- **乱序后 RST**：清除该方向缓存，emit `FlowDropped { reason: "reset" }`。
- **半关闭（FIN 但 ACK 还在）**：A→B FIN 但 B→A 还在收数据。两个 DirectionBuf 独立 emit `FlowClosed` 时机不同。
- **零窗口 + 重传**：忽略；只看 seq + payload。
- **MSS 不一致**：上层无需关心。
- **会话清理**：TODO：要不要 LRU 老旧 flow？P1 简化：永不清理，靠 RST/FIN；P2 加 idle timeout。

## 4. L7Dispatcher

```rust
pub trait L7Decoder: Send {
    /// Try to consume bytes from `buf` and emit zero or more events.
    /// Returns the number of bytes consumed (which the reassembler will discard).
    fn poll(&mut self, buf: &[u8], dir: Direction) -> (usize, Vec<L7Event>);
}
```

`L7Dispatcher` 持有一组 decoder，按 FlowKey 选一个。选哪个？

- **基于端口的启发式**（Phase 1）：80/8080 → HTTP/1；443 → TLS handshake + 之后通过 keylog 切到 HTTP/2；53 → DNS。
- **基于嗅探**（Phase 2）：看前 N 字节（HTTP/1 看 `GET /`、HTTP/2 看 `PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n` magic、TLS 看 `0x16 0x03 0x0_`）。

P1 走端口启发式即可，简化复杂度。

### 4.1 HTTP/1 decoder

用 `httparse`：
- 状态机：`WaitingRequest` → `ParsingHeaders` → `ParsingBody (content-length / chunked)` → `Done`
- emit `L7Event::HttpRequest` 在 headers 完成时；body 单独 emit `Reassembled` 带 `body_preview`。
- response 同理。

### 4.2 HTTP/2 decoder

剥离 hyper 的 `h2` frame parser（`h2::frame::Frame::load`）：
- 处理 SETTINGS、HEADERS（含 CONTINUATION）、DATA、RST_STREAM、GOAWAY。
- HPACK 解压：用 `hpack` crate。
- 每个 stream 独立状态。
- emit `L7Event::Http2Frame { stream_id, kind }`，kind 详细化（Headers + decompressed pseudo-headers）。

### 4.3 DNS decoder

UDP 是无连接的，不走 TCP reassembler；直接在 `l234.rs` 处理 UDP payload。

DNS over TCP（端口 53/TCP）：先 2 字节长度，再 message body。

Parser：自己写最小 RFC 1035 + RFC 3596 + RFC 6891 (EDNS) 子集。约 300 行。

### 4.4 TLS handshake decoder

只解 ClientHello / ServerHello（找 SNI、ALPN、cipher suite、JA3）。
**不解密** —— 那是 obs-tls 的事。但提供 hook 把 ClientRandom 喂给 obs-tls 的 `KeyLog::resolve()`。

JA3 计算：MD5(version + cipher_suites + extensions + curves + point_formats)。

## 5. Layer234 facade

```rust
pub struct Layer234 {
    config: DecodeConfig,
    reasm: TcpReassembler,
    l7: L7Dispatcher,
    tls: Option<obs_tls::TlsContext>,
}

impl Layer234 {
    pub fn new(config: DecodeConfig, tls: Option<obs_tls::TlsContext>) -> Self { ... }

    /// 喂一个 RawPacket，吐零或多个 NetEvent。
    pub fn feed(&mut self, pkt: obs_capture::RawPacket) -> obs_core::Result<Vec<obs_core::NetEvent>> { ... }
}
```

## 6. 测试策略

### 6.1 fixtures

`tests/fixtures/` 放小型 pcap：
- `http1-simple.pcap`：一个 curl GET 请求
- `http2-h2c.pcap`：一个 grpcurl HTTP/2 cleartext
- `dns-mixed.pcap`：UDP / TCP 混合 DNS
- `tls13-handshake.pcap`：完整 TLS 1.3 handshake（不含 application_data）
- `tcp-reorder.pcap`：人为乱序（用 scapy 构造）
- `tcp-retransmit.pcap`：人为重传
- `tcp-rst.pcap`：异常 RST

每个配 `*.expected.yaml`（snapshot 用 insta）。

### 6.2 fuzz

```bash
cargo +nightly fuzz run tcp_reassembler -- -max_total_time=86400
cargo +nightly fuzz run http2_frame -- -max_total_time=86400
cargo +nightly fuzz run dns_parse -- -max_total_time=86400
```

P1 末尾跑 24h fuzz。

## 7. Phase 演进 checklist

### P1（M2-M4，配合 `ngr` 0.1）
- [ ] `l234.rs`：facade + UDP 直通
- [ ] `tcp_reassembler.rs`：核心算法 + wraparound + FIN/RST
- [ ] `l7/http1.rs`：req + resp
- [ ] `l7/http2.rs`：HEADERS + DATA + HPACK
- [ ] `l7/dns.rs`：query + response 解析
- [ ] `l7/tls_handshake.rs`：ClientHello / ServerHello + SNI + JA3
- [ ] `l7/raw.rs`：兜底
- [ ] 8 个 pcap fixtures + snapshot 测试
- [ ] fuzz 跑 24h

### P2（M5-M7）
- [ ] L7 嗅探取代纯端口启发式
- [ ] gRPC 解码（HTTP/2 + Content-Type: application/grpc）
- [ ] WebSocket 解码（HTTP/1 Upgrade 之后切到 WebSocket frame）
- [ ] QUIC（HTTP/3）—— 大工程，可能推到 P4

### P3+
- [ ] Flow LRU + idle timeout
- [ ] 并行 decode（按 flow 分桶给多个 worker）

## 8. 性能预算

P1 在 1Gbps 流量下：
- single thread decode ≥ 500 Mbps（用 criterion 验证）
- TCP reassembler per-packet overhead < 1µs
- memory per flow < 100 KB（含 4MB max buf 时为 worst case）

P2 在 10Gbps 流量下：
- parallel decode ≥ 5 Gbps
- 配合 AF_PACKET + cpu pinning
