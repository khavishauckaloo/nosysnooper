//! Input detection.
//!
//! `client` is what the service uses on every system. On Linux, `service` runs
//! with access to /dev/input and publishes coarse events on a Unix socket. On
//! Windows the events are read inside the user's own session.

#[cfg(target_os = "linux")]
pub mod client;
#[cfg(target_os = "linux")]
pub mod evdev_source;
#[cfg(target_os = "linux")]
pub mod service;

#[cfg(windows)]
#[path = "windows.rs"]
pub mod client;

pub const PROTOCOL_VERSION: u32 = 1;
pub const DEFAULT_SOCKET: &str = "/run/nosysnooper/input.sock";
