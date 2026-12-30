#!/usr/bin/env python3
"""End-to-end test of the real daemon and relay.

Stands in for exactly three things that a CI machine lacks: the input devices
(a socket speaking the input service protocol), the camera (a JPEG file, needs
the test-hooks build) and the phone (HTTPS with certificate pinning).

    cargo build --features nosysnooper-daemon/test-hooks && python3 tests/e2e.py
"""
import base64, hashlib, http.client, json, os, shutil, signal, socket, ssl, subprocess, sys, tempfile, threading, time, urllib.error, urllib.parse, urllib.request
from cryptography.hazmat.primitives.ciphers.aead import AESGCM

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BIN = os.path.join(os.environ.get("CARGO_TARGET_DIR", os.path.join(ROOT, "target")), "debug")
TMP = tempfile.mkdtemp(prefix="nosysnooper-e2e-")
RELAY_PORT, LAN_PORT = 47811, 47812
results = []


def check(name, ok, extra=""):
    results.append(bool(ok))
    print(("  ok   " if ok else "  FAIL ") + name + ("" if ok else f"  {extra}"))


def until(fn, timeout=10):
    end = time.time() + timeout
    while time.time() < end:
        v = fn()
        if v:
            return v
        time.sleep(0.1)
    return None


class FakeInput:
    def __init__(self, path):
        self.path, self.clients = path, []
        self.start()

    def start(self):
        if os.path.exists(self.path):
            os.unlink(self.path)
        self.srv = socket.socket(socket.AF_UNIX)
        self.srv.bind(self.path)
        self.srv.listen()
        threading.Thread(target=self.accept, args=(self.srv,), daemon=True).start()

    def accept(self, srv):
        while True:
            try:
                c, _ = srv.accept()
            except OSError:
                return
            c.sendall(b'{"type":"hello","version":1,"devices":2,"error":null}\n')
            self.clients.append(c)

    def send(self, kind, synthetic=False, magnitude=0, device="Test keyboard", source="other"):
        msg = {"type": "input", "kind": kind, "device": device, "synthetic": synthetic, "magnitude": magnitude, "source": source}
        for c in list(self.clients):
            try:
                c.sendall((json.dumps(msg) + "\n").encode())
            except OSError:
                self.clients.remove(c)

    def stop(self):
        self.srv.shutdown(socket.SHUT_RDWR)
        self.srv.close()
        for c in self.clients:
            c.shutdown(socket.SHUT_RDWR)
        self.clients.clear()
        os.unlink(self.path)


PIN = None  # the signed-in PIN, sent unless a call gives its own


def ipc(cmd, pin=None, **kw):
    s = socket.socket(socket.AF_UNIX)
    s.connect(f"{TMP}/run/daemon.sock")
    req = {"cmd": cmd, **kw}
    if pin is None:
        pin = PIN
    if pin:
        req["pin"] = pin
    s.sendall((json.dumps(req) + "\n").encode())
    r = json.loads(s.makefile().readline())
    s.close()
    return r


def incidents(pin=None):
    return ipc("incidents")["data"]


def state():
    return ipc("status")["data"]["state"]["name"]


class Phone:
    def __init__(self, uri):
        q = dict(urllib.parse.parse_qsl(urllib.parse.urlparse(uri).query))
        self.fp, self.port, self.code, self.token = q["f"], int(q["p"]), q["c"], None

    def call(self, method, path, body=None, token=None, fp=None):
        ctx = ssl.create_default_context()
        ctx.check_hostname, ctx.verify_mode = False, ssl.CERT_NONE
        c = http.client.HTTPSConnection("127.0.0.1", self.port, context=ctx, timeout=30)
        c.connect()
        if hashlib.sha256(c.sock.getpeercert(True)).hexdigest() != (fp or self.fp):
            raise ssl.SSLError("certificate pin mismatch")
        headers = {"Authorization": f"Bearer {token or self.token}"} if (token or self.token) else {}
        c.request(method, path, json.dumps(body) if body else None, headers)
        r = c.getresponse()
        data = r.read()
        return r.status, (json.loads(data) if r.getheader("content-type") == "application/json" else data)


def phone_test(phone, cfg):
    print("test sent to phones, and stopping it")
    ipc("disarm")
    on = {**cfg, "phone_alarm": True, "remote_notify": True}
    ipc("set_config", config=on)
    now = lambda: ipc("status")["data"]["phone_test"]
    feed = lambda extra="": phone.call("GET", f"/v1/events?after=999999{extra}")[1]
    check("no phone test to begin with", now() is None and feed()["phone_test"] is None)
    sent = ipc("test_remote")["data"]
    first = sent["id"]
    check("a test rings the phones", sent["ringing"] and now() == first)
    seen = feed()
    check("a phone is told which test is running", seen["phone_test"] == first and first not in seen["tests_over"])
    heard = []
    poll = threading.Thread(target=lambda: heard.append(feed(f"&wait=20&rev={seen['rev']}")))
    started = time.time()
    poll.start()
    time.sleep(0.5)
    check("stopping it on the computer", ipc("stop_phone_test")["ok"] and now() is None)
    poll.join(25)
    check("waiting phones hear the stop at once",
          time.time() - started < 5 and first in heard[0]["tests_over"] and heard[0]["phone_test"] is None, heard)
    check("stopping again does no harm", ipc("stop_phone_test")["ok"])

    second = ipc("test_remote")["data"]["id"]
    check("stopping needs a paired phone", phone.call("POST", "/v1/stop_test", {"id": second}, token="bad")[0] == 401)
    check("stopping needs the test's name", phone.call("POST", "/v1/stop_test", {})[0] == 400)
    phone.call("POST", "/v1/stop_test", {"id": first})
    check("an old test cannot stop a new one", now() == second)
    phone.call("POST", "/v1/stop_test", {"id": second})
    check("a phone can stop the test", now() is None and second in feed()["tests_over"])

    third = ipc("test_remote")["data"]["id"]
    fourth = ipc("test_remote")["data"]["id"]
    check("a new test replaces the one before", now() == fourth and third in feed()["tests_over"])
    ipc("arm")
    check("arming ends the test", now() is None and fourth in feed()["tests_over"])
    ipc("disarm")

    ipc("test_remote")
    ipc("set_config", config={**on, "phone_alarm": False})
    check("switching phone alarms off ends the test", now() is None)
    quiet = ipc("test_remote")["data"]
    check("with phone alarms off only a notification is sent", not quiet["ringing"] and now() is None and quiet["id"] in feed()["tests_over"])
    ipc("set_config", config=on)
    last = ipc("test_remote")["data"]["id"]
    time.sleep(27)
    check("the test is still running shortly before its time is up", now() == last)
    check("and ends by itself after 30 seconds", until(lambda: now() is None, 8) and last in feed()["tests_over"])
    check("the number of finished tests kept is small", len(feed()["tests_over"]) == 4)
    ipc("set_config", config=cfg)


def stand_ins():
    """Never the real screen lock, notifications, sound or service manager: the
    tests may run on the owner's own desktop. A test can replace any of these."""
    for name in ("gdbus", "loginctl", "notify-send", "pw-play", "paplay", "pactl", "wpctl", "systemctl", "systemd-inhibit"):
        path = f"{TMP}/bin/{name}"
        if not os.path.exists(path):
            with open(path, "w") as f:
                f.write("#!/bin/sh\n" + ("exec cat\n" if name == "systemd-inhibit" else "exit 0\n"))
            os.chmod(path, 0o755)


def start_daemon():
    env = {**os.environ, "NOSYSNOOPER_DATA_DIR": f"{TMP}/data", "NOSYSNOOPER_RUNTIME_DIR": f"{TMP}/run",
           "NOSYSNOOPER_INPUT_SOCKET": f"{TMP}/input.sock", "NOSYSNOOPER_TEST_SYS": f"{TMP}/sys", "NOSYSNOOPER_TEST_PHOTO": f"{TMP}/camera.jpg",
           "PATH": f"{TMP}/bin:{os.environ['PATH']}", "HOME": TMP, "NOSYSNOOPER_TEST_GSETTINGS": f"{TMP}/bin/gsettings"}
    if not os.path.exists(f"{TMP}/bin/gsettings"):
        shutil.copy(os.path.join(os.path.dirname(os.path.abspath(__file__)), "fake_gsettings.py"), f"{TMP}/bin/gsettings")
        os.chmod(f"{TMP}/bin/gsettings", 0o755)
    stand_ins()
    p = subprocess.Popen([f"{BIN}/nosysnooperd"], env=env, stderr=open(f"{TMP}/daemon.log", "a"))
    until(lambda: os.path.exists(f"{TMP}/run/daemon.sock"))
    time.sleep(0.3)
    return p, env


procs = {}


def main():
    os.makedirs(f"{TMP}/bin")
    # A stand-in audio player that records that it was asked to play.
    with open(f"{TMP}/bin/pw-play", "w") as f:
        # The short "protection is active" sound is noted apart from alarms.
        f.write(f"#!/bin/sh\ncase \"$*\" in *active.wav) echo x >> {TMP}/chirps; sleep 1 ;; *) echo \"$@\" >> {TMP}/played; sleep 1 ;; esac\n")
    os.chmod(f"{TMP}/bin/pw-play", 0o755)
    with open(f"{TMP}/bin/notify-send", "w") as f:
        f.write(f'#!/bin/sh\necho "$@" >> {TMP}/notices\n')
    os.chmod(f"{TMP}/bin/notify-send", 0o755)
    with open(f"{TMP}/camera.jpg", "wb") as f:
        f.write(b"\xff\xd8\xff\xe0TEST-PHOTO\xff\xd9")
    # Lid open, charger in, connected. Stand-ins record what was asked of the system.
    os.makedirs(f"{TMP}/sys")
    sensor("lid", 0), sensor("power", 1), sensor("online", 1)
    for name, body in (("systemd-inhibit", f'echo "$1" >> {TMP}/inhibits\nexec cat'), ("systemctl", f'echo "$@" >> {TMP}/systemctl')):
        with open(f"{TMP}/bin/{name}", "w") as f:
            f.write(f"#!/bin/sh\n{body}\n")
        os.chmod(f"{TMP}/bin/{name}", 0o755)
    fake = FakeInput(f"{TMP}/input.sock")
    relay = subprocess.Popen([f"{BIN}/nosysnooper-relay", f"127.0.0.1:{RELAY_PORT}"], stderr=subprocess.DEVNULL)
    daemon, env = start_daemon()
    procs["relay"] = relay
    try:
        run(fake, daemon, env)
    finally:
        for p in (procs["relay"], daemon):
            p.poll() is None and p.kill()



