#!/usr/bin/env python3
"""Tests the `nosysnooper` CLI, the features added with it and the uninstaller,
against the real daemon. Stand-ins are the same as in e2e.py.

    cargo build --features nosysnooper-daemon/test-hooks && python3 tests/cli.py
"""
import json, os, shutil, subprocess, sys, threading, time
import e2e
from e2e import BIN, TMP, ROOT, check, until, ipc

LAN_PORT = 47813
e2e.LAN_PORT = LAN_PORT


def env():
    return {**os.environ, "NOSYSNOOPER_RUNTIME_DIR": f"{TMP}/run", "PATH": f"{TMP}/bin:{os.environ['PATH']}", "HOME": TMP}


def cli(*args, pin=None, extra_env=None):
    cmd = [f"{BIN}/nosysnooper", *args] + (["--pin-stdin"] if pin is not None else [])
    return subprocess.run(cmd, env={**env(), **(extra_env or {})}, input=(pin + "\n") if pin is not None else "",
                          capture_output=True, text=True, timeout=40)


def data(*args, **kw):
    return json.loads(cli(*args, "--json", **kw).stdout)["data"]


def stub(name, body):
    with open(f"{TMP}/bin/{name}", "w") as f:
        f.write("#!/bin/sh\n" + body + "\n")
    os.chmod(f"{TMP}/bin/{name}", 0o755)


def state():
    return data("status")["state"]["name"]


