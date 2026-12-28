//! The window and tray icon. There is no security logic here: every request is
//! forwarded to nosysnooperd, which keeps running when this process exits.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, Manager, WindowEvent};
use tauri_plugin_dialog::DialogExt;

/// /usr/local from source; the .deb build sets NOSYSNOOPER_PREFIX to /usr.
const PREFIX: &str = match option_env!("NOSYSNOOPER_PREFIX") {
    Some(p) => p,
    None => "/usr/local",
};

/// While set, losing the service is expected and the window must stay.
static UNINSTALLING: AtomicBool = AtomicBool::new(false);

fn socket_path() -> Option<PathBuf> {
    std::env::var_os("NOSYSNOOPER_RUNTIME_DIR")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("XDG_RUNTIME_DIR").map(|d| PathBuf::from(d).join("nosysnooper")))
        .map(|d| d.join("daemon.sock"))
}

fn send(request: &Value) -> Result<Value, String> {
    let offline = "The NosySnooper service is not running.";
    let mut stream = UnixStream::connect(socket_path().ok_or(offline)?).map_err(|_| offline)?;
    let err = |e: std::io::Error| e.to_string();
    stream.set_read_timeout(Some(Duration::from_secs(40))).map_err(err)?;
    stream.write_all(format!("{request}\n").as_bytes()).map_err(err)?;
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line).map_err(err)?;
    serde_json::from_str(&line).map_err(|e| e.to_string())
}

/// The service's status, or `None` if it is not answering.
fn status() -> Option<Value> {
    send(&json!({ "cmd": "status" })).ok().map(|r| r["data"].clone())
}

fn is_armed(status: &Value) -> bool {
    status["state"]["name"] != "disarmed"
}

/// The tray menu's status line, worded like the rest of the app.
fn tray_line(status: &Value) -> String {
    let left = status["grace_remaining_ms"].as_i64().unwrap_or(0);
    match status["state"]["name"].as_str().unwrap_or("") {
        "disarmed" => "Protection is inactive".into(),
        "arming" => "Protection is starting".into(),
        _ if left > 0 => format!("Protection starting in {} s", (left + 999) / 1000),
        "degraded" => "Protection is not fully active".into(),
        _ => "Protection is active".into(),
    }
}

/// Armed and not in a test, which arms protection only to try it.
fn is_guarding(status: &Value) -> bool {
    is_armed(status) && status["testing"].is_null()
}

fn set_tray(app: &AppHandle, visible: bool) {
    if let Some(t) = app.tray_by_id("main") {
        let _ = t.set_visible(visible);
    }
}

/// Armed and closed: no window, no tray icon. The service carries on, and the
/// icon comes back once protection is off or the app is opened.
fn leave_armed(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.hide();
    }
    set_tray(app, false);
}

/// What the last look at the service said, so that arming is noticed once.
static GUARDING: AtomicBool = AtomicBool::new(false);
static SEEN: AtomicBool = AtomicBool::new(false);

/// Hides the app the moment protection turns on, however it was turned on. It
/// can still be opened while armed, to disarm.
fn note_guarding(app: &AppHandle, guarding: bool) {
    let was = GUARDING.swap(guarding, Ordering::SeqCst);
    // An app opened while already armed stays open.
    if SEEN.swap(true, Ordering::SeqCst) && guarding && !was {
        let _ = app.emit("lock", ());
        leave_armed(app);
    }
}

