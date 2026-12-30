# Architecture

NosySnooper is a user service that does the work, a small system service that reads
input, and two front ends (a window and a command) that talk to the user service
over a local socket. A paired Android phone connects to it over the network.

```mermaid
flowchart TD
    I["/dev/input"] --> S[nosysnooper-input: system service]
    S -->|event kinds only| D[nosysnooperd: user service]
    W[Desktop window] --> D
    C[nosysnooper command] --> D
    D --> Cam[Camera]
    D --> A[Alarm]
    D --> DB[(SQLite, encrypted evidence)]
    D --> F[NosySnooper/Photos, Videos and Phones]
    D <-->|TLS, pinned certificate| P[Android app]
    D <-->|sealed messages| R[nosysnooper-relay] <--> P
```

## Modules

| File | Job |
|---|---|
| `crates/nosysnooper-core` | Types, settings, detection rules, state machine. No OS calls. |
| `crates/nosysnooper-detect` | Input devices, hotplug, the input service and its client |
| `crates/nosysnooper-camera` | Still pictures and video frames through V4L2; AVI writer |
| `crates/nosysnooper-alarm` | Tone synthesis and playback |
| `crates/nosysnooper-storage` | SQLite, encrypted evidence, delivery queue |
| `crates/nosysnooper-security` | PIN hashing, encryption, tokens |
| `crates/nosysnooper-notifications` | TLS identity, network server, relay client |
| `crates/nosysnooper-daemon` | `nosysnooperd`: engine, save folder, intruder tests (`drill.rs`), what phones report (`phones.rs`) |
| `crates/nosysnooper-cli` | The `nosysnooper` command |
| `crates/nosysnooper-relay` | Optional store-and-forward server |
| `apps/desktop` | Tauri window, tray icon, in-app manual |
| `apps/android` | Phone app |

Code that depends on the operating system is kept apart, one version for each.

| Job | Linux | Windows |
|---|---|---|
| Lock, suspend, notifications, sensors, ports, volume, shortcuts, private files | `daemon/src/platform/linux` | `daemon/src/platform/windows` |
| Service connection | Unix socket | Named pipe (`crates/nosysnooper-pipe`) |
| Input | evdev, in a separate service | Low-level hooks inside `nosysnooperd` |
| Camera | V4L2 (`camera/src/linux.rs`) | Media Foundation (`camera/src/windows.rs`) |
| Alarm playback | System players (`alarm/src/linux.rs`) | Decoded in process (`alarm/src/windows.rs`) |
| Command line and app | `platform/linux.rs` | `platform/windows.rs` |
| Packaging | `packaging/deb`, `install.sh` | `packaging/windows` (NSIS) |

## Why two services

This applies to Linux. On Windows one process does both jobs.

Reading `/dev/input` needs privilege. Adding your user to the `input` group
would let every program you run record keystrokes. Instead one small service
holds that access and passes on only that something was pressed, never what. It
opens devices only while protection is armed.

## One incident

The incident is written first. Alarm, capture and phone notification then run
separately, so a failed camera or phone blocks nothing else.

```mermaid
flowchart LR
    E[Input event] --> R{Detection rules}
    R -->|trigger| W[Write incident]
    W --> A[Alarm, if on]
    W --> C{Capture}
    C -->|photo| P[Photos/]
    C -->|video| V[Videos/]
    W --> N[Phone]
```

## States

```mermaid
stateDiagram-v2
    [*] --> Disarmed
    Disarmed --> Arming: arm
    Arming --> Armed: countdown ends
    Armed --> Triggered: activity
    Triggered --> Alerting
    Alerting --> Disarmed: disarm
    Armed --> Degraded: input lost
    Degraded --> Armed: input restored
    Armed --> Disarmed: disarm
```

The state is worked out from "is protection armed" and "is there a fault", so a
broken input service cannot show as armed. Each armed session has one activity
incident; later input is counted against it. Disarm works from every state and
ends the countdown, the alarm, pictures and any recording.

## What is watched

| Signal | Where it is read | Extra rule |
|---|---|---|
| Lid | `/proc/acpi/button/lid` | Stays awake with a `systemd-inhibit` lock until disarm or the time limit |
| Charger | `/sys/class/power_supply` | |
| Connection | Routing table and NetworkManager | Must be gone for a few seconds |
| USB | `/sys/bus/usb/devices` | Built-in parts are skipped |
| Screen cables | `/sys/class/drm` | |
| Network cable | `/sys/class/net` | |
| SD card | `/sys/block` | |
| Type-C | `/sys/class/typec` | |
| Headphones | Sound server, through `pactl` | |
| Camera view | A frame every 3 seconds (`view.rs`) | See below |

A port change must be seen twice. None of these need extra privileges.

## Camera view alert

| Step | Rule |
|---|---|
| Reference | The first frame with enough light and detail after protection becomes active |
| Blocked | Detail falls to about a third, or the picture turns black |
| Confirmed | Two frames in a row |
| Camera gone | Reported the same way, once a reference exists |
| Skipped | Camera busy in another app, or while a video is recorded |
| Too dark to tell | A warning is shown. It is watched as soon as there is a usable view |

