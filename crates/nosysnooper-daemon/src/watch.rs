//! The lid, the charger and the network, read while protection is on.
//!
//! Each reading is `None` when this computer cannot tell, so a missing sensor
//! is never reported as a change.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use nosysnooper_core::Port;
use std::time::{Duration, Instant};

#[cfg(feature = "test-hooks")]
fn hooked(name: &str) -> Option<Option<bool>> {
    let dir = std::env::var_os("NOSYSNOOPER_TEST_SYS")?;
    Some(std::fs::read_to_string(std::path::Path::new(&dir).join(name)).ok().map(|v| v.trim() == "1"))
}

fn output(cmd: &str, args: &[&str]) -> Option<String> {
    let o = Command::new(cmd).args(args).stderr(Stdio::null()).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).trim().to_string())
}

pub fn lid_closed() -> Option<bool> {
    #[cfg(feature = "test-hooks")]
    if let Some(v) = hooked("lid") {
        return v;
    }
    for lid in std::fs::read_dir("/proc/acpi/button/lid").into_iter().flatten().flatten() {
        if let Ok(s) = std::fs::read_to_string(lid.path().join("state")) {
            return Some(s.contains("closed"));
        }
    }
    None
}

/// What is plugged into one kind of port, keyed by an identity, with a name.
/// `None` when this computer cannot tell, so nothing is ever reported for it.
pub type Plugged = std::collections::BTreeMap<String, String>;

pub fn port(port: Port) -> Option<Plugged> {
    #[cfg(feature = "test-hooks")]
    if let Some(dir) = std::env::var_os("NOSYSNOOPER_TEST_SYS") {
        let list = std::fs::read_to_string(std::path::Path::new(&dir).join(port.id())).ok()?;
        return Some(list.lines().filter_map(|l| l.split_once(' ')).map(|(id, name)| (id.into(), name.into())).collect());
    }
    let sys = Path::new("/sys");
    match port {
        Port::Usb => usb(sys),
        Port::Display => display(sys),
        Port::Headphones => headphones(&sinks()?),
        Port::Cable => cable(sys),
        Port::SdCard => sd_card(sys),
        Port::TypeC => type_c(sys),
    }
}

fn attr(dir: &Path, file: &str) -> String {
    std::fs::read_to_string(dir.join(file)).unwrap_or_default().trim().to_string()
}

/// The entries of a folder as (name, path). Empty if it is not there.
fn entries(dir: PathBuf) -> Vec<(String, PathBuf)> {
    std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| (e.file_name().to_string_lossy().into_owned(), e.path())).collect()
}

/// Devices on a USB port, by an identity that changes when one is taken out
/// and put back. Built-in parts are left out.
fn usb(sys: &Path) -> Option<Plugged> {
    let root = sys.join("bus/usb/devices");
    if !root.is_dir() {
        return None;
    }
    let mut found = Plugged::new();
    for (port, dir) in entries(root) {
        // Interfaces have a colon; "usb1" and the like are the computer's own.
        if port.contains(':') || port.starts_with("usb") {
            continue;
        }
        let (vendor, product) = (attr(&dir, "idVendor"), attr(&dir, "idProduct"));
        if vendor.is_empty() || attr(&dir, "removable") == "fixed" {
            continue;
        }
        let name = match attr(&dir, "product") {
            n if n.is_empty() => format!("{vendor}:{product}"),
            n => n.chars().take(60).collect(),
        };
        found.insert(format!("{port}:{vendor}:{product}:{}", attr(&dir, "devnum")), name);
    }
    Some(found)
}

/// Screens on a socket. The laptop's own panel is not one.
fn display(sys: &Path) -> Option<Plugged> {
    let mut sockets = 0;
    let mut found = Plugged::new();
    for (name, dir) in entries(sys.join("class/drm")) {
        // "card1-HDMI-A-1" is a socket; "card1" is the adapter itself.
        let Some((_, socket)) = name.split_once('-').filter(|_| name.starts_with("card")) else { continue };
        if ["eDP", "LVDS", "DSI", "Writeback", "Virtual"].iter().any(|k| socket.starts_with(k)) {
            continue;
        }
        sockets += 1;
        if attr(&dir, "status") == "connected" {
            found.insert(socket.to_string(), socket.to_string());
        }
    }
    (sockets > 0).then_some(found)
}

