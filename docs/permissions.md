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

Android: internet, notifications, a foreground service, start at boot, and an
optional exemption from battery optimisation. The camera is used only while
scanning the pairing code. No location access.

## Windows

Everything runs as the signed-in user; nothing is installed as a system service.

| What | Why |
|---|---|
| Low-level keyboard and mouse hooks | Notice input while armed. Only the kind of input is passed on, never the key |
| Camera and audio | Photos, video and the alarm |
| Named pipe limited to your account | The app and command line talk to the service |
| `%LOCALAPPDATA%\NosySnooper` and `NosySnooper` in your user folder | Data, photos and videos |
| Administrator | `reset-pin.ps1` only |
