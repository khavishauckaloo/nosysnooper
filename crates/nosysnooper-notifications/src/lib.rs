//! Talking to paired phones: a pinned-TLS server on the local network and an
//! end-to-end encrypted client for the optional relay.

pub mod http;
pub mod lan;
pub mod relay;
pub mod tls;