def run(fake, daemon, env):
    global PIN
    with open(f"{TMP}/bin/gdbus", "w") as f:
        f.write(f'#!/bin/sh\ncase "$*" in *ScreenSaver.Lock*) echo lock >> {TMP}/locks;; esac\n')
    os.chmod(f"{TMP}/bin/gdbus", 0o755)
    print("setup")
    check("arming needs a PIN first", ipc("arm").get("code") == "pin_unset" and state() == "disarmed")
    check("set PIN returns recovery code", bool(ipc("set_pin", new="4821")["data"]["recovery_code"]))
    check("the PIN cannot be removed", not ipc("set_pin", new="", current="4821")["ok"] and ipc("status")["data"]["pin_set"])
    check("sign-in checks the PIN", ipc("verify_pin", pin="4821")["ok"] and ipc("verify_pin", pin="1111").get("code") == "pin_wrong")
    PIN = "4821"
    ipc("verify_pin")
    cfg = ipc("get_config")["data"]
    cfg.update(grace_secs=1, lan_port=LAN_PORT, relay_url=f"http://127.0.0.1:{RELAY_PORT}",
               pc_alarm=False, phone_alarm=False, alarm_start_delay_secs=0,
               ready_sound=True, auto_lock=False)
    check("settings saved", ipc("set_config", config=cfg)["ok"])
    check("invalid settings rejected", not ipc("set_config", config={**cfg, "camera_path": "/etc/passwd"})["ok"])

    print("pairing")
    uri = ipc("pair_start")["data"]["uri"]
    phone = Phone(uri)
    check("wrong code refused", phone.call("POST", "/v1/pair", {"code": "nope", "name": "x"})[0] == 403)
    status, req = phone.call("POST", "/v1/pair", {"code": phone.code, "name": "Test phone"})
    check("pair request accepted", status == 200)
    check("code is single use", phone.call("POST", "/v1/pair", {"code": phone.code, "name": "evil"})[0] == 403)
    check("nothing granted before approval", phone.call("GET", f"/v1/pair?request={req['request']}")[1] == {"status": "pending"})
    seen = ipc("pair_status")["data"]
    check("desktop shows the same digits", seen.get("confirm") == req["confirm"])
    ipc("pair_decide", approve=True)
    grant = phone.call("GET", f"/v1/pair?request={req['request']}")[1]
    phone.token = grant.get("token")
    check("approved phone gets credentials once",
          bool(phone.token) and phone.call("GET", f"/v1/pair?request={req['request']}")[0] == 403)
    check("requests without a token are refused", phone.call("GET", "/v1/events", token="bad")[0] == 401)
    try:
        phone.call("GET", "/v1/events", fp="0" * 64)
        check("certificate pin enforced", False)
    except ssl.SSLError:
        check("certificate pin enforced", True)

    print("grace period and the protection-active sound")
    chirps = lambda: len(open(f"{TMP}/chirps").read().split()) if os.path.exists(f"{TMP}/chirps") else 0
    ipc("set_config", config={**cfg, "grace_secs": 3})
    check("armed with a countdown", ipc("arm")["ok"] and 2000 < ipc("status")["data"]["grace_remaining_ms"] <= 3000)
    events = phone.call("GET", "/v1/events?after=0")[1]
    check("the phone is told how long is left", 0 < events["starts_in_ms"] <= 3000 and events["phone_alarm"] is False)
    check("no sound during the countdown", chirps() == 0)
    check("one sound when it becomes active", until(lambda: chirps() == 1, 6) and ipc("status")["data"]["grace_remaining_ms"] == 0)
    ipc("disarm")
    ipc("arm"), ipc("disarm")
    time.sleep(3.5)
    check("disarming during the countdown cancels the sound", chirps() == 1)
    ipc("set_config", config={**cfg, "grace_secs": 0, "ready_sound": False})
    ipc("arm")
    check("no grace period means active at once", ipc("status")["data"]["grace_remaining_ms"] == 0)
    time.sleep(0.5)
    check("the sound can be turned off", chirps() == 1)
    ipc("disarm")
    ipc("set_config", config={**cfg, "grace_secs": 0})
    ipc("arm")
    check("it sounds at once without a grace period", until(lambda: chirps() == 2, 3))
    ipc("disarm")
    ipc("set_config", config={**cfg, "grace_secs": 2})
    ipc("arm")
    events = phone.call("GET", "/v1/events?after=0")[1]
    first = events["armed_id"]
    check("during the countdown the phone is told it is not active yet", first and events["active_for_ms"] is None)
    ipc("set_config", config={**cfg, "grace_secs": 600})
    check("changing the grace period does not stretch a running countdown", ipc("status")["data"]["grace_remaining_ms"] <= 2000)
    until(lambda: ipc("status")["data"]["grace_remaining_ms"] == 0, 4)
    check("or restart it once protection is active", ipc("status")["data"]["grace_remaining_ms"] == 0)
    events = phone.call("GET", "/v1/events?after=0")[1]
    check("and then how long it has been active", events["armed_id"] == first and events["active_for_ms"] >= 0)
    ipc("disarm")
    events = phone.call("GET", "/v1/events?after=0")[1]
    check("nothing to announce once disarmed", events["armed_id"] is None and events["active_for_ms"] is None)
    ipc("set_config", config={**cfg, "grace_secs": 0, "pc_alarm": True})
    ipc("test_alarm")
    ipc("arm")
    check("arming ends a sound being tried out", not ipc("status")["data"]["alarm_active"])
    ipc("disarm")
    time.sleep(1.2)
    if os.path.exists(f"{TMP}/played"):
        os.remove(f"{TMP}/played")
    check("a negative grace period is refused", not ipc("set_config", config={**cfg, "grace_secs": -1})["ok"])
    check("a fraction is refused", not ipc("set_config", config={**cfg, "grace_secs": 1.5})["ok"])
    ipc("set_config", config=cfg)

    print("detection")
    check("armed", ipc("arm")["ok"] and state() == "armed")
    fake.send("key")
    time.sleep(0.3)
    check("grace period ignores own input", incidents() == [])
    time.sleep(1)
    fake.send("key", synthetic=True)
    fake.send("motion", magnitude=3)
    time.sleep(0.3)
    check("synthetic and tiny motion ignored", incidents() == [])
    fake.send("key")
    i = until(lambda: next((x for x in incidents() if x["capture"]["status"] == "captured"), None))
    check("incident recorded with photo", i is not None)
    fake.send("click")
    time.sleep(0.3)
    check("later activity joins the same incident", len(incidents()) == 1 and incidents()[0]["repeats"] == 1)
    events = phone.call("GET", "/v1/events?after=0&wait=5")[1]["events"]
    check("phone receives the incident", [e["incident"]["id"] for e in events] == [i["id"]])
    check("phone downloads the photo", b"TEST-PHOTO" in phone.call("GET", f"/v1/photo?id={i['id']}")[1])
    check("photo is encrypted on disk", b"TEST-PHOTO" not in open(f"{TMP}/data/evidence/{i['id']}.enc", "rb").read())

    relay = grant["relay"]
    def from_relay():
        r = urllib.request.Request(f"{relay['url']}/c/{relay['channel']}/down?after=0",
                                   headers={"Authorization": f"Bearer {relay['read']}"})
        try:
            return json.load(urllib.request.urlopen(r))["messages"]
        except urllib.error.HTTPError:
            return []  # nothing published yet
    msgs = until(lambda: from_relay())
    blob = base64.b64decode(msgs[0]["data"]) if msgs else b""
    check("relay holds no plaintext", bool(blob) and b"incident" not in blob)
    key = AESGCM(base64.b64decode(relay["key"]))
    payload = json.loads(key.decrypt(blob[:12], blob[12:], f"{relay['channel']}:down".encode()))
    check("phone can decrypt the relayed incident and photo",
          payload["incident"]["id"] == i["id"] and b"TEST-PHOTO" in base64.b64decode(payload["photo"]))
    def relay_state(channel=None):
        r = urllib.request.Request(f"{relay['url']}/c/{channel or relay['channel']}/state",
                                   headers={"Authorization": f"Bearer {relay['read']}"})
        try:
            sealed = json.load(urllib.request.urlopen(r))["data"]
        except urllib.error.HTTPError:
            return None
        if not sealed:
            return None
        raw = base64.b64decode(sealed)
        return json.loads(key.decrypt(raw[:12], raw[12:], f"{relay['channel']}:state".encode()))
    check("relay carries armed status", until(lambda: (relay_state() or {}).get("state") in ("armed", "alerting", "triggered"), 8))
    ipc("disarm")
    check("relay carries disarmed status within seconds", until(lambda: (relay_state() or {}).get("state") == "disarmed", 5))
    check("relay status is current", abs(time.time() * 1000 - relay_state()["at_ms"]) < 20000)
    write = urllib.request.Request(f"{relay['url']}/c/{relay['channel']}/state", data=b"forged",
                                   headers={"Authorization": f"Bearer {relay['read']}"})
    try:
        urllib.request.urlopen(write)
        check("a phone cannot overwrite the status", False)
    except urllib.error.HTTPError as e:
        check("a phone cannot overwrite the status", e.code == 403)
    ipc("arm")
    check("no alarm when disabled", not os.path.exists(f"{TMP}/played") and incidents()[0]["alarm"] == "disabled")
    phone.call("POST", "/v1/ack", {"incident_id": i["id"]})
    check("delivery shows acknowledged", incidents()[0]["deliveries"][0]["status"] == "acked")
    check("acknowledged events are not re-sent", phone.call("GET", "/v1/events?after=0")[1]["events"] == [])

    phone_test(phone, cfg)

    print("alarms and PIN")
    ipc("disarm")
    ipc("test_alarm")
    check("a test alarm is marked as one", ipc("status")["data"]["test_alarm"])
    ipc("stop_alarm")
    check("and stops", not ipc("status")["data"]["test_alarm"] and not ipc("status")["data"]["alarm_active"])
    if os.path.exists(f"{TMP}/played"):
        os.remove(f"{TMP}/played")
    cfg.update(pc_alarm=True, phone_alarm=True)
    check("settings need the PIN", ipc("set_config", pin="", config=cfg).get("code") == "pin_required")
    ipc("set_config", pin="4821", config=cfg)
    ipc("arm")
    time.sleep(1.2)
    fake.send("click")
    check("local alarm plays when enabled", until(lambda: os.path.exists(f"{TMP}/played")))
    check("alarm recorded", until(lambda: incidents()[0]["alarm"] == "sounded"))
    check("phone alarm flag sent", incidents()[0]["phone_alarm"] is True)
    check("a real alarm is not called a test", not ipc("status")["data"]["test_alarm"] and not ipc("test_alarm")["ok"])
    time.sleep(3.5)
    check("alarm keeps sounding until stopped", ipc("status")["data"]["alarm_active"] and len(open(f"{TMP}/played").read().splitlines()) >= 2)
    check("the old unprotected stop route is gone", phone.call("POST", "/v1/stop-alarm", {})[0] == 404 and state() != "disarmed")
    r = phone.call("POST", "/v1/protect", {"arm": False, "pin": "0000"})[1]
    check("phone cannot disarm with a wrong PIN", r["ok"] is False and r["error"] and state() != "disarmed", r)
    r = phone.call("POST", "/v1/protect", {"arm": False, "pin": "4821"})[1]
    check("phone disarms with the PIN, ending the alarm", r["ok"] and state() == "disarmed" and not ipc("status")["data"]["alarm_active"], r)
    r = phone.call("POST", "/v1/protect", {"arm": True, "pin": "4821"})[1]
    check("phone arms with the PIN", r["ok"] and state() != "disarmed", r)
    phone.call("POST", "/v1/protect", {"arm": False, "pin": "4821"})
    check("an unpaired caller cannot use it", phone.call("POST", "/v1/protect", {"arm": True, "pin": "4821"}, token="nope")[0] == 401)
    n = len(incidents())
    fake.send("key")
    time.sleep(0.4)
    check("nothing is recorded while off", len(incidents()) == n and not ipc("status")["data"]["alarm_active"])
    check("there is no pause any more", not ipc("pause")["ok"] and not ipc("resume")["ok"])

    print("timed pictures")
    photos = [os.path.join(d, f) for d, _, fs in os.walk(f"{TMP}/NosySnooper/Photos") for f in fs]
    check("photos are saved in NosySnooper/Photos", len(photos) >= 1 and all(f.endswith(".jpg") for f in photos), photos)
    reports = ipc("reports")["data"]
    check("disarming leaves a session summary", reports and reports[0]["disarmed_at_ms"] >= reports[0]["at_ms"]
          and reports[0]["alarm_at_ms"] > 0, reports[:1])
    check("the summary stays until dismissed", ipc("reports")["data"][0]["id"] == reports[0]["id"])
    check("dismissing needs the PIN", ipc("dismiss_report", pin="", id=reports[0]["id"]).get("code") == "pin_required")
    for x in reports:
        ipc("dismiss_report", id=x["id"])
    check("dismissed summaries are gone", ipc("reports")["data"] == [])
    open(f"{TMP}/notices", "w").close()
    cfg.update(pc_alarm=False, photo_interval_secs=2, photo_count=0)
    ipc("set_config", config=cfg)
    check("too short an interval is refused", not ipc("set_config", config={**cfg, "photo_interval_secs": 1})["ok"])
    ipc("arm")
    time.sleep(1.2)
    n = len(incidents())
    fake.send("key")
    first = until(lambda: incidents()[0] if len(incidents()) > n and incidents()[0]["capture"]["status"] == "captured" else None)
    time.sleep(5)
    fake.send("click")
    time.sleep(0.3)
    now = incidents()[0]
    check("pictures repeat at the interval", bool(first) and len(now["files"]) >= 3, now["files"])
    check("one incident for the whole session", len(incidents()) == n + 1 and now["repeats"] >= 1)
    check("status says pictures are being taken", ipc("status")["data"]["taking_pictures"])
    ipc("disarm")
    time.sleep(0.5)  # a picture already being taken may still be written
    count = len(incidents()[0]["files"])
    time.sleep(2.5)
    check("disarming ends the pictures", len(incidents()[0]["files"]) == count and not ipc("status")["data"]["taking_pictures"],
          (count, len(incidents()[0]["files"]), ipc("status")["data"]["taking_pictures"], incidents()[0]["trigger"]))
    i = incidents()[0]
    files, folder = i["files"], i["folder"]
    check("a series gets its own dated folder", os.path.dirname(folder) == f"{TMP}/NosySnooper/Photos"
          and all(os.path.dirname(f) == folder for f in files) and os.path.basename(folder)[:2] == "20", folder)
    check("pictures are listed in the order taken", files == sorted(files, key=os.path.getmtime))
    check("summary counts pictures and time", ipc("reports")["data"][0]["media_secs"] >= 3 and i["done_files"] == len(files), i)
    check("any picture can be fetched", base64.b64decode(ipc("media", id=i["id"], index=len(files) - 1)["data"]).startswith(b"\xff\xd8"))
    t = ipc("open_target", id=i["id"])["data"]
    check("open folder points at the series", t["folder"] == folder and t["file"] is None, t)
    ipc("delete_incident", id=i["id"])
    check("deleting removes every picture and the folder", not any(os.path.exists(f) for f in files) and not os.path.exists(folder))
    cfg.update(photo_count=2)
    ipc("set_config", config=cfg)
    ipc("arm")
    time.sleep(1.2)
    fake.send("key")
    time.sleep(5.5)
    check("stops at the chosen number", len(incidents()[0]["files"]) == 2 and not ipc("status")["data"]["taking_pictures"], incidents()[0]["files"])
    ipc("disarm")
    kept, last = incidents()[0]["files"], incidents()[0]["id"]
    ipc("delete_incident", id=last, keep_files=True)
    check("an incident can be deleted and its files kept", all(os.path.exists(f) for f in kept) and ipc("incident", id=last)["ok"] is False)
    cfg.update(photo_count=1)
    ipc("set_config", config=cfg)
    ipc("arm")
    time.sleep(1.2)
    fake.send("key")
    one = until(lambda: incidents()[0] if incidents()[0]["files"] else None)
    ipc("disarm")
    check("a single picture goes straight into Photos", one and os.path.dirname(one["files"][0]) == f"{TMP}/NosySnooper/Photos", one)
    t = ipc("open_target", id=one["id"])["data"]
    check("open folder picks out the single picture", t["file"] == one["files"][0], t)

    print("live media")
    check("files are not handed out while off", phone.call("GET", f"/v1/file?id={one['id']}&index=0")[0] == 403)
    cfg.update(photo_count=2, live_media=True)
    ipc("set_config", config=cfg)
    check("earlier media is not sent", phone.call("GET", "/v1/events?after=0")[1]["media"] == [])
    ipc("arm")
    time.sleep(1.2)
    fake.send("key")
    until(lambda: len(incidents()[0]["files"]) == 2)
    ipc("disarm")
    ev = phone.call("GET", "/v1/events?after=0&rev=old")[1]
    m = ev["media"][0] if ev["media"] else {}
    check("the phone is told of each picture and its folder", len(m.get("files", [])) == 2 and m.get("folder") == os.path.basename(incidents()[0]["folder"]), m)
    status, data = phone.call("GET", f"/v1/file?id={m.get('id')}&index=1")
    check("and can copy it", status == 200 and data == open(incidents()[0]["files"][1], "rb").read())
    check("the response box is sent", dict(ev["response"])["Media to phone"] == "On")
    check("nothing outside the list is served", phone.call("GET", f"/v1/file?id={m.get('id')}&index=9")[0] == 404)
    cfg.update(live_media=False)
    ipc("set_config", config=cfg)

    print("storage limit")
    ballast = f"{TMP}/NosySnooper/Videos/ballast.bin"
    with open(ballast, "wb") as f:
        f.truncate(2_000_000)
    check("space used is reported", ipc("storage")["data"]["used"] >= 2_000_000)
    cfg.update(storage_limit_mb=1)
    ipc("set_config", config=cfg)
    ipc("arm")
    time.sleep(1.2)
    fake.send("key")
    full = until(lambda: incidents()[0] if incidents()[0]["capture"]["status"] == "failed" else None)
    ipc("disarm")
    check("capture stops at the storage limit and says so", full and not full["files"] and "storage limit" in incidents()[0]["problems"][0], full)
    os.remove(ballast)
    cfg.update(storage_limit_mb=0, photo_count=0)
    ipc("set_config", config=cfg)

    print("alarm sounds")
    wav = f"{TMP}/Air Horn.wav"
    open(wav, "wb").write(b"RIFF\0\0\0\0WAVEfmt " + bytes(64))
    open(f"{TMP}/fake.mp3", "w").write("not audio")
    check("adding a sound needs the PIN", ipc("add_sound", pin="", path=wav).get("code") == "pin_required")
    check("a sound is copied into Custom Alarms", ipc("add_sound", path=wav)["data"]["name"] == "Air Horn.wav"
          and os.path.isfile(f"{TMP}/NosySnooper/Custom Alarms/Air Horn.wav"))
    check("other files are refused", not ipc("add_sound", path=f"{TMP}/fake.mp3")["ok"] and not ipc("add_sound", path=f"{TMP}/camera.jpg")["ok"])
    check("it is listed", ipc("sounds")["data"]["files"] == ["Air Horn.wav"])
    open(f"{TMP}/played", "w").close()
    ipc("test_alarm", sound="custom:Air Horn.wav")
    check("it can be played", until(lambda: "Air Horn.wav" in open(f"{TMP}/played").read()))
    ipc("stop_alarm")
    os.remove(f"{TMP}/NosySnooper/Custom Alarms/Air Horn.wav")
    check("deleting it in the folder drops it from the list", ipc("sounds")["data"]["files"] == [])
    cfg.update(custom_sound="Air Horn.wav")
    ipc("set_config", config=cfg)
    open(f"{TMP}/played", "w").close()
    ipc("test_alarm")
    check("a missing sound falls back to the built-in one", until(lambda: "alarm.wav" in open(f"{TMP}/played").read())
          and "no longer" in (ipc("status")["data"]["sound_problem"] or ""))
    ipc("stop_alarm")
    cfg.update(custom_sound="")
    ipc("set_config", config=cfg)

    print("camera off and phone notification")
    cfg.update(photo_enabled=False)
    ipc("set_config", config=cfg)
    check("camera off keeps phone notification on", ipc("get_config")["data"]["remote_notify"] is True)
    ipc("arm")
    time.sleep(1.2)
    fake.send("key")
    check("and the phone still gets a text alert", until(lambda: incidents()[0]["capture"]["status"] == "disabled" and incidents()[0]["deliveries"]))
    ipc("disarm")
    cfg.update(photo_enabled=True)
    ipc("set_config", config=cfg)

    print("video")
    cfg.update(capture_mode="video")
    check("video mode saved", ipc("set_config", config=cfg)["ok"])
    ipc("arm")
    time.sleep(1.2)
    fake.send("key")
    rec = until(lambda: next((x for x in incidents() if x["capture"]["status"] == "recording"), None))
    check("video recording starts on activity", bool(rec) and rec["media"] == "video" and ipc("status")["data"]["recording"])
    check("phone gets the first frame", bool(rec) and b"TEST-PHOTO" in phone.call("GET", f"/v1/photo?id={rec['id']}")[1])
    time.sleep(2.2)
    n = len(incidents())
    fake.send("key")
    time.sleep(0.4)
    check("further activity joins the same video", len(incidents()) == n and ipc("incident", id=rec["id"])["data"]["repeats"] >= 1)
    ipc("disarm")
    done = until(lambda: next((x for x in incidents() if x["id"] == rec["id"] and x["capture"]["status"] == "captured"), None))
    check("disarming ends the video", bool(done) and not ipc("status")["data"]["recording"])
    video = done["files"][0]
    data = open(video, "rb").read()
    check("video is a complete AVI in Videos", video.startswith(f"{TMP}/NosySnooper/Videos/") and data[:4] == b"RIFF"
          and int.from_bytes(data[4:8], "little") == len(data) - 8 and data.count(b"00dc") > 10)
    check("summary gives the video's length", ipc("reports")["data"][0]["id"] == rec["id"] and ipc("reports")["data"][0]["media_secs"] >= 2)
    ipc("delete_incident", id=rec["id"])
    check("deleting an incident removes its file", not os.path.exists(video))

    print("screen lock and pop-ups")
    cfg.update(capture_mode="photo", auto_lock=True, photo_count=1)
    ipc("set_config", config=cfg)
    open(f"{TMP}/locks", "w").close()
    open(f"{TMP}/notices", "w").close()
    for n in range(3):
        ipc("arm")
        until(lambda: len(open(f"{TMP}/locks").read().splitlines()) > n)
        ipc("disarm")
    check("screen locks every time protection is turned on", len(open(f"{TMP}/locks").read().splitlines()) == 3, open(f"{TMP}/locks").read())
    cfg.update(auto_lock=False)
    ipc("set_config", config=cfg)
    popups = open(f"{TMP}/notices").read().splitlines()
    check("each arming says how long is left, then Done", [p.split("-- ", 1)[1] for p in popups] == ["Arming in 1 s", "Done"] * 3, popups)
    ipc("arm")
    time.sleep(1.2)
    fake.send("click")
    until(lambda: incidents()[0]["capture"]["status"] == "captured")
    check("disarm without PIN refused", ipc("disarm", pin="").get("code") == "pin_required" and state() != "disarmed")
    cfg.update(photo_count=0)
    check("delete without PIN refused", ipc("delete_incident", pin="", id=i["id"]).get("code") == "pin_required")

    print("relay restart")
    relay_proc = procs["relay"]
    def highest():
        r = urllib.request.Request(f"{relay['url']}/c/{relay['channel']}/down?after=0",
                                   headers={"Authorization": f"Bearer {relay['read']}"})
        try:
            m = json.load(urllib.request.urlopen(r))["messages"]
        except (urllib.error.URLError, ConnectionError):
            return None
        return m[0]["n"] if m else None
    ipc("disarm")
    ipc("arm")
    time.sleep(1.2)
    before = until(highest, 10)
    relay_proc.kill()
    relay_proc.wait()
    procs["relay"] = subprocess.Popen([f"{BIN}/nosysnooper-relay", f"127.0.0.1:{RELAY_PORT}"], stderr=subprocess.DEVNULL)
    time.sleep(2.5)
    fake.send("key")
    after = until(highest, 20)
    check("numbers keep rising after a relay restart", bool(before and after) and after > before, (before, after))
    check("status returns after a relay restart", until(lambda: relay_state(), 25) is not None)

    print("failures")
    ipc("disarm")
    ipc("arm")
    time.sleep(1.2)
    os.rename(f"{TMP}/camera.jpg", f"{TMP}/camera.off")
    fake.send("key")
    check("camera failure is reported, incident kept",
          until(lambda: incidents()[0]["capture"]["status"] == "failed"))
    fake.stop()
    check("lost input service shows degraded", until(lambda: state() == "degraded"))
    check("interruption recorded", any(x["trigger"] == "input_lost" for x in incidents()))
    fake.start()
    check("input detection recovers", until(lambda: state() in ("armed", "alerting"), 15))
    second = subprocess.run([f"{BIN}/nosysnooperd"], env=env, capture_output=True, timeout=5)
    check("second instance refused", second.returncode != 0 and b"already running" in second.stderr)

    for _ in range(5):
        ipc("disarm", pin="0000")
    check("five wrong PINs lock out, even the right one", ipc("disarm", pin="4821").get("code") == "locked")

    heard = []
    after = phone.call("GET", "/v1/events?after=0")[1]["events"]
    for ev in after:
        phone.call("POST", "/v1/ack", {"incident_id": ev["incident"]["id"]})
    poll = threading.Thread(target=lambda: heard.extend(phone.call("GET", "/v1/events?after=0&wait=10")[1]["events"]))
    poll.start()
    time.sleep(0.5)
    daemon.terminate()
    daemon.wait()
    poll.join(12)
    check("phone is told when the service is stopped while armed",
          [e["incident"]["trigger"] for e in heard] == ["service_stopped"], heard)
    daemon, _ = start_daemon()
    ipc("arm")  # still locked out is fine: arming only needs a PIN to exist
    daemon.send_signal(signal.SIGKILL)
    daemon.wait()
    time.sleep(1)
    d2, _ = start_daemon()
    try:
        check("after a crash it does not silently re-arm", state() == "disarmed")
        check("the interruption and duration are reported",
              incidents()[0]["trigger"] == "interrupted" and "second" in incidents()[0]["detail"])
    finally:
        d2.terminate()
        d2.wait()
    shortcuts_and_quiet_arm(fake)
    usb_alerts(fake)
    sensors(fake)
    features(fake)
    done_and_camera_view(fake)


