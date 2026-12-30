#!/usr/bin/env python3
"""A phone protecting itself: the app's own logic (Guard, Rules, Records, Pin,
Senses, Uploader) on a desktop JVM, and what the computer makes of its reports.

    cargo build --features nosysnooper-daemon/test-hooks && python3 tests/phone_guard.py
"""
import base64, http.client, json, os, shutil, ssl, subprocess, sys, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import e2e as e

JAR = "/usr/share/java/json-android.jar"
APP = os.path.join(e.ROOT, "apps", "android")
SRC = f"{APP}/src/io/github/khavishauckaloo/nosysnooper"
check, ipc, until = e.check, e.ipc, e.until


def notices():
    try:
        return open(f"{e.TMP}/notices").read()
    except FileNotFoundError:
        return ""


def pair(name, app):
    phone = e.Phone(ipc("pair_start")["data"]["uri"])
    request = phone.call("POST", "/v1/pair", {"code": phone.code, "name": name, "app_id": app})[1]["request"]
    ipc("pair_decide", approve=True)
    grant = phone.call("GET", f"/v1/pair?request={request}")[1]
    phone.token, phone.id, phone.relay = grant["token"], grant["device_id"], grant["relay"]
    return phone


def upload(phone, query, body):
    ctx = ssl.create_default_context()
    ctx.check_hostname, ctx.verify_mode = False, ssl.CERT_NONE
    c = http.client.HTTPSConnection("127.0.0.1", phone.port, context=ctx, timeout=10)
    c.request("POST", f"/v1/phone/file?{query}", body, {"Authorization": f"Bearer {phone.token}"})
    r = c.getresponse()
    return r.status, json.loads(r.read())


def guard(phone):
    return next((d["guard"] for d in ipc("devices")["data"]["devices"] if d["id"] == phone.id), None)


def of_phones():
    return [i for i in e.incidents() if i["phone"]]


def incident(id, **more):
    return {"id": id, "kind": "interaction", "at_ms": int(time.time() * 1000), "trigger": "volume_button", "detail": "Volume button pressed",
            "capture": {"status": "pending"}, "media": "", "secs": 0, "repeats": 0, "alarm_at_ms": 0, "disarmed_at_ms": 0, "problems": [],
            "count": 0, "revision": 1, **more}


