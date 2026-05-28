# obs-capture · Design

## 1. 边界

**做什么**：从内核（libpcap / AF_PACKET / eBPF）拿到 raw L2 frame，吐给上层。
**不做什么**：协议解码（那是 obs-decode）、过滤表达式 parse（直接调 libpcap_compile）。

## 2. Backend 矩阵

### 2.1 libpcap_backend（P1 默认）

实现路径：单独的 OS 线程跑 `pcap::Capture::next_packet()`（**阻塞 API**），把每个包 `Bytes::copy_from_slice` 后通过 `tokio::mpsc::channel(4096)` 喂给 async 消费者。

为什么用线程而不是 epoll？
- libpcap 的 file descriptor 在 Linux 上可以 `pcap_get_selectable_fd()` + 非阻塞模式，但 macOS 上行为不一致；线程模式简单可靠且 Phase 1 不需要极致性能。
- 内存代价：一个线程 + 一个 channel buffer ≈ 几 MB，可忽略。

snaplen：默认 65535（完整包）。可通过 `PcapCapturer::with_snaplen()` 改小（pcapng 输出场景用得到）。

timeout：100ms。这是 libpcap 的"超时拉取"参数；保证即使没包也能定时唤醒，让 async 消费者有机会被 cancel。

### 2.2 af_packet_backend（P2 性能补强，Linux only）

`TPACKET_v3` mmap ring buffer：
- `socket(AF_PACKET, SOCK_RAW, htons(ETH_P_ALL))`
- `setsockopt(PACKET_VERSION, TPACKET_V3)`
- `setsockopt(PACKET_RX_RING, struct tpacket_req3)` 申请 N 个 block × 每 block M 字节的 mmap 区域
- `mmap()` 拿到用户态指针
- `poll(POLLIN)` 等 block 可用
- 逐 frame 解析 `tpacket3_hdr`，得到 timestamp + caplen + len + data offset

零拷贝：`RawPacket::data` 可以是 `Bytes::from_static`-like 的 mmap 切片。为了简化，Phase 2 初版仍然 copy（性能足够），等 Phase 3 再做零拷贝。

BPF：用 `SO_ATTACH_FILTER` 挂 libpcap 编译出的 `sock_fprog`。这是关键 —— **过滤表达式不重写**，复用 `libpcap_compile()`。

### 2.3 eBPF backend（P2/P3 进阶，住在 obs-capture-ebpf）

eBPF skb redirect 程序：
- attach 到 `tc` ingress / egress hook 或 XDP（XDP 更快但限制更多）
- 通过 BPF ring buffer (`bpf_ringbuf_output()`) 把数据吐给用户态
- 用户态用 `aya::maps::RingBuf` 拉
- 不需要 CAP_NET_RAW（CAP_BPF 即可，5.8+ 内核）

阻塞点：eBPF 程序大小限制（~1MB），不能在内核侧做 HTTP 解码；所以**仍然把整包吐到用户态**，让 obs-decode 处理。

### 2.4 backend 自动选择

```rust
pub fn auto(iface: &str) -> Result<Box<dyn Capturer>> {
    #[cfg(target_os = "linux")]
    {
        if ebpf_available() && has_cap_bpf() {
            return Ok(Box::new(EbpfCapturer::open(iface)?));
        }
        if has_cap_net_raw() {
            return Ok(Box::new(AfPacketCapturer::open(iface)?));
        }
    }
    Ok(Box::new(PcapCapturer::open(iface)?))
}
```

P1 阶段先 hardcode 走 libpcap。Phase 2 实装 detection。

## 3. RawPacket 设计

```rust
pub struct RawPacket {
    pub ts: SystemTime,
    pub iface_id: u32,
    pub data: Bytes,           // L2 起头
    pub captured_len: usize,
    pub original_len: usize,
}
```

- `Bytes` 而不是 `Vec<u8>` —— 上层可以零成本切片。
- `ts` 用 `SystemTime` 而不是 `Instant`，因为我们要写 pcapng 文件（绝对时间）。
- `iface_id` 在 `tcpdump -i any` 场景很重要；P1 hardcode 0，P2 实装。

## 4. BPF 过滤

Phase 1 痛点：libpcap 的 filter 必须在 `pcap_compile + pcap_setfilter` 时 capture 已经 open；而我们的 `Capturer::set_filter` 是 trait 方法，会在 open 之后调用。

两种解决方案：
- **方案 A（推荐）**：把 `Capturer::open` 重构成 `Capturer::open_with(iface, filter)`。trait 上的 `set_filter` 改成"如果尚未 capture，缓存表达式；如果已经 capture，返回错误"。
- 方案 B：每次 `set_filter` 后重启 capture 线程。难看。

**实现 TODO**：当前骨架的 `set_filter` 是 `unimplemented!()`，必须在 Phase 1 W7 之前完成方案 A 重构。

## 5. 错误处理

`obs_capture::Error` 与 `obs_core::Error` 解耦：每层有自己的错误类型，避免错误细节通过 `Box<dyn Error>` 泄漏到上层。

转换：`impl From<obs_capture::Error> for obs_core::Error` 在 obs-core 里写一个 catch-all。

## 6. 测试

- **mock backend**：写一个 `MockCapturer` 从 pcap 文件回放（`pcap::Capture::from_file()`），用于上层测试。
- 实际 live capture 测试：手动跑（CI 没办法可靠 mock 网卡）。

## 7. Phase 演进 checklist

### P1（M2-M4）
- [x] `libpcap_backend::PcapCapturer` 骨架
- [ ] `PcapCapturer::open_with(iface, filter)` 重构
- [ ] `from_file()` 支持读 pcap 文件（测试用）
- [ ] `Capturer` trait 文档完善
- [ ] `auto()` Phase 1 行为：永远 libpcap

### P2（M5-M7）
- [ ] `af_packet_backend::AfPacketCapturer`
- [ ] capability 检测（`linux::has_cap_net_raw()`、`has_cap_bpf()`）
- [ ] benchmark：libpcap vs AF_PACKET（用 tcpreplay 灌 10G 流量）

### P3+
- [ ] `auto()` 加 ebpf 分支
- [ ] 零拷贝 mmap 切片（避开 `Bytes::copy_from_slice`）

## 8. 不在范围内

- ❌ 解码 / 协议识别
- ❌ 过滤表达式 parse（直接 libpcap_compile）
- ❌ Windows-Npcap 优化（先够用即可）
- ❌ pcap 文件**写**入（那是 obs-render 的 `PcapngRenderer`）