/// The sound server's outputs, in English whatever the desktop's language.
fn sinks() -> Option<serde_json::Value> {
    let o = Command::new("pactl").args(["-f", "json", "list", "sinks"]).env("LC_ALL", "C.UTF-8").stderr(Stdio::null()).output().ok()?;
    o.status.success().then(|| serde_json::from_slice(&o.stdout).ok())?
}

/// The headphone or headset socket. USB and Bluetooth sets are not sockets.
fn headphones(sinks: &serde_json::Value) -> Option<Plugged> {
    let mut can_tell = false;
    let mut found = Plugged::new();
    for sink in sinks.as_array()? {
        let card = sink["name"].as_str().unwrap_or_default();
        if card.contains("usb") || card.starts_with("bluez") {
            continue;
        }
        for p in sink["ports"].as_array().into_iter().flatten() {
            let text = |k: &str| p[k].as_str().unwrap_or_default().to_ascii_lowercase();
            if !["name", "type"].iter().any(|k| text(k).contains("headphone") || text(k).contains("headset")) {
                continue;
            }
            match text("availability").as_str() {
                "available" => found.insert("jack".into(), "headphone socket".into()),
                "not available" => None,
                _ => continue,
            };
            can_tell = true;
        }
    }
    can_tell.then_some(found)
}

/// Wired network sockets with a live cable in them.
fn cable(sys: &Path) -> Option<Plugged> {
    let mut sockets = 0;
    let mut found = Plugged::new();
    for (name, dir) in entries(sys.join("class/net")) {
        // Real hardware of the wired kind: not Wi-Fi, loopback or virtual.
        if attr(&dir, "type") != "1" || !dir.join("device").exists() || dir.join("wireless").exists() || dir.join("phy80211").exists() {
            continue;
        }
        sockets += 1;
        if attr(&dir, "carrier") == "1" {
            found.insert(name.clone(), name);
        }
    }
    (sockets > 0).then_some(found)
}

/// SD cards, in a built-in slot or in a card reader.
fn sd_card(sys: &Path) -> Option<Plugged> {
    let mut slot = !entries(sys.join("class/mmc_host")).is_empty();
    let mut found = Plugged::new();
    for (name, dir) in entries(sys.join("block")) {
        let device = dir.join("device");
        if name.starts_with("mmcblk") {
            // "MMC" is storage soldered to the board.
            if attr(&device, "type") == "SD" {
                found.insert(format!("{name}:{}", attr(&device, "cid")), "SD card".into());
            }
        } else if name.starts_with("sd") && attr(&dir, "removable") == "1" {
            let model = attr(&device, "model").to_ascii_lowercase();
            if ["card", "reader", "sd/mmc", "sdmmc", "sd/ms"].iter().any(|k| model.contains(k)) {
                slot = true;
                // An empty reader has no size.
                if !matches!(attr(&dir, "size").as_str(), "" | "0") {
                    found.insert(format!("{name}:{}", attr(&dir, "size")), "card in a reader".into());
                }
            }
        }
    }
    slot.then_some(found)
}

/// Type-C sockets the computer reports on. Many computers report none.
fn type_c(sys: &Path) -> Option<Plugged> {
    let all = entries(sys.join("class/typec"));
    let sockets: Vec<&String> = all.iter().map(|(n, _)| n).filter(|n| n.starts_with("port") && !n.contains('-')).collect();
    let found = sockets
        .iter()
        .filter(|s| all.iter().any(|(n, _)| *n == format!("{s}-partner")))
        .map(|s| (s.to_string(), format!("Type-C {s}")))
        .collect();
    (!sockets.is_empty()).then_some(found)
}

