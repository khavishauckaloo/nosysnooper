# Behaviour when things go wrong

| Failure | What NosySnooper does | What you see | Still protected? | Recorded |
|---|---|---|---|---|
| Camera covered, camera view alert on | Raises an incident | The alert | Yes | In the incident |
| Room too dark when arming | Cannot judge the view yet | A warning | Yes, without that alert | State only |
| Room lights switched off, camera view alert on | Can raise the alert | The alert | Yes | In the incident |
| No camera | Carries on | Warning at arm time; "No photo: …" | Yes, without photos | In the incident |
| Disk nearly full while recording | Stops the video, keeps what was saved | The incident | Yes | In the incident |
| Camera used by a video call | Does not interfere | "Camera is in use" | Yes, without photos | In the incident |
| No input permission or service | Refuses to arm | The reason | No | Log |
| Input service stops while armed | Retries every 2 s | **Degraded** | **No** until restored | Diagnostic, phones told |
| All keyboards and mice unplugged | Watches for new ones | Degraded | No | State only |
| Keyboard or mouse plugged in | Starts watching it | Nothing, or an incident if "devices" is a trigger | Yes | Optional |
| Window closed while armed | Protection continues, tray icon stays hidden | Nothing until reopened | Yes | |
| Quit completely (only when disarmed) | Stops the service | | No | |
| Daemon crashes or is killed | systemd restarts it | "Protection was interrupted for …" | Disarmed until you arm it | Diagnostic |
| Service stopped or computer shut down while armed | Tries to tell phones first; the phone rings if its alarm is on | Same, on next start | No | Diagnostic |
| Suspend | Nothing can be recorded | Duration recorded on wake | Stays armed | Diagnostic |
| No internet or phone offline | Queues, retries with backoff (5 s to 10 min) | "Waiting" or "retrying" | Yes | Delivery status |
| Phone battery saver | Delivery may be late | Warning in the phone app | Yes | |
| Computer off or offline, phone away | Status stops being repeated | "Armed (last heard 4 min ago)" | Unknown | |
| Relay restarts | Unacknowledged items are sent again | | Yes | |
| Connection lost while armed | Raises an incident, if that alert is on | In the summary | Yes | Phones told when reachable |
| System refuses to stay awake with the lid closed | Carries on | Warning | Only until it sleeps | Log |
| No lid or charger sensor | That alert does nothing | Warning at arm time | Yes | |
| USB devices reconnect by themselves (after sleep, or a phone changing USB mode) | Can raise a USB alert | The alert | Yes | In the incident |
| A socket the computer cannot sense | That alert does nothing | Marked in Protection, warning at arm time | Yes | |
| A screen that drops its connection when it sleeps | Can raise a screen cable alert | The alert | Yes | In the incident |
| Audio player missing | | Alarm "failed" | Yes | In the incident |
| Your alarm sound is missing or will not play | Plays a built-in sound | A message, and in the summary | Yes | In the incident |
| Storage limit reached | Stops pictures and video; deletes nothing | In the summary | Yes, without new photos | In the incident |
| Phone loses the network while media is being copied | Carries on from where it stopped at the next contact | "3 of 10 received" | Yes | |
| Protected phone cannot reach the computer | Keeps everything on the phone and sends it later | "Waiting for your computer" | Yes | |
| Protected phone switched off, in flight mode or out of range | | The computer reports lost contact after 3 minutes | Unknown | Phone incidents |
| Android ends the app on a protected phone | Goes on when Android starts it again | | After the gap | The gap, if over 45 s |
| Protected phone restarts | | Notice on the phone | **No** | On the phone |
| Front camera busy or refused | Tries again at the next picture | In the incident | Yes | In the incident |
| Phone storage almost full (300 MB left) | Stops pictures and video | In the incident | Yes | In the incident |
| Computer has no room for phone files | Files stay on the phone | On the phone and in the incident | Yes | In the incident |
| Arm or disarm from the phone gets no answer | Reports no change | "Not armed" or "Not disarmed", with the reason | Check the state | |
| System volume muted or low, or headphones in | Unmutes, sets the chosen volume and uses the speakers, then restores | The alarm | Yes | |
| `pactl` missing or the sound system does not answer | Plays at whatever the system is set to. NosySnooper cannot tell whether that is silent | Shows "sounded" | Yes | |
| Service stops while the volume is raised | Restores it when it next starts | | | |
| Screen lock cannot be read (not GNOME) | "Arm when the screen locks" does nothing | Protection stays off | No | |
| Test left open, or the service stops during one | Ends it after 10 minutes, or clears it at the next start | | Disarmed | Nothing kept |
| Armed by accident | Grace period | Disarm | | |
| Forgot PIN | Recovery code, or `sudo nosysnooper-reset-pin $USER` | | | Root reset is recorded |
| You return and type your PIN | Your input raises an incident | Disarm within the alarm delay to stay quiet | | Yes |

Phone with the screen off: the short alarm for active protection can be late or missing if background delivery is not allowed, the phone maker closes background apps, or the phone is out of touch with the computer.