def app(phone):
    print("the phone app's own logic")
    out = f"{e.TMP}/guard-classes"
    names = ["Protocol", "Rules", "Guard", "Records", "Pin", "Senses", "Uploader"]
    subprocess.run(["javac", "-nowarn", "-d", out, "-cp", JAR, f"{APP}/harness/GuardHarness.java", *[f"{SRC}/{n}.java" for n in names]], check=True)
    java = subprocess.Popen(["java", "-cp", f"{out}:{JAR}", "io.github.khavishauckaloo.nosysnooper.GuardHarness", e.TMP, str(phone.port), phone.fp, phone.token],
                            stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)

    def read_until(word):
        for line in java.stdout:
            if line.startswith("CHECK "):
                _, result, name = line.strip().split(" ", 2)
                check(name, result == "ok")
            elif line.startswith(word):
                return line.strip()[len(word):].strip()
        raise SystemExit(f"The phone stopped before {word}")

    def go():
        java.stdin.write("\n")
        java.stdin.flush()

    try:
        read_until("OFF")
        print("reporting to the computer")
        g = guard(phone)
        check("the computer shows the phone as not protected", g["state"] == "off" and g["battery"] == 80 and g["charging"] and len(g["rows"]) == 5, g)
        go()
        read_until("ON")
        check("then as protected", guard(phone)["state"] == "on")
        before = notices()
        go()
        id = read_until("ALERT")
        g, x = guard(phone), of_phones()[0]
        check("an alert arrives at once", g["state"] == "alarm" and g["trigger"] == "volume_button" and x["id"] == id and x["alarm"] == "sounded", (g, x))
        check("as the phone's own, not the computer's", x["phone"] == phone.id and x["device_name"] == "Pixel" and not x["deliveries"])
        check("with a notification here", until(lambda: "Pixel: Volume button pressed" in notices()[len(before):], 5))
        check("it does not set anything off here", e.state() == "disarmed" and not ipc("status")["data"]["alarm_active"])
        go()
        one, two = read_until("FILES").split("|")
        x = of_phones()[0]
        check("pictures are copied, in order", [os.path.basename(f) for f in x["files"]] == ["00001.jpg", "00002.jpg"] and x["done_files"] == x["expected_files"] == 2, x)
        check("and are the same", all(open(a, "rb").read() == open(b, "rb").read() for a, b in zip((one, two), x["files"])))
        check("into the Phones folder, private to the user", "/NosySnooper/Phones/" in x["folder"] and os.stat(x["files"][0]).st_mode & 0o077 == 0)
        check("with no part files left", len(os.listdir(x["folder"])) == 2)
        check("the small picture is shown in the list", len(base64.b64decode(ipc("photo", id=id)["data"])) == 300)
        check("the slideshow can read them", len(base64.b64decode(ipc("media", id=id, index=1)["data"])) == os.path.getsize(two))
        other = pair("Second", "app-2")
        ipc("set_config", config={**ipc("get_config")["data"], "live_media": True})
        check("one phone's incidents are not sent to another", not other.call("GET", "/v1/events?after=0")[1]["media"] and not other.call("GET", "/v1/events?after=0")[1]["events"])
        go()
        read_until("DISARMED")
        x = of_phones()[0]
        check("turning it off is recorded, with what followed", x["disarmed_at_ms"] > 0 and x["repeats"] == 1 and "Then: Charger unplugged at" in x["detail"] and x["capture"]["status"] == "captured", x)
        check("and shown", guard(phone)["state"] == "off")
        folder = x["folder"]
        ipc("set_notes", id=id, notes="mine")
        ipc("acknowledge", id=id)
        phone.call("POST", "/v1/phone", {"incident": incident(id, revision=99, count=2)})
        x = of_phones()[0]
        check("notes and files made here are kept when the phone adds something", x["notes"] == "mine" and x["acknowledged"] and len(x["files"]) == 2)
        phone.call("POST", "/v1/phone", {"incident": incident(id, revision=5, detail="old news")})
        check("a late message does not undo a newer one", of_phones()[0]["detail"] != "old news")
        ipc("delete_incidents", ids=[id])
        check("deleting removes the copies here", not os.path.exists(folder) and not of_phones())
        check("and tells the phone", id in phone.call("GET", "/v1/events?after=0")[1]["removed"])
        go()
        lost = read_until("DONE")
        x = of_phones()
        check("a deleted incident does not come back", id not in [i["id"] for i in x] and next(i["media"] == "video" and i["files"][0].endswith("00001.mp4") for i in x if i["id"] == lost), x)
    finally:
        java.poll() is None and java.kill()
    return other


