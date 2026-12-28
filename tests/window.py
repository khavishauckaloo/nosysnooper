#!/usr/bin/env python3
"""Runs the real desktop app against the real service and watches its window and
tray icon while protection is armed by each route.

Needs the test-hooks build, the release build of the app, Xvfb, xdotool and a
session bus:

    xvfb-run -a dbus-run-session -- python3 tests/window.py
"""
import os, re, signal, subprocess, sys, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import e2e
from e2e import TMP, check, ipc, sensor, until, PORTS, port

APP = os.path.join(e2e.ROOT, "apps/desktop/src-tauri/target/release/nosysnooper-desktop")


def script(name, body):
    with open(f"{TMP}/bin/{name}", "w") as f:
        f.write(f"#!/bin/sh\n{body}\n")
    os.chmod(f"{TMP}/bin/{name}", 0o755)


def window():
    r = subprocess.run(["xdotool", "search", "--onlyvisible", "--name", "^NosySnooper$"], capture_output=True, text=True)
    return bool(r.stdout.strip())


def bus(dest, path, method, *args):
    return subprocess.run(["gdbus", "call", "--session", "--dest", dest, "--object-path", path, "--method", method, *args],
                          capture_output=True, text=True, env={**os.environ, "PATH": "/usr/bin:/bin"}).stdout


def tray_item():
    """The app's tray icon on the session bus, as the desktop's panel sees it."""
    names = bus("org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus.ListNames")
    for name in re.findall(r"':[\d.]+'", names):
        name = name.strip("'")
        tree = subprocess.run(["gdbus", "introspect", "--session", "--dest", name, "--object-path", "/org/ayatana/NotificationItem", "--recurse"],
                              capture_output=True, text=True, timeout=10).stdout
        found = re.search(r"node (/org/ayatana/NotificationItem/[\w]+)\s*\{", tree)
        if found:
            return name, found.group(1)
    return None


def tray(item):
    reply = bus(item[0], item[1], "org.freedesktop.DBus.Properties.Get", "org.kde.StatusNotifierItem", "Status")
    return "Active" in reply


def stayed_hidden(item, seconds):
    """Looks all the while, so that even a brief appearance is caught."""
    end, seen = time.time() + seconds, set()
    while time.time() < end:
        if window():
            seen.add("window")
        if tray(item):
            seen.add("tray icon")
        time.sleep(0.05)
    if seen:
        print("    appeared:", ", ".join(sorted(seen)))
    return not seen


def incidents():
    return len(ipc("incidents")["data"])


def detections(item, fake, daemon, env):
    """Nothing an intruder does, and nothing that goes wrong meanwhile, brings the app back."""
    cfg = ipc("get_config")["data"]
    cfg.update(photo_enabled=True, photo_count=3, photo_interval_secs=2, pc_alarm=True, phone_alarm=True,
               lock_after_detect=True, lock_delay_secs=1, lid_alert=True, power_alert=True, auto_lock=True)
    saved = ipc("set_config", config=cfg)
    check("detection settings saved", saved["ok"], saved.get("error", ""))
    ipc("arm")
    check("armed and hidden before the intruder", until(lambda: not window() and not tray(item), 3))
    time.sleep(4)
    before = incidents()
    fake.send("key")
    check("the intruder is detected", until(lambda: incidents() > before, 10))
    check("hidden through the alarm, pictures and screen lock", stayed_hidden(item, 6))
    for kind in ("click", "touch", "key"):
        fake.send(kind)
        time.sleep(0.4)
    fake.send("motion", magnitude=900)
    sensor("lid", 1)
    sensor("power", 0)
    check("hidden through repeated activity, lid and charger", stayed_hidden(item, 6))
    sensor("lid", 0)
    sensor("power", 1)
    fake.stop()
    check("hidden when the input service stops", stayed_hidden(item, 4))
    fake.start()
    check("and when it comes back", stayed_hidden(item, 4))
    daemon.send_signal(signal.SIGSTOP)
    check("hidden while the service does not answer", stayed_hidden(item, 4))
    daemon.send_signal(signal.SIGCONT)
    daemon.kill()
    daemon.wait()
    check("hidden while the service is down", stayed_hidden(item, 4))
    daemon, _ = e2e.start_daemon()
    # A restarted service is not armed, and the owner has to be able to see that.
    check("a restarted service is inactive, so the icon returns", until(lambda: tray(item), 8))
    check("without opening the window", not window())
    return daemon


