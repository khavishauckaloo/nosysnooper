//! The connection to the service, local time and the terminal.

use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToFileTime, SystemTimeToTzSpecificLocalTime, TzSpecificLocalTimeToSystemTime};

pub type Stream = nosysnooper_pipe::Stream;

/// The pipe's name comes from the user, not from the folder.
pub fn connect(_socket: PathBuf) -> std::io::Result<Stream> {
    nosysnooper_pipe::connect()
}

pub fn runtime_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("NosySnooper").join("run"))
}

/// Windows ends a closed pipe with an error, which is handled where it happens.
pub fn end_quietly_on_closed_pipe() {}

/// Milliseconds from 1601 to 1970.
const EPOCH: i64 = 11_644_473_600_000;

/// Local date and time.
pub fn time(ms: i64) -> String {
    let ticks = (ms + EPOCH).max(0) as u64 * 10_000;
    let file = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    let (mut utc, mut t) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    // SAFETY: valid structures to read and fill in.
    unsafe {
        if FileTimeToSystemTime(&file, &mut utc).is_ok() && SystemTimeToTzSpecificLocalTime(None, &utc, &mut t).is_err() {
            t = utc;
        }
    }
    format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}

/// Start of a local day, from `YYYY-MM-DD`.
pub fn day_start(date: &str) -> Option<i64> {
    let mut p = date.split('-').map(|x| x.parse::<u16>().ok());
    let (y, m, d) = (p.next()??, p.next()??, p.next()??);
    if p.next().is_some() || !(1970..=9999).contains(&y) {
        return None;
    }
    let local = SYSTEMTIME { wYear: y, wMonth: m, wDay: d, ..Default::default() };
    let (mut utc, mut file) = (SYSTEMTIME::default(), FILETIME::default());
    // SAFETY: valid structures. A date that does not exist is refused.
    unsafe {
        TzSpecificLocalTimeToSystemTime(None, &local, &mut utc).ok()?;
        SystemTimeToFileTime(&utc, &mut file).ok()?;
    }
    let ticks = u64::from(file.dwHighDateTime) << 32 | u64::from(file.dwLowDateTime);
    Some((ticks / 10_000) as i64 - EPOCH)
}

/// Whether a copy of the service answers.
fn running() -> bool {
    nosysnooper_pipe::connect().is_ok()
}

/// The service, the input service and start at sign-in.
pub fn service_states() -> [String; 3] {
    let at_sign_in = Command::new("reg")
        .args(["query", r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run", "/v", "NosySnooper"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    [
        if running() { "active" } else { "inactive" }.into(),
        "part of the service".into(),
        if at_sign_in { "enabled" } else { "disabled" }.into(),
    ]
}

fn start() -> Result<(), String> {
    if running() {
        return Ok(());
    }
    let service = std::env::current_exe().map_err(|e| e.to_string())?.with_file_name("nosysnooperd.exe");
    // DETACHED_PROCESS, so it outlives this window.
    Command::new(service).creation_flags(0x0000_0008).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|e| format!("The service could not be started: {e}"))?;
    Ok(())
}

fn stop() -> Result<(), String> {
    if !running() {
        return Ok(());
    }
    let mut pipe = nosysnooper_pipe::connect().map_err(|e| e.to_string())?;
    std::io::Write::write_all(&mut pipe, b"{\"cmd\":\"shutdown\"}\n").map_err(|e| e.to_string())?;
    let mut reply = String::new();
    std::io::BufRead::read_line(&mut std::io::BufReader::new(pipe), &mut reply).map_err(|e| e.to_string())?;
    if !reply.contains("\"ok\":true") {
        return Err("The service would not stop.".into());
    }
    for _ in 0..50 {
        if !running() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    Ok(())
}

pub fn control_service(verb: &str) -> Result<(), String> {
    match verb {
        "start" => start(),
        "stop" => stop(),
        _ => stop().and_then(|()| start()),
    }
}

/// Windows has no journal for user programs; the app's own log is shown without it.
pub fn journal(_lines: usize) -> std::io::Result<bool> {
    eprintln!("There is no system journal for NosySnooper on Windows. Run `nosysnooper logs` without --journal.");
    Ok(false)
}