def refusals(phone, other):
    print("what a phone cannot do")
    say = lambda body, who=phone: who.call("POST", "/v1/phone", body)
    check("an unpaired phone is not heard", phone.call("POST", "/v1/phone", {"incident": incident("p1-a")}, token="bad")[0] == 401)
    check("made-up states are refused", say({"status": {"state": "armed", "at_ms": 1}})[0] == 400)
    for bad in ("../../x", "1abc", "", "p" * 70, "p1/../2"):
        check(f"a bad id is refused: {bad[:10]!r}", say({"incident": incident(bad)})[0] == 400)
    ipc("test_remote")
    own = next(i["id"] for i in e.incidents() if not i["phone"])
    check("a phone cannot change the computer's incidents", say({"incident": incident(own)})[0] == 400)
    say({"incident": incident("p1-aa", count=1)})
    check("nor another phone's", say({"incident": incident("p1-aa", revision=9)}, other)[0] == 400)
    check("nor add files to it", upload(other, "incident=p1-aa&name=00001.jpg&size=3&offset=0", b"abc")[1] == {"unknown": True})
    for name in ("x.sh", "00001.exe", "..%2F..%2Fx.jpg", "../001.jpg", "00001.jpg.sh", "/0001.jpg"):
        check(f"only pictures and video under their own names: {name}", upload(phone, f"incident=p1-aa&name={name}&size=3&offset=0", b"abc")[0] == 400)
    check("nor more than it announced", upload(phone, "incident=p1-aa&name=00001.jpg&size=3&offset=0", b"abcd")[0] == 400)
    check("nor a file without end", upload(phone, "incident=p1-aa&name=00001.mp4&size=99999999999&offset=0", b"abcd")[0] == 400)
    check("pieces continue where the last one ended", upload(phone, "incident=p1-aa&name=00001.jpg&size=6&offset=0", b"abc")[1] == {"have": 3}
          and upload(phone, "incident=p1-aa&name=00001.jpg&size=6&offset=0", b"abc")[1] == {"have": 3}
          and upload(phone, "incident=p1-aa&name=00001.jpg&size=6&offset=5", b"c")[1] == {"have": 3}
          and upload(phone, "incident=p1-aa&name=00001.jpg&size=6&offset=3", b"def")[1] == {"have": 6})
    x = next(i for i in of_phones() if i["id"] == "p1-aa")
    check("and make one file", open(x["files"][0], "rb").read() == b"abcdef")
    check("long texts are cut", say({"incident": incident("p1-bb", detail="x" * 9000, problems=["y" * 9000] * 20)})[0] == 200
          and next(len(i["detail"]) == 3000 and len(i["problems"]) == 10 for i in of_phones() if i["id"] == "p1-bb"))
    check("very old ones are not taken up", say({"incident": incident("p1-cc", at_ms=1000)})[1] == {"gone": True})
    big = "z" * (400 * 1024)
    try:
        check("huge messages are refused", say({"incident": incident("p1-dd", detail=big)})[0] >= 400)
    except (OSError, http.client.HTTPException):
        check("huge messages are refused", True)
    cfg = ipc("get_config")["data"]
    big = os.path.join(e.TMP, "NosySnooper", "Photos", "big")
    with open(big, "wb") as f:
        f.truncate(3_000_000)
    ipc("set_config", config={**cfg, "storage_limit_mb": 1})
    say({"incident": incident("p1-ee", count=1)})
    check("the storage limit holds for phones too", upload(phone, "incident=p1-ee&name=00001.jpg&size=3&offset=0", b"abc")[0] == 507)
    check("and it says what is missing", "stayed on the phone" in next(i["problems"][0] for i in of_phones() if i["id"] == "p1-ee"))
    os.unlink(big)
    ipc("set_config", config=cfg)


def quiet_phone(phone, other, restart):
    print("a phone that goes quiet")
    now = lambda: int(time.time() * 1000)
    tell = lambda who, state: who.call("POST", "/v1/phone", {"status": {"state": state, "at_ms": now(), "since_ms": now(), "starts_in_ms": 0, "battery": 40}})
    lost = lambda: [i for i in of_phones() if i["trigger"] == "phone_lost"]
    tell(phone, "on"), tell(other, "off")
    for _ in range(12):
        phone.call("GET", "/v1/events?after=0")
        time.sleep(0.5)
    check("a phone that looks in is not lost", not lost())
    before = len(notices())
    check("a protected phone that goes quiet is reported", until(lambda: lost(), 12))
    check("with a notification", until(lambda: "Lost contact with Pixel" in notices()[before:], 5))
    check("and shown", guard(phone)["lost"])
    time.sleep(6)
    check("once, and only for protected phones", len(lost()) == 1 and lost()[0]["phone"] == phone.id)
    restart()
    time.sleep(7)
    check("also after a restart of the service", len(lost()) == 1 and guard(phone)["lost"])
    tell(phone, "on")
    check("being heard again clears it", not guard(phone)["lost"] and guard(phone)["state"] == "on")
    e.sensor("online", 0)
    time.sleep(8)
    check("when this computer is offline the phone is not blamed", len(lost()) == 1)
    e.sensor("online", 1)
    tell(phone, "off")
    time.sleep(6)
    check("a phone turned off by its owner may go quiet", len(lost()) == 1)
    phone.call("POST", "/v1/phone", {"status": {"state": "starting", "at_ms": now(), "starts_in_ms": 1500}})
    check("a countdown is shown", guard(phone)["state"] == "starting" and 0 < guard(phone)["starts_in_ms"] <= 1500)
    check("and runs out by itself", until(lambda: guard(phone)["state"] == "on", 4))
    tell(phone, "off")


