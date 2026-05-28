# obs-tls · Design

> 让 `ngr` 能 grep HTTPS 流量的关键。
> 这不是 rustls 的替代品 —— 我们**只做"已有抓包 + 已知密钥 → 明文"这一条路径**。

## 1. SSLKEYLOGFILE 格式（NSS Key Log Format）

参考：<https://datatracker.ietf.org/doc/html/draft-thomson-tls-keylogfile>

每行一条 secret。格式：

```
<LABEL> <CLIENT_RANDOM_HEX> <SECRET_HEX>
```

**TLS 1.3 标签**：
- `CLIENT_HANDSHAKE_TRAFFIC_SECRET`
- `SERVER_HANDSHAKE_TRAFFIC_SECRET`
- `CLIENT_TRAFFIC_SECRET_0`（首个 application traffic secret，KeyUpdate 后会有 _1 _2 ...）
- `SERVER_TRAFFIC_SECRET_0`
- `EARLY_TRAFFIC_SECRET`（0-RTT）
- `EXPORTER_SECRET`（不解密，但记录）

**TLS 1.2 标签**：
- `CLIENT_RANDOM`（这一行的"secret" 实际是 master_secret，因为 1.2 是 master_secret 派生所有 key）

注意 client_random 永远是 hex 编码的 32 字节，唯一索引一个 session。

## 2. KeyLog 模块

```rust
pub struct KeyLog {
    by_random: HashMap<[u8;32], KeyLogEntry>,
    // notify watcher 在背景线程追加新条目
}

pub struct KeyLogEntry {
    pub client_handshake_traffic: Option<Vec<u8>>,
    pub server_handshake_traffic: Option<Vec<u8>>,
    pub client_traffic:           Vec<Vec<u8>>,  // _0, _1, _2, ... 按 KeyUpdate 顺序
    pub server_traffic:           Vec<Vec<u8>>,
    pub early_traffic:            Option<Vec<u8>>,
    pub master_secret_tls12:      Option<Vec<u8>>,
}
```

### API

```rust
impl KeyLog {
    /// 一次性加载文件全部内容
    pub fn load(path: &Path) -> anyhow::Result<Self>;

    /// 加载文件 + 后台线程监听追加（用 notify crate）
    pub fn watch(path: &Path) -> anyhow::Result<Self>;

    /// 通过 client_random 查询
    pub fn lookup(&self, client_random: &[u8;32]) -> Option<&KeyLogEntry>;
}
```

## 3. KDF 模块（TLS 1.3 key schedule）

TLS 1.3 解密流程：

```text
handshake_traffic_secret ──► HKDF-Expand-Label("key", key_len) ──► AEAD key
                       ├─► HKDF-Expand-Label("iv", 12) ─────────► AEAD IV
                       └─► HKDF-Expand-Label("traffic upd", N) ──► next traffic secret
```

实现：
```rust
pub fn hkdf_expand_label<H: digest::Digest>(
    secret: &[u8],
    label: &[u8],   // 不含 "tls13 " 前缀
    context: &[u8],
    out: &mut [u8],
) -> anyhow::Result<()>;
```

参考 RFC 8446 §7.1。

## 4. AEAD 模块

支持的 cipher suite（按市占率排序）：
1. `TLS_AES_128_GCM_SHA256`（80%+ 流量）
2. `TLS_AES_256_GCM_SHA384`
3. `TLS_CHACHA20_POLY1305_SHA256`（手机网络偏好）

API：

```rust
pub enum Aead {
    Aes128Gcm,
    Aes256Gcm,
    ChaCha20Poly1305,
}

impl Aead {
    pub fn decrypt(&self, key: &[u8], iv: &[u8;12], seq: u64,
                   aad: &[u8], ciphertext: &[u8]) -> anyhow::Result<Vec<u8>>;
}
```

`iv` 真正用于 AEAD 的 nonce 是 `iv XOR seq_as_be64_padded_to_12`（RFC 8446 §5.3）。这一步在 `decrypt` 内部做。

## 5. record 模块（TLS 1.3 record decryption）

```rust
pub struct TlsDecryptor {
    role: Role,  // Client / Server view
    aead: Aead,
    secret: Vec<u8>,  // current traffic secret
    key: Vec<u8>,
    iv: [u8; 12],
    seq: u64,
    pending_ciphertext: BytesMut,  // record reassembly buffer
}

pub enum Role { Client, Server }

impl TlsDecryptor {
    pub fn from_keylog_entry(role: Role, entry: &KeyLogEntry, suite: CipherSuite) -> Self;

    /// 喂连续的 TLS record 字节（已经过 TCP 重组），吐解密事件。
    pub fn feed(&mut self, bytes: &[u8]) -> Vec<obs_core::L7Event>;
}
```

state machine 大致：

```text
[wait_header]  ──5 bytes──►  read_length
[read_body]    ──length bytes──►  decrypt → emit
                                  on KeyUpdate frame: rotate to next traffic_secret
```

