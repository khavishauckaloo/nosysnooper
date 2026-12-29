# Manual test checklist

Setup
- [ ] `install.sh` finishes; `systemctl status nosysnooper-input` is active
- [ ] After logging back in, Arm protection works

Detection (screen unlocked, 10 s grace)
- [ ] Keyboard, mouse click, mouse movement, touchpad each create an incident
- [ ] A tap on the desk does not (Standard), and does (Sensitive)
- [ ] A USB mouse plugged in after arming is watched
- [ ] During a video call: incidents still appear, the call is not disturbed
- [ ] `ydotool` input is ignored
- [ ] Window closed: still detects
- [ ] Sleep, then wake: duration is reported and detection continues
- [ ] With "Count input that wakes the screen" off, waking a blank screen is ignored

Camera and alarm
- [ ] Photo is clear and not black at each quality
- [ ] Camera held by another app gives "in use"
- [ ] Alarm starts at once and sounds until disarmed
- [ ] Video records until disarmed and plays in Videos
- [ ] Files land in `~/NosySnooper/Photos` and `Videos`
- [ ] First run asks for a PIN; every arm locks the app; Forgot PIN works
- [ ] With the screen lock option on, the screen locks on every arm
- [ ] Pictures repeat at the chosen interval and stop on disarm
- [ ] "Done" appears once on arming and takes itself away; nothing shows on the lock screen
- [ ] With the screen lock option on, "Done" shows before the screen locks
- [ ] With the camera view alert on, covering the lens raises one alert within about 10 seconds
- [ ] Moving about in front of the camera, or dimming the room a little, raises none
- [ ] A camera shutter or camera-off key raises the alert
- [ ] The session summary stays after "Open folder" and after restarting the app
- [ ] "Open folder" shows the right folder, with a single picture selected
- [ ] "Add your own sound" offers only sound files; MP3, OGG and FLAC each play
- [ ] A file deleted in Custom Alarms leaves the Sound list

Loud alarm and screen lock
- [ ] Muted, low volume and headphones in: the alarm comes out of the speakers at 100%, and all three are restored on disarm
- [ ] Pressing mute during the alarm is undone, also with the screen locked and the lid closed
- [ ] Super+L arms after the grace period; unlocking does not disarm
- [ ] The idle lock arms only with its own switch on
- [ ] Every row of Check my setup and every test in Simulate Intruder
- [ ] At 20% and 10% battery the phone is warned

Lid, charger, connection
- [ ] Armed, lid closed: alert arrives, and after 20 minutes on battery the computer is still awake
- [ ] With a 1 minute limit it sleeps when the minute passes
- [ ] Disarm from the phone with the lid closed: the computer sleeps
- [ ] Unplugging the charger raises an alert
- [ ] Turning Wi-Fi off raises an alert within 20 seconds, if that alert is on
- [ ] "Lock the screen after activity" locks at 0 and at a delay

Ports and cables
- [ ] For each of USB, screen, headphones, network cable, SD card and Type-C: set to plugged in, plugging raises an alert and unplugging does not; then the reverse
- [ ] Each socket this laptop has is not marked "Not detected"
- [ ] Armed with things already connected: no alert until something changes
- [ ] A dock raises one alert
- [ ] A screen going to sleep does not raise an alert
- [ ] The laptop camera and Bluetooth do not raise USB alerts while in use

Phone
- [ ] APK installs, pairs by QR code
- [ ] Incident with photo arrives with the app closed, and with the screen off for 30 min
- [ ] Phone alarm sounds; "Silence this phone" asks for the screen lock
- [ ] Turning Phone alarm off on the computer stops a ringing phone, and later alerts stay quiet
- [ ] Stopping the service or shutting down while armed alerts the phone
- [ ] The phone's "Sound when protection starts" switch works on its own
- [ ] Arm and disarm from the phone with the PIN, on the same network and through a relay; a wrong PIN is refused
- [ ] With "Send media live" on, pictures appear on the phone as they are taken; arrows and swipe work; a video plays
- [ ] Both alarms on, then both off
- [ ] On mobile data with a relay: incident arrives
- [ ] Phone restart: the service returns

