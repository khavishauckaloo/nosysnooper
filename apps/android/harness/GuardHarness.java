package io.github.khavishauckaloo.nosysnooper;

import java.io.BufferedReader;
import java.io.File;
import java.io.InputStreamReader;
import java.nio.file.Files;
import java.util.ArrayList;
import java.util.List;
import org.json.JSONArray;
import org.json.JSONObject;

/** Runs the phone's own protection on a desktop JVM, with a clock the test moves. See tests/phone_guard.py. */
public class GuardHarness {
    static int failed;

    static void check(String name, boolean ok) {
        if (!ok) failed++;
        System.out.println("CHECK " + (ok ? "ok " : "fail ") + name);
    }

    static final class Fake implements Guard.Host {
        long wall = 1798452249830L, mono = 1000000, boot = 7;
        final List<String> did = new ArrayList<String>();
        JSONObject saved;

        void pass(long ms) {
            wall += ms;
            mono += ms;
        }

        public long wall() { return wall; }
        public long mono() { return mono; }
        public long boot() { return boot; }
        public void changed() { }
        public void active() { did.add("active"); }
        public void began(String id) { did.add("began"); }
        public void alarm(boolean on) { did.add(on ? "alarm" : "silence"); }
        public void ended(String id) { did.add("ended"); }
        public void save(JSONObject s) { saved = s; }

        String take() {
            String s = did.toString();
            did.clear();
            return s;
        }
    }

    static Rules rules(String json) throws Exception {
        return new Rules(new JSONObject(json));
    }

    static void delete(File f) {
        File[] in = f.listFiles();
        if (in != null) for (File x : in) delete(x);
        f.delete();
    }

    static Records records(File dir) {
        delete(dir);
        return new Records(dir);
    }

    static void rulesTest() throws Exception {
        Rules r = new Rules(null);
        check("first choices: 10 s, alarm at once, photos until turned off", r.grace == 10 && r.delay == 0 && r.alarm && r.capture.equals("photo") && r.count == 0);
        check("Wi-Fi, Bluetooth, pocket and wrong unlock are off at first", !r.on(Rules.Trigger.WIFI) && !r.on(Rules.Trigger.BLUETOOTH)
                && !r.on(Rules.Trigger.POCKET) && !r.on(Rules.Trigger.WRONG_LOCK) && r.chosen() == Rules.Trigger.values().length - 4);
        r.grace = 45;
        r.set(Rules.Trigger.WIFI, true);
        r.set(Rules.Trigger.VOLUME, false);
        Rules again = new Rules(r.save());
        check("choices are kept", again.grace == 45 && again.on(Rules.Trigger.WIFI) && !again.on(Rules.Trigger.VOLUME));
        Rules bad = rules("{\"grace\":-5,\"delay\":999,\"interval\":0,\"count\":-1,\"capture\":\"x\",\"quality\":\"x\",\"sensitivity\":\"x\"}");
        check("impossible saved values fall back", bad.grace == 10 && bad.delay == 0 && bad.interval == 5 && bad.count == 0 && bad.capture.equals("photo") && bad.quality.equals("medium"));
        check("whole numbers within limits only", Rules.wrongNumber("45", 0, 600) == null && Rules.wrongNumber(" 0 ", 0, 600) == null
                && Rules.wrongNumber("", 0, 600) != null && Rules.wrongNumber("-3", 0, 600) != null && Rules.wrongNumber("1.5", 0, 600) != null
                && Rules.wrongNumber("601", 0, 600) != null && Rules.wrongNumber("99999999999", 0, 600) != null);
        for (Rules.Trigger t : Rules.Trigger.values()) r.set(t, false);
        check("nothing chosen cannot protect", r.problem() != null && r.rows().toString().contains("Nothing"));
        check("camera in words", rules("{\"capture\":\"video\"}").camera().equals("Video") && rules("{\"count\":1}").camera().equals("One photo")
                && rules("{\"count\":3,\"interval\":9}").camera().equals("Photo every 9 s, 3 in total") && rules("{\"capture\":\"off\"}").camera().equals("Off"));
    }