def run(fake):
    print("basics")
    r = cli("status", "--json", extra_env={"NOSYSNOOPER_RUNTIME_DIR": f"{TMP}/nothing"})
    check("no service: exit 3 and a JSON error", r.returncode == 3 and json.loads(r.stdout)["code"] == "no_service", r.stdout)
    daemon, _ = e2e.start_daemon()
    st = data("status")
    check("status reports state, input and cameras",
          st["state"]["name"] == "disarmed" and st["input"]["ok"] and "cameras" in st)
    check("help and exit codes documented", "Exit codes" in cli("--help").stdout)
    check("bad arguments exit 2", cli("frobnicate").returncode == 2)
    for shell in ("bash", "zsh", "fish"):
        check(f"{shell} completions", "nosysnooper" in cli("completions", shell).stdout)
    check("version", data("version")["cli"] == data("version")["service"])

    print("PIN and configuration")
    r = cli("arm")
    check("arming without a PIN: exit 4", r.returncode == 4 and state() == "disarmed", r.stderr)
    r = cli("pin", "set", pin="4821")
    check("PIN set from the CLI", r.returncode == 0 and "Recovery code" in r.stdout, r.stderr)
    check("there is no command to remove the PIN", cli("pin", "remove").returncode == 2)
    for key, value in [("grace_secs", "0"), ("photo_interval_secs", "2"), ("lan_port", str(LAN_PORT)), ("custom.keys", "off")]:
        check(f"set {key}", cli("config", "set", key, value, pin="4821").returncode == 0)
    check("get sees it", cli("config", "get", "grace_secs").stdout.strip() == "0")
    check("out of range refused", cli("config", "set", "photo_interval_secs", "0", pin="4821").returncode == 2)
    check("wrong type refused", cli("config", "set", "pc_alarm", "maybe", pin="4821").returncode == 2)
    check("unknown key refused", cli("config", "set", "nope", "1", pin="4821").returncode == 2)

    check("arm", cli("arm").returncode == 0 and state() == "armed") if state() != "armed" else None
    check("disarm without PIN: exit 4", cli("disarm").returncode == 4 and state() == "armed")
    check("wrong PIN: exit 4", cli("disarm", pin="0000").returncode == 4)
    check("there are no pause or resume commands", cli("pause").returncode == 2 and cli("resume").returncode == 2)
    check("service stop refused while on", cli("service", "stop").returncode == 1)
    check("shutdown refused while on", ipc("shutdown")["ok"] is False)
    check("disarm with PIN", cli("disarm", pin="4821").returncode == 0 and state() == "disarmed")
    fake.send("key")
    time.sleep(0.4)
    check("nothing recorded while off", data("incidents") == [])

    print("incidents")
    for device, kind, source in [("Test keyboard", "key", "keyboard"), ("Acme Touchpad", "touch", "touchpad"), ("USB Mouse", "click", "mouse")]:
        n = len(data("incidents"))
        cli("arm")
        time.sleep(0.3)
        fake.send(kind, device=device, source=source)
        until(lambda: len(data("incidents")) > n)
        time.sleep(0.3)
        cli("disarm", pin="4821")
    all_ = data("incidents")
    check("three recorded", len(all_) == 3, all_)
    check("filter by source", [i["source"] for i in data("incidents", "--source", "touchpad")] == ["touchpad"])
    check("filter by date", data("incidents", "--since", "2099-01-01") == [] and len(data("incidents", "--until", "2099-01-01")) == 3)
    check("bad date: exit 2", cli("incidents", "--since", "soon").returncode == 2)
    first = all_[0]["id"]
    check("show", data("incidents", "show", first)["id"] == first)
    check("unknown id: exit 6", cli("incidents", "show", "nope").returncode == 6)
    ids = [i["id"] for i in all_]
    cli("incidents", "note", ids[0], "-t", "first", pin="4821")
    r = cli("incidents", "note", ids[0], ids[1], "-t", "shared note", pin="4821")
    notes = {i["id"]: i["notes"] for i in data("incidents")}
    check("one note on several, keeping earlier notes",
          r.returncode == 0 and notes[ids[0]] == "first\nshared note" and notes[ids[1]] == "shared note", notes)
    check("review several", cli("incidents", "review", "--all", pin="4821").returncode == 0 and data("incidents", "--unreviewed") == [])
    check("export", cli("incidents", "export", first, pin="4821").returncode == 0 and os.path.exists(f"{TMP}/Downloads/nosysnooper-{first}/incident.json"))
    check("delete needs confirmation: exit 8", cli("incidents", "delete", first).returncode == 8)
    check("delete needs the PIN", cli("incidents", "delete", first, "--yes").returncode == 4)
    check("a bad id in a list deletes nothing",
          cli("incidents", "delete", first, "nope", "--yes", pin="4821").returncode == 6 and len(data("incidents")) == 3)
    check("delete two", cli("incidents", "delete", ids[0], ids[1], "--yes", pin="4821").returncode == 0 and len(data("incidents")) == 1)
    check("delete all", cli("incidents", "delete", "--all", "--yes", pin="4821").returncode == 0 and data("incidents") == [])

    print("phones and live state")
    phones = []
    for name in ("Phone A", "Phone B", "Phone C"):
        phone = e2e.Phone(ipc("pair_start", pin="4821")["data"]["uri"])
        req = phone.call("POST", "/v1/pair", {"code": phone.code, "name": name})[1]
        ipc("pair_decide", pin="4821", approve=True)
        phone.token = phone.call("GET", f"/v1/pair?request={req['request']}")[1]["token"]
        phones.append(phone)
    listed = data("devices")["devices"]
    check("devices listed", [d["name"] for d in listed] == ["Phone A", "Phone B", "Phone C"])

    def waiting_phone(change, known):
        heard = {}
        def poll():
            start = time.time()
            heard["reply"] = phones[0].call("GET", f"/v1/events?after=999999&wait=20&state={known}&alarm=false")[1]
            heard["took"] = time.time() - start
        t = threading.Thread(target=poll)
        t.start()
        time.sleep(1)
        change()
        t.join(25)
        return heard

    ipc("disarm", pin="4821")
    h = waiting_phone(lambda: cli("arm"), "disarmed")
    check("a waiting phone hears of arming at once", h["reply"]["state"]["name"] == "armed" and h["took"] < 2.5, h)
    h = waiting_phone(lambda: cli("disarm", pin="4821"), "armed")
    check("and of disarming", h["reply"]["state"]["name"] == "disarmed" and h["took"] < 2.5, h)

    def answer(phone):
        for e in phone.call("GET", "/v1/events?after=0&wait=12")[1]["events"]:
            phone.call("POST", "/v1/ack", {"incident_id": e["incident"]["id"]})
    threads = [threading.Thread(target=answer, args=(p,)) for p in phones]
    [t.start() for t in threads]
    cli("config", "set", "phone_alarm", "on", pin="4821")
    r = cli("alarm", "test", "--phone", "--json", pin="4821")
    [t.join(15) for t in threads]
    check("phone alarm test reports receipt", r.returncode == 0 and json.loads(r.stdout)["data"] == {"received": 3, "total": 3}, r.stdout)
    check("the phone test is running", data("status")["phone_test"] is not None)
    check("alarm stop also stops the phone test",
          cli("alarm", "stop", pin="4821").returncode == 0 and data("status")["phone_test"] is None)
    check("remove one phone", cli("devices", "remove", listed[0]["id"], "--yes", pin="4821").returncode == 0 and len(data("devices")["devices"]) == 2)
    check("remove all", cli("devices", "remove", "--all", "--yes", pin="4821").returncode == 0 and data("devices")["devices"] == [])

    print("watch, logs, degraded")
    watch = subprocess.Popen([f"{BIN}/nosysnooper", "watch", "--json"], env=env(), stdout=subprocess.PIPE, text=True)
    time.sleep(0.8)
    cli("arm")
    time.sleep(0.8)
    fake.send("key")
    time.sleep(1.5)
    watch.terminate()
    events = [json.loads(l) for l in watch.stdout.read().splitlines()]
    check("watch streams state changes and incidents",
          {"state", "incident"} <= {e["type"] for e in events} and any(e["type"] == "state" and e["status"]["state"]["name"] == "armed" for e in events), events)
    check("logs", "protection armed" in cli("logs").stdout)
    fake.stop()
    until(lambda: ipc("status")["data"]["state"]["name"] == "degraded")
    check("degraded status: exit 7", cli("status").returncode == 7)
    fake.start()
    until(lambda: ipc("status")["data"]["state"]["name"] != "degraded", 15)

    print("camera")
    daemon.terminate()
    daemon.wait()
    flag = f"{TMP}/busy"
    os.environ["NOSYSNOOPER_TEST_CAMERA_BUSY"] = flag
    daemon, _ = e2e.start_daemon()
    check("free camera is not marked busy", ipc("cameras")["data"][0]["busy"] is False)
    open(flag, "w").close()
    check("busy camera is reported", ipc("cameras")["data"][0]["busy"] is True)
    check("status says the camera is in use", "in use by another app" in cli("status").stdout)
    del os.environ["NOSYSNOOPER_TEST_CAMERA_BUSY"]

    print("uninstall")
    check("authorisation needs the PIN", ipc("authorize_uninstall").get("code") == "pin_required")
    check("authorisation disarms", ipc("authorize_uninstall", pin="4821")["ok"] and state() == "disarmed")
    check("shutdown allowed when off", ipc("shutdown")["ok"] and until(lambda: daemon.poll() is not None))
    uninstaller(False)
    uninstaller(True)


