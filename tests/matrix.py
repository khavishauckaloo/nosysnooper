#!/usr/bin/env python3
"""Every way of arming against every lock, grace and notice setting.

Checks when the screen locks and what is shown, that disarming cancels what was
still to come, and that NosySnooper's own lock never arms protection again.
Needs the same build as e2e.py.
"""
import itertools, os, subprocess, sys, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import e2e
from e2e import TMP, BIN, check, ipc, sensor, state, until, PORTS, port

LOCKS, NOTICES = f"{TMP}/locks", f"{TMP}/notices"
GRACE = 2
ROUTES = ("app", "shortcut", "phone", "screen lock")


def script(name, body):
    with open(f"{TMP}/bin/{name}", "w") as f:
        f.write(f"#!/bin/sh\n{body}\n")
    os.chmod(f"{TMP}/bin/{name}", 0o755)


def lines(path):
    try:
        with open(path) as f:
            return f.read().splitlines()
    except FileNotFoundError:
        return []


def said():
    return [line.split("-- ", 1)[1] for line in lines(NOTICES)]


def fresh():
    open(LOCKS, "w").close()
    open(NOTICES, "w").close()
    sensor("locked", 0)


def arm(route, phone):
    if route == "app":
        return ipc("arm")["ok"]
    if route == "shortcut":
        return ipc("arm_shortcut")["ok"]
    if route == "phone":
        return phone.call("POST", "/v1/protect", {"arm": True, "pin": "4821"})[1]["ok"]
    sensor("locked", 1)
    return bool(until(lambda: state() != "disarmed", 5))


def case(route, phone, base, auto_lock, later, notice, grace):
    name = f"{route}: lock {'off' if not auto_lock else 'after grace' if later else 'at once'}, notice {'on' if notice else 'off'}, grace {grace}"
    cfg = {**base, "auto_lock": auto_lock, "lock_after_grace": later, "arm_notice": notice, "grace_secs": grace, "arm_on_lock": route == "screen lock"}
    if not ipc("set_config", config=cfg)["ok"]:
        return check(name, False, "settings refused")
    fresh()
    if route == "screen lock":
        time.sleep(0.5)  # the watcher has to see the screen unlocked first
    asked = time.time()
    if not arm(route, phone):
        return check(name, False, "did not arm")
    # The request includes checking the PIN, which takes seconds on a slow
    # machine or build, so lateness is counted from its answer.
    armed = time.time()
    by_screen = route == "screen lock"
    delayed = auto_lock and later and grace > 0 and not by_screen
    wait = max(grace, 2) if route == "shortcut" else grace
    while time.time() < armed + wait + 2.6:
        time.sleep(0.05)
    locks = len(lines(LOCKS))
    problems = []
    if by_screen or not auto_lock:
        if locks:
            problems.append(f"locked {locks} times")
    elif locks != 1:
        problems.append(f"locked {locks} times")
    else:
        # When the lock was asked for, from the file it writes.
        locked = os.path.getmtime(LOCKS)
        if delayed and locked - asked < wait - 0.2:
            problems.append(f"locked early, {locked - asked:.1f}s after the request")
        elif not delayed and locked - armed > 2.2:
            problems.append(f"locked late, {locked - armed:.1f}s after arming")
    if by_screen or not notice:
        expected = []
    else:
        expected = [f"Arming in {grace} s"] if grace else ["Done"]
        # A second "Done" only where the screen is still there to show it.
        if grace and (delayed or not auto_lock):
            expected.append("Done")
    if said() != expected:
        problems.append(f"showed {said()}, expected {expected}")
    if state() == "disarmed":
        problems.append("disarmed by itself")
    ipc("disarm")
    check(name, not problems, "; ".join(problems))


def cancelled(phone, base):
    print("disarming before the lock")
    for route in ("app", "shortcut", "phone"):
        for later, notice in ((True, True), (True, False), (False, True)):
            ipc("set_config", config={**base, "auto_lock": True, "lock_after_grace": later, "arm_notice": notice, "grace_secs": GRACE})
            fresh()
            arm(route, phone)
            ipc("disarm")
            time.sleep(GRACE + 2.2)
            check(f"{route}, {'after grace' if later else 'at once'}, notice {'on' if notice else 'off'}: no lock once disarmed",
                  lines(LOCKS) == [] and "Done" not in said(), (lines(LOCKS), said()))