Frames are compared in memory and discarded. Nothing is recognised.

## Arming

| Who armed | "Done" | Active sound, if on | Grace |
|---|:---:|:---:|---|
| Window, phone or command line | Yes | Yes | As set |
| Keyboard shortcut | Yes | No | At least 2 s |
| Screen lock | No | Yes | As set |
| Intruder test | No | No | Fixed |

| Lock setting | With a grace period | With none |
|---|---|---|
| Immediately | "Arming in N s", lock 1.5 s later | "Done", lock 1.5 s later |
| After the grace period | "Arming in N s", then "Done" and lock | Same as immediately |
| Off | "Arming in N s", then "Done" | "Done" |

With "Done" switched off nothing is shown and the screen locks at once. A warning
found while arming is shown as a notification, since the window is gone by then.
Disarming cancels a lock that has not happened yet. A lock made by NosySnooper
itself never arms protection again.

### Window and tray

The desktop app watches the service. When protection turns on, by any route, it
hides its window and tray icon. It can be opened again to disarm, and the icon
returns only once protection is off. A test keeps both, and refuses arming from
the window, the command line or a phone while it runs.

Detection changes nothing here: no alarm, picture or lock shows the app. If the
service stops answering, the icon is left as it was. A service that has been
restarted is inactive, so the icon then returns to show it.

## Video

Camera frames are already JPEG, so `avi.rs` wraps them in a Motion JPEG AVI
without re-encoding. The header is updated every two seconds, so a file cut off
by a power loss is still mostly readable. A part ends at 1 GB, or after 30
seconds when media is being sent to phones. The first frame
is also stored encrypted as the thumbnail.

## Volume, screen lock and tests

The system volume is read and set with `pactl`. What it was is stored before it
is changed, so it can be restored even after a crash.

The screen lock is read from GNOME once a second, only when one of the "arm when
the screen locks" switches is on. GNOME's idle time tells a lock made by hand
from one made by the idle timer.

A test from "Simulate Intruder" runs the normal engine with settings held in
memory, so the saved ones are never changed. Its incidents are flagged, hidden
from the window and command line, and deleted when it ends. While a simulated
test runs, real input is not counted.

## A phone protecting itself

The phone app can also protect the phone it runs on. It decides everything by
itself and works without a computer.

| Class in `apps/android` | Job |
|---|---|
| `Rules` | The choices, and what each trigger is called |
| `Guard` | States: off, starting, on, alarm. One incident for each session |
| `Senses` | Separates movement from vibration, and a person from a call or a notice |
| `Records` | Incidents and files in the app's private storage |
| `Pin` | Phone PIN and recovery code (PBKDF2), five tries |
| `Finger` | Turning protection off with a fingerprint, through a key Android destroys when a fingerprint is added |
| `Uploader` | Copies incidents and files to the computer, and carries on after a break |
| `GuardService` | Sensors, receivers, alarm and notice. A foreground service while protection is on |
| `FrontCamera` | Photos or 30 second video parts, with the screen on or off |
| `GuardActivity` | Countdown, "Protected", alarm and PIN, over the lock screen too |

`Rules`, `Guard`, `Senses`, `Records`, `Pin` and `Uploader` have no Android calls,
so they are tested on an ordinary Java runtime.

| Signal | Where it comes from | Not counted |
|---|---|---|
| Volume button | A media session that receives the keys, and volume changes | The app's own alarm, plugging and unplugging |
| Power button, screen on | Screen-on broadcast | Calls, and the app's own notices for 5 s |
| Movement | Accelerometer, smoothed | The first 1.5 s, vibration, slow drift |
| Out of a pocket | Proximity sensor | A phone that was not covered at the start |
| Wrong unlock | Device administrator with the "watch login" policy only | |
| SIM card | SIM state, for 3 s | Flight mode |
| Wi-Fi | Network callback, for 10 s | |

If Android ends the app, the same session goes on when it returns and the gap is
recorded. After the phone itself restarts, protection is off and that is
recorded. The build SDK does not know `foregroundServiceType`, so `manifest.py`
sets it in the compiled manifest. `stubs` holds the shape of the fingerprint
prompt for the compiler; it is not in the app.

The computer keeps phone incidents apart from its own by the `phone` field. A
phone can add only to its own incidents. It cannot change protection, settings
or incidents of the computer or of another phone. A protected phone not heard
from for three minutes is reported once.

## Phone protocol

The QR code holds the addresses, port, certificate fingerprint and a one-time
code.