Window, tray and command line
- [ ] Tray icon appears in GNOME while protection is off
- [ ] Arm with the button, the shortcut, the phone, the terminal and by locking the screen: each time the window and tray icon go at once
- [ ] Open the app while armed: it asks for the PIN and no tray icon appears; disarm and the icon returns
- [ ] Lock "Immediately" and "After the grace period" both lock when they say, with a 10 s grace period
- [ ] Disarmed: closing asks; "Keep running" keeps the icon, "Quit completely" stops the service
- [ ] Armed: closing shows Acknowledge and Cancel; Acknowledge closes the window and detection continues
- [ ] Ctrl+Alt+V opens at the PIN screen, with the app running, closed and quit
- [ ] Ctrl+Alt+A arms, shows "Done", makes no sound and raises no alert from the keys themselves
- [ ] With a grace period, arming shows "Arming in N s"; "Done" appears only when protection is active
- [ ] Changed shortcuts work at once; a combination GNOME already uses is refused
- [ ] After uninstalling, neither shortcut is listed in Ubuntu's keyboard settings
- [ ] Arm with `nosysnooper arm`: the window and phone change within a few seconds
- [ ] `nosysnooper devices pair` QR code scans from the terminal
- [ ] "Scan code" in the phone app asks for the camera once, shows a live picture and pairs; refusing it explains what to do; Back closes the camera

- [ ] With a camera app open, the Camera box says it is in use, and the light does
  not blink on the Overview page when the camera is free
- [ ] Away from home with a relay: phone follows arm and disarm

Uninstall
- [ ] Settings → Uninstall asks for both passwords and notifies at start and end
- [ ] Nothing is left in `/usr/local` and the desktop shortcut is gone
- [ ] `.deb`: `sudo apt install ./nosysnooper_1.0.0_amd64.deb`, reboot, then everything above works; Uninstall in Settings removes the package

Recovery
- [ ] Reboot while armed: interruption reported; protection stays inactive
- [ ] Grace period: countdown on sign-in screen, Overview and phone, then one short alarm at full volume, also on a phone with the screen off and the app closed, and with the computer muted
- [ ] `systemctl --user kill -s KILL nosysnooperd`: it restarts and reports
- [ ] `pkexec nosysnooper-reset-pin $USER` shows a dialog, and the app then asks for a new PIN

## Windows

Setup
- [ ] The setup file installs without administrator rights and opens the app
- [ ] The window shows, the PIN can be created, and the Overview reports no problem
- [ ] The tray icon appears while protection is off and goes at once when armed
- [ ] After a restart, nothing starts unless "Start in the background when I log in" is on

Detection and camera
- [ ] Keyboard, mouse and touchpad each create an incident, with the screen unlocked and locked
- [ ] Test now takes a clear picture; video records and plays
- [ ] A covered lens raises the camera view alert, if on
- [ ] Charger, USB, screen cable, headphones, network cable and SD card raise alerts as set
- [ ] With the lid action set to "Do nothing", closing the lid raises an alert and the computer stays awake
- [ ] Wi-Fi off raises an alert, if on

Response
- [ ] The alarm plays on the speakers at the set volume, with headphones plugged in, and the volume is restored
- [ ] Arming locks the screen when that option is on; Windows+L arms when that option is on
- [ ] "Arming in N s" and "Done" notifications show the name and icon
- [ ] Ctrl+Alt+V opens the app and Ctrl+Alt+A arms

Phone and removal
- [ ] The phone pairs, shows incidents with pictures, and arms and disarms
- [ ] Settings, Uninstall asks for the PIN and removes the program; incidents are kept unless chosen
- [ ] `reset-pin.ps1` run as administrator clears the PIN; run without administrator rights it does not