def done_and_camera_view(fake):
    print("the Done notice, the camera view alert and the phone's alarm setting")
    from PIL import Image, ImageDraw
    notices, locks, chirps, photo = f"{TMP}/notices", f"{TMP}/locks", f"{TMP}/chirps", f"{TMP}/camera.jpg"
    said = lambda path: open(path).read() if os.path.exists(path) else ""
    original = open(photo, "rb").read()

    def view(covered):
        picture = Image.new("RGB", (320, 240), (2, 2, 2) if covered else (90, 90, 90))
        if not covered:
            draw = ImageDraw.Draw(picture)
            for x in range(0, 320, 40):
                for y in range(0, 240, 40):
                    if (x + y) // 40 % 2:
                        draw.rectangle((x, y, x + 39, y + 39), fill=(200, 190, 180))
        picture.save(f"{photo}.new", "JPEG", quality=90)
        os.replace(f"{photo}.new", photo)

    def forget():
        for path in (notices, locks, chirps):
            open(path, "w").close()

    sensor("lid", 0), sensor("power", 1), sensor("online", 1), sensor("locked", 0), sensor("idle", 100)
    for each in PORTS.values():
        port(each)
    daemon, _ = start_daemon()
    try:
        ipc("reset_defaults", sections=["detection", "locking", "sensors", "ports", "evidence", "alarms", "computer", "shortcuts"])
        base = ipc("get_config")["data"]
        check("defaults: no sound, lock on arm, Done on, camera view alert off",
              (base["ready_sound"], base["auto_lock"], base["arm_notice"], base["block_alert"]) == (False, True, True, False), base)
        cfg = {**base, "grace_secs": 0, "pc_alarm": False, "phone_alarm": False, "relay_url": None, "lid_alert": False, "power_alert": False,
               "network_alert": False, "battery_alert": False, "arm_on_lock": False, "arm_on_idle_lock": False, "lock_after_detect": False,
               "photo_enabled": False, "keep_unmuted": False}
        check("settings saved", until(lambda: ipc("set_config", config=cfg)["ok"], 70))

        forget()
        ipc("arm")
        check("Done is shown before the screen locks", until(lambda: "Done" in said(notices), 1) and said(locks) == "", (said(notices), said(locks)))
        check("then the screen locks", until(lambda: "lock" in said(locks), 4))
        time.sleep(0.5)
        check("Done is shown once, with no sound", said(notices).count("Done") == 1 and said(chirps) == "", said(notices))
        ipc("disarm")

        ipc("set_config", config={**cfg, "auto_lock": False, "grace_secs": 3})
        forget()
        ipc("arm")
        time.sleep(1.5)
        check("with a grace period, only the time left", "Arming in 3 s" in said(notices) and "Done" not in said(notices), said(notices))
        check("Done once protection is active", until(lambda: "Done" in said(notices), 4))
        ipc("disarm")
        forget()
        ipc("arm"), ipc("disarm")
        time.sleep(3.5)
        check("disarming first cancels it", "Done" not in said(notices), said(notices))

        ipc("set_config", config={**cfg, "arm_on_lock": True, "auto_lock": False})
        time.sleep(2)
        forget()
        sensor("locked", 1)
        check("the screen lock arms", until(lambda: state() != "disarmed", 8))
        time.sleep(1)
        check("with nothing on the lock screen", said(notices) == "", said(notices))
        ipc("disarm")
        sensor("locked", 0)

        watching = {**cfg, "auto_lock": False, "photo_enabled": True, "block_alert": True, "photo_count": 1}
        ipc("set_config", config=watching)
        blocked = lambda: [x for x in incidents() if x["trigger"] == "camera_blocked"]
        ipc("delete_incidents", ids=[x["id"] for x in incidents()]) if incidents() else None
        view(False)
        ipc("arm")
        time.sleep(1.5)
        check("a clear view raises nothing", blocked() == [])
        view(True)
        check("a covered camera is reported", until(blocked, 8), incidents())
        time.sleep(2)
        check("once, however long it stays covered", len(blocked()) == 1 and blocked()[0]["repeats"] == 0, blocked())
        ipc("disarm")
        ipc("delete_incidents", ids=[x["id"] for x in incidents()])
        ipc("arm")
        time.sleep(2)
        check("a view that was already dark is not called covered", blocked() == [])
        check("but the owner is told it cannot tell", any("too dark" in w for w in ipc("status")["data"]["warnings"]))
        ipc("disarm")
        view(False)
        ipc("set_config", config={**watching, "block_alert": False})
        ipc("arm")
        time.sleep(1)
        view(True)
        time.sleep(2)
        check("switched off, nothing is checked", blocked() == [])
        ipc("disarm")

        uri = ipc("pair_start")["data"]["uri"]
        phone = Phone(uri)
        req = phone.call("POST", "/v1/pair", {"code": phone.code, "name": "Second phone"})[1]
        ipc("pair_decide", approve=True)
        phone.token = phone.call("GET", f"/v1/pair?request={req['request']}")[1]["token"]
        events = lambda extra="": phone.call("GET", f"/v1/events?after=0{extra}")[1]
        ipc("set_config", config={**cfg, "auto_lock": False, "phone_alarm": True, "remote_notify": True})
        first = events()
        check("the phone is told its alarm is on", first["phone_alarm"] is True, first)
        ipc("set_config", config={**cfg, "auto_lock": False, "phone_alarm": False, "remote_notify": True})
        check("and at once when it is turned off", events()["phone_alarm"] is False)
        for on in (True, False):
            ipc("set_config", config={**cfg, "auto_lock": False, "phone_alarm": on, "remote_notify": True})
            ipc("arm")
            seq = max([e["seq"] for e in events()["events"]] or [0])
            for e in events()["events"]:
                phone.call("POST", "/v1/ack", {"incident_id": e["incident"]["id"]})
            daemon.terminate()
            heard = []
            def listen():
                try:
                    heard.extend(phone.call("GET", "/v1/events?after=0&wait=5")[1].get("events", []))
                except Exception:
                    pass
            listener = threading.Thread(target=listen, daemon=True)
            listener.start()
            listener.join(8)
            daemon.wait()
            stopped = [e["incident"] for e in heard if e["incident"]["trigger"] == "service_stopped"]
            check(f"stopping the service while armed reaches the phone, alarm {'on' if on else 'off'}",
                  stopped and stopped[-1]["phone_alarm"] is on, heard)
            daemon, _ = start_daemon()
            ipc("disarm")
            for e in events()["events"]:
                phone.call("POST", "/v1/ack", {"incident_id": e["incident"]["id"]})
        d = ipc("devices")["data"]
        d = d if isinstance(d, list) else d["devices"]
        ipc("remove_devices", ids=[x["id"] for x in d])
        ipc("set_config", config=base)
    finally:
        ipc("disarm")
        daemon.terminate()
        daemon.wait()
        with open(photo, "wb") as f:
            f.write(original)