KeyUpdate 处理：当看到 handshake_type = 24 (key_update) 时，从 `KeyLogEntry::client_traffic[seq+1]` 拉新 secret，重新 derive key/iv，`seq = 0`。

## 6. 把 obs-tls 接入 obs-decode

在 `obs-decode::l7::tls_handshake.rs` 解出 `client_random` 后：

```rust
if let Some(keylog) = ctx.keylog.as_ref() {
    if let Some(entry) = keylog.lookup(&client_random) {
        ctx.tls_decryptors.insert(
            (flow.clone(), Direction::AtoB),
            TlsDecryptor::from_keylog_entry(Role::Client, entry, suite),
        );
        ctx.tls_decryptors.insert(
            (flow.clone(), Direction::BtoA),
            TlsDecryptor::from_keylog_entry(Role::Server, entry, suite),
        );
    }
}
```

之后所有这条 flow 的 TLS record（type=23 application_data）都走 decryptor，吐 `L7Event::TlsDecrypted { payload }`，下游 L7 dispatcher 再尝试 HTTP/2 解码。

## 7. TLS 1.2 路径

简化处理：
- 从 `CLIENT_RANDOM` 行拿 master_secret。
- key block 派生：`PRF(master_secret, "key expansion", server_random + client_random, key_block_len)`。
- 切出 client_write_key, server_write_key, client_write_iv, server_write_iv（GCM）/mac_keys（CBC）。

CBC + HMAC（老 cipher）不实装（生产环境基本绝迹）。只支持 GCM。

## 8. 边界情况

| 场景 | 处理 |
|---|---|
| keylog 文件不存在 | warn + 跳过 TLS 解密；handshake 仍 emit |
| client_random 不在 keylog（异步 race） | 缓冲若干 record，等 keylog 刷新后重试；超时后丢弃 + warn |
| 收到 0-RTT early_data | 用 `EARLY_TRAFFIC_SECRET`；如果 keylog 没有，跳过 |
| 收到 alert | emit `L7Event::TlsAlert`（新加 variant） |
| 中间 record 解密失败 | 该 flow 该方向标记 broken，停止后续解密 |
| 服务器证书不存在 | 不影响解密（我们靠 keylog 不靠证书） |

## 9. 安全声明

- `obs-tls` **不**做 active interception；它**只**在用户已经控制的进程上有 `SSLKEYLOGFILE` 时工作。
- README 里要写明：「If you can't get the originating process to set SSLKEYLOGFILE, you can't decrypt that traffic. This is not a TLS attack tool.」
- 不要被有人误用做 wiretapping 网关。

## 10. 测试

### 10.1 fixture

```
tests/fixtures/
├── tls13-h2/
│   ├── capture.pcap         # curl -k --http2 https://server:8443 抓的
│   ├── sslkeylog.txt        # CURL_SSLKEYLOGFILE 留下的
│   └── expected.yaml        # 解密后预期看到的 HTTP/2 PRI + GET
├── tls12-https/
│   └── ...
└── chacha20/
    └── ...
```

### 10.2 测试矩阵

| 客户端 | TLS 版本 | Cipher Suite | 应用层 |
|---|---|---|---|
| curl 8.x | 1.3 | AES_128_GCM | HTTP/2 |
| curl 8.x | 1.3 | CHACHA20 | HTTP/1.1 |
| curl 7.x | 1.2 | AES_256_GCM | HTTP/1.1 |
| Firefox latest | 1.3 | AES_128_GCM | HTTP/2 |
| Go std client | 1.3 | AES_128_GCM | HTTP/2 |

### 10.3 fuzz

`cargo fuzz` 喂随机字节给 `TlsDecryptor::feed()`；不应 panic。

## 11. Phase checklist

### P1（M2-M4）
- [ ] keylog 文件解析
- [ ] keylog 后台 watch
- [ ] HKDF-Expand-Label
- [ ] AES-128-GCM + ChaCha20-Poly1305
- [ ] TLS 1.3 record decryptor + KeyUpdate
- [ ] 3 个 fixture（curl + 1.3 + h2/h1）
- [ ] 24h fuzz

### P2
- [ ] TLS 1.2 路径
- [ ] AES-256-GCM
- [ ] 性能基准：每秒可解多少 MB TLS

### P3+
- [ ] DTLS（不太可能 P3 之前需要）
- [ ] post-quantum cipher suites（X25519MLKEM768 等）

## 12. 参考资料

- RFC 8446（TLS 1.3）— 必读
- RFC 5246（TLS 1.2）
- Wireshark `epan/dissectors/packet-tls.c` 和 `packet-tls-utils.c` — 移植起点
- NSS keylog 格式：<https://firefox-source-docs.mozilla.org/security/nss/legacy/key_log_format/index.html>
- BoringSSL 的 ssl-test-runner（生成 keylog 测试用）
