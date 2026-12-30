# Permissions

| What | Who holds it | Why |
|---|---|---|
| Read `/dev/input/event*` | `nosysnooper-input`, a dedicated system user in group `input` | Detect physical input |
| Connect to `/run/nosysnooper/input.sock` | Group `nosysnooper` (your user is added) | Receive event kinds |
| `/dev/video*` | Your desktop session, granted by Ubuntu automatically | Photos and video; checking whether it is busy (no picture, no light); the camera view alert, if on, while armed |
| Audio | Your session | Alarm, and reading and setting the system volume while it sounds |
| GNOME screen lock and idle time | `nosysnooperd` | Locking, and arming when the screen locks |
| `~/NosySnooper` or the chosen folder | `nosysnooperd` | Saving photos and videos |
| TCP 47600 on your network | `nosysnooperd` | Paired phones |
| Administrator | `install.sh`, the uninstaller and `nosysnooper-reset-pin` only | Install, uninstall, forgotten PIN |

Nothing runs as root. Any program running as you can also connect to the input
socket, and would learn *when* you type but not *what*.

`nosysnooper-reset-pin` has a polkit policy, so `pkexec` shows a normal
authentication dialog.

## Android

| Permission | When it is used |
|---|---|
| Internet, network state | Talking to the paired computer; noticing lost Wi-Fi |
| Notifications, foreground service, start at boot | Alerts, and the notice shown while protecting |
| Camera | Scanning the pairing code; the front camera after something happens to a protected phone |
| Full screen notice | Puts the PIN screen in front when the phone's own alarm sounds |
| Nearby devices | Only if **Bluetooth lost** is turned on |
| Device administrator | Only if **Wrong screen lock attempts** is turned on. It only reports wrong tries; it cannot lock or wipe |
| Fingerprint | Only if **Turn off with fingerprint** is on. Android says yes or no; the app never sees the fingerprint |
| Battery optimisation exemption | Optional |

No location, microphone, contacts or messages.

## Windows

Everything runs as the signed-in user; nothing is installed as a system service.

| What | Why |
|---|---|
| Low-level keyboard and mouse hooks | Notice input while armed. Only the kind of input is passed on, never the key |
| Camera and audio | Photos, video and the alarm |
| Named pipe limited to your account | The app and command line talk to the service |
| `%LOCALAPPDATA%\NosySnooper` and `NosySnooper` in your user folder | Data, photos and videos |
| Administrator | `reset-pin.ps1` only |
