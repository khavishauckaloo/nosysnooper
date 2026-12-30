package io.github.khavishauckaloo.nosysnooper;

import android.app.Notification;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.media.AudioManager;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.media.AudioAttributes;
import android.media.MediaPlayer;
import android.media.RingtoneManager;
import android.net.wifi.WifiManager;
import android.os.Build;
import android.os.Handler;
import android.os.IBinder;
import android.os.Looper;
import android.os.PowerManager;
import android.os.Vibrator;
import android.util.Base64;
import java.io.File;
import org.json.JSONArray;
import org.json.JSONObject;

/**
 * Keeps in touch with the computer: long polls it on the local network, and
 * falls back to the relay. Runs as a foreground service with a visible notice.
 */
public class NosySnooperService extends Service {
    static final String STOP_ALARM = "stop_alarm", TEST_ALARM = "test_alarm";
    private static final String QUIET = "status", ALERTS = "incidents";

    static volatile String connection = "Connecting…";
    /** Where the computer was reached, to show the owner. */
    static volatile String address = "";
    static volatile String computerState = "";
    static volatile long heardAt;
    /** When the computer's grace period ends, by this phone's clock. */
    static volatile long startsAt;
    /** Chosen on the computer: a short alarm when protection becomes active. */
    private static final Object POKE = new Object();
    static volatile boolean computerAlarm, ringing;
    /** The alarm is one the owner is trying out on this phone. */
    static volatile boolean testing;
    /** The computer's test this phone is ringing for, if any. */
    private static volatile String remoteTest;
    /** Tests the computer says are over. */
    private final java.util.Set<String> testsOver = java.util.Collections.synchronizedSet(new java.util.HashSet<String>());
    /** Things that happened in the background, for the open app to say. */
    static final java.util.concurrent.ConcurrentLinkedQueue<String> news = new java.util.concurrent.ConcurrentLinkedQueue<>();
    /** Changes whenever something the screen shows has changed. */
    static volatile int changes;
    private static volatile String rev = "";
    private final java.util.concurrent.ExecutorService copier = java.util.concurrent.Executors.newSingleThreadExecutor();
    private volatile boolean copying;
    /** Where the computer last answered on the local network, or null. */
    private volatile String lastHost;

    private volatile boolean running;
    private Thread worker, reporter;
    private MediaPlayer player;
    /** The short "protection is active" alarm, and the arming it is waiting for. */
    private MediaPlayer cue;
    private long pendingArm;
    private volatile boolean fetchingSound;
    private boolean copyFailed;
    /** While ringing, puts the alarm volume back to full if anyone lowers it. */
    private final Runnable loud = new Runnable() {
        public void run() {
            if (player == null && cue == null) return;
            Loudness.hold(NosySnooperService.this, "computer");
            main.postDelayed(this, cue != null ? 150 : 500);
        }
    };

    private final Runnable sayActive = new Runnable() {
        public void run() {
            // Disarmed during the countdown: stay quiet.
            if (pendingArm == 0 || !on(computerState)) return;
            Store.own(NosySnooperService.this).edit().putLong("sounded", pendingArm).apply();
            pendingArm = 0;
            playCue();
        }
    };

    private static boolean on(String state) {
        return "armed".equals(state) || "degraded".equals(state);
    }

    /**
     * Sounds once for each time the computer is armed, when its grace period ends.
     * activeFor is how long it has been active, or -1 during the grace period.
     */
    private void follow(final long arming, final long startsIn, final long activeFor) {
        main.post(new Runnable() {
            public void run() {
                main.removeCallbacks(sayActive);
                pendingArm = 0;
                if (!running || !Store.own(NosySnooperService.this).getBoolean("active_sound", true) || arming == 0 || !on(computerState)) return;
                if (arming == Store.own(NosySnooperService.this).getLong("sounded", 0)) return;
                // Old news is not announced: only a countdown, or a start moments ago.
                if (startsIn <= 0 && (activeFor < 0 || activeFor > 30000)) return;
                pendingArm = arming;
                if (startsIn > 0) main.postDelayed(sayActive, startsIn);
                else sayActive.run();
            }
        });
    }