def sensor(name, value):
    with open(f"{TMP}/sys/{name}", "w") as f:
        f.write(str(value))


def read(name):
    try:
        with open(f"{TMP}/{name}") as f:
            return f.read()
    except FileNotFoundError:
        return ""


# Name used by a test, and the port it stands for.
PORTS = {"usb": "usb", "display": "display", "headphones": "headphones", "cable": "cable", "sdcard": "sd_card", "typec": "type_c"}
SETTING = {"usb": "usb", "display": "display", "headphones": "headphone", "cable": "cable", "sd_card": "sdcard", "type_c": "typec"}


def usb(*devices):
    port("usb", *devices)


def port(name, *devices):
    with open(f"{TMP}/sys/{name}", "w") as f:
        f.write("".join(f"{d} {d.split(':')[0]}\n" for d in devices))


def shortcuts_and_quiet_arm(fake):
    print("keyboard shortcuts and arming quietly")
    store = f"{TMP}/bin/gsettings.json"
    media = "org.gnome.settings-daemon.plugins.media-keys"
    base = "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/"
    theirs = f"{base}custom0/"

    def saved():
        return json.load(open(store))

    def key(name, what="binding"):
        return saved().get(f"{media}.custom-keybinding:{base}nosysnooper-{name}/ {what}")

    def notices():
        path = f"{TMP}/notices"
        return open(path).read() if os.path.exists(path) else ""

    def forget():
        open(f"{TMP}/notices", "w").close()

    with open(store, "w") as f:
        json.dump({f"{media} custom-keybindings": f"['{theirs}']", f"{media}.custom-keybinding:{theirs} binding": "'<Super>k'",
                   "org.gnome.desktop.wm.keybindings close": "['<Alt>F4']"}, f)
    for each in PORTS.values():
        port(each)
    sensor("lid", 0), sensor("power", 1), sensor("online", 1)
    daemon, _ = start_daemon()
    try:
        before = ipc("get_config")["data"]
        check("both shortcuts are registered when the service starts", until(lambda: key("open") == "'<Control><Alt>v'" and key("arm") == "'<Control><Alt>a'"))
        check("they run the app", key("open", "command") == "'/usr/local/bin/nosysnooper-desktop --open'" and key("arm", "command") == "'/usr/local/bin/nosysnooper-desktop --arm'")
        check("the owner's own shortcuts are kept", theirs in saved()[f"{media} custom-keybindings"])
        check("the status carries the open shortcut", ipc("status")["data"]["open_shortcut"] == "<Control><Alt>v")
        cfg = {**before, "grace_secs": 0, "ready_sound": True, "pc_alarm": False, "auto_lock": False, "lock_after_detect": False,
               "photo_enabled": False, "lid_alert": False, "power_alert": False, "network_alert": False, "arm_on_lock": False, "arm_on_idle_lock": False}
        check("settings saved", until(lambda: ipc("set_config", config=cfg)["ok"], 70))

        def refused(**change):
            r = ipc("set_config", config={**cfg, **change})
            return not r["ok"] and r.get("error", r.get("message", ""))

        check("a shortcut without Ctrl, Alt or Super is refused", refused(open_shortcut="v"))
        check("the two must differ", refused(open_shortcut="<Alt><Control>a"))
        check("one used by the desktop is refused", refused(open_shortcut="<Alt>F4"))
        check("one of the owner's own is refused", refused(arm_shortcut="<Super>k"))
        check("a free one is accepted and registered", ipc("set_config", config={**cfg, "open_shortcut": "<Alt><Primary>O"})["ok"] and key("open") == "'<Control><Alt>o'")
        ipc("reset_defaults", sections=["shortcuts"])
        check("reset restores both", key("open") == "'<Control><Alt>v'" and ipc("get_config")["data"]["arm_notice"] is True)
        ipc("set_config", config=cfg)

        chirps = f"{TMP}/chirps"
        if os.path.exists(chirps):
            os.remove(chirps)
        forget()
        r = ipc("arm_shortcut")
        check("the arm shortcut arms without a PIN", r["ok"] and r["data"]["changed"] and state() != "disarmed", r)
        check("there is a moment's grace even when it is 0", ipc("status")["data"]["grace_remaining_ms"] > 0)
        fake.send("key", device="Keyboard", source="keyboard")
        time.sleep(0.5)
        check("letting go of the keys raises nothing", [x for x in incidents() if x["trigger"] == "key" and time.time() * 1000 - x["at_ms"] < 2000] == [])
        check("a short Done is shown", until(lambda: "Done" in notices()), notices())
        time.sleep(2)
        check("no sound announces it", not os.path.exists(chirps))
        forget()
        r = ipc("arm_shortcut")
        time.sleep(0.5)
        check("pressing it again changes nothing and never disarms", r["ok"] and r["data"]["changed"] is False and state() != "disarmed" and notices() == "")
        ipc("disarm")
        ipc("set_config", config={**cfg, "arm_notice": False})
        forget()
        ipc("arm_shortcut")
        time.sleep(0.7)
        check("the notice can be switched off", notices() == "" and state() != "disarmed", notices())
        ipc("disarm")
        ipc("set_config", config=before)
    finally:
        ipc("disarm")
        daemon.terminate()
        daemon.wait()


