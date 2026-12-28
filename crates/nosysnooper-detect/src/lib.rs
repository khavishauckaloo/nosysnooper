//! Linux input detection through evdev.
//!
//! `service` runs with access to /dev/input and publishes coarse events on a
//! Unix socket. `client` is what the unprivileged daemon uses to read them.

pub mod client;
pub mod evdev_source;
pub mod service;

pub const PROTOCOL_VERSION: u32 = 1;
pub const DEFAULT_SOCKET: &str = "/run/nosysnooper/input.sock";
