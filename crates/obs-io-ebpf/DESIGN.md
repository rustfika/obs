# obs-io-ebpf · Design

> Phase 3 deliverable. Linux only.

## 目标

观察块设备 IO（disk read/write），按进程归因。这是 iop 的核心数据源。

## Tracepoints

- `tracepoint:block:block_rq_issue` — 请求提交到块设备
- `tracepoint:block:block_rq_complete` — 请求完成（dev + sector + bytes）

也可以选 `kprobe:blk_account_io_start` / `blk_account_io_done`，但 tracepoint 更稳定（ABI 内核保证）。

## 状态机

```c
struct in_flight_value { u64 issue_ts; u32 pid; char comm[16]; };

map<u64 /*req_ptr*/, struct in_flight_value> IN_FLIGHT;

void block_rq_issue(req_ptr) {
    let now = bpf_ktime_get_ns();
    let pid = bpf_get_current_pid_tgid() >> 32;
    let comm = bpf_get_current_comm();
    IN_FLIGHT.insert(req_ptr, { now, pid, comm });
}

void block_rq_complete(req_ptr, bytes, op) {
    if let Some(v) = IN_FLIGHT.remove(req_ptr) {
        let latency = bpf_ktime_get_ns() - v.issue_ts;
        ringbuf.output({ pid: v.pid, comm: v.comm, bytes, latency, op });
    }
}
```

## ringbuf 项

```c
struct obs_io_event {
    u64 ts_ns;
    u32 pid;
    u64 cgroup_id;        // bpf_get_current_cgroup_id()
    u64 latency_ns;
    u64 bytes;
    u8  op;               // 0=R, 1=W, 2=S, 3=D
    u8  comm[16];
    u8  dev_name[32];     // 来自 struct gendisk
};
```

## 注意点

- `block_rq_issue` 的 PID 可能不是真正发起 IO 的进程（比如 writeback 是 kworker）；要不要追溯到原始 PID？复杂；P3 v0.1 接受这个限制，README 写明。
- KASLR + BTF：要用 CO-RE（CO-RE Relocation）从内核 BTF 拿 struct 偏移。aya 提供。
- 老内核（5.8 以下）退路：用 ftrace（这是 iotop-c 的做法）；本仓库不实装，README 说明 5.8+ only。

## 用户态对接

iop 仓库的 main.rs：
- 用 aya 加载 .bpf.o
- attach 两个 tracepoint
- `RingBuf::next()` 拉事件，转 `obs_core::IoEvent`，喂 TUI

## 测试

- 跑 `dd if=/dev/zero of=/tmp/x bs=1M count=100`，看是否能看到 dd 的 IO
- 跑 `fio` 标准负载，比对总字节数与 fio 输出
- 多容器场景：cgroup_id 是否能区分

## 不在范围内

- ❌ macOS / Windows
- ❌ NFS（block 层看不到 NFS；要用别的探针）
