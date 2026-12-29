# Installation

## Windows 10 and 11
Run `NosySnooper-1.0.0-setup.exe` from the latest release. It installs to
`%LOCALAPPDATA%\Programs\NosySnooper` without administrator rights. The window
needs the Microsoft Edge WebView2 Runtime, which Windows 11 and most Windows 10
computers already have. To use a phone, allow `nosysnooperd` through the firewall
on private networks. To remove it, use **Settings**, then **Uninstall**.

To build the installer on Windows, install Rust, Node and NSIS, then run:

```powershell
powershell -ExecutionPolicy Bypass -File packaging\windows\build.ps1
```
The setup file is written to `dist\NosySnooper-setup.exe`.

## Computer, from the package
Download the `.deb` from the latest release, then:

```sh
sudo apt install ./nosysnooper_1.0.0_amd64.deb
```
Restart once, open NosySnooper and create a PIN. To remove it, use **Settings**,
then **Uninstall**, or `sudo apt purge nosysnooper`. It will not install over a
copy built from source, and `install.sh` will not install over the package.

## Computer, from source
```sh
./install.sh
```
Run it as your normal user. It installs the system packages, Rust and Node if
they are missing, builds, installs the app, the `nosysnooper` command and the
background services, and adds a desktop shortcut. It asks for your password when
it needs it. Reboot if it tells you to, then open NosySnooper and create a PIN.

To update, disarm, then run `./install.sh` from the new copy. Incidents, settings
and paired phones are kept.

Firewall, if enabled:
`sudo ufw allow from 192.168.0.0/16 to any port 47600 proto tcp`

## Phone (Android 8 or newer)
```sh
sudo apt install aapt apksigner zipalign dalvik-exchange android-sdk-platform-23 default-jdk-headless libzxing-core-java
./apps/android/build.sh
```
Copy `apps/android/build/nosysnooper.apk` (or the one supplied to you) to the phone and open it (allow installing
from that source). A build made this way is signed with a local test key,
`~/.android/nosysnooper-debug.keystore`; keep it, or updates will not install over
the old app. Released builds use a separate key with its own password, given in
`NOSYSNOOPER_KEYSTORE` and `NOSYSNOOPER_KEYSTORE_PASSWORD`.

Pair: on the computer, Devices → Pair a phone. In the phone app tap Scan code, or
paste the link into the app. Check the six digits match, then approve. On the
phone, allow notifications and background delivery.

## Away from home (optional)
The phone cannot reach your computer from another network. Run the relay on a
server you control, behind a TLS reverse proxy:

```sh
NOSYSNOOPER_RELAY_SECRET='long random text' nosysnooper-relay 127.0.0.1:47601
```
Caddy example: `relay.example.com { reverse_proxy 127.0.0.1:47601 }`

If you already run a relay, rebuild and restart it when you update: armed and
disarmed status needs the new one.

Enter the address and secret in Settings **before** pairing. The relay sees only
ciphertext, sizes and timing. It keeps messages in memory for up to a day.

## Uninstall
In the app: Settings → Uninstall. It needs your NosySnooper PIN and an administrator
password, lists each step, and notifies you when it starts and ends. Incidents
and settings are kept unless you ask to delete them.

Without the app: `./packaging/uninstall.sh` (add `--delete-data` to remove
everything).