def conflicts(phone, fake):
    print("with the computer's own protection")
    before = len(notices())
    ipc("arm")
    time.sleep(0.5)
    before = len(notices())
    phone.call("POST", "/v1/phone", {"incident": incident("p2-aa")})
    time.sleep(1)
    check("no notification gives an armed computer away", "Pixel" not in notices()[before:])
    check("the incident is kept", any(i["id"] == "p2-aa" for i in of_phones()))
    check("an alert on a phone leaves the computer armed and quiet", e.state() == "armed" and not ipc("status")["data"]["alarm_active"])
    fake.send("key")
    check("the computer still notices activity", until(lambda: e.state() in ("triggered", "alerting"), 5))
    ipc("disarm")
    check("phone incidents stay out of the computer's summaries", all(not i["phone"] for i in ipc("reports")["data"]))
    cfg = ipc("get_config")["data"]
    ipc("set_config", config={**cfg, "phone_watch": False})
    before = len(notices())
    phone.call("POST", "/v1/phone", {"incident": incident("p2-bb")})
    time.sleep(1)
    check("notifications about phones can be turned off", "Pixel" not in notices()[before:])
    ipc("reset_defaults", sections=["alarms"])
    check("and are back after a reset", ipc("get_config")["data"]["phone_watch"])
    ipc("set_config", config=cfg)


def by_relay(phone):
    print("away from home")
    from cryptography.hazmat.primitives.ciphers.aead import AESGCM
    import urllib.request
    key, channel = base64.b64decode(phone.relay["key"]), phone.relay["channel"]

    def send(message):
        nonce = os.urandom(12)
        body = base64.b64encode(nonce + AESGCM(key).encrypt(nonce, json.dumps(message).encode(), f"{channel}:up".encode()))
        r = urllib.request.Request(f"http://127.0.0.1:{e.RELAY_PORT}/c/{channel}/up", body, {"Authorization": f"Bearer {phone.relay['read']}"})
        urllib.request.urlopen(r).read()

    now = lambda: int(time.time() * 1000)
    late = now() - 5000
    picture = base64.b64encode(b"\xff\xd8SMALL").decode()
    send({"cmd": "phone", "sent_ms": now(), "status": {"state": "alarm", "at_ms": now(), "trigger": "phone_moved"}})
    send({"cmd": "phone", "sent_ms": now(), "incident": incident("p3-aa", photo=picture, count=4)})
    check("an alert arrives through the relay", until(lambda: guard(phone)["state"] == "alarm", 15))
    x = until(lambda: next((i for i in of_phones() if i["id"] == "p3-aa"), None), 10)
    check("with its first picture", x and base64.b64decode(ipc("photo", id="p3-aa")["data"]) == b"\xff\xd8SMALL" and x["done_files"] == 0 and x["expected_files"] == 4)
    send({"cmd": "phone", "sent_ms": now(), "status": {"state": "off", "at_ms": late}})
    time.sleep(8)
    check("an old message does not undo it", guard(phone)["state"] == "alarm")
    send({"cmd": "phone", "sent_ms": now(), "status": {"state": "off", "at_ms": now()}})
    check("a new one does", until(lambda: guard(phone)["state"] == "off", 15))