    static void everyTrigger(File dir) throws Exception {
        for (Rules.Trigger t : Rules.Trigger.values()) {
            for (boolean on : new boolean[] {true, false}) {
                Fake h = new Fake();
                Records rec = records(dir);
                Rules r = rules("{\"grace\":0}");
                r.set(t, on);
                Guard g = new Guard(h, rec, r, "Phone");
                g.arm();
                h.take();
                boolean counted = g.signal(t, null);
                boolean right = counted == on && (g.state() == Guard.State.ALARM) == on && h.take().equals(on ? "[began, alarm]" : "[]") && rec.all().length() == (on ? 1 : 0);
                if (!right) check(t.id + (on ? " on" : " off"), false);
            }
        }
        check("each of the " + Rules.Trigger.values().length + " triggers alerts when chosen, and only then", failed == 0);
    }

    /** Every trigger, timing, alarm and camera choice against every state. */
    static void matrix(File dir) throws Exception {
        int cases = 0, before = failed;
        for (Rules.Trigger t : Rules.Trigger.values()) for (int grace : new int[] {0, 7}) for (int delay : new int[] {0, 5})
            for (boolean alarm : new boolean[] {true, false}) for (String cam : new String[] {"photo", "video", "off"}) {
                cases++;
                Fake h = new Fake();
                Records rec = records(dir);
                Rules r = rules("{\"grace\":" + grace + ",\"delay\":" + delay + ",\"alarm\":" + alarm + ",\"capture\":\"" + cam + "\"}");
                r.set(t, true);
                Guard g = new Guard(h, rec, r, "Phone");
                String name = t + " " + r.save();
                boolean ok = !g.signal(t, null) && g.arm() == null && g.arm() != null;
                ok &= g.change(new Rules(null)) != null;
                if (grace > 0) {
                    ok &= g.state() == Guard.State.STARTING && !g.signal(t, null) && g.startsIn() == 7000;
                    h.pass(6999);
                    g.tick();
                    ok &= g.state() == Guard.State.STARTING && !g.signal(t, null);
                    h.pass(1);
                }
                g.tick();
                ok &= g.state() == Guard.State.ON && h.take().equals("[active]");
                h.pass(2000);
                ok &= g.signal(t, null) && g.state() == Guard.State.ALARM && g.first() == t;
                ok &= h.take().equals(alarm && delay == 0 ? "[began, alarm]" : "[began]");
                String id = g.incident();
                ok &= rec.get(id).getJSONObject("capture").getString("status").equals(cam.equals("off") ? "disabled" : "pending");
                if (alarm && delay > 0) {
                    h.pass(4999);
                    g.tick();
                    ok &= !g.sounding() && g.alarmIn() == 1;
                    h.pass(1);
                    g.tick();
                    ok &= g.sounding() && h.take().equals("[alarm]");
                }
                h.pass(100000);
                g.tick();
                ok &= g.sounding() == alarm && (rec.get(id).getLong("alarm_at_ms") > 0) == alarm;
                g.disarm();
                ok &= g.isOff() && h.take().equals(alarm ? "[silence, ended]" : "[ended]") && rec.get(id).getLong("disarmed_at_ms") == h.wall;
                ok &= !g.signal(t, null) && rec.all().length() == 1 && g.change(new Rules(null)) == null;
                g.disarm();
                ok &= h.take().equals("[]");
                if (!ok) check(name, false);
            }
        check(cases + " combinations of trigger, timing, alarm and camera behave", failed == before);
    }

