//! The connection to the service, local time and the terminal.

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

/// End quietly when piped into something like `head`.
pub fn end_quietly_on_closed_pipe() {
    // SAFETY: restoring the default disposition.
    unsafe { libc::signal(libc::SIGPIPE, libc::SIG_DFL) };
}

/// Local date and time.
pub fn time(ms: i64) -> String {
    let t = (ms / 1000) as libc::time_t;
    // SAFETY: localtime_r fills the struct we own.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::localtime_r(&t, &mut tm) };
    format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday, tm.tm_hour, tm.tm_min, tm.tm_sec)
}

/// Start of a local day, from `YYYY-MM-DD`.
pub fn day_start(date: &str) -> Option<i64> {
    let mut p = date.split('-').map(|x| x.parse::<i32>().ok());
    let (y, m, d) = (p.next()??, p.next()??, p.next()??);
    if p.next().is_some() || !(1970..=9999).contains(&y) || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    // SAFETY: mktime reads and normalises the struct we own.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    (tm.tm_year, tm.tm_mon, tm.tm_mday, tm.tm_isdst) = (y - 1900, m - 1, d, -1);
    let t = unsafe { libc::mktime(&mut tm) };
    (tm.tm_mday == d).then_some(t as i64 * 1000)
}

fn unit_state(args: &[&str]) -> String {
    Command::new("systemctl")
        .args(args)
        .stderr(Stdio::null())
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "unknown".into())
}

/// The service, the input service and start at sign-in.
pub fn service_states() -> [String; 3] {
    [
        unit_state(&["--user", "is-active", "nosysnooperd.service"]),
        unit_state(&["is-active", "nosysnooper-input.service"]),
        unit_state(&["--user", "is-enabled", "nosysnooperd.service"]),
    ]
}

pub fn control_service(verb: &str) -> Result<(), String> {
    let ok = Command::new("systemctl").args(["--user", verb, "nosysnooperd.service"]).status().is_ok_and(|s| s.success());
    ok.then_some(()).ok_or_else(|| format!("systemctl could not {verb} nosysnooperd.service."))
}

/// Prints the service's journal. False if it could not be read.
pub fn journal(lines: usize) -> std::io::Result<bool> {
    let st = Command::new("journalctl").args(["--user", "-u", "nosysnooperd", "--no-pager", "-n", &lines.to_string()]).status()?;
    Ok(st.success())
}
