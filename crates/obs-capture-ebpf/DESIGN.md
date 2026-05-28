# obs-capture-ebpf · Design

> Phase 2 deliverable. Linux only. P1 内只占位。

## 目标

替代 AF_PACKET 作为最高性能 capture 后端：
- 不需要 CAP_NET_RAW，只要 CAP_BPF
- 早期过滤（包到用户态前就被 BPF program 丢弃）
- 通过 `bpf_ringbuf_output()` 零额外 syscall 投递到用户态

## Attach 点选择

| 点 | 优点 | 缺点 |
|---|---|---|
| **tc ingress/egress** | 看到完整 skb；可改可重路由 | 内核版本要求 5.8+ |
| XDP | 最早，最快 | 一些网卡驱动不支持 native XDP；改包难 |
| socket filter | 简单 | 性能不如前两个 |
| kprobe netif_receive_skb | 灵活 | API 易变 |

**推荐 tc ingress**：性能足够，API 稳定。后期 XDP 作为可选高速通路。

## 数据流

```
[网卡 driver] ──skb──► [tc ingress hook] ──BPF program──► [ringbuf map] ──> [user-space aya consumer]
                                              │
                                              └── BPF filter program（libpcap_compile() 输出）
```

## ringbuf 项格式

```c
struct obs_packet {
    u64 ts_ns;          // ktime_get_ns
    u32 iface_id;
    u32 captured_len;
    u32 original_len;
    u8  data[];          // captured_len bytes
};
```

Aya 用户态 `RingBuf` 拉这个结构，转成 `obs_capture::RawPacket`。

## BPF program 大小限制

eBPF verifier 限制：1M 指令、stack 512 字节。所以**不在内核里做任何复杂逻辑**——只做：
1. 应用 user-provided filter
2. copy header + truncate snaplen
3. ringbuf output

## 编译流程

eBPF crate 用 `bpfel-unknown-none` target，需要：
- `cargo-bpf` 或 `cargo-aya`（aya 自带 cargo subcommand）
- `bpf-linker`
- nightly toolchain（aya 文档明示）

写一个 `xtask` 脚本（住在 `obs/xtask/`）封装：

```rust
// xtask/src/main.rs
fn build_ebpf() {
    Command::new("cargo")
        .args(["+nightly", "build", "--release", "--target", "bpfel-unknown-none"])
        .current_dir("crates/obs-capture-ebpf")
        .status()?;
    // 把 .bpf.o 复制到一个可被 include_bytes_aligned! 拿到的位置
}
```

每个工具 binary 在自己的 `build.rs` 调用 `obs::xtask::build_ebpf()`（或者直接 vendoring 编译好的 .bpf.o）。

## 测试

- bpftool 加载 + dmesg 看 trace_printk 输出
- CO-RE: 在多个内核版本编译一次、运行多个版本

## 不在范围内

- ❌ XDP（P3）
- ❌ kprobe（P3）
- ❌ Windows ETW（独立 crate）