    static void session(File dir) throws Exception {
        Fake h = new Fake();
        Records rec = records(dir);
        Guard g = new Guard(h, rec, rules("{\"grace\":0,\"delay\":8}"), "Phone");
        g.arm();
        g.signal(Rules.Trigger.VOLUME, null);
        check("holding a button is one event", !g.signal(Rules.Trigger.VOLUME, null) && rec.all().getJSONObject(0).getInt("repeats") == 0);
        g.disarm();
        h.pass(60000);
        g.tick();
        check("the PIN in time keeps the alarm quiet", !h.take().contains("alarm"));

        g.change(rules("{\"grace\":0}"));
        g.arm();
        g.signal(Rules.Trigger.MOTION, null);
        for (int i = 0; i < 50; i++) {
            h.pass(2000);
            g.signal(i % 2 == 0 ? Rules.Trigger.VOLUME : Rules.Trigger.CHARGER, i == 0 ? "extra" : null);
        }
        JSONObject x = rec.get(g.incident());
        check("one session is one incident, with what followed", rec.all().length() == 2 && x.getInt("repeats") == 50 && x.getJSONArray("events").length() == 30
                && x.getString("trigger").equals("phone_moved") && x.getJSONArray("events").getJSONObject(0).getString("what").equals("Volume button pressed: extra"));
        check("the line says what set it off", g.line().equals("Intruder alert: Phone moved"));
        JSONObject s = g.status(55, true);
        check("the computer is told", s.getString("state").equals("alarm") && s.getString("trigger").equals("phone_moved") && s.getInt("battery") == 55 && s.getJSONArray("rows").length() == 5);

        // The app is stopped by Android and started again.
        JSONObject saved = new JSONObject(h.saved.toString());
        h.pass(300000);
        Guard g2 = new Guard(h, rec, rules("{\"grace\":0}"), "Phone");
        h.take();
        check("an alarm goes on after the app was stopped", g2.resume(saved) && g2.state() == Guard.State.ALARM && g2.first() == Rules.Trigger.MOTION && h.take().equals("[active, began, alarm]"));
        check("and the gap is recorded", rec.all().getJSONObject(0).getString("trigger").equals("phone_interrupted"));
        g2.disarm();
        check("nothing to resume once it is off", !new Guard(h, rec, new Rules(null), "Phone").resume(new JSONObject(h.saved.toString())));

        g2.arm();
        saved = new JSONObject(h.saved.toString());
        h.pass(5000);
        h.boot++;
        int n = rec.all().length();
        Guard g3 = new Guard(h, rec, new Rules(null), "Phone");
        check("a restarted phone is not protected by itself", !g3.resume(saved) && g3.isOff() && h.saved.getString("state").equals("OFF"));
        check("and the restart is recorded", rec.all().length() == n + 1 && rec.all().getJSONObject(0).getString("trigger").equals("phone_restarted"));
        check("resuming nothing is harmless", !g3.resume(null));

        Guard quiet = new Guard(h, rec, rules("{\"share\":false,\"grace\":0}"), "Phone");
        quiet.arm();
        check("not sharing says only that", quiet.status(50, false).toString().contains("private") && quiet.status(50, false).length() == 2);
        Rules none = new Rules(null);
        for (Rules.Trigger t : Rules.Trigger.values()) none.set(t, false);
        check("nothing chosen is refused", new Guard(h, rec, none, "Phone").arm() != null);
        Guard c = new Guard(h, rec, new Rules(null), "Phone");
        c.arm();
        check("counts down", c.line().equals("Phone protection starting in 10 seconds"));
        h.pass(9500);
        check("to the last second", c.line().equals("Phone protection starting in 1 second"));
        h.pass(500);
        check("something in the very moment it starts counts", c.signal(Rules.Trigger.CHARGER, null));
        check("durations in words", Guard.duration(1000).equals("1 second") && Guard.duration(119000).equals("119 seconds") && Guard.duration(180000).equals("3 minutes") && Guard.duration(8000000).equals("2 hours"));
    }

    static void pins() throws Exception {
        String code = Pin.recoveryCode();
        JSONObject p = Pin.create("4821", code);
        check("only hashes are kept", !p.toString().contains("4821") && !p.toString().contains(code));
        check("the right PIN is accepted", Pin.check(p, "4821", false, 0) == null);
        check("the recovery code works however it is typed", Pin.check(p, code.toLowerCase().replace("-", " "), true, 0) == null);
        check("the PIN is not a recovery code", Pin.check(p, "4821", true, 0) != null);
        Pin.check(p, "4821", false, 0);
        for (int i = 0; i < 4; i++) Pin.check(p, "0000", false, 1000);
        check("the last try says so", Pin.check(p, "0000", false, 1000).startsWith("Too many"));
        check("then even the right one waits", Pin.check(p, "4821", false, 30000) != null && Pin.check(p, code, true, 30000) != null);
        check("until the minute is over", Pin.check(p, "4821", false, 61001) == null);
        for (int i = 0; i < 5; i++) Pin.check(p, "0000", false, 90000000);
        check("restarting the phone does not lock the owner out for good", Pin.check(p, "4821", false, 5000).contains("61 seconds") && Pin.check(p, "4821", false, 65001) == null);
        check("PIN rules", Pin.wrong("123", "123") != null && Pin.wrong("1234", "1235") != null && Pin.wrong("1234", "1234") == null);
        check("an empty PIN is not a try", Pin.check(p, "", false, 65002) != null && p.getInt("fails") == 0);
    }