/// The window can be open while armed, but the tray icon stays away until disarmed.
fn show(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        set_tray(app, !status().map_or_else(|| GUARDING.load(Ordering::SeqCst), |s| is_guarding(&s)));
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

/// The open shortcut: the app comes up at its PIN screen.
fn open_locked(app: &AppHandle) {
    let _ = app.emit("lock", ());
    show(app);
}

/// The arm shortcut. The service arms and says how it went; the app then gets
/// out of sight. `launched` is when this copy was started only for that.
fn arm_by_shortcut(app: AppHandle, launched: bool) {
    std::thread::spawn(move || {
        if status().is_none() {
            let _ = Command::new("systemctl").args(["--user", "start", "nosysnooperd.service"]).status();
            for _ in 0..50 {
                std::thread::sleep(Duration::from_millis(100));
                if status().is_some() {
                    break;
                }
            }
        }
        match send(&json!({ "cmd": "arm_shortcut" })) {
            Ok(r) if r["ok"] == true && r["data"]["changed"] == true => {
                let _ = app.emit("lock", ());
                GUARDING.store(true, Ordering::SeqCst);
                leave_armed(&app);
            }
            // Already armed: nothing changes.
            Ok(r) if r["ok"] == true => {}
            reply => {
                // The service reports its own refusals. This is for no service.
                if reply.is_err() {
                    let _ = Command::new("notify-send").args(["--", "Not armed: the service is not running."]).status();
                }
                if launched {
                    app.exit(0);
                }
            }
        }
    });
}

#[tauri::command(async)]
fn ipc(app: AppHandle, request: Value) -> Result<Value, String> {
    let reply = send(&request)?;
    // The Arm button: gone at once, without waiting for the next look.
    if request["cmd"] == "arm" && reply["ok"] == true {
        note_guarding(&app, true);
    }
    Ok(reply)
}

/// Answer to the "close NosySnooper?" question. While armed it can only keep running.
#[tauri::command(async)]
fn close_choice(app: AppHandle, quit: bool) -> Result<(), String> {
    let now = status();
    // Something may have armed it while the question was open.
    if now.as_ref().is_some_and(is_armed) {
        leave_armed(&app);
    } else if quit {
        let _ = Command::new("systemctl").args(["--user", "stop", "nosysnooperd.service"]).status();
        // Started some other way than systemd.
        if status().is_some() {
            let reply = send(&json!({ "cmd": "shutdown" }))?;
            if reply["ok"] != true {
                return Err(reply["error"].as_str().unwrap_or("Could not stop the service.").into());
            }
        }
        app.exit(0);
    } else if let Some(w) = app.get_webview_window("main") {
        w.hide().map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Removes NosySnooper, reporting each step. The service checks the PIN, and the
/// system asks for an administrator password before anything is deleted.
#[tauri::command(async)]
fn uninstall(app: AppHandle, pin: String, delete_data: bool) -> Result<(), String> {
    let uninstaller = format!("{PREFIX}/lib/nosysnooper/uninstall.sh");
    if !std::path::Path::new(&uninstaller).exists() {
        return Err("The uninstaller is not installed. Run packaging/uninstall.sh from the NosySnooper folder.".into());
    }
    let was_armed = status().as_ref().is_some_and(is_armed);
    let reply = send(&json!({ "cmd": "authorize_uninstall", "pin": pin }))?;
    if reply["ok"] != true {
        return Err(reply["error"].as_str().unwrap_or("Not allowed.").into());
    }
    UNINSTALLING.store(true, Ordering::SeqCst);
    let run = || -> Result<(), String> {
        let mut cmd = Command::new("sh");
        cmd.arg(&uninstaller).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
        if delete_data {
            cmd.arg("--delete-data");
        }
        let mut child = cmd.spawn().map_err(|e| e.to_string())?;
        if let Some(out) = child.stdout.take() {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                let _ = app.emit("uninstall-line", line);
            }
        }
        match child.wait() {
            Ok(s) if s.success() => Ok(()),
            _ if was_armed => Err("NosySnooper was not removed. Protection was turned off for this, so arm it again.".into()),
            _ => Err("NosySnooper was not removed. See the steps above.".into()),
        }
    };
    let result = run();
    if result.is_err() {
        UNINSTALLING.store(false, Ordering::SeqCst);
    }
    result
}

fn open_with_desktop(path: &str) -> Result<(), String> {
    let mut child = Command::new("xdg-open").arg(path).spawn().map_err(|e| format!("Could not open it: {e}"))?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// Asks the file manager to open the folder with this file selected.
fn show_in_file_manager(path: &str) -> bool {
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

/// Opens the folder of an incident's pictures or video, or the save folder.
/// `play` opens the first file itself. Only paths the service reports are used.
#[tauri::command(async)]
fn open_saved(id: Option<String>, play: bool) -> Result<(), String> {
    let reply = send(&json!({ "cmd": "open_target", "id": id }))?;
    if reply["ok"] != true {
        return Err(reply["error"].as_str().unwrap_or("Could not open it.").into());
    }
    let (folder, file) = (reply["data"]["folder"].as_str().ok_or("Nothing to open.")?, reply["data"]["file"].as_str());
    if play {
        let files = send(&json!({ "cmd": "incident_files", "id": id }))?;
        let first = files["data"].as_array().and_then(|f| f.first()).and_then(Value::as_str).ok_or("The file is no longer there.")?;
        return open_with_desktop(first);
    }
    match file {
        Some(f) if show_in_file_manager(f) => Ok(()),
        _ => open_with_desktop(folder),
    }
}

/// Opens the folder of the owner's own alarm sounds.
#[tauri::command(async)]
fn open_sounds() -> Result<(), String> {
    let reply = send(&json!({ "cmd": "sounds" }))?;
    open_with_desktop(reply["data"]["folder"].as_str().ok_or("The service is not running.")?)
}

/// A file chooser that offers only the kinds of sound that can be played.
#[tauri::command(async)]
fn pick_sound(app: AppHandle) -> Option<String> {
    let types = ["mp3", "wav", "ogg", "flac", "MP3", "WAV", "OGG", "FLAC"];
    let picked = app.dialog().file().set_title("Choose an alarm sound").add_filter("Sounds (MP3, WAV, OGG, FLAC)", &types).blocking_pick_file()?;
    picked.into_path().ok().map(|p| p.display().to_string())
}

#[tauri::command]
fn exit(app: AppHandle) {
    app.exit(0);
}

fn main() {
    let given = |flag: &str| std::env::args().any(|a| a == flag);
    let (start_in_tray, arm, open) = (given("--tray"), given("--arm"), given("--open"));
    tauri::Builder::default()
        // Opening NosySnooper again, or pressing a shortcut, reaches the running copy.
        .plugin(tauri_plugin_single_instance::init(|app, args, _| {
            let given = |flag: &str| args.iter().any(|a| a == flag);
            if given("--arm") {
                arm_by_shortcut(app.clone(), false);
            } else if given("--open") {
                open_locked(app);
            } else if !given("--tray") {
                show(app);
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![ipc, close_choice, uninstall, open_saved, open_sounds, pick_sound, exit])
        .setup(move |app| {
            let line = MenuItem::with_id(app, "status", "Checking…", false, None::<&str>)?;
            let open_item = MenuItem::with_id(app, "open", "Open NosySnooper", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Quit…", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&line, &open_item, &quit])?;
            let mut tray = TrayIconBuilder::with_id("main").menu(&menu).on_menu_event(|app, event| match event.id.as_ref() {
                "open" => show(app),
                "quit" => {
                    show(app);
                    let _ = app.emit("close-requested", status().as_ref().is_some_and(is_guarding));
                }
                _ => {}
            });
            if let Some(icon) = app.default_window_icon() {
                tray = tray.icon(icon.clone());
            }
            // A missing tray must not stop the window from opening.
            let tray = tray.build(app).map_err(|e| eprintln!("no tray icon: {e}")).ok();
            if arm {
                if let Some(t) = &tray {
                    let _ = t.set_visible(false);
                }
                arm_by_shortcut(app.handle().clone(), true);
            } else if start_in_tray {
                if let Some(t) = &tray {
                    let _ = t.set_visible(!status().as_ref().is_some_and(is_guarding));
                }
            } else if open {
                open_locked(app.handle());
            } else {
                show(app.handle());
            }

            let handle = app.handle().clone();
            std::thread::spawn(move || {
                // Opening the app starts the service if it is installed.
                // Arming stays manual.
                if status().is_none() {
                    let _ = Command::new("systemctl").args(["--user", "start", "nosysnooperd.service"]).status();
                }
                loop {
                    std::thread::sleep(Duration::from_millis(250));
                    if UNINSTALLING.load(Ordering::SeqCst) {
                        continue;
                    }
                    let now = status();
                    let text = match &now {
                        Some(s) => format!("NosySnooper: {}", tray_line(s)),
                        None => "NosySnooper: service not running".into(),
                    };
                    let _ = line.set_text(text);
                    // No answer says nothing about arming, so the icon is left
                    // as it is: a stopped or busy service must not bring it
                    // back in front of an intruder.
                    if let Some(s) = &now {
                        let guarding = is_guarding(s);
                        note_guarding(&handle, guarding);
                        set_tray(&handle, !guarding);
                    }
                }
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            let WindowEvent::CloseRequested { api, .. } = event else { return };
            api.prevent_close();
            if UNINSTALLING.load(Ordering::SeqCst) {
                return;
            }
            let app = window.app_handle().clone();
            std::thread::spawn(move || match status() {
                Some(s) => {
                    let _ = app.emit("close-requested", is_guarding(&s));
                }
                None => app.exit(0),
            });
        })
        .run(tauri::generate_context!())
        .expect("could not open the NosySnooper window");
}