| Request | Purpose |
|---|---|
| `POST /v1/pair` | Spend the code. Returns six digits to compare. |
| `GET /v1/pair?request=` | The credentials, once, after approval on the computer |
| `GET /v1/events` | Long poll for incidents and state changes |
| `GET /v1/photo?id=` | The picture, or the first frame of a video |
| `POST /v1/ack` | Delivery acknowledgement |
| `GET /v1/file?id=&index=&offset=` | A piece of a saved picture or video, only while sending media is on |
| `GET /v1/sound?id=&offset=` | A piece of the chosen alarm sound |
| `POST /v1/protect` | Arm or disarm. The PIN is required and checked like any other |
| `POST /v1/phone` | The phone's own protection, or one of its incidents |
| `POST /v1/phone/file?incident=&name=&size=&offset=` | A piece of a picture or video from the phone. The reply says how much is here |
| `POST /v1/stop_test` | Stop the test named by `id`. No PIN: it only silences a test |

The event reply also carries whether the phone alarm is on, the ID of the chosen alarm sound and the incidents
deleted on the computer (the latest 500; the relay status carries the
latest 20), so phones delete their copies. Incidents removed by the retention
period are not listed, and `keep_on_phones` leaves the copies in place.

### Telling phones apart

Each install of the phone app has a random ID, sent when pairing and never shown.
A pairing request with a known ID replaces that entry. A request with no matching
ID also replaces an entry when both the MAC address and the name match, which
covers a reinstalled app. Names alone are never used. The computer records the
address a phone connects from and reads its MAC address from the system's
neighbour table (`/proc/net/arp`), so there is none for a phone reached through
the relay. Neither address is used to authenticate a phone.

There are no other remote actions. Relay messages are AES-256-GCM sealed with a
per-phone key. An arm or disarm request sent through the relay carries the PIN
inside that seal, is obeyed once, and is refused when more than two minutes old.
The answer comes back with the sealed status. Saved files are copied over the
local network only.

### Alerts

The phone rings for an alert only while the computer's phone alarm setting is
on, as last heard, and a ringing phone stops when it is switched off. When the
service stops while armed, it sends a last alert to the phones first. A forced
power-off or a lost network gives no such alert; the phone reports lost contact
after two minutes.

## Data

SQLite in WAL mode (`schema.sql` in the storage crate). Thumbnails and original
captures are encrypted. The copies in the save folder are ordinary files so they
can be opened and shared. Files are written to a temporary name, synced and
renamed.

## Safety rules

- Capture happens only while armed, and the camera light is never bypassed.
- Desktop notifications are limited to arming (time left, "Done", warnings), a lock that failed, installing and uninstalling, and what happens to a protected phone. The last are not shown while the computer is armed.
- The phone shows a notice for as long as it is protected, and Android shows its camera sign.
- A phone cannot run commands.
- The PIN is checked by the service, so the command line cannot skip it.
- A capture or delivery is only reported as done once it has happened.

## Decisions

| Choice | Reason |
|---|---|
| Separate input service | No keylogging access for your own programs |
| Long polling, no push service | No third party sees anything |
| Motion JPEG | No encoder dependency |
| Alarm loops until stopped | Only a deliberate action ends it |

## Built with

Rust, Tauri 2, React, Vite, SQLite, rustls, and Java for Android.

## Release

The version is 1.0.0, set in `Cargo.toml`, `apps/desktop/package.json`,
`apps/desktop/src-tauri/Cargo.toml`, `apps/desktop/src-tauri/tauri.conf.json`
and `apps/android/AndroidManifest.xml`. Pushing a `v*` tag that
matches the version runs `release.yml`. It first runs the whole tests workflow,
and only then builds the phone app and the `.deb` and attaches them to the
release with the Windows setup file and a zip of the source.

| Built by | Installs under |
|---|---|
| `install.sh` | `/usr/local` |
| `packaging/build-deb.sh` | `/usr` (`NOSYSNOOPER_PREFIX` is compiled in) |

Each refuses to install over the other.

| Secret | Holds |
|---|---|
| `ANDROID_KEYSTORE_BASE64` | The phone app's signing key, as base64 text |
| `ANDROID_KEYSTORE_PASSWORD` | The password of that key |

The release stops if the secret is missing. Android refuses an update signed with
a different key, so every release must use the same one.

## Testing

`scripts/test.sh` runs everything, both in the pre-push hook and on GitHub.

| Check | Covers |
|---|---|
| Unit tests | Arming, detection and settings rules in each crate |
| `tests/e2e.py` | The real service and relay, with simulated input devices, camera and phone |
| `tests/cli.py` | The command line and uninstaller |
| `tests/matrix.py` | Every arming route against every lock, grace and notice setting |
| `tests/window.py` | The real desktop app's window and tray icon on a virtual display |
| `tests/android_protocol.py` | The phone app's networking code |
| `tests/phone_guard.py` | The phone's own protection: every trigger with every timing, alarm and camera choice, and its reports to the real service |
| `apps/desktop/test` | The screens, against replies captured from the service |

On Windows, GitHub also runs the unit tests, builds the setup file, installs it,
asks the service for its status and uninstalls it.

No test locks the real screen or shows a real notification.

## Known limits

- Anyone able to run commands as you can stop the service or delete its data.
- A changed computer address needs the phone paired again.
- No sound in videos.