def own_lock(phone, base):
    print("NosySnooper's own lock and arming on screen lock")
    ipc("set_config", config={**base, "auto_lock": True, "arm_notice": False, "grace_secs": 0, "arm_on_lock": True})
    time.sleep(0.5)
    fresh()
    ipc("arm")
    ipc("disarm")
    time.sleep(1.5)
    check("disarming right after it locked does not arm again", state() == "disarmed" and len(lines(LOCKS)) == 1, (state(), lines(LOCKS)))
    time.sleep(2)
    sensor("locked", 0)
    time.sleep(0.5)
    sensor("locked", 1)
    check("the owner's next lock still arms", until(lambda: state() != "disarmed", 5))
    ipc("disarm")
    sensor("locked", 0)


def during_a_test(phone, base):
    print("arming while a test is running")
    ipc("set_config", config={**base, "auto_lock": True, "arm_notice": False, "grace_secs": 0})
    for case_id in ("sim-bump", "act-locked"):
        fresh()
        check(f"{case_id} starts", ipc("drill_start", id=case_id)["ok"])
        before = state()
        r = ipc("arm")
        check(f"{case_id}: arming from the app or terminal is refused", not r["ok"] and state() == before, (r, state()))
        r = ipc("arm_shortcut")
        check(f"{case_id}: and by shortcut", not r["ok"] and state() == before, (r, state()))
        r = phone.call("POST", "/v1/protect", {"arm": True, "pin": "4821"})[1]
        check(f"{case_id}: and from the phone, which is told why", not r["ok"] and "test" in r["error"] and state() == before, r)
        ipc("drill_stop")
        check(f"{case_id}: afterwards the settings are back and it is off",
              state() == "disarmed" and ipc("get_config")["data"]["auto_lock"] is True)


def main():
    os.makedirs(f"{TMP}/bin")
    os.makedirs(f"{TMP}/sys")
    script("notify-send", f'echo "$@" >> {NOTICES}')
    script("gdbus", f'''case "$*" in
  *ScreenSaver.Lock*) echo lock >> {LOCKS}; echo 1 > {TMP}/sys/locked ;;
  *ScreenSaver.GetActive*) if [ "$(cat {TMP}/sys/locked)" = 1 ]; then echo "(true,)"; else echo "(false,)"; fi ;;
  *IdleMonitor*) echo "(uint64 100,)" ;;
esac''')
    script("pw-play", "sleep 1")
    script("systemctl", "exit 0")
    script("systemd-inhibit", "exec cat")
    sensor("lid", 0), sensor("power", 1), sensor("online", 1), sensor("locked", 0), sensor("idle", 100)
    for each in PORTS.values():
        port(each)
    with open(f"{TMP}/camera.jpg", "wb") as f:
        f.write(b"\xff\xd8\xff\xe0TEST-PHOTO\xff\xd9")
    fake = e2e.FakeInput(f"{TMP}/input.sock")
    daemon, _ = e2e.start_daemon()
    try:
        ipc("set_pin", new="4821")
        e2e.PIN = "4821"
        base = ipc("get_config")["data"]
        base.update(lan_port=e2e.LAN_PORT + 10, photo_enabled=False, lid_alert=False, power_alert=False, battery_alert=False,
                    keep_unmuted=False, ready_sound=False, lock_after_detect=False, arm_on_idle_lock=False)
        check("settings saved", until(lambda: ipc("set_config", config=base)["ok"], 70))
        phone = e2e.Phone(ipc("pair_start")["data"]["uri"])
        req = phone.call("POST", "/v1/pair", {"code": phone.code, "name": "Matrix phone"})[1]
        ipc("pair_decide", approve=True)
        phone.token = phone.call("GET", f"/v1/pair?request={req['request']}")[1]["token"]
        for route in ROUTES:
            print(route)
            for auto_lock, later, notice, grace in itertools.product((True, False), (False, True), (True, False), (0, GRACE)):
                # The lock timing means nothing while locking is off.
                if auto_lock or not later:
                    case(route, phone, base, auto_lock, later, notice, grace)
        cancelled(phone, base)
        own_lock(phone, base)
        during_a_test(phone, base)
    finally:
        ipc("disarm")
        daemon.terminate()
        daemon.wait()
    print(f"\n{sum(e2e.results)}/{len(e2e.results)} checks passed")
    sys.exit(0 if all(e2e.results) else 1)


if __name__ == "__main__":
    main()
