# Threat model

The target is someone who finds your unlocked computer: a colleague, visitor or
family member. It is not an attacker with administrator rights or a prepared
tool.

| Threat | Protection | What remains |
|---|---|---|
| Disarming or uninstalling | PIN (Argon2id), lockout after five tries | Someone at an already unlocked window. The app locks when protection is armed |
| Stopping or altering the service from a terminal | First key press is already an incident; a clean stop notifies phones; phones report lost contact while armed | **Anyone running commands as you can kill it, delete evidence or remove the PIN from the database.** The PIN is an interface lock, not a boundary |
| Deleting evidence in the app | Needs the PIN | See above. A copy already on the phone survives |
| Reading photos from disk | The app's own copies are encrypted | Files in `~/NosySnooper` are **not** encrypted. The key for the rest is stored beside them. Use disk encryption |
| Impersonating a phone | 256-bit token per phone, stored hashed | Theft of the phone: remove it under Devices |
| Impersonating the computer | Certificate pinned from the QR code | Someone who photographs the QR could pair, but needs your approval on screen |
| Malicious pairing request | Single-use code, 5 minute life, six digits confirmed on the computer (PIN protected) | Approving without comparing |
| Malicious pairing link sent to the phone | Only local network addresses accepted; user confirmation | A hostile device on your own network |
| Intercepting photographs | TLS on the LAN, end-to-end sealing on the relay | The relay learns timing and size, including when the status changes |
| Network or relay compromise | Cannot read or forge messages | Can delay or drop them |
| Phone used to control the computer | Arm and disarm need the PIN, with the same lockout; the phone does not store it; relayed requests work once and expire | Someone with a paired phone **and** the PIN can turn protection off. Wrong guesses from a phone can lock sign-in for a minute |
| Media copied to phones | Off by default; local network only; only to phones set to receive incidents | Copies on the phone are in the app's private storage, not separately encrypted |
| Covering the camera first | Optional camera view alert | A partly covered or turned camera may pass. Detection of input still works |
| Closing the lid or unplugging to carry it off | Both raise an incident; the computer stays awake with the lid closed | Holding the power button still turns it off |
| Switching off the network to silence alerts | Optional connection alert; the computer responds by itself | The phone hears only when the connection returns |
| Taking a protected phone | Alarm, front camera, copies on the computer; the computer reports lost contact | A long press on the power button switches it off. The app cannot be sure of seeing every button on every phone |
| Turning phone protection off | Phone PIN (PBKDF2), five tries. Fingerprint only if turned on, and it switches itself off when one is added to the phone | Someone who can unlock the phone can force stop or uninstall the app. The computer then reports lost contact |
| A paired phone sending harmful data | It can add only pictures, MP4 video and short text to its own incidents, within the storage limit | Files a phone sends are opened by your own viewer |
| Privilege escalation | Input service is unprivileged, sandboxed, accepts no input from clients | Kernel or systemd bugs |
| Network exposure | One port, authenticated routes, size and connection limits; can be turned off | Connection flooding from your own network |

While armed the tray icon is hidden, so that an intruder
does not see that the computer is watched. Arming shows only a brief
"Done". The app and service keep their own names, and the camera light works as usual. Tell people who share the computer, and check local rules
about photographing and filming them. The same goes for the phone's front camera.

On Windows, anyone at an unlocked computer can also end the service in Task
Manager or remove NosySnooper from Windows Settings without the PIN. There is no
separate input service: the hooks run inside `nosysnooperd`. Lock the screen when
arming.
