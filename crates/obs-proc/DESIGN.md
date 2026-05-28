# obs-proc · Design

> Phase 3 deliverable. P1/P2 内只占位。

## 目标

`/proc` 和 cgroup v2 的轻量包装；让 iop 这类工具不必直接和 `/proc/<pid>/stat` 这种"列分隔的列偏移" 文件搏斗。

## 公开 API（草稿）

```rust
pub struct ProcessInfo {
    pub pid: u32,
    pub ppid: u32,
    pub comm: String,        // /proc/<pid>/comm
    pub cmdline: Vec<String>,
    pub uid: u32,
    pub gid: u32,
    pub cgroup: Option<String>,    // raw cgroup v2 path
    pub container: Option<Container>,
}

pub enum Container {
    /// 是个 K8s Pod 里的 container；包含 pod uid 和 container name
    Kubernetes { pod_uid: String, container: String },
    /// systemd unit
    Systemd { unit: String },
    /// docker / podman / other OCI
    Oci { id: String },
    /// 未知 cgroup 路径
    Unknown(String),
}

impl ProcessInfo {
    pub fn for_pid(pid: u32) -> Option<Self>;
    pub fn all() -> impl Iterator<Item = ProcessInfo>;
}
```

## cgroup v2 推断

cgroup v2 path 形如：
- K8s containerd: `/sys/fs/cgroup/kubepods.slice/kubepods-podXXXX.slice/cri-containerd-YYYY.scope`
- K8s CRI-O:     `/sys/fs/cgroup/kubepods.slice/.../crio-YYYY.scope`
- docker:        `/sys/fs/cgroup/system.slice/docker-YYYY.scope`
- systemd unit:  `/sys/fs/cgroup/system.slice/nginx.service`

写 regex 抽 pod_uid / container_id 即可。这是 iop 在 K8s 环境的核心卖点（"我能告诉你哪个 Pod 在炸盘"）。

## 性能

iop 每 1-2s 全量扫一次 /proc；2000 进程下 < 50ms 应该不难。
缓存策略：每次 `all()` 内部用 ArrayVec / SmallVec 减少分配。

## 测试

- mock /proc 文件树（用 tempdir 造 fake `/proc/<pid>/...`）
- 真实数据快照（手动从生产环境抓一份 cgroup 路径列表）

## 不在范围内

- ❌ Windows（用 ETW 后端，独立 crate）
- ❌ macOS（用 libproc，独立 crate）
