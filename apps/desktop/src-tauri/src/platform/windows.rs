//! Windows 10 and 11.

use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};

pub type Stream = nosysnooper_pipe::Stream;

/// CREATE_NO_WINDOW and DETACHED_PROCESS.
const HIDDEN: u32 = 0x0800_0000;
const DETACHED: u32 = 0x0000_0008;

/// The pipe's name comes from the user, not from the folder.
pub fn connect(_socket: PathBuf) -> std::io::Result<Stream> {
    nosysnooper_pipe::connect()
}

pub fn runtime_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("NosySnooper").join("run"))
}

/// A file installed beside this program.
fn beside(name: &str) -> Option<PathBuf> {
    Some(std::env::current_exe().ok()?.with_file_name(name))
}

pub fn start_service() {
    if let Some(service) = beside("nosysnooperd.exe") {
        let _ = Command::new(service).creation_flags(DETACHED).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
    }
}

/// The service is then asked to stop through its own connection.
pub fn stop_service() {}

/// For the one message the service cannot send itself, because it is not running.
pub fn notify(text: &str) {
    if let Some(service) = beside("nosysnooperd.exe") {
        let _ = Command::new(service).arg("--notify").arg(text).creation_flags(HIDDEN).status();
    }
}

pub fn uninstaller() -> Result<PathBuf, String> {
    beside("uninstall.ps1").filter(|p| p.exists()).ok_or_else(|| "The uninstaller is not installed. Remove NosySnooper from Windows Settings, Apps.".into())
}

pub fn uninstall_command(script: &std::path::Path, delete_data: bool) -> Command {
    let mut command = Command::new("powershell.exe");
    command.creation_flags(HIDDEN).args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"]).arg(script).arg("-FromApp");
    if delete_data {
        command.arg("-DeleteData");
    }
    command
}

pub fn open_with_desktop(path: &str) -> Result<(), String> {
    // Explorer opens a folder, or a file with the program chosen for it.
    Command::new("explorer.exe").arg(path).spawn().map(drop).map_err(|e| format!("Could not open it: {e}"))
}

/// Opens the folder with this file selected.
pub fn show_in_file_manager(path: &str) -> bool {
    // Explorer reads its own command line, so the quotes go round the path only.
    Command::new("explorer.exe").raw_arg(format!("/select,\"{path}\"")).spawn().is_ok()
}