    private void playCue() {
        // A real alarm is louder and says more.
        if (player != null || cue != null) return;
        final MediaPlayer m = new MediaPlayer();
        try {
            File file = new File(getCacheDir(), "active.wav");
            java.io.FileOutputStream out = new java.io.FileOutputStream(file);
            try {
                out.write(Protocol.readyWav());
            } finally {
                out.close();
            }
            m.setAudioAttributes(new AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_ALARM).build());
            java.io.FileInputStream in = new java.io.FileInputStream(file);
            try {
                m.setDataSource(in.getFD());
            } finally {
                in.close();
            }
            m.setWakeMode(this, PowerManager.PARTIAL_WAKE_LOCK);
            m.setOnCompletionListener(new MediaPlayer.OnCompletionListener() {
                public void onCompletion(MediaPlayer done) {
                    stopCue();
                }
            });
            m.prepare();
            cue = m;
            loud.run();
            m.start();
        } catch (Exception e) {
            m.release();
            cue = null;
            news.add("The sound for active protection could not play.");
        }
    }

    private void stopCue() {
        if (cue == null) return;
        cue.release();
        cue = null;
        // The full alarm, if it is ringing, keeps the volume up.
        if (player == null) Loudness.release(this, "computer");
    }
    private PowerManager.WakeLock wake;
    private WifiManager.WifiLock wifi;
    private final Handler main = new Handler(Looper.getMainLooper());
    private long lastContact;
    private boolean lostReported;

    private final Runnable endTest = new Runnable() {
        public void run() {
            if (testing) {
                stopAlarm();
                news.add("The test alarm stopped.");
            }
        }
    };

    /** Brings the notice up to date when the countdown ends. */
    private final Runnable countedDown = new Runnable() {
        public void run() {
            if (running) notifications(1, status());
        }
    };

    private void grace(long end) {
        startsAt = end;
        main.removeCallbacks(countedDown);
        long wait = end - System.currentTimeMillis();
        if (wait > 0) main.postDelayed(countedDown, wait + 50);
    }

    static void start(Context c, String action) {
        NotificationChannels.startForegroundService(c, new Intent(c, NosySnooperService.class).setAction(action));
    }

    @Override
    public IBinder onBind(Intent i) {
        return null;
    }

    @Override
    public void onCreate() {
        // Left turned up if Android ended the app while it was ringing.
        Loudness.restoreIfIdle(this);
        NotificationChannels.create(this, QUIET, "Connection status", 2);
        NotificationChannels.create(this, ALERTS, "Security incidents", 4);
        PowerManager pm = (PowerManager) getSystemService(POWER_SERVICE);
        wake = pm.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "nosysnooper:poll");
        wake.setReferenceCounted(false);
        WifiManager wm = (WifiManager) getApplicationContext().getSystemService(WIFI_SERVICE);
        wifi = wm.createWifiLock(WifiManager.WIFI_MODE_FULL, "nosysnooper:poll");
        wifi.setReferenceCounted(false);
    }

    @Override
    public int onStartCommand(Intent intent, int flags, int startId) {
        startForeground(1, status());
        // Opening the app checks again now instead of at the next turn.
        synchronized (POKE) {
            POKE.notifyAll();
        }
        String action = intent == null ? null : intent.getAction();
        if (STOP_ALARM.equals(action)) {
            // Stopping the computer's test here ends it everywhere.
            String test = remoteTest;
            stopAlarm();
            if (test != null) tellTestStopped(test);
        }
        if (TEST_ALARM.equals(action) && !ringing) {
            testing = true;
            startAlarm();
        }
        if (Store.pairing(this) == null) {
            stopSelf();
            return START_NOT_STICKY;
        }
        if (worker == null) {
            running = true;
            lastContact = System.currentTimeMillis();
            worker = new Thread(new Runnable() {
                public void run() {
                    loop();
                }
            });
            worker.start();
            reporter = new Thread(new Runnable() {
                public void run() {
                    reports();
                }
            });
            reporter.start();
        }
        return START_STICKY;
    }

    @Override
    public void onDestroy() {
        running = false;
        rev = "";
        copier.shutdownNow();
        if (worker != null) worker.interrupt();
        if (reporter != null) reporter.interrupt();
        stopAlarm();
        stopCue();
        main.removeCallbacks(sayActive);
        release();
    }

    private void release() {
        if (wake.isHeld()) wake.release();
        if (wifi.isHeld()) wifi.release();
    }

    private PendingIntent open() {
        return PendingIntent.getActivity(this, 0, new Intent(this, MainActivity.class), PendingIntent.FLAG_IMMUTABLE);
    }

    private Notification status() {
        return NotificationChannels.builder(this, QUIET)
                .setSmallIcon(R.drawable.status)
                .setContentTitle("NosySnooper")
                .setContentText(connection + (computerState.isEmpty() ? "" : " · " + Protocol.describe(computerState, startsAt, heardAt, System.currentTimeMillis())))
                .setContentIntent(open())
                .setOngoing(true)
                .build();
    }

    private void notifications(int id, Notification n) {
        if (id != 1) GuardService.ownNotice();
        ((NotificationManager) getSystemService(NOTIFICATION_SERVICE)).notify(id, n);
    }

    private void loop() {
        boolean wasQuiet = false;
        while (running) {
            JSONObject p = Store.pairing(this);
            if (p == null) break;
            boolean armed = !computerState.isEmpty() && !"disarmed".equals(computerState) && !"off".equals(computerState);
            // Stay awake while the computer is armed. With the sound for active
            // protection on, also while the computer is in touch, so that arming
            // is heard with the screen off.
            if (armed || !GuardService.guard(this).isOff() || Store.own(this).getBoolean("active_sound", true) && System.currentTimeMillis() - heardAt < Protocol.FRESH_MS) {
                wake.acquire(120000);
                wifi.acquire();
            } else {
                release();
            }
            boolean direct = false, removed = false;
            try {
                // Held open by the computer until something changes.
                direct = pollLan(p, 25);
            } catch (Protocol.HttpError e) {
                removed = e.status == 401;
            } catch (Exception e) {
                // Away from home, or the computer is off. The relay is next.
            }
            boolean relayed = false;
            if (removed) {
                connection = "Removed on the computer. Pair again.";
                computerState = "";
                computerAlarm = false;
            } else if (!direct) {
                relayed = pollRelay(p);
                connection = relayed ? "Via relay" : "Computer not reachable";
                if (relayed) address = "";
            }
            long now = System.currentTimeMillis();
            // Through the relay, only a current status proves the computer is there.
            if (direct || relayed && now - heardAt < Protocol.FRESH_MS) {
                lastContact = now;
                lostReported = false;
            } else if (armed && !lostReported && now - lastContact > 120000) {
                lostReported = true;
                alert(2, "Lost contact with your computer",
                        "It was armed. It may have left the network, slept or been turned off.", null);
            }
            // Disarming on the computer ends the phone's alarm too.
            boolean quiet = "disarmed".equals(computerState);
            if (quiet && !wasQuiet) {
                main.post(new Runnable() {
                    public void run() {
                        stopAlarm();
                        stopCue();
                    }
                });
            }
            wasQuiet = quiet;
            notifications(1, status());
            try {
                long pause = direct ? 300 : remoteTest != null ? 3000 : relayed || !armed ? 15000 : 20000;
                if (direct) {
                    Thread.sleep(pause);
                } else {
                    synchronized (POKE) {
                        POKE.wait(pause);
                    }
                }
            } catch (InterruptedException e) {
                return;
            }
        }
    }

    private boolean pollLan(JSONObject p, int wait) throws Exception {
        Exception last = null;
        for (String host : p.getString("hosts").split(",")) {
            try {
                long seq = Store.prefs(this).getLong("seq", 0);
                JSONObject r = new JSONObject(new String(lan(p, host, "GET", "/v1/events?after=" + seq + "&wait=" + wait
                        + "&app=" + Store.appId(this) + "&state=" + computerState + "&alarm=" + computerAlarm + "&rev=" + rev, null), "UTF-8"));
                connection = "Connected";
                lastHost = host;
                address = "IP address " + host + "\nPort " + p.getInt("port");
                computerState = r.getJSONObject("state").getString("name");
                computerAlarm = r.getBoolean("alarm_active");
                heardAt = System.currentTimeMillis();
                phoneAlarm(r.optBoolean("phone_alarm", true));
                // Before the events, so that a test already over stays quiet.
                testsEnded(r.optJSONArray("tests_over"));
                grace(r.optLong("starts_in_ms") > 0 ? heardAt + r.optLong("starts_in_ms") : 0);
                follow(r.optLong("armed_id"), r.optLong("starts_in_ms"), r.isNull("active_for_ms") ? -1 : r.optLong("active_for_ms"));
                JSONArray events = r.getJSONArray("events");
                for (int i = 0; i < events.length(); i++) {
                    JSONObject e = events.getJSONObject(i);
                    JSONObject incident = e.getJSONObject("incident");
                    String id = incident.getString("id");
                    if (!Store.has(this, id)) {
                        byte[] photo = null;
                        String capture = incident.getJSONObject("capture").getString("status");
                        if ("captured".equals(capture) || "recording".equals(capture)) {
                            photo = lan(p, host, "GET", "/v1/photo?id=" + id, null);
                        }
                        received(incident, photo);
                    }
                    lan(p, host, "POST", "/v1/ack", new JSONObject().put("incident_id", id));
                    Store.prefs(this).edit().putLong("seq", e.getLong("seq")).apply();
                }
                showResponse(r.optJSONArray("response"));
                forget(r.optJSONArray("removed"));
                fetchSound(p, host, r.optString("sound"));
                Store.saveMedia(this, r.getJSONArray("media"));
                rev = r.getString("rev");
                copyMissing(p, host);
                return true;
            } catch (Protocol.HttpError e) {
                throw e;
            } catch (Exception e) {
                last = e;
            }
        }
        lastHost = null;
        if (last != null) throw last;
        return false;
    }

    private void forget(JSONArray ids) {
        int own = GuardService.records(this).delete(ids);
        if (own > 0) {
            changes++;
            news.add(own == 1 ? "A phone incident deleted on the computer was removed from this phone."
                    : own + " phone incidents deleted on the computer were removed from this phone.");
        }
        int count = Store.forget(this, ids);
        if (count == 0) return;
        changes++;
        for (int i = 0; i < ids.length(); i++) {
            ((NotificationManager) getSystemService(NOTIFICATION_SERVICE)).cancel(ids.optString(i).hashCode());
        }
        news.add(count == 1 ? "An incident deleted on the computer was removed from this phone."
                : count + " incidents deleted on the computer were removed from this phone.");
    }

    /** Copies the computer's chosen alarm sound, so this phone rings with it, offline too. */
    private void fetchSound(final JSONObject p, final String host, final String id) {
        if (id.isEmpty() || fetchingSound || id.equals(Store.prefs(this).getString("sound_id", "")) && Store.sound(this).exists()) return;
        fetchingSound = true;
        new Thread(new Runnable() {
            public void run() {
                try {
                    Protocol.downloadSound(host, p.getInt("port"), p.getString("fingerprint"), p.getString("token"), id,
                            Store.sound(NosySnooperService.this));
                    if (running) {
                        Store.prefs(NosySnooperService.this).edit().putString("sound_id", id).apply();
                        news.add("This phone now uses the same alarm sound as your computer.");
                    }
                } catch (Exception e) {
                    // The next contact tries again.
                } finally {
                    fetchingSound = false;
                }
            }
        }).start();
    }

    private void showResponse(JSONArray rows) {
        if (rows != null) Store.prefs(this).edit().putString("response", rows.toString()).apply();
    }

    /** Fetches, one at a time and in order, any picture or video not yet on this phone. */
    private void copyMissing(final JSONObject p, final String host) {
        if (copying || copier.isShutdown()) return;
        copying = true;
        copier.execute(new Runnable() {
            public void run() {
                try {
                    JSONObject all = Store.media(NosySnooperService.this);
                    java.util.Iterator<String> ids = all.keys();
                    while (ids.hasNext() && running) {
                        String id = ids.next();
                        JSONObject m = all.getJSONObject(id);
                        int copied = 0;
                        for (int n = 0; n < m.getJSONArray("files").length() && running && !Store.isRemoved(NosySnooperService.this, id); n++) {
                            File to = Store.mediaFile(NosySnooperService.this, m, n);
                            if (to.exists()) continue;
                            to.getParentFile().mkdirs();
                            try {
                                Protocol.download(host, p.getInt("port"), p.getString("fingerprint"), p.getString("token"), id, n, to);
                                changes++;
                                copied++;
                                copyFailed = false;
                            } catch (Protocol.HttpError gone) {
                                // Deleted on the computer, or sending was turned off.
                            }
                        }
                        // Deleted while it was being copied.
                        if (Store.isRemoved(NosySnooperService.this, id)) Store.removeMedia(NosySnooperService.this, id);
                        else if (copied > 0) news.add(copied == 1 ? "1 file from an incident was saved on this phone."
                                : copied + " files from an incident were saved on this phone.");
                    }
                } catch (Exception e) {
                    // The connection dropped. The next contact carries on.
                    if (!copyFailed) news.add("A picture or video could not be copied yet. It will try again.");
                    copyFailed = true;
                } finally {
                    copying = false;
                }
            }
        });
    }

    private byte[] lan(JSONObject p, String host, String method, String path, JSONObject body) throws Exception {
        return Protocol.lan(host, p.getInt("port"), p.getString("fingerprint"), p.getString("token"), method, path, body, 35000);
    }

    private boolean pollRelay(JSONObject p) {
        JSONObject relay = p.optJSONObject("relay");
        if (relay == null) return false;
        try {
            String channel = relay.getString("channel"), read = relay.getString("read");
            String url = relay.getString("url"), secret = relay.isNull("secret") ? null : relay.getString("secret");
            byte[] key = Base64.decode(relay.getString("key"), Base64.DEFAULT);
            pollState(url, secret, read, channel, key);
            // The relay hands over one incident at a time, so ask until none are left.
            for (int turn = 0; turn < 20 && running; turn++) {
                long after = Store.prefs(this).getLong("relay_n", 0);
                JSONArray messages = new JSONObject(new String(
                        Protocol.relay(url, secret, read, "GET", "/c/" + channel + "/down?after=" + after, null), "UTF-8"))
                        .getJSONArray("messages");
                if (messages.length() == 0) break;
                JSONObject m = messages.getJSONObject(0);
                try {
                    JSONObject body = new JSONObject(new String(
                            Protocol.open(key, channel + ":down", Base64.decode(m.getString("data"), Base64.DEFAULT)), "UTF-8"));
                    JSONObject incident = body.getJSONObject("incident");
                    received(incident, body.isNull("photo") ? null : Base64.decode(body.getString("photo"), Base64.DEFAULT));
                    upstream(p, new JSONObject().put("cmd", "ack").put("incident_id", incident.getString("id")));
                } catch (javax.crypto.AEADBadTagException forged) {
                    // Not from the paired computer. Skip it.
                }
                Store.prefs(this).edit().putLong("relay_n", m.getLong("n")).apply();
            }
            return true;
        } catch (Protocol.HttpError e) {
            // 403 means nothing has ever been published on this channel.
            return e.status == 403;
        } catch (Exception e) {
            return false;
        }
    }

    private void pollState(String url, String secret, String read, String channel, byte[] key) throws Exception {
        try {
            JSONObject reply = new JSONObject(new String(
                    Protocol.relay(url, secret, read, "GET", "/c/" + channel + "/state", null), "UTF-8"));
            if (reply.isNull("data")) return;
            JSONObject state = Protocol.relayState(Base64.decode(reply.getString("data"), Base64.DEFAULT), key, channel, heardAt);
            if (state == null) return;
            computerState = state.getString("state");
            computerAlarm = state.getBoolean("alarm_active") && System.currentTimeMillis() - state.getLong("at_ms") < Protocol.FRESH_MS;
            heardAt = state.getLong("at_ms");
            phoneAlarm(state.optBoolean("phone_alarm", true));
            testsEnded(state.optJSONArray("tests_over"));
            grace(state.optLong("starts_in_ms") > 0 ? heardAt + state.optLong("starts_in_ms") : 0);
            // A relayed status may be a little old.
            long age = Math.max(0, System.currentTimeMillis() - heardAt), startsIn = state.optLong("starts_in_ms");
            long activeFor = !state.isNull("active_for_ms") ? state.optLong("active_for_ms") + age
                    : startsIn > 0 && age >= startsIn ? age - startsIn : -1;
            follow(state.optLong("armed_id"), Math.max(0, startsIn - age), activeFor);
            showResponse(state.optJSONArray("response"));
            forget(state.optJSONArray("removed"));
        } catch (Protocol.HttpError olderRelay) {
            // 403: nothing published yet. 404: the relay has no status support.
            if (olderRelay.status != 403 && olderRelay.status != 404) throw olderRelay;
        } catch (javax.crypto.AEADBadTagException forged) {
            // Not from the paired computer.
        }
    }

    /** What the computer last answered about this phone's own incidents, for the screen. */
    static volatile String shared = "";

    /** Keeps the computer up to date about this phone: at once when something changes, and every minute while protected. */
    private void reports() {
        while (running) {
            final Guard guard = GuardService.guard(this);
            try {
                GuardService.awaitChange(guard.isOff() ? 20000 : 5000);
                JSONObject p = Store.pairing(this);
                if (p == null || !running) return;
                Link link = new Link(p);
                link.between();
                if (guard.rules().share) {
                    int files = Uploader.push(GuardService.records(this), link, new Uploader.Encoder() {
                        public String encode(byte[] data) {
                            return Base64.encodeToString(data, Base64.NO_WRAP);
                        }
                    });
                    if (files > 0 && guard.isOff()) news.add(files == 1 ? "1 phone file was copied to your computer." : files + " phone files were copied to your computer.");
                }
                shared = "";
            } catch (InterruptedException stopping) {
                return;
            } catch (Protocol.HttpError e) {
                shared = e.status == 507 ? "Your computer has no room for more pictures and video."
                        : e.status == 404 ? "Update NosySnooper on your computer to see this phone there." : "";
                pause(5000);
            } catch (Exception unreachable) {
                shared = "Waiting for your computer. Nothing is lost.";
                pause(5000);
            }
        }
    }

    /** The status last sent, so that the same one is not sent again. */
    private String sentStatus = "";
    private long sentAt;

    private static void pause(long ms) {
        try {
            Thread.sleep(ms);
        } catch (InterruptedException stopping) {
            Thread.currentThread().interrupt();
        }
    }

    /** The local network first, then the relay, which takes short messages only. */
    private final class Link implements Uploader.Link {
        private final JSONObject p;
        private String host;

        Link(JSONObject p) {
            this.p = p;
            host = lastHost;
        }

        private byte[] post(String path, byte[] body) throws Exception {
            Exception last = null;
            for (String h : (host != null ? host : p.getString("hosts")).split(",")) {
                try {
                    byte[] answer = Protocol.lanBytes(h, p.getInt("port"), p.getString("fingerprint"), p.getString("token"), "POST", path, body, 20000);
                    host = h;
                    return answer;
                } catch (Protocol.HttpError e) {
                    throw e;
                } catch (java.io.IOException tryNext) {
                    last = tryNext;
                }
            }
            host = null;
            throw last == null ? new java.io.IOException("No address") : last;
        }

        public JSONObject report(JSONObject body) throws Exception {
            try {
                return new JSONObject(new String(post("/v1/phone", body.toString().getBytes("UTF-8")), "UTF-8"));
            } catch (Protocol.HttpError e) {
                throw e;
            } catch (java.io.IOException away) {
                if (p.isNull("relay") || !p.has("relay")) throw away;
                upstream(p, body.put("cmd", "phone").put("sent_ms", System.currentTimeMillis()));
                return null;
            }
        }

        public void between() throws Exception {
            JSONObject status = GuardService.status(NosySnooperService.this);
            // A countdown is sent once; the computer counts by itself.
            String key = p.getString("fingerprint") + new JSONObject(status.toString()).put("at_ms", 0).put("starts_in_ms", 0);
            long now = android.os.SystemClock.elapsedRealtime();
            if (key.equals(sentStatus) && (GuardService.guard(NosySnooperService.this).isOff() || now - sentAt < 60000)) return;
            report(new JSONObject().put("status", status));
            sentStatus = key;
            sentAt = now;
        }

        public boolean carriesFiles() {
            return host != null;
        }

        public JSONObject file(String query, byte[] piece) throws Exception {
            return new JSONObject(new String(post("/v1/phone/file?" + query, piece), "UTF-8"));
        }

        public boolean wanted() {
            return running && GuardService.guard(NosySnooperService.this).rules().share;
        }
    }

    private static void upstream(JSONObject p, JSONObject command) throws Exception {
        JSONObject relay = p.getJSONObject("relay");
        String channel = relay.getString("channel");
        byte[] key = Base64.decode(relay.getString("key"), Base64.DEFAULT);
        String sealed = Base64.encodeToString(Protocol.seal(key, channel + ":up", command.toString().getBytes("UTF-8")), Base64.NO_WRAP);
        Protocol.relay(relay.getString("url"), relay.isNull("secret") ? null : relay.getString("secret"),
                relay.getString("read"), "POST", "/c/" + channel + "/up", sealed);
    }

    private void testsEnded(JSONArray ids) {
        if (ids == null) return;
        for (int i = 0; i < ids.length(); i++) testsOver.add(ids.optString(i));
        main.post(new Runnable() {
            public void run() {
                if (remoteTest != null && testsOver.contains(remoteTest)) stopAlarm();
            }
        });
    }

    private void tellTestStopped(final String id) {
        final JSONObject p = Store.pairing(this);
        if (p == null) return;
        new Thread(new Runnable() {
            public void run() {
                try {
                    for (String host : p.getString("hosts").split(",")) {
                        try {
                            lan(p, host, "POST", "/v1/stop_test", new JSONObject().put("id", id));
                            return;
                        } catch (java.io.IOException tryNext) {
                            // Another address, or the relay.
                        }
                    }
                    if (p.has("relay")) upstream(p, new JSONObject().put("cmd", "stop_test").put("id", id));
                } catch (Exception unreachable) {
                    // The computer ends its test by itself after a short time.
                }
            }
        }).start();
    }

    /** The computer's Phone alarm setting. Switched off, a ringing alarm stops at once. */
    private void phoneAlarm(boolean on) {
        Store.own(this).edit().putBoolean("phone_alarm", on).apply();
        if (!on) {
            main.post(new Runnable() {
                public void run() {
                    // A test the owner started here is theirs to finish.
                    if (ringing && (!testing || remoteTest != null)) stopAlarm();
                }
            });
        }
    }

    private void received(JSONObject incident, byte[] photo) throws Exception {
        // The list of files can be long, and arrives separately.
        incident.remove("files");
        if (!Store.add(this, incident, photo)) return;
        news.add("New incident: " + Store.label(incident.getString("trigger")) + ".");
        String title = Store.label(incident.getString("trigger")) + " on " + incident.getString("device_name");
        boolean interaction = "interaction".equals(incident.getString("kind"));
        String time = java.text.DateFormat.getDateTimeInstance().format(new java.util.Date(incident.getLong("at_ms")));
        String text = interaction ? time : incident.getString("detail");
        // With the app locked, its pictures stay out of the notification too.
        Bitmap picture = photo == null || Store.own(this).getBoolean("app_lock", false) ? null : BitmapFactory.decodeByteArray(photo, 0, photo.length);
        alert(incident.getString("id").hashCode(), title, text, picture);
        boolean recent = System.currentTimeMillis() - incident.getLong("at_ms") < 600000;
        final boolean test = "test".equals(incident.getString("trigger"));
        final String testId = incident.getString("id");
        // Whether the phone rings is chosen on the computer.
        // Not for something the owner has already dealt with by disarming.
        boolean handled = "disarmed".equals(computerState) && !test;
        // Protection stopped on the computer while armed rings too.
        boolean stopped = "service stopped".equals(incident.getString("trigger").replace('_', ' '));
        // Only while the computer's setting, as last heard, still says to ring.
        if ((interaction && !handled || stopped) && recent && incident.getBoolean("phone_alarm") && Store.own(this).getBoolean("phone_alarm", true)) {
            main.post(new Runnable() {
                public void run() {
                    if (!test) {
                        // A real alarm takes over from a test, and needs the screen lock to silence.
                        testing = false;
                        remoteTest = null;
                        changes++;
                        startAlarm();
                    } else if (Protocol.testRings(testId, testsOver, ringing, testing)) {
                        testing = true;
                        remoteTest = testId;
                        changes++;
                        main.removeCallbacks(endTest);
                        if (ringing) main.postDelayed(endTest, 30000);
                        else startAlarm();
                    }
                }
            });
        }
    }

    private void alert(int id, String title, String text, Bitmap picture) {
        Notification.Builder b = NotificationChannels.builder(this, ALERTS)
                .setSmallIcon(R.drawable.status)
                .setContentTitle(title)
                .setContentText(text)
                .setContentIntent(open())
                .setAutoCancel(true)
                .setCategory(Notification.CATEGORY_ALARM)
                // Keep the photo off a locked screen.
                .setVisibility(Notification.VISIBILITY_PRIVATE);
        if (picture != null) b.setLargeIcon(picture).setStyle(new Notification.BigPictureStyle().bigPicture(picture));
        notifications(id, b.build());
    }

    private MediaPlayer play(boolean own) throws Exception {
        MediaPlayer m = new MediaPlayer();
        try {
            m.setAudioAttributes(new AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_ALARM).build());
            if (own) {
                java.io.FileInputStream in = new java.io.FileInputStream(Store.sound(this));
                try {
                    m.setDataSource(in.getFD());
                } finally {
                    in.close();
                }
            } else {
                m.setDataSource(this, RingtoneManager.getDefaultUri(RingtoneManager.TYPE_ALARM));
            }
            m.setLooping(true);
            m.prepare();
            m.start();
            return m;
        } catch (Exception e) {
            m.release();
            throw e;
        }
    }

    private void startAlarm() {
        if (player != null) return;
        stopCue();
        try {
            try {
                player = play(Store.sound(this).exists());
            } catch (Exception unplayable) {
                // Better the phone's own alarm tone than silence.
                player = play(false);
                news.add("The computer's alarm sound cannot play here, so this phone's alarm tone is used.");
            }
            ringing = true;
            changes++;
            // A test ends by itself, in case it is forgotten.
            if (testing) main.postDelayed(endTest, 30000);
            loud.run();
            ((Vibrator) getSystemService(VIBRATOR_SERVICE)).vibrate(new long[] {0, 600, 400}, 0);
        } catch (Exception e) {
            testing = false;
            news.add("The alarm could not play.");
            alert(3, "The alarm could not play", String.valueOf(e.getMessage()), null);
        }
    }

    private void stopAlarm() {
        ringing = false;
        testing = false;
        remoteTest = null;
        changes++;
        main.removeCallbacks(loud);
        main.removeCallbacks(endTest);
        ((Vibrator) getSystemService(VIBRATOR_SERVICE)).cancel();
        GuardService.vibrateAgain(this);
        if (player != null) {
            player.release();
            player = null;
            Loudness.release(this, "computer");
        }
    }

}