def uninstaller(wipe):
    """Runs the real scripts against a throwaway file tree."""
    root, home = f"{TMP}/root", f"{TMP}/home"
    shutil.rmtree(root, ignore_errors=True)
    shutil.rmtree(home, ignore_errors=True)
    installed = ["usr/local/bin/nosysnooper", "usr/local/bin/nosysnooperd", "etc/systemd/system/nosysnooper-input.service"]
    mine = ["Desktop/nosysnooper.desktop", ".config/autostart/nosysnooper-tray.desktop", ".local/share/nosysnooper/nosysnooper.db"]
    for base, files in ((root, installed), (home, mine)):
        for f in files:
            os.makedirs(os.path.dirname(f"{base}/{f}"), exist_ok=True)
            open(f"{base}/{f}", "w").close()
    shutil.copy(os.path.join(os.path.dirname(os.path.abspath(__file__)), "fake_gsettings.py"), f"{TMP}/bin/gsettings")
    os.chmod(f"{TMP}/bin/gsettings", 0o755)
    media = "org.gnome.settings-daemon.plugins.media-keys"
    base = "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/"
    with open(f"{TMP}/bin/gsettings.json", "w") as f:
        json.dump({f"{media} custom-keybindings": f"['{base}custom0/', '{base}nosysnooper-open/', '{base}nosysnooper-arm/']",
                   f"{media}.custom-keybinding:{base}custom0/ binding": "'<Super>k'",
                   f"{media}.custom-keybinding:{base}nosysnooper-open/ binding": "'<Control><Alt>v'"}, f)
    # The script refuses to run as root, which CI containers often are.
    stub("id", "echo 1000")
    for name in ("systemctl", "groupdel"):
        stub(name, "exit 0")
    stub("notify-send", f'echo "$@" >> {TMP}/notices')
    stub("xdg-user-dir", f"echo {home}/Desktop")
    open(f"{TMP}/notices", "w").close()
    e = {**env(), "HOME": home, "NOSYSNOOPER_ELEVATE": f"env NOSYSNOOPER_ROOT={root}"}
    for k in ("XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_CACHE_HOME"):
        e.pop(k, None)
    args = ["sh", f"{ROOT}/packaging/uninstall.sh"] + (["--delete-data"] if wipe else [])
    r = subprocess.run(args, env=e, capture_output=True, text=True, timeout=20)
    gone = not any(os.path.exists(f"{root}/{f}") for f in installed) and not os.path.exists(f"{home}/{mine[0]}")
    kept = os.path.exists(f"{home}/{mine[2]}")
    check(f"uninstall {'with' if wipe else 'without'} data removal", r.returncode == 0 and gone and kept != wipe, r.stdout)
    left = json.load(open(f"{TMP}/bin/gsettings.json"))
    listed = left[f"{media} custom-keybindings"]
    check("its shortcuts are removed and yours are kept", listed == f"['{base}custom0/']" and not any("nosysnooper-" in k for k in left), left)
    check("each step is shown", "Removed /usr/local/bin/nosysnooperd" in r.stdout and "Finished" in r.stdout, r.stdout)
    notices = open(f"{TMP}/notices").read()
    check("notified at start and end", "Removal has started" in notices and "Uninstall finished" in notices, notices)
    if not wipe:
        r = subprocess.run(args, env={**e, "NOSYSNOOPER_ELEVATE": "false"}, capture_output=True, text=True)
        check("refused permission removes nothing", r.returncode == 1 and kept and "not removed" in r.stdout)


def main():
    os.makedirs(f"{TMP}/bin")
    stub("pw-play", "sleep 1")
    stub("systemctl", "exit 0")
    stub("notify-send", "exit 0")
    with open(f"{TMP}/camera.jpg", "wb") as f:
        f.write(b"\xff\xd8\xff\xe0TEST-PHOTO\xff\xd9")
    fake = e2e.FakeInput(f"{TMP}/input.sock")
    try:
        run(fake)
    finally:
        for p in STARTED:
            p.poll() is None and p.kill()


STARTED = []
_start = e2e.start_daemon


def tracked():
    p, v = _start()
    STARTED.append(p)
    return p, v


e2e.start_daemon = tracked

if __name__ == "__main__":
    main()
    failed = e2e.results.count(False)
    print(f"\n{len(e2e.results) - failed}/{len(e2e.results)} passed")
    if failed:
        print(open(f"{TMP}/daemon.log").read()[-2000:])
    shutil.rmtree(TMP, ignore_errors=True)
    sys.exit(1 if failed else 0)