    static int alerts(Senses s, double[] v, long from, long to, double wobble) {
        int n = 0;
        java.util.Random r = new java.util.Random(4);
        for (long t = from; t < to; t += 60) if (s.moved(v[0] + (r.nextDouble() - 0.5) * wobble, v[1] + (r.nextDouble() - 0.5) * wobble, v[2] + (r.nextDouble() - 0.5) * wobble, t)) n++;
        return n;
    }

    static void senses() {
        double[] flat = {0.1, 0.2, 9.8}, tilted = {0.1, 5.0, 8.4}, slight = {0.1, 0.9, 9.76};
        for (String level : new String[] {"low", "medium", "high"}) {
            Senses s = new Senses(level, 0);
            check(level + ": put down at the start is no alert", alerts(s, tilted, 0, 600, 0.1) == 0 && alerts(s, flat, 600, 1500, 0.1) == 0);
            check(level + ": an hour on a table is no alert", alerts(s, flat, 1500, 3600000, 0.15) == 0);
            check(level + ": picked up is an alert", alerts(s, tilted, 3600000, 3601500, 0.3) >= 1);
        }
        check("a buzzing phone on a table is no alert", alerts(settled("medium"), flat, 3000, 63000, 2.0) == 0);
        check("a slight tilt counts only with more sensitivity", alerts(settled("medium"), slight, 3000, 6000, 0.05) == 0 && alerts(settled("high"), slight, 3000, 6000, 0.05) == 1);
        Senses s = new Senses("medium", 0);
        s.uncovered(true, 100);
        s.uncovered(true, 1600);
        check("a finger's width of light is not enough", !s.uncovered(false, 2000) && !s.uncovered(true, 2200));
        s.uncovered(false, 3000);
        check("taken out of a pocket", s.uncovered(false, 3500) && !s.uncovered(false, 4000));
        Senses open = new Senses("medium", 0);
        open.uncovered(false, 100);
        open.uncovered(false, 1600);
        check("a phone in the open was in no pocket", !open.uncovered(false, 5000));
        check("calls and our own notices do not count as the power button", !Senses.screenCounts(true, 0, 9000) && !Senses.screenCounts(false, 5000, 9000)
                && Senses.screenCounts(false, 5000, 10001) && Senses.screenCounts(false, 0, 100));
        check("our own alarm volume and unplugging do not count as the volume button", !Senses.volumeCounts(true, true, 0, 9000) && !Senses.volumeCounts(false, false, 8000, 9000)
                && Senses.volumeCounts(true, false, 0, 9000) && Senses.volumeCounts(false, true, 0, 9000) && Senses.volumeCounts(false, false, 1000, 9000));
        check("SIM removal needs one to have been there, outside flight mode", Senses.simRemoved(true, true, false) && !Senses.simRemoved(false, true, false)
                && !Senses.simRemoved(true, false, false) && !Senses.simRemoved(true, true, true));
        Senses up = new Senses("medium", 0);
        for (int i = 0; i < 60; i++) up.moved(0, 9.8, 0, i);
        check("upright pictures", up.turned() == 0);
        for (int i = 0; i < 60; i++) up.moved(9.8, 0, 0, i);
        int left = up.turned();
        for (int i = 0; i < 60; i++) up.moved(-9.8, 0, 0, i);
        int right = up.turned();
        for (int i = 0; i < 60; i++) up.moved(0, -9.8, 0, i);
        check("and on each side", left == 270 && right == 90 && up.turned() == 180);
    }

