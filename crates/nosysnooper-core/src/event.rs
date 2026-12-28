use serde::{Deserialize, Serialize};

/// What happened. Deliberately coarse: key codes and pointer positions never
/// leave the input service.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    Key,
    Click,
    Motion,
    Scroll,
    Touch,
    DeviceAdded,
    DeviceRemoved,
    LidClosed,
    ChargerUnplugged,
    UsbPlugged,
    UsbUnplugged,
    DisplayPlugged,
    DisplayUnplugged,
    HeadphonesPlugged,
    HeadphonesUnplugged,
    CablePlugged,
    CableUnplugged,
    SdCardPlugged,
    SdCardUnplugged,
    TypeCPlugged,
    TypeCUnplugged,
    ConnectionLost,
    CameraBlocked,
}

/// A kind of socket that something can be plugged into or pulled out of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Port {
    Usb,
    Display,
    Headphones,
    Cable,
    SdCard,
    TypeC,
}

impl Port {
    pub const ALL: [Port; 6] = [Port::Usb, Port::Display, Port::Headphones, Port::Cable, Port::SdCard, Port::TypeC];

    pub fn id(self) -> &'static str {
        match self {
            Port::Usb => "usb",
            Port::Display => "display",
            Port::Headphones => "headphones",
            Port::Cable => "cable",
            Port::SdCard => "sd_card",
            Port::TypeC => "type_c",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Port::Usb => "USB device",
            Port::Display => "Screen cable",
            Port::Headphones => "Headphones",
            Port::Cable => "Network cable",
            Port::SdCard => "SD card",
            Port::TypeC => "Type-C device",
        }
    }

    pub fn event(self, plugged: bool) -> EventKind {
        match (self, plugged) {
            (Port::Usb, true) => EventKind::UsbPlugged,
            (Port::Usb, false) => EventKind::UsbUnplugged,
            (Port::Display, true) => EventKind::DisplayPlugged,
            (Port::Display, false) => EventKind::DisplayUnplugged,
            (Port::Headphones, true) => EventKind::HeadphonesPlugged,
            (Port::Headphones, false) => EventKind::HeadphonesUnplugged,
            (Port::Cable, true) => EventKind::CablePlugged,
            (Port::Cable, false) => EventKind::CableUnplugged,
            (Port::SdCard, true) => EventKind::SdCardPlugged,
            (Port::SdCard, false) => EventKind::SdCardUnplugged,
            (Port::TypeC, true) => EventKind::TypeCPlugged,
            (Port::TypeC, false) => EventKind::TypeCUnplugged,
        }
    }
}

impl EventKind {
    /// The port and direction, for events about one.
    pub fn port(self) -> Option<(Port, bool)> {
        Port::ALL.into_iter().flat_map(|p| [(p, true), (p, false)]).find(|(p, on)| p.event(*on) == self)
    }
}

/// What kind of hardware produced an event.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Keyboard,
    Mouse,
    Touchpad,
    Touchscreen,
    Tablet,
    #[default]
    Other,
}

impl Source {
    pub fn as_str(self) -> &'static str {
        match self {
            Source::Keyboard => "keyboard",
            Source::Mouse => "mouse",
            Source::Touchpad => "touchpad",
            Source::Touchscreen => "touchscreen",
            Source::Tablet => "tablet",
            Source::Other => "other",
        }
    }

    /// Best guess from the device name and what it did, for events and stored
    /// incidents that carry no source.
    pub fn guess(device: &str, trigger: &str) -> Self {
        let n = device.to_ascii_lowercase();
        if n.contains("touchpad") || n.contains("trackpad") {
            Source::Touchpad
        } else if n.contains("touchscreen") || n.contains("touch screen") {
            Source::Touchscreen
        } else if trigger == "key" || n.contains("keyboard") {
            Source::Keyboard
        } else if matches!(trigger, "click" | "motion" | "scroll") || n.contains("mouse") {
            Source::Mouse
        } else {
            Source::Other
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct InputEvent {
    pub kind: EventKind,
    /// Device name as reported by the kernel.
    pub device: String,
    /// Created through uinput, so produced by software rather than hardware.
    #[serde(default)]
    pub synthetic: bool,
    /// Relative movement size for motion events, 0 otherwise.
    #[serde(default)]
    pub magnitude: u32,
    #[serde(default)]
    pub source: Source,
}

/// Messages from the input service to the daemon, one JSON object per line.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum InputMessage {
    Hello { version: u32, devices: usize, error: Option<String> },
    Devices { count: usize },
    Input(InputEvent),
}
