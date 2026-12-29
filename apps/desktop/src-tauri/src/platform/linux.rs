//! Ubuntu with GNOME.

use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Command, Stdio};

pub type Stream = UnixStream;

pub fn connect(socket: PathBuf) -> std::io::Result<Stream> {
    UnixStream::connect(socket)
}

pub fn runtime_dir() -> Option<PathBuf> {
    std::env::var_os("XDG_RUNTIME_DIR").map(|d| PathBuf::from(d).join("nosysnooper"))
}

fn service(action: &str) {
    let _ = Command::new("systemctl").args(["--user", action, "nosysnooperd.service"]).status();
}

pub fn start_service() {
    service("start");
}

pub fn stop_service() {
    service("stop");
}

pub fn notify(text: &str) {
    let _ = Command::new("notify-send").args(["--app-name=NosySnooper", "--icon=nosysnooper", "--", text]).status();
}

/// /usr/local from source; the .deb build sets NOSYSNOOPER_PREFIX to /usr.
const PREFIX: &str = match option_env!("NOSYSNOOPER_PREFIX") {
    Some(p) => p,
    None => "/usr/local",
};

pub fn uninstaller() -> Result<PathBuf, String> {
    let script = PathBuf::from(format!("{PREFIX}/lib/nosysnooper/uninstall.sh"));
    if !script.exists() {
        return Err("The uninstaller is not installed. Run packaging/uninstall.sh from the NosySnooper folder.".into());
    }
    Ok(script)
}

pub fn uninstall_command(script: &std::path::Path, delete_data: bool) -> Command {
    let mut command = Command::new("sh");
    command.arg(script);
    if delete_data {
        command.arg("--delete-data");
    }
    command
}

pub fn open_with_desktop(path: &str) -> Result<(), String> {
    let mut child = Command::new("xdg-open").arg(path).spawn().map_err(|e| format!("Could not open it: {e}"))?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// Asks the file manager to open the folder with this file selected.
pub fn show_in_file_manager(path: &str) -> bool {
    let uri: String = path
        .bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b"/-._~".contains(&b) { char::from(b).to_string() } else { format!("%{b:02X}") })
        .collect();
    Command::new("gdbus")
        .args(["call", "--session", "--timeout", "5", "--dest", "org.freedesktop.FileManager1", "--object-path", "/org/freedesktop/FileManager1"])
        .args(["--method", "org.freedesktop.FileManager1.ShowItems", &format!("['file://{uri}']"), ""])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}
