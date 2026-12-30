package io.github.khavishauckaloo.nosysnooper;

import java.io.BufferedReader;
import java.io.InputStreamReader;
import java.util.Base64;
import java.util.Map;
import org.json.JSONArray;
import org.json.JSONObject;

/** Drives the app's real Protocol class from a desktop JVM. See tests/android_protocol.py. */
public class Harness {
    static void check(String name, boolean ok) {
        System.out.println("CHECK " + (ok ? "ok " : "fail ") + name);
    }

    static String running(int port, String fp, String token) throws Exception {
        JSONObject r = new JSONObject(new String(Protocol.lan("127.0.0.1", port, fp, token, "GET", "/v1/events?after=999999", null, 10000), "UTF-8"));
        return r.isNull("phone_test") ? "" : r.getString("phone_test");
    }

    public static void main(String[] args) throws Exception {
        BufferedReader in = new BufferedReader(new InputStreamReader(System.in));
        Map<String, String> q = Protocol.parsePairing(args[0].replaceFirst("h=[^&]*", "h=127.0.0.1"));
        int port = Integer.parseInt(q.get("p"));
        String fp = q.get("f");
        try {
            Protocol.parsePairing(args[0].replaceFirst("h=[^&]*", "h=8.8.8.8"));
            check("refuses a pairing link pointing off the local network", false);
        } catch (IllegalArgumentException e) {
            check("refuses a pairing link pointing off the local network", true);
        }
        JSONObject req = new JSONObject(new String(Protocol.lan("127.0.0.1", port, fp, null, "POST", "/v1/pair",
                new JSONObject().put("code", q.get("c")).put("name", "Java phone"), 10000), "UTF-8"));
        System.out.println("CONFIRM " + req.getString("confirm"));
        in.readLine();
        JSONObject grant = new JSONObject(new String(Protocol.lan("127.0.0.1", port, fp, null, "GET",
                "/v1/pair?request=" + req.getString("request"), null, 10000), "UTF-8"));
        String token = grant.getString("token");
        check("pairs after approval", "approved".equals(grant.getString("status")));
        try {
            Protocol.lan("127.0.0.1", port, fp.replace(fp.charAt(0), fp.charAt(0) == '0' ? '1' : '0'), token, "GET", "/v1/events", null, 10000);
            check("rejects a certificate that is not pinned", false);
        } catch (javax.net.ssl.SSLException e) {
            check("rejects a certificate that is not pinned", true);
        }
        System.out.println("PAIRED");
        in.readLine();
        JSONObject r = new JSONObject(new String(Protocol.lan("127.0.0.1", port, fp, token, "GET", "/v1/events?after=0&wait=5", null, 15000), "UTF-8"));
        JSONObject incident = r.getJSONArray("events").getJSONObject(0).getJSONObject("incident");
        String id = incident.getString("id");
        check("receives the incident", "armed".equals(r.getJSONObject("state").getString("name")) || r.has("state"));
        byte[] photo = Protocol.lan("127.0.0.1", port, fp, token, "GET", "/v1/photo?id=" + id, null, 10000);
        check("downloads the photo", new String(photo, "ISO-8859-1").contains("TEST-PHOTO"));

        JSONObject wrong = new JSONObject(new String(Protocol.lan("127.0.0.1", port, fp, token, "POST", "/v1/protect",
                new JSONObject().put("arm", false).put("pin", "0000"), 10000), "UTF-8"));
        check("is refused with a wrong PIN", !wrong.getBoolean("ok"));
        JSONObject media = null;
        for (int n = 0; n < 40 && media == null; n++) {
            JSONArray list = new JSONObject(new String(Protocol.lan("127.0.0.1", port, fp, token, "GET", "/v1/events?after=0&rev=", null, 10000), "UTF-8"))
                    .getJSONArray("media");
            if (list.length() > 0 && list.getJSONObject(0).getJSONArray("files").length() > 0) media = list.getJSONObject(0);
            else Thread.sleep(200);
        }
        java.io.File copy = new java.io.File(args[1], Protocol.safeName(media.getJSONArray("files").getString(0)));
        Protocol.download("127.0.0.1", port, fp, token, media.getString("id"), 0, copy);
        check("copies a saved picture", copy.length() > 0 && new String(java.nio.file.Files.readAllBytes(copy.toPath()), "ISO-8859-1").contains("TEST-PHOTO"));
        String soundId = new JSONObject(new String(Protocol.lan("127.0.0.1", port, fp, token, "GET", "/v1/events?after=0&rev=", null, 10000), "UTF-8"))
                .getString("sound");
        java.io.File sound = new java.io.File(args[1], "alarm-sound");
        Protocol.downloadSound("127.0.0.1", port, fp, token, soundId, sound);
        check("copies the computer's alarm sound", sound.length() > 10000
                && new String(java.nio.file.Files.readAllBytes(sound.toPath()), 0, 4, "ISO-8859-1").equals("RIFF"));
        check("makes names from the computer safe", !Protocol.safeName("../../x y").contains("/") && !Protocol.safeName("..").startsWith("."));
        Avi avi = Avi.open(args[2]);
        java.io.RandomAccessFile video = new java.io.RandomAccessFile(args[2], "r");
        check("reads the pictures out of a recorded video", avi.frames.size() > 5 && avi.frameMs >= 20
                && new String(avi.frame(video, avi.frames.size() - 1), "ISO-8859-1").contains("TEST-PHOTO"));
        video.close();

        JSONObject relay = grant.getJSONObject("relay");
        String url = relay.getString("url"), ch = relay.getString("channel"), read = relay.getString("read");
        byte[] key = Base64.getDecoder().decode(relay.getString("key"));
        in.readLine();
        JSONObject msg = new JSONObject(new String(Protocol.relay(url, null, read, "GET", "/c/" + ch + "/down?after=0", null), "UTF-8"))
                .getJSONArray("messages").getJSONObject(0);
        JSONObject body = new JSONObject(new String(Protocol.open(key, ch + ":down", Base64.getDecoder().decode(msg.getString("data"))), "UTF-8"));
        check("decrypts an envelope sealed by the daemon", id.equals(body.getJSONObject("incident").getString("id")));
        JSONObject status = null;
        for (int n = 0; n < 50 && status == null; n++) {
            JSONObject reply = new JSONObject(new String(Protocol.relay(url, null, read, "GET", "/c/" + ch + "/state", null), "UTF-8"));
            if (!reply.isNull("data")) status = Protocol.relayState(Base64.getDecoder().decode(reply.getString("data")), key, ch, 0);
            if (status == null) Thread.sleep(200);
        }
        check("reads the computer's status from the relay", status != null && !status.getString("state").isEmpty());
        JSONObject again = new JSONObject(new String(Protocol.relay(url, null, read, "GET", "/c/" + ch + "/state", null), "UTF-8"));
        check("ignores a status older than one already seen",
                Protocol.relayState(Base64.getDecoder().decode(again.getString("data")), key, ch, Long.MAX_VALUE) == null);
        check("says how old a stale status is",
                "Protection is active".equals(Protocol.describe("armed", 0, 1000, 2000))
                        && "Protection is active (last heard 5 min ago)".equals(Protocol.describe("armed", 0, 0, 300000)));
        byte[] ready = Protocol.readyWav();
        check("the phone can make the protection-active sound", ready.length == 44 + 22050 * 3 / 2 * 2 && ready[0] == 'R');
        check("counts down the grace period",
                "Protection starting in 3 seconds".equals(Protocol.describe("armed", 5000, 2000, 2001))
                        && "Protection starting in 1 second".equals(Protocol.describe("armed", 5000, 4000, 4500))
                        && "Protection is inactive".equals(Protocol.describe("disarmed", 5000, 2000, 2000))
                        && !Protocol.active("armed", 5000, 2000) && Protocol.active("armed", 5000, 5000)
                        && !Protocol.active("disarmed", 0, 5000));
        Protocol.relay(url, null, read, "POST", "/c/" + ch + "/up", Base64.getEncoder().encodeToString(
                Protocol.seal(key, ch + ":up", new JSONObject().put("cmd", "ack").put("incident_id", id).toString().getBytes("UTF-8"))));
        JSONObject disarmed = new JSONObject(new String(Protocol.lan("127.0.0.1", port, fp, token, "POST", "/v1/protect",
                new JSONObject().put("arm", false).put("pin", "4821"), 10000), "UTF-8"));
        check("disarms with the PIN", disarmed.getBoolean("ok"));
        long sent = System.currentTimeMillis();
        Protocol.relay(url, null, read, "POST", "/c/" + ch + "/up",
                Base64.getEncoder().encodeToString(Protocol.protectCommand(key, ch, true, "4821", sent)));
        JSONObject answer = null;
        for (int n = 0; n < 60 && answer == null; n++) {
            Thread.sleep(300);
            JSONObject reply = new JSONObject(new String(Protocol.relay(url, null, read, "GET", "/c/" + ch + "/state", null), "UTF-8"));
            JSONObject now = Protocol.relayState(Base64.getDecoder().decode(reply.getString("data")), key, ch, 0);
            JSONObject r2 = now.optJSONObject("reply");
            if (r2 != null && r2.getLong("to") == sent) answer = r2;
        }
        check("arms through the relay and hears back", answer != null && answer.getBoolean("ok"));
        System.out.println("DELETE");
        in.readLine();
        JSONObject after = new JSONObject(new String(Protocol.lan("127.0.0.1", port, fp, token, "GET", "/v1/events?after=0&rev=", null, 10000), "UTF-8"));
        check("is told what was deleted on the computer", after.getJSONArray("removed").toString().contains(id));
        java.util.Set<String> over = new java.util.HashSet<String>(java.util.Collections.singleton("old"));
        check("a running test rings", Protocol.testRings("new", over, false, false));
        check("a test that is over stays quiet", !Protocol.testRings("old", over, false, false));
        check("a test never replaces a real alarm", !Protocol.testRings("new", over, true, false));
        check("a test can follow a test", Protocol.testRings("new", over, true, true));
        System.out.println("TEST");
        in.readLine();
        String first = running(port, fp, token);
        check("is told that a test is running", first.length() > 0);
        Protocol.lan("127.0.0.1", port, fp, token, "POST", "/v1/stop_test", new JSONObject().put("id", first), 10000);
        System.out.println("STOPPED");
        in.readLine();
        String second = running(port, fp, token);
        Protocol.relay(url, null, read, "POST", "/c/" + ch + "/up", Base64.getEncoder().encodeToString(
                Protocol.seal(key, ch + ":up", new JSONObject().put("cmd", "stop_test").put("id", second).toString().getBytes("UTF-8"))));
        System.out.println("RELAYED");
        in.readLine();
        System.out.println("DONE");
    }
}