def usb_alerts(fake):
    print("USB devices")
    usb()
    sensor("lid", 0), sensor("power", 1), sensor("online", 1)
    daemon, _ = start_daemon()
    try:
        before = ipc("get_config")["data"]
        check("the USB alert starts off", before["usb_alert"] is False and before["usb_trigger"] == "plugged_in")
        cfg = {**before, "grace_secs": 0, "ready_sound": False, "pc_alarm": False, "auto_lock": False, "lock_after_detect": False,
               "photo_enabled": False, "lid_alert": False, "power_alert": False, "network_alert": False, "arm_on_lock": False,
               "arm_on_idle_lock": False, "profile": "standard"}
        check("settings saved", until(lambda: ipc("set_config", config=cfg)["ok"], 70))
        check("only the two triggers are accepted", not ipc("set_config", config={**cfg, "usb_trigger": "both"})["ok"])

        def of(trigger):
            return [x for x in incidents() if x["trigger"] == trigger]

        def anything():
            return [x for x in incidents() if x["trigger"].startswith(("usb_", "device_"))]

        def run(changes, first=(), **settings):
            ipc("disarm")
            if incidents():
                ipc("delete_incidents", ids=[x["id"] for x in incidents()], keep_files=True)
            usb(*first)
            ipc("set_config", config={**cfg, **settings})
            ipc("arm")
            time.sleep(1.0)
            usb(*changes)
            time.sleep(1.2)

        run(["stick:1"], usb_alert=False)
        check("off: plugging in is ignored", anything() == [])
        run([], first=["stick:1"], usb_alert=False)
        check("off: unplugging is ignored", anything() == [])
        run(["stick:1"], usb_alert=True)
        check("plugged in: plugging in alerts", len(of("usb_plugged")) == 1)
        check("the device is named", "stick" in of("usb_plugged")[0]["detail"])
        run([], first=["stick:1"], usb_alert=True)
        check("plugged in: unplugging is ignored", anything() == [])
        run([], first=["stick:1"], usb_alert=True, usb_trigger="unplugged")
        check("unplugged: unplugging alerts", len(of("usb_unplugged")) == 1)
        run(["stick:1"], usb_alert=True, usb_trigger="unplugged")
        check("unplugged: plugging in is ignored", anything() == [])
        run(["stick:1"], first=["stick:1"], usb_alert=True)
        check("what was already connected is not reported", anything() == [])
        run(["stick:2"], first=["stick:1"], usb_alert=True)
        check("taken out and put back counts", len(of("usb_plugged")) == 1)
        run(["hub:1", "stick:1", "mouse:1"], usb_alert=True)
        check("a hub with devices is one incident", len(of("usb_plugged")) == 1)
        run(["stick:1"], usb_alert=True, grace_secs=30)
        check("ignored during the grace period", anything() == [])
        usb("stick:1")
        ipc("set_config", config={**cfg, "usb_alert": False})
        ipc("disarm"), ipc("arm")
        time.sleep(0.8)
        ipc("set_config", config={**cfg, "usb_alert": True})
        time.sleep(0.8)
        check("switching the alert on while armed reports nothing old", anything() == [])
        run(["stick:1"], usb_alert=True, profile="sensitive")
        check("works with the Sensitive profile", len(of("usb_plugged")) == 1)
        run(["stick:1"], usb_alert=True, profile="custom", custom={**cfg["custom"], "device_changes": False})
        check("works with a Custom profile", len(of("usb_plugged")) == 1)

        run([], usb_alert=True)
        fake.send("key")
        time.sleep(0.5)
        usb("stick:1")
        note = lambda: any("USB device was plugged in: stick" in p for x in of("key") for p in x["problems"])
        check("after other activity it is added to that incident", until(note) and len([x for x in incidents() if x["kind"] == "interaction"]) == 1)
        check("and reported again", until(lambda: of("usb_plugged")))

        run([], usb_alert=True, profile="sensitive")
        fake.send("device_added")
        time.sleep(0.2)
        usb("mouse:1")
        time.sleep(1.2)
        check("a USB mouse seen as input too gives one alert", len(of("device_added")) == 1 and of("usb_plugged") == [])

        run([], usb_alert=True, power_alert=True, lid_alert=True)
        usb("stick:1")
        time.sleep(0.8)
        sensor("power", 0)
        check("a charger pulled at the same moment is noted on the same alert", until(lambda: any("Charger" in p or "charger" in p for i in incidents() for p in i["problems"])) and of("charger_unplugged") == [])
        sensor("power", 1)
        time.sleep(5.5)
        sensor("power", 0)
        check("the charger alert still works on its own later", until(lambda: of("charger_unplugged")))
        sensor("power", 1)
        ipc("disarm")
        usb("stick:1")
        uri = ipc("pair_start")["data"]["uri"]
        phone = Phone(uri)
        _, req = phone.call("POST", "/v1/pair", {"code": phone.code, "name": "Sync phone"})
        ipc("pair_decide", approve=True)
        phone.token = phone.call("GET", f"/v1/pair?request={req['request']}")[1]["token"]
        rows = lambda r: dict(r["response"])
        ipc("set_config", config=cfg)
        last = phone.call("GET", "/v1/events?after=0&rev=old")[1]
        check("the phone is shown the port settings", rows(last)["Ports"] == "Off")
        for what, change, wanted in (("turning USB on", lambda: ipc("set_config", config={**cfg, "usb_alert": True}), lambda r: rows(r)["Ports"] == "USB device in"),
                                     ("changing the trigger", lambda: ipc("set_config", config={**cfg, "usb_alert": True, "usb_trigger": "unplugged"}), lambda r: rows(r)["Ports"] == "USB device out"),
                                     ("arming", lambda: ipc("arm"), lambda r: r["state"]["name"] == "armed"),
                                     ("disarming", lambda: ipc("disarm"), lambda r: r["state"]["name"] == "disarmed")):
            answer = []
            poll = threading.Thread(target=lambda: answer.append((phone.call("GET", f"/v1/events?after=999999&wait=20&rev={last['rev']}")[1], time.time())))
            poll.start()
            time.sleep(0.5)
            at = time.time()
            change()
            poll.join(25)
            ok = bool(answer) and wanted(answer[0][0]) and answer[0][1] - at < 3
            check(f"{what} reaches a waiting phone within 3 seconds", ok)
            last = phone.call("GET", "/v1/events?after=999999&rev=old")[1]

        ipc("disarm")
        print(" every port")

        def change(before_, after, **settings):
            ipc("disarm")
            if incidents():
                ipc("delete_incidents", ids=[x["id"] for x in incidents()], keep_files=True)
            port(before_[0], *before_[1])
            ipc("set_config", config={**cfg, **settings})
            ipc("arm")
            time.sleep(0.8)
            port(before_[0], *after)
            time.sleep(1.0)
            return [x["trigger"] for x in incidents() if x["kind"] == "interaction"]

        for name, key in SETTING.items():
            if name == "usb":
                continue
            empty, full = (name, []), (name, ["thing:1"])
            into = {f"{key}_alert": True, f"{key}_trigger": "plugged_in"}
            out = {f"{key}_alert": True, f"{key}_trigger": "unplugged"}
            check(f"{name} off: nothing is reported", change(empty, ["thing:1"]) == [] and change(full, []) == [])
            check(f"{name} in: plugging in alerts", change(empty, ["thing:1"], **into) == [f"{name}_plugged"])
            check(f"{name} in: unplugging is ignored", change(full, [], **into) == [])
            check(f"{name} out: unplugging alerts", change(full, [], **out) == [f"{name}_unplugged"])
            check(f"{name} out: plugging in is ignored", change(empty, ["thing:1"], **out) == [])
            check(f"{name}: ignored during the grace period", change(empty, ["thing:1"], grace_secs=30, **into) == [])
            os.remove(f"{TMP}/sys/{name}")
            ipc("disarm")
            ipc("set_config", config={**cfg, **into})
            warnings = ipc("arm")["data"]["warnings"]
            found = {p["id"]: p["supported"] for p in ipc("ports")["data"]}
            check(f"{name}: a computer without it says so", found[name] is False and any("cannot be detected" in w for w in warnings), warnings)

        everything = {f"{k}_alert": True for k in SETTING.values()}
        for name in SETTING:
            port(name)
        ipc("disarm")
        ipc("delete_incidents", ids=[x["id"] for x in incidents()], keep_files=True) if incidents() else None
        ipc("set_config", config={**cfg, **everything, "power_alert": True})
        ipc("arm")
        time.sleep(0.8)
        for name in SETTING:
            port(name, "dock:1")
        sensor("power", 0)
        time.sleep(1.5)
        all_ = incidents()
        check("a dock changing everything at once gives one alert", len(all_) == 1, [x["trigger"] for x in all_])
        check("and the rest are noted on it", until(lambda: len(incidents()[0]["problems"]) >= 5), incidents()[0]["problems"])
        sensor("power", 1)
        time.sleep(5)
        port("display")
        ipc("set_config", config={**cfg, **everything, "display_trigger": "unplugged"})
        time.sleep(1.0)
        port("display", "screen:1")
        time.sleep(0.5)
        port("display")
        check("a change later on is reported again", until(lambda: any(x["trigger"] == "display_unplugged" for x in incidents())))
        ipc("disarm")

        ipc("set_config", config={**cfg, "usb_alert": True, "cable_alert": True})
        ipc("reset_defaults", sections=["ports"])
        now = ipc("get_config")["data"]
        check("reset to defaults turns them all off", not any(now[f"{k}_alert"] for k in SETTING.values()))
        usb("stick:1")
        check("the setup check names what is connected", "stick" in ipc("check", item="ports")["data"]["detail"])
        ipc("set_config", config=before)
    finally:
        ipc("disarm")
        daemon.terminate()
        daemon.wait()


