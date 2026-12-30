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

## Protecting the phone

| Problem | What to do |
|---|---|
| Protection stops by itself | Allow background use for NosySnooper in the phone's battery settings. Some makers also have a list of apps that may keep running. |
| The alarm goes off when the phone is put down | Give yourself more **Time to put it down**, or set movement to **Less**. |
| It goes off with nobody near | Turn off **Wi-Fi lost** and **Bluetooth lost** first. A notification from another app that lights the screen can also do it. |
| Volume buttons are missed | Another app playing music can receive them first. |
| No pictures | Phone protection, **Test the front camera**. Turn protection on from the app, not after a restart. |
| Wrong attempts are not noticed | Android must allow the device administrator. Fingerprint tries do not count. |
| Fingerprint stopped working | A fingerprint was added to the phone, or it was tried too often. Enter the phone PIN, then turn the option on again. |
| The app cannot be uninstalled | Turn off **Wrong screen lock attempts** first. |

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
