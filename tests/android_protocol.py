#!/usr/bin/env python3
"""Runs the Android app's networking code (Protocol.java) against the real
daemon and relay. Needs a JDK and libandroid-json-org-java.

    cargo build --features nosysnooper-daemon/test-hooks && python3 tests/android_protocol.py
"""
import os, shutil, subprocess, sys, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import e2e as e

JAR = "/usr/share/java/json-android.jar"
APP = os.path.join(e.ROOT, "apps", "android")


def main():
    out = f"{e.TMP}/classes"
    subprocess.run(["javac", "-nowarn", "-d", out, "-cp", JAR, f"{APP}/harness/Harness.java",
                    f"{APP}/src/io/github/khavishauckaloo/nosysnooper/Protocol.java",
                    f"{APP}/src/io/github/khavishauckaloo/nosysnooper/Avi.java"], check=True, capture_output=True)
    os.makedirs(f"{e.TMP}/bin")
    open(f"{e.TMP}/camera.jpg", "wb").write(b"\xff\xd8TEST-PHOTO\xff\xd9")
    fake = e.FakeInput(f"{e.TMP}/input.sock")
    relay = subprocess.Popen([f"{e.BIN}/nosysnooper-relay", f"127.0.0.1:{e.RELAY_PORT}"], stderr=subprocess.DEVNULL)
    daemon, _ = e.start_daemon()
    java = None
    try:
        e.ipc("set_pin", new="4821")
        e.PIN = "4821"
        cfg = e.ipc("get_config")["data"]
        cfg.update(grace_secs=0, lan_port=e.LAN_PORT, relay_url=f"http://127.0.0.1:{e.RELAY_PORT}",
                   pc_alarm=True, alarm_start_delay_secs=60, photo_count=1)
        e.ipc("set_config", config=cfg)
        # A short recording, for the phone to read.
        e.ipc("set_config", config={**cfg, "capture_mode": "video", "pc_alarm": False})
        e.ipc("arm")
        time.sleep(0.3)
        fake.send("key")
        time.sleep(2)
        e.ipc("disarm")
        video = e.until(lambda: next((i["files"][0] for i in e.incidents() if i["capture"]["status"] == "captured"), None))
        for i in e.incidents():
            e.ipc("delete_incident", id=i["id"], keep_files=True)
        uri = e.ipc("pair_start")["data"]["uri"]
        java = subprocess.Popen(["java", "-cp", f"{out}:{JAR}", "io.github.khavishauckaloo.nosysnooper.Harness", uri, e.TMP, video],
                                stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)

        def read_until(word):
            for line in java.stdout:
                if line.startswith("CHECK "):
                    _, result, name = line.strip().split(" ", 2)
                    e.check(name, result == "ok")
                elif line.startswith(word):
                    return line.split()[-1]
            raise SystemExit(f"Java phone stopped before {word}")

        def go():
            java.stdin.write("\n")
            java.stdin.flush()

        e.check("both sides show the same digits", read_until("CONFIRM") == e.ipc("pair_status")["data"]["confirm"])
        e.ipc("pair_decide", approve=True)
        go()
        read_until("PAIRED")
        e.ipc("set_config", config={**cfg, "live_media": True})
        e.ipc("arm")
        time.sleep(0.3)
        fake.send("key")
        e.until(lambda: e.incidents() and e.incidents()[0]["deliveries"])
        go()
        e.until(lambda: e.incidents()[0]["deliveries"][0]["status"] == "relayed")
        e.check("alarm is waiting to sound", e.ipc("status")["data"]["alarm_active"])
        go()
        read_until("DELETE")
        e.check("daemon accepts the phone's encrypted acknowledgement",
                e.until(lambda: e.incidents()[0]["deliveries"][0]["status"] == "acked", 15))
        e.check("daemon is armed again by the relayed command", e.ipc("status")["data"]["state"]["name"] != "disarmed")
        e.ipc("delete_incidents", ids=[e.incidents()[0]["id"]])
        go()
        read_until("TEST")
        phone_test = lambda: e.ipc("status")["data"]["phone_test"]
        e.ipc("disarm")
        e.ipc("set_config", config={**cfg, "phone_alarm": True, "remote_notify": True})
        e.ipc("test_remote")
        go()
        read_until("STOPPED")
        e.check("the phone's stop over the local network ends the test", phone_test() is None)
        e.ipc("test_remote")
        go()
        read_until("RELAYED")
        e.check("the phone's stop through the relay ends the test", e.until(lambda: phone_test() is None, 20))
        go()
        read_until("DONE")
    finally:
        for p in (java, relay, daemon):
            p and p.poll() is None and p.kill()


main()
failed = e.results.count(False)
print(f"\n{len(e.results) - failed}/{len(e.results)} passed")
shutil.rmtree(e.TMP, ignore_errors=True)
sys.exit(1 if failed else 0)