def sensors(fake):
    print("lid, charger, connection and locking")
    daemon, _ = start_daemon()
    try:
        cfg = ipc("get_config")["data"]
        check("lid and charger alerts are on to begin with, the others off",
              cfg["lid_alert"] and cfg["power_alert"] and not cfg["network_alert"] and not cfg["lock_after_detect"])
        cfg.update(grace_secs=0, pc_alarm=False, auto_lock=False, lid_alert=True, lid_awake_mins=0,
                   power_alert=True, network_alert=True, lock_after_detect=True, lock_delay_secs=2)
        # The lockout test above may still be running its minute.
        check("new settings saved", until(lambda: ipc("set_config", config=cfg)["ok"], 70))
        check("an impossible delay is refused", not ipc("set_config", config={**cfg, "lock_delay_secs": 99999})["ok"])

        def of(trigger):
            return [x for x in incidents() if x["trigger"] == trigger]

        def session(trigger, change):
            ipc("delete_incidents", ids=[x["id"] for x in incidents()], keep_files=True)
            sensor("lid", 0), sensor("power", 1), sensor("online", 1)
            for f in ("locks", "inhibits"):
                open(f"{TMP}/{f}", "w").close()
            ipc("arm")
            time.sleep(1.2)
            sensor(*change)
            return until(lambda: next(iter(of(trigger)), None))

        i = session("lid_closed", ("lid", 1))
        check("closing the lid is an incident", i is not None)
        check("the computer is kept awake", until(lambda: "handle-lid-switch" in read("inhibits") and "sleep:idle" in read("inhibits")))
        check("not locked before the delay", read("locks") == "")
        check("locked after the delay", until(lambda: "lock" in read("locks")))
        sensor("power", 0)
        check("a second alert is recorded and phones are told", until(lambda: of("charger_unplugged")))
        problems = until(lambda: next((x["problems"] for x in of("lid_closed") if "The charger was unplugged." in x["problems"]), None))
        check("it is noted in the session summary", bool(problems))
        ipc("disarm")

        check("unplugging the charger is an incident", session("charger_unplugged", ("power", 0)) is not None)
        ipc("disarm")
        time.sleep(2.5)
        check("disarming before the delay cancels the lock", read("locks") == "")

        i = session("connection_lost", ("online", 0))
        check("losing the connection is an incident", i is not None)
        check("the summary says phones may not be told",
              until(lambda: any("Phones may not be told" in p for x in of("connection_lost") for p in x["problems"])))
        ipc("disarm")

        cfg.update(lid_alert=False, power_alert=False, network_alert=False, lock_after_detect=False)
        ipc("set_config", config=cfg)
        session("none", ("lid", 1))
        sensor("power", 0), sensor("online", 0)
        time.sleep(2)
        check("nothing happens with the alerts off", incidents() == [] and read("inhibits") == "")
        ipc("disarm")
    finally:
        daemon.terminate()
        daemon.wait()