def again(phone):
    print("pairing again and removing")
    n = len(of_phones())
    silent = sum(i["trigger"] == "phone_lost" for i in of_phones())
    new = pair("Pixel", "app-1")
    check("the phone replaces its old entry", len(ipc("devices")["data"]["devices"]) == 2 and guard(new) is None)
    check("it can go on with an incident from before", new.call("POST", "/v1/phone", {"incident": incident("p3-aa", revision=50, detail="more")})[0] == 200
          and next(i["phone"] == new.id and i["detail"] == "more" for i in of_phones() if i["id"] == "p3-aa"))
    new.call("POST", "/v1/phone", {"status": {"state": "on", "at_ms": 1}})
    ipc("remove_device", id=new.id)
    check("removing a phone keeps what happened to it", len(of_phones()) == n)
    check("and nothing more is taken from it", new.call("POST", "/v1/phone", {"incident": incident("p4-aa")})[0] == 401)
    time.sleep(6)
    check("nor is it reported as lost", sum(i["trigger"] == "phone_lost" for i in of_phones()) == silent)


def commands():
    print("command line")
    env = {**os.environ, "NOSYSNOOPER_RUNTIME_DIR": f"{e.TMP}/run"}
    run = lambda *a: subprocess.run([f"{e.BIN}/nosysnooper", *a], env=env, capture_output=True, text=True).stdout
    check("lists phone incidents apart", "volume button" in run("incidents", "--phones") and "volume button" not in run("incidents"))
    check("shows one", "Phone       Pixel" in run("incidents", "show", "p3-aa"), run("incidents", "show", "p3-aa"))
    check("shows whether phones are protected", "PHONE PROTECTION" in run("devices"))


def main():
    os.environ["NOSYSNOOPER_TEST_PHONE_LOST_MS"] = "4000"
    os.makedirs(f"{e.TMP}/bin"), os.makedirs(f"{e.TMP}/sys")
    for name, value in (("lid", 0), ("power", 1), ("online", 1)):
        e.sensor(name, value)
    with open(f"{e.TMP}/bin/notify-send", "w") as f:
        f.write(f'#!/bin/sh\necho "$@" >> {e.TMP}/notices\n')
    os.chmod(f"{e.TMP}/bin/notify-send", 0o755)
    open(f"{e.TMP}/camera.jpg", "wb").write(b"\xff\xd8TEST-PHOTO\xff\xd9")
    fake = e.FakeInput(f"{e.TMP}/input.sock")
    relay = subprocess.Popen([f"{e.BIN}/nosysnooper-relay", f"127.0.0.1:{e.RELAY_PORT}"], stderr=subprocess.DEVNULL)
    daemon = [e.start_daemon()[0]]

    def restart():
        daemon[0].terminate()
        daemon[0].wait(15)
        daemon[0] = e.start_daemon()[0]

    try:
        ipc("set_pin", new="4821")
        e.PIN = "4821"
        cfg = ipc("get_config")["data"]
        cfg.update(grace_secs=0, lan_port=e.LAN_PORT, relay_url=f"http://127.0.0.1:{e.RELAY_PORT}", auto_lock=False, arm_notice=False)
        ipc("set_config", config=cfg)
        phone = pair("Pixel", "app-1")
        other = app(phone)
        refusals(phone, other)
        quiet_phone(phone, other, restart)
        conflicts(phone, fake)
        by_relay(phone)
        commands()
        again(phone)
    finally:
        for p in (relay, daemon[0]):
            p.poll() is None and p.kill()


main()
failed = e.results.count(False)
print(f"\n{len(e.results) - failed}/{len(e.results)} passed")
shutil.rmtree(e.TMP, ignore_errors=True)
sys.exit(1 if failed else 0)
