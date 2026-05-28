//! `obs-tls` — TLS 1.2 / 1.3 decryption using `SSLKEYLOGFILE`.
//!
//! Workflow:
//! 1. User exports `SSLKEYLOGFILE` env var in the **traffic-generating** process
//!    (curl / Firefox / Chrome / Go HTTP client / etc. — every mainstream stack supports it).
//! 2. That process writes secrets to a file as connections happen.
//! 3. `obs-tls` watches the file and indexes secrets by `client_random`.
//! 4. When `obs-capture` + `obs-decode` see a `ClientHello`, they pull `client_random`
//!    and ask `obs-tls` for the keys. From there, we can decrypt each `record`.
//!
//! See `DESIGN.md` for the NSS keylog format and TLS 1.3 key schedule.

#![deny(rust_2018_idioms)]
#![warn(missing_docs)]

mod aead;
mod kdf;
mod keylog;
mod record;

pub use keylog::{KeyLog, KeyLogEntry};
pub use record::TlsDecryptor;