    static Senses settled(String level) {
        Senses s = new Senses(level, 0);
        alerts(s, new double[] {0.1, 0.2, 9.8}, 0, 3000, 0.1);
        return s;
    }

    static void stored(File dir) throws Exception {
        Records rec = records(dir);
        String id = rec.add(Records.fresh("interaction", 1000, "Phone", "volume_button", "Volume button pressed", "pending"));
        File one = rec.next(id, "jpg");
        Files.write(one.toPath(), new byte[] {1, 2, 3});
        rec.saved(id, one, "photo", 4000);
        check("files are numbered in order", one.getName().equals("00001.jpg") && rec.next(id, "jpg").getName().equals("00002.jpg"));
        Records back = new Records(dir);
        check("incidents survive a restart", back.get(id).getJSONArray("files").length() == 1 && back.get(id).getInt("secs") == 4 && back.size() == 3);
        back.problem(id, "Another app took it");
        back.problem(id, "Another app took it");
        check("a problem is said once, and does not undo pictures", back.get(id).getJSONArray("problems").length() == 1 && back.get(id).getJSONObject("capture").getString("status").equals("captured"));
        String empty = back.add(Records.fresh("interaction", 2000, "Phone", "volume_button", "x", "pending"));
        back.problem(empty, "No camera");
        back.finished(empty);
        check("no picture says why", back.get(empty).getJSONObject("capture").getString("reason").equals("No camera"));
        String early = back.add(Records.fresh("interaction", 3000, "Phone", "volume_button", "x", "pending"));
        back.finished(early);
        check("turned off before the first picture", back.get(early).getJSONObject("capture").getString("status").equals("failed"));
        back.delete(new JSONArray().put(id));
        File late = back.next(id, "jpg");
        Files.write(late.toPath(), new byte[] {1});
        back.saved(id, late, "photo", 1);
        check("a deleted incident and its files stay deleted", back.get(id) == null && !one.exists() && !late.exists() && back.all().length() == 2);
        for (int i = 0; i < 120; i++) back.add(Records.fresh("interaction", 5000 + i, "Phone", "volume_button", "x", "disabled"));
        check("the newest 100 are kept", back.all().length() == 100 && back.all().getJSONObject(0).getLong("at_ms") == 5119);
        Files.write(new File(dir, "records.json").toPath(), "{damaged".getBytes());
        check("a damaged list does not stop the app", new Records(dir).all().length() == 0);
    }

    // ---- against the real service ----

    static final class Lan implements Uploader.Link {
        final int port;
        final String fp, token;
        boolean files = true, cut;
        int pieces;
        Runnable late;
        final List<String> order = new ArrayList<String>();

        Lan(int port, String fp, String token) {
            this.port = port;
            this.fp = fp;
            this.token = token;
        }

        JSONObject post(String path, byte[] body) throws Exception {
            return new JSONObject(new String(Protocol.lanBytes("127.0.0.1", port, fp, token, "POST", path, body, 10000), "UTF-8"));
        }

        public JSONObject report(JSONObject b) throws Exception {
            if (b.has("incident")) order.add(b.getJSONObject("incident").getString("trigger"));
            return post("/v1/phone", b.toString().getBytes("UTF-8"));
        }

        public void between() throws Exception {
            if (late != null) {
                late.run();
                late = null;
            }
        }

        public boolean carriesFiles() {
            return files;
        }

        public JSONObject file(String q, byte[] piece) throws Exception {
            if (cut && ++pieces == 2) throw new java.io.IOException("cut off");
            order.add("piece");
            return post("/v1/phone/file?" + q, piece);
        }

        public boolean wanted() {
            return true;
        }
    }

    static final Uploader.Encoder BASE64 = new Uploader.Encoder() {
        public String encode(byte[] d) {
            return java.util.Base64.getEncoder().encodeToString(d);
        }
    };

    static byte[] noise(int n, int seed) {
        byte[] b = new byte[n];
        new java.util.Random(seed).nextBytes(b);
        return b;
    }

