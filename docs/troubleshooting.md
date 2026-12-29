# Troubleshooting

| Problem | What to do |
|---|---|
| No permission to use the input service | Run `groups`; if `nosysnooper` is missing, `sudo usermod -aG nosysnooper $USER`, then log out and in. |
| The input service is not running | `systemctl status nosysnooper-input` and `journalctl -u nosysnooper-input`. |
| Window says "Not protected | `systemctl --user status nosysnooperd` and `journalctl --user -u nosysnooperd`. |
| No photo | `ls -l /dev/video*`, close video apps, then "Test now". |
| Phone cannot pair | Same Wi-Fi, no guest isolation, port 47600 allowed through the firewall, Local network access on. |
| Phone alerts arrive late | Allow background delivery in the app; some makers also need the app excluded from their own battery saver. |
| No phone alarm in Do Not Disturb | It uses the alarm stream, which most Do Not Disturb settings allow. Check that alarms are permitted. |
| Remote desktop or automation does not trigger | By design: NosySnooper watches hardware. Input injected by the compositor never reaches evdev, and uinput devices are ignored unless you turn that option off. |
| Video is damaged or will not open | Some webcams omit JPEG tables. Please report the camera model. |
| No tray icon on GNOME | Ubuntu's "AppIndicators" extension must be on. The icon is hidden on purpose while protection is on. |
| A keyboard shortcut does nothing | Shortcuts need GNOME. Open Settings, Keyboard shortcuts: it says if another shortcut already uses the same keys. |
| Phone shows the old state | Update the phone app, and check it is on the same network, or that both use an up-to-date relay. The phone checks the relay about every 15 seconds, and less often while it sleeps. |
| Phone cannot reach the computer on the same network | The computer's address may have changed since pairing. Pair again, or reserve the address in your router. |
| The camera view alert fires with nothing covering it | The room became much darker, or the camera points at a plain wall. Turn the alert off, or light the room. |
| No "Done" message | Check that Show "Done" is on, and that Ubuntu notifications are not on Do Not Disturb. |
| The computer still makes a sound when arming | Settings are kept across updates. Turn off Sound when protection becomes active in Protection. |

## Windows

| Problem | What to do |
|---|---|
| The window does not open | Install the Microsoft Edge WebView2 Runtime. |
| Window says "Not protected" | Open NosySnooper again, or sign out and in. |
| No photo | Settings, Privacy and security, Camera: let desktop apps use the camera. Close video apps. |
| No notifications | Turn off Do not disturb and allow NosySnooper under Settings, System, Notifications. |
| Phone cannot pair | Same Wi-Fi, network set to private, and `nosysnooperd` allowed through the firewall. |
| The computer sleeps when the lid closes | Set the lid action to "Do nothing" in Power Options. |
| A keyboard shortcut does nothing | NosySnooper must be running, and no other program may use the same keys. |
