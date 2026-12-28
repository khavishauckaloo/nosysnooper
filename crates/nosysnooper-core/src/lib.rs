//! Platform-independent types, detection rules and the protection state machine.
//! Nothing here touches the OS, so a Windows or macOS port can reuse it as is.

pub mod config;
pub mod detect;
pub mod event;
pub mod incident;
pub mod state;

pub mod shortcut;
pub use config::*;
pub use detect::{Decision, Detector};
pub use event::*;
pub use incident::*;
pub use state::{ProtectionState, StateMachine};

/// Milliseconds since the Unix epoch.
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}