    public static void main(String[] args) throws Exception {
        File dir = new File(args[0], "records");
        rulesTest();
        everyTrigger(dir);
        matrix(dir);
        session(dir);
        pins();
        senses();
        stored(dir);

        BufferedReader in = new BufferedReader(new InputStreamReader(System.in));
        Lan lan = new Lan(Integer.parseInt(args[1]), args[2], args[3]);
        Fake h = new Fake();
        h.wall = System.currentTimeMillis();
        Records rec = records(dir);
        Guard g = new Guard(h, rec, rules("{\"grace\":0}"), "Pixel");
        lan.report(new JSONObject().put("status", g.status(80, true)));
        System.out.println("OFF");
        in.readLine();
        g.arm();
        lan.report(new JSONObject().put("status", g.status(80, true)));
        System.out.println("ON");
        in.readLine();
        g.signal(Rules.Trigger.VOLUME, null);
        String id = g.incident();
        lan.report(new JSONObject().put("status", g.status(80, true)));
        Uploader.push(rec, lan, BASE64);
        System.out.println("ALERT " + id);
        in.readLine();
        File a = rec.next(id, "jpg");
        Files.write(a.toPath(), noise(5000, 1));
        rec.saved(id, a, "photo", 0);
        byte[] thumb = noise(300, 9);
        thumb[0] = (byte) 0xff;
        thumb[1] = (byte) 0xd8;
        Files.write(rec.thumb(id).toPath(), thumb);
        File b = rec.next(id, "jpg");
        Files.write(b.toPath(), noise(Uploader.PIECE * 2 + 77, 2));
        rec.saved(id, b, "photo", 5000);
        lan.cut = true;
        try {
            Uploader.push(rec, lan, BASE64);
            check("a cut connection is noticed", false);
        } catch (java.io.IOException e) {
            check("a cut connection is noticed", rec.get(id).getInt("sent") == 1);
        }
        lan.cut = false;
        check("and the file goes on from there", Uploader.push(rec, lan, BASE64) == 1 && rec.get(id).getInt("sent") == 2);
        check("nothing is sent twice", Uploader.push(rec, lan, BASE64) == 0);
        System.out.println("FILES " + a.getPath() + "|" + b.getPath());
        in.readLine();
        h.pass(3000);
        g.signal(Rules.Trigger.CHARGER, null);
        g.disarm();
        rec.finished(id);
        lan.report(new JSONObject().put("status", g.status(80, false)));
        Uploader.push(rec, lan, BASE64);
        System.out.println("DISARMED");
        in.readLine();
        // Deleted on the computer: not offered again, whatever changes here.
        rec.problem(id, "late change");
        Uploader.push(rec, lan, BASE64);
        check("what the computer deleted is not offered again", rec.get(id).getInt("told") == -1);
        // Told over the relay only, and lost there.
        String lost = rec.add(Records.fresh("interaction", System.currentTimeMillis(), "Pixel", "sim_removed", "SIM card removed", "pending"));
        rec.told(lost, rec.get(lost).getInt("edits"), 0);
        File c = rec.next(lost, "mp4");
        Files.write(c.toPath(), noise(900, 3));
        rec.saved(lost, c, "video", 30000);
        rec.told(lost, rec.get(lost).getInt("edits"), 0);
        Uploader.push(rec, lan, BASE64);
        check("a message lost on the way is sent again, then its files", rec.get(lost).getInt("sent") == 0 && Uploader.push(rec, lan, BASE64) == 1);
        // A new alert while a long video is on its way.
        final Records r2 = rec;
        String big = rec.add(Records.fresh("interaction", System.currentTimeMillis(), "Pixel", "phone_moved", "Phone moved", "pending"));
        File d = rec.next(big, "mp4");
        Files.write(d.toPath(), noise(Uploader.PIECE * 3, 5));
        rec.saved(big, d, "video", 30000);
        lan.order.clear();
        lan.late = new Runnable() {
            public void run() {
                r2.add(Records.fresh("interaction", System.currentTimeMillis(), "Pixel", "flight_mode", "Flight mode turned on", "disabled"));
            }
        };
        Uploader.push(rec, lan, BASE64);
        check("a new alert goes ahead of a long video", lan.order.toString().equals("[phone_moved, flight_mode, piece, piece, piece]"));
        rec.delete(new JSONArray().put(big));
        System.out.println("DONE " + lost);
        if (failed > 0) System.exit(1);
    }
}
