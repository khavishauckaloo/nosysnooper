//! Everything the window and tray ask of the operating system.
//! Each system has its own folder offering the same functions.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::*;

#[cfg(not(target_os = "linux"))]
compile_error!("NosySnooper is not yet available for this operating system.");