FAKE_PACTL = """#!/usr/bin/env python3
import json, os, sys
d = os.environ["NOSYSNOOPER_TEST_SYS"]
get = lambda n: open(f"{d}/audio-{n}").read().strip()
def put(n, v):
    open(f"{d}/audio-{n}", "w").write(v)
a = sys.argv[1:]
if a == ["-f", "json", "list", "sinks"]:
    pct = get("volume")
    print(json.dumps([{"name": "card", "mute": get("mute") == "1", "active_port": get("port"),
        "ports": [{"name": "analog-output-speaker"}, {"name": "analog-output-headphones"}],
        "volume": {"front-left": {"value_percent": pct}, "front-right": {"value_percent": pct}}}]))
elif a == ["get-default-sink"]:
    print(get("default"))
elif a[0] == "set-default-sink":
    put("default", a[1])
else:
    put({"set-sink-port": "port", "set-sink-mute": "mute", "set-sink-volume": "volume"}[a[0]], a[2])
"""


def audio(name, value=None):
    if value is not None:
        sensor(f"audio-{name}", value)
    return read_sys(f"audio-{name}")


def read_sys(name):
    with open(f"{TMP}/sys/{name}") as f:
        return f.read().strip()


def features(fake):
    print("loud alarm, arming on lock, battery, reset and the tests in Simulate Intruder")
    for name, body in (("pactl", FAKE_PACTL), ("gdbus", f"""#!/bin/sh
case "$*" in
  *ScreenSaver.Lock*) echo lock >> {TMP}/locks;;
  *ScreenSaver.GetActive*) if [ "$(cat {TMP}/sys/locked 2>/dev/null)" = 1 ]; then echo '(true,)'; else echo '(false,)'; fi;;
  *GetIdletime*) echo "(uint64 $(cat {TMP}/sys/idle 2>/dev/null || echo 100),)";;
esac
""")):
        with open(f"{TMP}/bin/{name}", "w") as f:
            f.write(body)
        os.chmod(f"{TMP}/bin/{name}", 0o755)

    def headphones_quiet():
        audio("default", "card"), audio("port", "analog-output-headphones"), audio("mute", "1"), audio("volume", "40%")

    def now():
        return tuple(audio(n) for n in ("port", "mute", "volume"))

    loud = ("analog-output-speaker", "0", "100%")
    was = ("analog-output-headphones", "1", "40%")
    with open(f"{TMP}/camera.jpg", "wb") as f:
        f.write(b"\xff\xd8\xff\xe0TEST-PHOTO\xff\xd9")
    headphones_quiet()
    sensor("lid", 0), sensor("power", 1), sensor("online", 1), sensor("locked", 0), sensor("battery", 80)
    daemon, _ = start_daemon()
    try:
        check("nothing left over to restore", now() == was)
        cfg = ipc("get_config")["data"]
        cfg.update(grace_secs=0, ready_sound=False, pc_alarm=True, volume=40, auto_lock=False, lock_after_detect=False, photo_enabled=False,
                   lid_alert=False, power_alert=False, network_alert=False, arm_on_lock=False, arm_on_idle_lock=False)
        check("settings saved", until(lambda: ipc("set_config", config=cfg)["ok"], 70))
        ipc("set_config", config={**cfg, "volume": 100})
        ipc("delete_incidents", ids=[x["id"] for x in incidents()], keep_files=True) if incidents() else None

        print(" protection-active sound")
        ipc("set_config", config={**cfg, "volume": 100, "ready_sound": True, "keep_unmuted": False})
        ipc("arm")
        check("it unmutes, turns up to full and uses the speakers", until(lambda: now() == loud), now())
        audio("mute", "1"), audio("volume", "0%")
        check("muting it is undone, even with keep unmuted off", until(lambda: now() == loud, 1), now())
        check("and everything is put back when it ends", until(lambda: now() == was, 6), now())
        ipc("disarm")
        ipc("set_config", config={**cfg, "volume": 100, "ready_sound": True})
        ipc("arm"), ipc("disarm")
        check("disarming at once puts the volume back", until(lambda: now() == was, 4), now())
        ipc("arm")
        fake.send("key")
        check("an intrusion takes over from it", until(lambda: ipc("status")["data"]["alarm_active"] and now() == loud))
        time.sleep(1.5)
        check("and keeps the volume up", now() == loud, now())
        ipc("disarm")
        check("then restores what was there before either", until(lambda: now() == was), now())
        ipc("set_config", config={**cfg, "volume": 100})
        ipc("delete_incidents", ids=[x["id"] for x in incidents()], keep_files=True) if incidents() else None

        print(" alarm volume")
        ipc("arm")
        time.sleep(0.3)
        fake.send("key")
        check("the alarm unmutes, turns up and uses the speakers", until(lambda: now() == loud), now())
        audio("mute", "1")
        check("pressing mute is undone", until(lambda: audio("mute") == "0"))
        audio("volume", "10%")
        check("turning the volume down is undone", until(lambda: audio("volume") == "100%"))
        ipc("disarm")
        check("disarming puts everything back", until(lambda: now() == was), now())

        ipc("set_config", config={**cfg, "volume": 100, "keep_unmuted": False})
        ipc("arm")
        time.sleep(0.3)
        fake.send("key")
        until(lambda: now() == loud)
        audio("mute", "1")
        time.sleep(1)
        check("with the switch off, mute is left alone", audio("mute") == "1")
        ipc("disarm")
        check("and still restored afterwards", until(lambda: now() == was), now())

        ipc("set_config", config={**cfg, "volume": 100})
        ipc("arm")
        time.sleep(0.3)
        fake.send("key")
        until(lambda: now() == loud)
        daemon.kill()
        daemon.wait()
        daemon, _ = start_daemon()
        check("volume left raised by a crash is restored at start", until(lambda: now() == was), now())
        ipc("disarm")
        ipc("set_config", config={**cfg, "volume": 30})
        daemon.terminate()
        daemon.wait()
        open(f"{TMP}/data/set-volume", "w").close()
        daemon, _ = start_daemon()
        check("an install puts the alarm back to 100%", ipc("get_config")["data"]["volume"] == 100 and not os.path.exists(f"{TMP}/data/set-volume"))

        print(" arming when the screen locks")
        cfg = {**ipc("get_config")["data"], "pc_alarm": False}

        def lock_with(manual, idle, idle_ms):
            ipc("disarm")
            sensor("locked", 0), sensor("idle", idle_ms)
            ipc("set_config", config={**cfg, "arm_on_lock": manual, "arm_on_idle_lock": idle})
            time.sleep(0.8)
            sensor("locked", 1)
            time.sleep(1)
            return state() != "disarmed"

        check("locking the screen arms", lock_with(True, False, 200))
        sensor("locked", 0)
        time.sleep(0.8)
        check("unlocking does not disarm", state() != "disarmed")
        check("an idle lock is left alone when only manual is on", not lock_with(True, False, 300000))
        check("an idle lock arms when asked for", lock_with(False, True, 300000))
        check("a manual lock is left alone when only idle is on", not lock_with(False, True, 200))
        check("nothing happens with both off", not lock_with(False, False, 200))
        ipc("disarm")
        sensor("locked", 0)
        ipc("set_config", config=cfg)

        print(" low battery")
        ipc("delete_incidents", ids=[x["id"] for x in incidents()], keep_files=True) if incidents() else None
        sensor("power", 1), sensor("battery", 15)
        ipc("arm")
        time.sleep(1.5)
        lows = lambda: [x for x in incidents() if x["trigger"] == "battery_low"]
        check("no warning while charging", lows() == [])
        sensor("power", 0)
        check("warned at 20%", until(lambda: len(lows()) == 1))
        sensor("battery", 13)
        time.sleep(1.2)
        check("not repeated", len(lows()) == 1)
        sensor("battery", 9)
        check("warned again at 10%", until(lambda: len(lows()) == 2))
        ipc("disarm")
        sensor("power", 1), sensor("battery", 80)

        print(" reset to defaults")
        ipc("set_config", config={**cfg, "grace_secs": 33, "volume": 20, "pc_alarm": True, "retention_days": 7})
        check("a reset needs a section", not ipc("reset_defaults", sections=[])["ok"])
        check("a reset needs the PIN", ipc("reset_defaults", pin="0000", sections=["alarms"]).get("code") == "pin_wrong")
        check("the chosen section is reset", ipc("reset_defaults", sections=["alarms"])["ok"])
        after = ipc("get_config")["data"]
        check("alarms are as on a new install", after["volume"] == 100 and not after["pc_alarm"])
        check("the other sections are not touched", after["grace_secs"] == 33 and after["retention_days"] == 7)
        ipc("set_config", config=cfg)

        print(" check my setup")
        for item in ("camera", "input", "lid", "charger", "connection", "disk"):
            r = ipc("check", item=item)
            check(f"{item} check answers", r["ok"] and r["data"]["ok"], r)
        sensor("online", 0)
        check("a failed check says what to do", "Wi-Fi" in ipc("check", item="connection")["data"]["detail"])
        sensor("online", 1)

        print(" telling phones apart")
        def pair(name, app=None):
            p = Phone(ipc("pair_start")["data"]["uri"])
            body = {"code": p.code, "name": name, **({"app_id": app} if app else {})}
            _, req = p.call("POST", "/v1/pair", body)
            seen = ipc("pair_status")["data"]
            done = ipc("pair_decide", approve=True)["data"]
            grant = p.call("GET", f"/v1/pair?request={req['request']}")[1]
            p.token = grant.get("token")
            return p, seen, done, grant

        def named(name):
            return [d for d in ipc("devices")["data"]["devices"] if d["name"] == name]

        sensor("arp", "IP address HW type Flags HW address Mask Device")
        a, seen, done, _ = pair("Pixel 9", "aaaa-1111")
        check("the request shows the phone's address", seen["ip"] == "127.0.0.1" and seen["replaces"] is None, seen)
        b, _, done, _ = pair("Pixel 9", "bbbb-2222")
        check("two phones may share a name", len(named("Pixel 9")) == 2 and not done["replaced"])
        check("the hidden ID is not given out", all("app_id" not in d for d in ipc("devices")["data"]["devices"]))
        check("an unknown hardware address is left empty", all(d["ip"] == "127.0.0.1" and d["mac"] == "" for d in named("Pixel 9")))
        again, seen, done, grant = pair("Pixel 9", "aaaa-1111")
        check("the same phone is recognised", seen["replaces"] == "Pixel 9" and done["replaced"] and grant["replaced"], (seen, done))
        check("and not added twice", len(named("Pixel 9")) == 2)
        check("its old key stops working", a.call("GET", "/v1/events")[0] == 401 and again.call("GET", "/v1/events")[0] == 200)
        sensor("arp", "IP address HW type Flags HW address Mask Device\n127.0.0.1 0x1 0x2 aa:bb:cc:dd:ee:ff * lo")
        b.call("GET", "/v1/events?app=bbbb-2222")
        check("the hardware address is shown once known", any(d["mac"] == "AA:BB:CC:DD:EE:FF" for d in named("Pixel 9")))
        _, _, done, _ = pair("Pixel 9", "cccc-3333")
        check("a reinstalled app is recognised by address and name", done["replaced"] and len(named("Pixel 9")) == 2, done)
        sensor("arp", "")
        old, _, _, _ = pair("Older app")
        old.call("GET", "/v1/events?app=dddd-4444")
        _, _, done, _ = pair("Older app", "dddd-4444")
        check("a phone paired before the update is recognised after it connects", done["replaced"], done)
        ipc("remove_devices", ids=[d["id"] for d in named("Pixel 9") + named("Older app")])

        print(" alarm sound and deleting on phones")
        first, _, _, _ = pair("Sound phone", "eeee-5555")
        told = first.call("GET", "/v1/events")[1]
        status, data = first.call("GET", f"/v1/sound?id={told['sound']}")
        check("a phone can copy the alarm sound", status == 200 and data[:4] == b"RIFF", status)
        check("an outdated sound ID is refused", first.call("GET", "/v1/sound?id=0000")[0] == 404)
        before = told["sound"]
        config = ipc("get_config")["data"]
        ipc("set_config", config={**config, "sound": "chime" if config["sound"] != "chime" else "beep"})
        check("the sound ID follows the chosen sound", first.call("GET", "/v1/events")[1]["sound"] != before)
        ipc("set_config", config=config)
        ipc("arm")
        time.sleep(0.4)
        fake.send("key")
        gone = until(lambda: next((i["id"] for i in incidents() if i["kind"] == "interaction"), None))
        ipc("disarm")
        ipc("delete_incidents", ids=[gone], keep_on_phones=True)
        check("copies can be left on phones", gone not in first.call("GET", "/v1/events")[1]["removed"])
        ipc("arm")
        time.sleep(0.4)
        fake.send("key")
        gone = until(lambda: next((i["id"] for i in incidents() if i["kind"] == "interaction" and i["id"] != gone), None))
        ipc("disarm")
        ipc("delete_incidents", ids=[gone])
        check("a deliberate delete is passed to phones", gone in first.call("GET", "/v1/events")[1]["removed"])
        ipc("remove_devices", ids=[d["id"] for d in named("Sound phone")])

        print(" simulate intruder")
        uri = ipc("pair_start")["data"]["uri"]
        phone = Phone(uri)
        _, req = phone.call("POST", "/v1/pair", {"code": phone.code, "name": "Drill phone"})
        ipc("pair_decide", approve=True)
        phone.token = phone.call("GET", f"/v1/pair?request={req['request']}")[1].get("token")
        stop_phone = threading.Event()

        def answer_phone():
            after_seq = 0
            while not stop_phone.is_set():
                try:
                    for e in phone.call("GET", f"/v1/events?after={after_seq}")[1].get("events", []):
                        phone.call("POST", "/v1/ack", {"incident_id": e["incident"]["id"]})
                        after_seq = max(after_seq, e["seq"])
                except Exception:
                    pass
                time.sleep(0.2)

        threading.Thread(target=answer_phone, daemon=True).start()
        ipc("delete_incidents", ids=[x["id"] for x in incidents()], keep_files=True) if incidents() else None
        mine = ipc("get_config")["data"]
        cases = ipc("drills")["data"]
        for each in PORTS.values():
            port(each, "already:1")
        check("there is a numbered list of tests", len(cases) >= 25 and len({c["id"] for c in cases}) == len(cases))
        check("a test needs the PIN", ipc("drill_start", pin="0000", id="sim-key").get("code") == "pin_wrong")

        def acted(case):
            time.sleep(2.5)
            if case == "act-key":
                fake.send("click")
                time.sleep(0.5)
                check("another kind of input does not decide the key test", ipc("drill_status")["data"]["passed"] is None)
                fake.send("key")
            elif case == "act-mouse":
                fake.send("click")
            elif case == "act-lid":
                sensor("lid", 1)
            elif case.startswith("act-") and case.rsplit("-", 1)[0][4:] in PORTS:
                short, way = case[4:].rsplit("-", 1)
                port(PORTS[short], *(["already:1", "plugged-now:1"] if way == "in" else []))
            elif case == "act-charger":
                sensor("power", 0)
            elif case == "act-camera-blocked":
                from PIL import Image, ImageDraw
                room = Image.new("RGB", (320, 240), (90, 90, 90))
                for x in range(0, 320, 80):
                    ImageDraw.Draw(room).rectangle((x, 0, x + 39, 239), fill=(200, 190, 180))
                kept = open(f"{TMP}/camera.jpg", "rb").read()
                room.save(f"{TMP}/camera.jpg", "JPEG")
                time.sleep(2)
                Image.new("RGB", (320, 240), (2, 2, 2)).save(f"{TMP}/camera.jpg", "JPEG")
                until(lambda: all(c["passed"] for c in ipc("drill_status")["data"]["checks"] if not c["ask"]), 15)
                with open(f"{TMP}/camera.jpg", "wb") as f:
                    f.write(kept)
            elif case == "act-network":
                sensor("online", 0)
            elif case == "act-mute":
                until(lambda: audio("mute") == "0")
                time.sleep(1)
                audio("mute", "1")
            elif case == "act-locked":
                sensor("locked", 1)
            elif case == "act-phone":
                phone.call("POST", "/v1/protect", {"arm": True, "pin": PIN})
                time.sleep(0.5)
                phone.call("POST", "/v1/protect", {"arm": False, "pin": PIN})
            elif case == "act-full":
                time.sleep(10)
                fake.send("key")

        def outcome():
            s = ipc("drill_status")["data"]
            if any(c["ask"] and c["passed"] is None for c in s["checks"]) and all(c["passed"] for c in s["checks"] if not c["ask"]):
                ipc("drill_answer", yes=True)
            return s if s["passed"] is not None else None

        for n, case in enumerate(cases, 1):
            headphones_quiet()
            sensor("lid", 0), sensor("power", 1), sensor("online", 1), sensor("locked", 0), sensor("idle", 100)
            r = ipc("drill_start", id=case["id"])
            if not r["ok"]:
                check(f"test {n} {case['title']}", False, r)
                continue
            if case["how"] == "act":
                acted(case["id"])
            s = until(outcome, 130)
            check(f"test {n} {case['title']}", s and s["passed"], s or ipc("drill_status")["data"])
            ipc("drill_stop")
            left = [x for x in incidents()]
            if left or state() != "disarmed" or ipc("get_config")["data"] != mine or not until(lambda: now() == was):
                check(f"test {n} leaves nothing behind", False, (left, state(), now()))
        check("every test leaves settings, incidents and volume as they were", incidents() == [] and ipc("get_config")["data"] == mine and ipc("reports")["data"] == [])
        check("results are remembered", all(c["last"] and c["last"]["passed"] for c in ipc("drills")["data"]))

        ipc("drill_start", id="sim-bump")
        time.sleep(2)
        fake.send("key")
        check("real input cannot spoil a simulated test", until(outcome, 20)["passed"] and incidents() == [])
        ipc("drill_stop")
        ipc("drill_start", id="sim-alarm")
        until(lambda: ipc("status")["data"]["alarm_active"])
        check("settings cannot change during a test", not ipc("set_config", config=mine)["ok"])
        check("starting again restarts", ipc("drill_start", id="sim-alarm")["ok"] and ipc("status")["data"]["testing"] == "sim-alarm")
        ipc("drill_stop")
        check("completing a test ends its alarm", state() == "disarmed" and not ipc("status")["data"]["alarm_active"])
        ipc("arm")
        check("no test while protection is on", not ipc("drill_start", id="sim-key")["ok"])
        ipc("disarm")
        ipc("drill_start", id="sim-key")
        time.sleep(2.5)
        daemon.kill()
        daemon.wait()
        daemon, _ = start_daemon()
        check("a crash during a test leaves no trace", incidents() == [] and ipc("get_config")["data"] == mine and state() == "disarmed", (incidents(), state()))
        stop_phone.set()
    finally:
        ipc("disarm")
        daemon.terminate()
        daemon.wait()


if __name__ == "__main__":
    main()
    failed = results.count(False)
    print(f"\n{len(results) - failed}/{len(results)} passed")
    if failed:
        print(open(f"{TMP}/daemon.log").read()[-3000:])
    shutil.rmtree(TMP, ignore_errors=True)
    sys.exit(1 if failed else 0)
