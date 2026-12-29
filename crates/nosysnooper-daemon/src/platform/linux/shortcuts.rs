//! The two keyboard shortcuts, registered as GNOME custom shortcuts so that
//! they work while the app is closed. Only NosySnooper's own entries are written.

use std::process::{Command, Stdio};
use nosysnooper_core::{shortcut, Config};

const MEDIA: &str = "org.gnome.settings-daemon.plugins.media-keys";
const BASE: &str = "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/";
const SYSTEM: &[&str] = &["org.gnome.desktop.wm.keybindings", "org.gnome.shell.keybindings", "org.gnome.mutter.keybindings", MEDIA];

fn gsettings(args: &[&str]) -> Option<String> {
    #[cfg(feature = "test-hooks")]
    let program = std::env::var_os("NOSYSNOOPER_TEST_GSETTINGS")?;
    #[cfg(not(feature = "test-hooks"))]
    let program = "gsettings";
    let o = Command::new(program).args(args).stderr(Stdio::null()).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).into_owned())
}

/// The quoted strings in a printed value such as `['a', 'b']`.
fn strings(value: &str) -> Vec<String> {
    value.split('\'').skip(1).step_by(2).map(String::from).collect()
}

fn custom_paths() -> Option<Vec<String>> {
    gsettings(&["get", MEDIA, "custom-keybindings"]).map(|v| strings(&v))
}

fn custom(path: &str) -> String {
    format!("{MEDIA}.custom-keybinding:{path}")
}

pub fn available() -> bool {
    custom_paths().is_some()
}

/// What else on this desktop already answers to a shortcut.
pub fn taken(binding: &str) -> Option<String> {
    let wanted = shortcut::canonical(binding)?;
    let same = |v: &str| strings(v).iter().any(|s| shortcut::canonical(s).as_ref() == Some(&wanted));
    for schema in SYSTEM {
        for line in gsettings(&["list-recursively", schema]).unwrap_or_default().lines() {
            let mut parts = line.splitn(3, ' ');
            if let (Some(_), Some(key), Some(value)) = (parts.next(), parts.next(), parts.next()) {
                if key != "custom-keybindings" && same(value) {
                    return Some(key.replace('-', " "));
                }
            }
        }
    }
    let other = custom_paths()?.into_iter().filter(|p| !p.starts_with(&format!("{BASE}nosysnooper-")));
    for path in other {
        if gsettings(&["get", &custom(&path), "binding"]).is_some_and(|v| same(&v)) {
            return Some("one of your own shortcuts".into());
        }
    }
    None
}

/// Writes both shortcuts. One already used elsewhere is left unset.
/// Where the programs are installed: /usr for the .deb, /usr/local from source.
const PREFIX: &str = match option_env!("NOSYSNOOPER_PREFIX") {
    Some(p) => p,
    None => "/usr/local",
};

pub fn apply(cfg: &Config) {
    let Some(mut paths) = custom_paths() else { return };
    let app = format!("{PREFIX}/bin/nosysnooper-desktop");
    let ours = [
        ("open", "Open NosySnooper", format!("{app} --open"), &cfg.open_shortcut),
        ("arm", "Arm NosySnooper", format!("{app} --arm"), &cfg.arm_shortcut),
    ];
    for (id, name, command, binding) in ours {
        let path = format!("{BASE}nosysnooper-{id}/");
        let binding = if taken(binding).is_some() { "" } else { binding.as_str() };
        let schema = custom(&path);
        // Quoted, so that they are read as strings whatever they hold.
        for (key, value) in [("name", name), ("command", command.as_str()), ("binding", binding)] {
            gsettings(&["set", &schema, key, &format!("'{value}'")]);
        }
        if !paths.contains(&path) {
            paths.push(path);
        }
    }
    let list = paths.iter().map(|p| format!("'{p}'")).collect::<Vec<_>>().join(", ");
    gsettings(&["set", MEDIA, "custom-keybindings", &format!("[{list}]")]);
}
