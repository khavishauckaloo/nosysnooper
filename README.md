<p align="center">
  <img src="docs/icon.png" width="128" alt="NosySnooper icon">
</p>

<h1 align="center">NosySnooper</h1>

<p align="center"><i>Catches the nosy ones.</i></p>

<p align="center">
  <a href="https://github.com/khavishauckaloo/nosysnooper/actions/workflows/tests.yml"><img src="https://github.com/khavishauckaloo/nosysnooper/actions/workflows/tests.yml/badge.svg" alt="Tests"></a>
  <a href="https://github.com/khavishauckaloo/nosysnooper/actions/workflows/tests.yml"><img src="https://img.shields.io/endpoint?url=https://raw.githubusercontent.com/khavishauckaloo/nosysnooper/badges/coverage.json" alt="Test coverage"></a>
  <img src="https://img.shields.io/badge/version-1.0.0-4682b4" alt="Version">
  <a href="https://github.com/khavishauckaloo/nosysnooper/blob/main/LICENSE"><img src="https://img.shields.io/badge/license-Apache%202.0-blue" alt="Apache License 2.0"></a>
  <img src="https://img.shields.io/badge/platform-Linux-lightgrey" alt="Linux">
  <img src="https://img.shields.io/badge/platform-Windows-lightgrey" alt="Windows">
</p>

<p align="center">
  <a href="#installing"><b>Install</b></a>
  &nbsp;&middot;&nbsp;
  <a href="#getting-started"><b>Walk through it</b></a>
  &nbsp;&middot;&nbsp;
  <a href="#what-it-can-notice"><b>Features</b></a>
  &nbsp;&middot;&nbsp;
  <a href="docs/testing.md"><b>Testing</b></a>
  &nbsp;&middot;&nbsp;
  <a href="ARCHITECTURE.md"><b>Architecture</b></a>
</p>

<p align="center">
  <img src="docs/screenshots/overview.png" width="720" alt="NosySnooper while protection is on">
</p>

## Contents