def main():
    os.makedirs(f"{TMP}/bin")
    os.makedirs(f"{TMP}/sys")
    script("notify-send", "exit 0")
    real = "/usr/bin/gdbus"
    # Only the screen lock is stood in for; the tray still uses the real bus.
    script("gdbus", f'case "$*" in *ScreenSaver*|*IdleMonitor*) echo "(false,)" ;; *) exec {real} "$@" ;; esac')
    script("pw-play", "sleep 1")
    script("systemctl", "exit 0")
    script("systemd-inhibit", "exec cat")
    sensor("lid", 0), sensor("power", 1), sensor("online", 1), sensor("locked", 0), sensor("idle", 100)
    for each in PORTS.values():
        port(each)
    fake = e2e.FakeInput(f"{TMP}/input.sock")
    daemon, env = e2e.start_daemon()
    app = None
    try:
        ipc("set_pin", new="4821")
        e2e.PIN = "4821"
        cfg = ipc("get_config")["data"]
        cfg.update(grace_secs=0, lan_port=47830, photo_enabled=False, lid_alert=False, power_alert=False,
                   battery_alert=False, keep_unmuted=False, auto_lock=True)
        check("settings saved", until(lambda: ipc("set_config", config=cfg)["ok"], 70))
        app_env = {**env, "XDG_CONFIG_HOME": f"{TMP}/config", "XDG_DATA_HOME": f"{TMP}/share"}
        # On a Wayland desktop the app would open on the real screen, out of
        # this test's sight. It is kept on the virtual X server.
        app_env.pop("WAYLAND_DISPLAY", None)
        app_env["GDK_BACKEND"] = "x11"
        run = lambda *args: subprocess.Popen([APP, *args], env=app_env, stdout=subprocess.DEVNULL, stderr=open(f"{TMP}/app.log", "a"))
        app = run()
        check("the app opens", until(window, 30))
        item = until(tray_item, 15)
        check("its tray icon is on the bus", item)
        if not item:
            return
        check("and shown while protection is off", tray(item))
        for route, arm in (("app or terminal", "arm"), ("keyboard shortcut", None), ("phone or screen lock", "arm")):
            run().wait(timeout=20)
            check(f"{route}: open before arming", until(window, 10))
            if arm:
                ipc(arm)
            else:
                run("--arm").wait(timeout=20)
            check(f"{route}: the window goes at once", until(lambda: not window(), 2))
            check(f"{route}: and the tray icon", until(lambda: not tray(item), 2))
            run().wait(timeout=20)
            check(f"{route}: the app can still be opened to disarm", until(window, 10))
            time.sleep(1)
            check(f"{route}: and stays open", window())
            check(f"{route}: with no tray icon while armed", not tray(item))
            ipc("disarm")
            check(f"{route}: the icon is back once disarmed", until(lambda: tray(item), 5))
        daemon = detections(item, fake, daemon, env)
        run().wait(timeout=20)
        check("opened again by the owner", until(window, 10))
        check("a test starts", ipc("drill_start", id="sim-bump")["ok"])
        time.sleep(1.5)
        check("a test keeps the window and the icon", window() and tray(item))
        ipc("drill_stop")
    finally:
        if app:
            app.kill()
        ipc("disarm")
        daemon.terminate()
        daemon.wait()
    print(f"\n{sum(e2e.results)}/{len(e2e.results)} checks passed")
    sys.exit(0 if all(e2e.results) else 1)


if __name__ == "__main__":
    main()