/// Whether external power is connected.
pub fn plugged() -> Option<bool> {
    #[cfg(feature = "test-hooks")]
    if let Some(v) = hooked("power") {
        return v;
    }
    let (mut mains, mut usb) = (Vec::new(), Vec::new());
    for s in std::fs::read_dir("/sys/class/power_supply").into_iter().flatten().flatten() {
        let read = |f: &str| std::fs::read_to_string(s.path().join(f)).unwrap_or_default().trim().to_string();
        // A mouse or headset battery is not this computer's charger.
        if read("scope") == "Device" {
            continue;
        }
        let online = read("online") == "1";
        match read("type").as_str() {
            "Mains" => mains.push(online),
            "USB" => usb.push(online),
            _ => {}
        }
    }
    let found = if mains.is_empty() { usb } else { mains };
    (!found.is_empty()).then(|| found.contains(&true))
}

/// The computer's own battery, in percent.
pub fn battery() -> Option<u32> {
    #[cfg(feature = "test-hooks")]
    if let Some(dir) = std::env::var_os("NOSYSNOOPER_TEST_SYS") {
        return std::fs::read_to_string(std::path::Path::new(&dir).join("battery")).ok()?.trim().parse().ok();
    }
    std::fs::read_dir("/sys/class/power_supply").into_iter().flatten().flatten().find_map(|s| {
        let read = |f: &str| std::fs::read_to_string(s.path().join(f)).unwrap_or_default().trim().to_string();
        (read("type") == "Battery" && read("scope") != "Device").then(|| read("capacity").parse().ok())?
    })
}

/// The hardware address the local network gives for an address, if it is known.
pub fn mac_of(ip: &str) -> Option<String> {
    #[cfg(feature = "test-hooks")]
    let table = match std::env::var_os("NOSYSNOOPER_TEST_SYS") {
        Some(dir) => std::fs::read_to_string(std::path::Path::new(&dir).join("arp")).ok()?,
        None => std::fs::read_to_string("/proc/net/arp").ok()?,
    };
    #[cfg(not(feature = "test-hooks"))]
    let table = std::fs::read_to_string("/proc/net/arp").ok()?;
    table.lines().find_map(|line| {
        // Address, hardware type, flags, hardware address, mask, device.
        let f: Vec<&str> = line.split_whitespace().collect();
        (f.len() > 3 && f[0] == ip && f[3] != "00:00:00:00:00:00").then(|| f[3].to_ascii_uppercase())
    })
}

fn has_default_route() -> bool {
    let v4 = std::fs::read_to_string("/proc/net/route").unwrap_or_default();
    let v6 = std::fs::read_to_string("/proc/net/ipv6_route").unwrap_or_default();
    v4.lines().skip(1).any(|l| l.split_whitespace().nth(1) == Some("00000000"))
        || v6.lines().any(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            f.len() == 10 && f[0].bytes().all(|b| b == b'0') && f[1] == "00" && f[9] != "lo"
        })
}

/// A network to leave by and, where NetworkManager can say, internet behind it.
pub fn online() -> bool {
    #[cfg(feature = "test-hooks")]
    if let Some(v) = hooked("online") {
        return v.unwrap_or(true);
    }
    if !has_default_route() {
        return false;
    }
    !matches!(output("nmcli", &["networking", "connectivity", "check"]).as_deref(), Some("none" | "limited" | "portal"))
}

/// Holds off suspending for as long as it lives.
pub struct Awake(Child);

impl Awake {
    pub fn hold(what: &str) -> Result<Self, String> {
        let mut child = Command::new("systemd-inhibit")
            .arg(format!("--what={what}"))
            .args(["--mode=block", "--who=NosySnooper", "--why=Protection is on", "cat"])
            // `cat` ends when this pipe closes, including if the service dies.
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| e.to_string())?;
        std::thread::sleep(Duration::from_millis(300));
        match child.try_wait() {
            Ok(None) => Ok(Self(child)),
            _ => Err("the system refused".into()),
        }
    }
}