- [What it does](#what-it-does)
- [Installing](#installing)
- [Getting started](#getting-started)
- [What it can notice](#what-it-can-notice)
- [What it can do about it](#what-it-can-do-about-it)
- [Ways to arm](#ways-to-arm)
- [The phone app](#the-phone-app)
- [Protecting the phone](#protecting-the-phone)
- [Settings](#settings)
- [Good to know](#good-to-know)
- [Updating and uninstalling](#updating-and-uninstalling)
- [Troubleshooting](#troubleshooting)
- [Your data](#your-data)
- [For developers](#for-developers)

## What it does

NosySnooper watches over a computer while you are away from it. Turn protection
on ("arm" it). If someone then touches the computer, it keeps a record, and can
take pictures, sound an alarm and alert your phone. The phone app can protect the
phone itself in the same way.

| Question | Answer |
|---|---|
| Which computers? | Linux with the GNOME desktop, such as Ubuntu, and Windows 10 or 11 |
| Which phones? | Android 8 or newer (optional) |
| Is an account needed? | No |
| Where is my data? | On your computer and your own phone |
| Does it identify people? | No. It records that something happened, and can take a picture |

## Installing

### Package (Ubuntu)

Download `nosysnooper_1.0.0_amd64.deb` from the
[latest release](https://github.com/khavishauckaloo/nosysnooper/releases/latest),
then, in the folder it is in:

```bash
sudo apt install ./nosysnooper_1.0.0_amd64.deb
```

Restart the computer once before using it.

### Windows 10 and 11

Download `NosySnooper-1.0.0-setup.exe` from the
[latest release](https://github.com/khavishauckaloo/nosysnooper/releases/latest)
and open it. It installs for the signed-in user and needs no administrator rights.

| Windows asks | What to do |
|---|---|
| "Windows protected your PC" | The installer is not code signed. Choose **More info**, then **Run anyway** |
| Firewall access for `nosysnooperd` | Allow it on private networks, to use a phone |

### From source (Linux)

```bash
git clone https://github.com/khavishauckaloo/nosysnooper.git
cd nosysnooper
./install.sh
```

With a zip instead, unzip it, open a terminal in the place you unzipped it, and
run the last two lines.

Run it as yourself, without `sudo`. It asks for your password when needed.
Restart the computer if it tells you to.

### Phone

Download `nosysnooper.apk` from the
[latest release](https://github.com/khavishauckaloo/nosysnooper/releases/latest),
copy it to the phone and open the file. To build the app
yourself, see [installation](docs/installation.md#phone-android-8-or-newer).

## Getting started

| Step | What to do |
|:---:|---|
| 1 | Open NosySnooper and create a PIN. Write down the recovery code it shows once. |
| 2 | Open **Protection** and choose what should happen. |
| 3 | Optional: open **Devices**, press **Pair a phone**, scan the code with the phone app and approve. |
| 4 | Press **Arm protection**. The window and tray icon disappear, and small messages show how long is left, then "Done". |
| 5 | When you return, enter your PIN and press **Disarm protection**. A summary shows what happened. |

<p align="center">
  <img src="docs/screenshots/setup.png" width="520" alt="Creating the PIN">
</p>
<p align="center">
  <img src="docs/screenshots/summary.png" width="720" alt="A summary after disarming">
</p>

## What it can notice

| It notices | On at first? | Notes |
|---|:---:|---|
| Keyboard, mouse, touchpad, touch screen | Yes | How easily it reacts is your choice |
| Lid closed | Yes | The computer stays awake while armed |
| Charger unplugged | Yes | |
| Camera covered or darkened | No | The camera light blinks while armed |
| USB, screen cable, headphones, network cable, SD card, Type-C | No | Choose "plugged in" or "unplugged" for each |
| Wi-Fi or internet lost | No | The phone may not be reachable then |

Picking up or moving the computer is not noticed. The phone app notices it for the
phone: see [Protecting the phone](#protecting-the-phone).

<p align="center">
  <img src="docs/screenshots/ports.png" width="720" alt="Ports and cables settings">
</p>

## What it can do about it

| Response | On at first? | What happens |
|---|:---:|---|
| Keep a record | Yes | One incident for each armed session, with any later activity counted |
| Take pictures or video | Pictures | Saved in the `NosySnooper` folder in your home folder |
| Tell your phone | Yes, once paired | Works on the same Wi-Fi, or anywhere with your own relay |
| Alarm on the computer | No | Full volume until you disarm |
| Alarm on the phone | No | Follows the computer's setting, and stops when you switch it off |
| Lock the screen | When arming, immediately | Or when the grace period ends. Can also lock after activity |

<p align="center">
  <img src="docs/screenshots/evidence.png" width="720" alt="Camera and notification settings">
</p>
<p align="center">
  <img src="docs/screenshots/incidents.png" width="720" alt="List of incidents">
</p>

## Ways to arm

| How | Sound |
|---|---|
| **Arm protection** button, your phone, or `nosysnooper arm` in a terminal | Only if you turn it on |
| Ctrl+Alt+A on the keyboard | None |
| Locking the screen (optional) | Only if you turn it on |

However it is armed, the window closes and the tray icon goes, and both stay out
of sight until you disarm. You can still open the app to disarm it.

| With a grace period | What you see |
|---|---|
| Lock immediately | "Arming in 10 s", then the screen locks |
| Lock when the grace period ends | "Arming in 10 s", "Done", then the screen locks |
| Locking off | "Arming in 10 s", then "Done" |

With no grace period you see "Done" alone, and locking the screen to arm shows
nothing. Arming never turns on by itself after a restart.

<p align="center">
  <img src="docs/screenshots/shortcuts.png" width="720" alt="Keyboard shortcut settings">
</p>

## The phone app

| Section | What it does |
|---|---|
| Home | Shows whether the computer and the phone are protected, and turns each on or off |
| Computer incidents | Shows alerts, pictures and video. Delete them on the computer. |
| Phone incidents | What happened to the phone itself |
| Phone protection | What sets it off, timing, alarm, front camera and phone PIN |
| Settings | App lock, its own "protection started" sound, background delivery, unpair |
| Help | How to use the app |
| About | Version and licence |

The phone also warns you if an armed computer is not heard from for two minutes,
and as soon as protection is stopped on the computer while armed.

## Protecting the phone

Press **Protect this phone** in the app and put the phone down. It works with or
without a paired computer.

| It notices | On at first? | Notes |
|---|:---:|---|
| Volume buttons | Yes | Another app playing music can receive them first |
| Power button, or the screen turned on | Yes | Calls do not count |
| Phone unlocked, or its Protected screen touched | Yes | |
| Picked up or moved | Yes | Less, normal or more sensitive |
| Charger, headphone jack or USB device unplugged | Yes | |
| SIM, SD or memory card removed | Yes | If the phone has one |
| Flight mode turned on | Yes | |
| Taken out of a pocket or bag | No | If it was covered at the start |
| Wrong screen lock attempts | No | Android asks you to allow it |
| Wi-Fi or Bluetooth lost | No | Both can drop by themselves |

| Response | At first |
|---|---|
| Time to put the phone down | 10 s, 0 to 600 |
| Alarm at full volume until you turn it off | At once, or after up to 60 s |
| Front camera, with the screen on or off | A photo every 5 s until it is turned off, or video |
| Copies on the computer | On, once paired. Files go over the same Wi-Fi only |
| Low battery warning | At 15% |
| Turn off with a fingerprint as well as the phone PIN | Off. Needs Android 9 or newer |

On the computer, **Phone incidents** lists these apart from the computer's own.
**Devices** and the **Overview** show whether each phone is protected, and a
protected phone that is not heard from for three minutes is reported.

| Limit | Detail |
|---|---|
| Switching off | No app can stop a long press on the power button |
| After a restart | Protection stays off until you turn it on |
| Notice | Android shows one while the phone is protected, and a sign while the camera is used |

<p align="center">
  <img src="docs/screenshots/phone-incidents.png" width="720" alt="What happened to a phone, on the computer">
</p>

## Settings

| Setting | What it does | At first |
|---|---|---|
| Detection profile | How easily input counts | Standard |
| Grace period | Time to step away after arming | 10 s |
| Show "Done" | Small message when protection starts | On |
| Sound when protection becomes active | Short alarm on this computer | Off |
| Lock the screen when arming | Locks each time protection starts | On |
| When to lock | Immediately, or when the grace period ends | Immediately |
| Use the camera | Pictures or video | On |
| Alert when the camera view is blocked | Checks a picture every few seconds | Off |
| Send media live to phones | Copies pictures and video to your phone | Off |
| Tell me about my phones | Notification when something happens to a protected phone | On |
| Alarm on this computer / on phones | Sounds on activity | Off / Off |
| Alarm volume | Level used while the alarm sounds | 100% |
| Keep the alarm unmuted | Undoes muting while it sounds | On |
| Arm when the screen locks | By hand, or after being idle | Off |
| Warn when the battery is low | Tells phones at 20% and 10% | On |
| Start in the background when I log in | Starts the program. It never arms. | Off |
| Keyboard shortcuts | Open (Ctrl+Alt+V) and arm (Ctrl+Alt+A) | On |
| Keep incidents for | Days before old records are removed | 30 days |

**Updating does not change settings you already have.** New "At first" values
apply to new installs, or after **Reset to defaults**.

The full guide is inside the app, under **Manual**.

## Good to know

| Topic | Detail |
|---|---|
| Tray icon | Hidden from the moment protection is armed until it is disarmed, detections included, so a passer-by is not told. |
| Camera | Used only while armed or when you test it. Its indicator light works as usual. |
| Camera view alert | Switching the room lights off can also raise it. A half-covered or turned camera may not be noticed. |
| Saved pictures | Ordinary files that are **not encrypted** |
| Limits | Someone who can run commands as you can stop NosySnooper. See the [threat model](docs/threat-model.md). |
| Privacy | Tell people who share the computer, and follow local rules about filming. |

## Differences on Windows

| Area | On Windows |
|---|---|
| Lid | Set "When I close the lid" to **Do nothing** in Power Options, or the computer sleeps |
| Lock screen | Typing and mouse use are noticed, without saying which of the two |
| Type-C | Not detected. USB devices plugged into it are |
| Keyboard shortcuts | Work while NosySnooper is running |
| Uninstall without the app | Windows Settings removes it without asking for the PIN. Lock the screen when arming |
| Forgotten PIN and recovery code | Run `reset-pin.ps1` from the program folder in PowerShell opened as administrator |
| Command line | `%LOCALAPPDATA%\Programs\NosySnooper\nosysnooper.exe` |

## Updating and uninstalling

| Task | How |
|---|---|
| Update | Disarm, then install the new `.deb` or Windows setup, or run `./install.sh` in the new folder. Your data is kept. |
| Switch between the two | Uninstall one before installing the other |
| Uninstall | **Settings**, then **Uninstall**. Incidents are kept unless you say otherwise. |

## Troubleshooting

| Problem | Try |
|---|---|
| Arming is refused | Restart the computer once after installing |
| Window says "Not protected" | `nosysnooper service start` |
| No picture | Close other camera apps, then press **Test now** |
| Phone cannot pair | Same Wi-Fi, and port 47600 allowed in the firewall |
| Phone alerts are late | Allow background delivery in the phone app |

More in [troubleshooting](docs/troubleshooting.md).

## Your data

| What | Location |
|---|---|
| Pictures and video | `~/NosySnooper/Photos` and `~/NosySnooper/Videos` |
| Copies from phones | `~/NosySnooper/Phones` |
| Incidents and settings | `~/.local/share/nosysnooper` |
| On Windows | `NosySnooper` in your user folder, and `%LOCALAPPDATA%\NosySnooper` |

To keep a copy, copy both folders.

## For developers

| Part | Built with |
|---|---|
| Background service and command line | Rust |
| Desktop window | Tauri 2, React |
| Phone app | Java |

```bash
scripts/test.sh                      # every check; skips what has no tools here
git config core.hooksPath .githooks  # run it before each push
cd apps/desktop && npm ci && npm run tauri dev
```

The coverage figure is the share of lines the tests run, in the Rust service and
tools and the desktop screens together. The phone app and the small Rust shell
around the desktop window are not included.

| Document | Covers |
|---|---|
| [ARCHITECTURE.md](ARCHITECTURE.md) | How the parts fit together |
| [docs/installation.md](docs/installation.md) | Installing in detail |
| [docs/cli.md](docs/cli.md) | Command line |
| [docs/permissions.md](docs/permissions.md) | What has access to what |
| [docs/threat-model.md](docs/threat-model.md) | What it cannot stop |
| [docs/failures.md](docs/failures.md) | What happens when things go wrong |
| [docs/testing.md](docs/testing.md) | Manual test checklist |

## License

[Apache License 2.0](LICENSE) © 2026 Khavish Auckaloo.

The phone app includes [ZXing](https://github.com/zxing/zxing) to read QR codes,
also under the Apache License 2.0.
Other libraries keep their own licenses; see [NOTICE](NOTICE). This software is
based in part on the work of the Independent JPEG Group.