impl Drop for Awake {
    fn drop(&mut self) {
        drop(self.0.stdin.take());
        let end = Instant::now() + Duration::from_secs(1);
        while Instant::now() < end {
            if !matches!(self.0.try_wait(), Ok(None)) {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A made-up /sys.
    fn sys(name: &str, files: &[(&str, &str)]) -> PathBuf {
        let root = std::env::temp_dir().join(format!("nosysnooper-sys-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for (path, text) in files {
            let file = root.join(path);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        }
        root
    }

    fn names(p: Option<Plugged>) -> Option<Vec<String>> {
        p.map(|m| m.into_values().collect())
    }

    #[test]
    fn built_in_usb_parts_are_left_out() {
        let s = sys("usb", &[("bus/usb/devices/usb1/idVendor", "1d6b"), ("bus/usb/devices/1-1/idVendor", "0781"), ("bus/usb/devices/1-1/product", "Stick"),
            ("bus/usb/devices/1-5/idVendor", "04f2"), ("bus/usb/devices/1-5/removable", "fixed"), ("bus/usb/devices/1-1:1.0/idVendor", "x")]);
        assert_eq!(names(usb(&s)), Some(vec!["Stick".to_string()]));
    }

    #[test]
    fn only_external_screens_count() {
        let s = sys("drm", &[("class/drm/card1/dev", ""), ("class/drm/card1-eDP-1/status", "connected"), ("class/drm/card1-HDMI-A-1/status", "connected"),
            ("class/drm/card1-DP-1/status", "disconnected")]);
        assert_eq!(names(display(&s)), Some(vec!["HDMI-A-1".to_string()]));
        assert_eq!(display(&sys("drm-none", &[("class/drm/card1-eDP-1/status", "connected")])), None);
    }

    #[test]
    fn the_headphone_socket_is_read_from_the_sound_server() {
        let sink = |name: &str, availability: &str| serde_json::json!([{ "name": name, "ports": [
            { "name": "analog-output-speaker", "type": "Speaker", "availability": "availability unknown" },
            { "name": "analog-output-headphones", "type": "Headphones", "availability": availability } ] }]);
        assert_eq!(headphones(&sink("alsa_output.pci", "available")).map(|p| p.len()), Some(1));
        assert_eq!(headphones(&sink("alsa_output.pci", "not available")).map(|p| p.len()), Some(0));
        assert_eq!(headphones(&sink("alsa_output.pci", "availability unknown")), None);
        assert_eq!(headphones(&sink("alsa_output.usb-headset", "available")), None);
    }

    #[test]
    fn only_wired_network_sockets_count() {
        let s = sys("net", &[("class/net/lo/type", "772"), ("class/net/wlan0/type", "1"), ("class/net/wlan0/device/x", ""), ("class/net/wlan0/wireless/x", ""),
            ("class/net/wlan0/carrier", "1"), ("class/net/docker0/type", "1"), ("class/net/docker0/carrier", "1"),
            ("class/net/enp2s0/type", "1"), ("class/net/enp2s0/device/x", ""), ("class/net/enp2s0/carrier", "1")]);
        assert_eq!(names(cable(&s)), Some(vec!["enp2s0".to_string()]));
    }

    #[test]
    fn sd_cards_but_not_built_in_storage_or_usb_sticks() {
        let s = sys("sd", &[("class/mmc_host/mmc0/x", ""), ("block/mmcblk0/device/type", "MMC"), ("block/mmcblk1/device/type", "SD"),
            ("block/sda/removable", "1"), ("block/sda/size", "100"), ("block/sda/device/model", "Cruzer Blade"),
            ("block/sdb/removable", "1"), ("block/sdb/size", "0"), ("block/sdb/device/model", "Card Reader")]);
        assert_eq!(names(sd_card(&s)), Some(vec!["SD card".to_string()]));
        assert_eq!(sd_card(&sys("sd-none", &[("block/sda/removable", "0")])), None);
    }

    #[test]
    fn type_c_only_where_the_computer_reports_it() {
        let s = sys("typec", &[("class/typec/port0/x", ""), ("class/typec/port1/x", ""), ("class/typec/port0-partner/x", "")]);
        assert_eq!(names(type_c(&s)), Some(vec!["Type-C port0".to_string()]));
        assert_eq!(type_c(&sys("typec-none", &[("class/x", "")])), None);
    }
}
