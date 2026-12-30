package io.github.khavishauckaloo.nosysnooper;

import android.app.Notification;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.hardware.Sensor;
import android.hardware.SensorEvent;
import android.hardware.SensorEventListener;
import android.hardware.SensorManager;
import android.media.AudioAttributes;
import android.media.AudioManager;
import android.media.MediaPlayer;
import android.media.RingtoneManager;
import android.media.VolumeProvider;
import android.media.session.MediaSession;
import android.media.session.PlaybackState;
import android.net.ConnectivityManager;
import android.net.Network;
import android.net.NetworkCapabilities;
import android.net.NetworkRequest;
import android.os.BatteryManager;
import android.os.Build;
import android.os.Environment;
import android.os.Handler;
import android.os.IBinder;
import android.os.Looper;
import android.os.PowerManager;
import android.os.SystemClock;
import android.os.Vibrator;
import android.provider.Settings;
import android.telephony.TelephonyManager;
import java.io.File;
import org.json.JSONObject;

/**
 * Protects this phone: watches what the owner chose, sounds the alarm and runs
 * the front camera. {@link Guard} makes the decisions. Runs only while
 * protection is on, with a visible notice throughout.
 */
public class GuardService extends Service implements SensorEventListener {
    private static final String ARM = "arm", TEST = "test", QUIET = "guard", LOUD = "guard-alert";
    private static final int NOTICE = 10, ALERT = 11, WARNING = 12;
    private static final Object CHANGE = new Object();
    private static long count, awaited;

    private static Guard guard;
    private static Records records;
    private static volatile GuardService service;
    private static volatile long noticeAt;
    /** The owner is trying out the alarm. */
    static volatile boolean testing;

    private final Handler main = new Handler(Looper.getMainLooper());
    private PowerManager.WakeLock wake;
    private MediaSession keys;
    private MediaPlayer player;
    private FrontCamera camera;
    private Senses senses;
    private volatile boolean onWifi;
    private boolean watching, hadSim, batteryTold;
    private int cardsMounted, turns;
    private long rerouted;
    private int jack = -1;

    // ---- shared with the rest of the app ----

    static synchronized Records records(Context c) {
        if (records == null) records = new Records(c.getApplicationContext().getDir("guard", MODE_PRIVATE));
        return records;
    }

    /** The one guard of this phone. Not yet resumed: see {@link #resume}. */
    static synchronized Guard guard(Context c) {
        if (guard == null) {
            final Context app = c.getApplicationContext();
            guard = new Guard(new Phone(app), records(app), new Rules(saved(app, "guard_rules")), Build.MODEL);
        }
        return guard;
    }

    private static JSONObject saved(Context c, String key) {
        try {
            return new JSONObject(Store.own(c).getString(key, ""));
        } catch (org.json.JSONException none) {
            return null;
        }
    }

    static void save(Context c, String key, JSONObject o) {
        // Written before going on: this has to survive the phone being switched off.
        Store.own(c).edit().putString(key, o.toString()).commit();
    }

    /** Whether protection was on when the app last ran. */
    static boolean wasOn(Context c) {
        JSONObject s = saved(c, "guard_state");
        return s != null && !"OFF".equals(s.optString("state", "OFF"));
    }

    /**
     * After the app or the phone was restarted. Goes on with the same session,
     * or records that the phone was restarted.
     */
    static void resume(Context c) {
        if (service != null || !wasOn(c)) return;
        Guard g = guard(c);
        if (!g.isOff()) return;
        JSONObject s = saved(c, "guard_state");
        if (s.optLong("boot") != bootCount(c)) {
            g.resume(s);
            channels(c);
            notice(c, WARNING, NotificationChannels.builder(c, LOUD).setSmallIcon(R.drawable.status)
                    .setContentTitle("This phone was restarted while protected")
                    .setContentText("It is not protected until you turn protection on again.")
                    .setContentIntent(open(c)).setAutoCancel(true).build());
            return;
        }
        NotificationChannels.startForegroundService(c, new Intent(c, GuardService.class));
    }

    /** Turns protection on. Call with the app on screen, or Android keeps the camera from it. Returns why not, or null. */
    static String arm(Context c) {
        testing = false;
        String no = guard(c).arm();
        if (no == null) NotificationChannels.startForegroundService(c, new Intent(c, GuardService.class).setAction(ARM));
        return no;
    }

    static void test(Context c, boolean on) {
        testing = on;
        if (on) NotificationChannels.startForegroundService(c, new Intent(c, GuardService.class).setAction(TEST));
        else if (service != null) service.testOver();
        touch();
    }

    static boolean pinSet(Context c) {
        return Store.own(c).contains("guard_pin");
    }

    /** Checks the phone PIN, or the recovery code. Returns why it was refused, or null. */
    static synchronized String check(Context c, String entered, boolean recovery) {
        try {
            JSONObject pin = new JSONObject(Store.own(c).getString("guard_pin", ""));
            String no = Pin.check(pin, entered, recovery, SystemClock.elapsedRealtime());
            save(c, "guard_pin", pin);
            return no;
        } catch (Exception e) {
            return "The PIN could not be checked.";
        }
    }

    /** Stores a new PIN and returns its recovery code. */
    static String setPin(Context c, String pin) throws Exception {
        String code = Pin.recoveryCode();
        save(c, "guard_pin", Pin.create(pin, code));
        return code;
    }

    static JSONObject status(Context c) {
        Intent b = c.registerReceiver(null, new IntentFilter(Intent.ACTION_BATTERY_CHANGED));
        int level = b == null ? -1 : b.getIntExtra(BatteryManager.EXTRA_LEVEL, -1) * 100 / Math.max(1, b.getIntExtra(BatteryManager.EXTRA_SCALE, 100));
        return guard(c).status(level, b != null && b.getIntExtra(BatteryManager.EXTRA_PLUGGED, 0) != 0);
    }

    /** Something the computer or the screen should know about has changed. */
    static void touch() {
        synchronized (CHANGE) {
            count++;
            CHANGE.notifyAll();
        }
        NosySnooperService.changes++;
    }

    static void awaitChange(long ms) throws InterruptedException {
        synchronized (CHANGE) {
            if (count == awaited) CHANGE.wait(ms);
            awaited = count;
        }
    }

    static void ownNotice() {
        noticeAt = SystemClock.elapsedRealtime();
    }

    /** Stopping one alarm stops the phone's only vibrator. */
    static void vibrateAgain(Context c) {
        GuardService s = service;
        if (s != null && s.player != null) s.vibrate();
    }

    private static long bootCount(Context c) {
        return Settings.Global.getInt(c.getContentResolver(), "boot_count", 0);
    }

    private static PendingIntent open(Context c) {
        return PendingIntent.getActivity(c, 1, new Intent(c, GuardActivity.class).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK), PendingIntent.FLAG_IMMUTABLE);
    }

    private static void notice(Context c, int id, Notification n) {
        if (id != NOTICE) ownNotice();
        ((NotificationManager) c.getSystemService(NOTIFICATION_SERVICE)).notify(id, n);
    }

    private static void channels(Context c) {
        NotificationChannels.create(c, QUIET, "Phone protection", 2);
        NotificationChannels.create(c, LOUD, "Phone alerts", 4);
    }

    /** What each option needs from this phone: null if it is there, else what is missing. */
    static String missing(Context c, Rules.Trigger t) {
        android.content.pm.PackageManager pm = c.getPackageManager();
        SensorManager sensors = (SensorManager) c.getSystemService(SENSOR_SERVICE);
        switch (t) {
            case MOTION:
                return sensors.getDefaultSensor(Sensor.TYPE_ACCELEROMETER) == null ? "This phone has no motion sensor." : null;
            case POCKET:
                return sensors.getDefaultSensor(Sensor.TYPE_PROXIMITY) == null ? "This phone has no proximity sensor." : null;
            case SIM:
                return !pm.hasSystemFeature("android.hardware.telephony") ? "This device takes no SIM card."
                        : simAbsent(c) ? "No SIM card is inserted now." : null;
            case SD:
                return cards(c) == 0 ? "No card is inserted now." : null;
            case USB:
                return pm.hasSystemFeature("android.hardware.usb.host") ? null : "This phone cannot see USB devices, only a computer's cable.";
            case BLUETOOTH:
                return pm.hasSystemFeature("android.hardware.bluetooth") ? null : "This phone has no Bluetooth.";
            default:
                return null;
        }
    }

    private static boolean simAbsent(Context c) {
        return ((TelephonyManager) c.getSystemService(TELEPHONY_SERVICE)).getSimState() == TelephonyManager.SIM_STATE_ABSENT;
    }

    private static boolean flightMode(Context c) {
        return Settings.Global.getInt(c.getContentResolver(), Settings.Global.AIRPLANE_MODE_ON, 0) != 0;
    }

    /** Memory cards inserted now. */
    private static int cards(Context c) {
        int n = 0;
        for (File f : c.getExternalFilesDirs(null)) {
            if (f != null && Environment.isExternalStorageRemovable(f) && Environment.MEDIA_MOUNTED.equals(Environment.getExternalStorageState(f))) n++;
        }
        return n;
    }

    /** Carries out what the guard decides. Lives as long as the app does; the service comes and goes. */
    private static final class Phone implements Guard.Host {
        private final Context app;
        private final Handler main = new Handler(Looper.getMainLooper());

        Phone(Context app) {
            this.app = app;
        }

        public long wall() {
            return System.currentTimeMillis();
        }

        public long mono() {
            return SystemClock.elapsedRealtime();
        }

        public long boot() {
            return bootCount(app);
        }

        public void save(JSONObject state) {
            GuardService.save(app, "guard_state", state);
        }

        public void changed() {
            touch();
            main.post(new Runnable() {
                public void run() {
                    if (service != null) service.show();
                }
            });
        }

        public void active() {
            main.post(new Runnable() {
                public void run() {
                    if (service != null) service.watch();
                }
            });
        }

        public void began(final String incident) {
            main.post(new Runnable() {
                public void run() {
                    if (service != null) service.incident(incident);
                }
            });
        }

        public void alarm(final boolean on) {
            main.post(new Runnable() {
                public void run() {
                    if (service == null) return;
                    if (on) service.ring();
                    else service.quiet();
                }
            });
        }

        public void ended(final String incident) {
            main.post(new Runnable() {
                public void run() {
                    if (service != null) service.finish();
                }
            });
        }
    }

    // ---- the service ----

    @Override
    public IBinder onBind(Intent i) {
        return null;
    }

    @Override
    public void onCreate() {
        service = this;
        channels(this);
        wake = ((PowerManager) getSystemService(POWER_SERVICE)).newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "nosysnooper:guard");
        wake.setReferenceCounted(false);
    }

    @Override
    public int onStartCommand(Intent intent, int flags, int startId) {
        startForeground(NOTICE, notice());
        String action = intent == null ? null : intent.getAction();
        Guard g = guard(this);
        if (TEST.equals(action)) {
            if (testing && g.isOff()) {
                ring();
                main.postDelayed(endTest, 30000);
            }
            return START_NOT_STICKY;
        }
        main.removeCallbacks(endTest);
        // A test that was still sounding ends here.
        if (ARM.equals(action)) quiet();
        if (g.isOff() && wasOn(this)) g.resume(saved(this, "guard_state"));
        if (g.isOff()) {
            stopSelf();
            return START_NOT_STICKY;
        }
        // The processor has to stay awake to notice anything with the screen off.
        wake.acquire();
        // What was decided before this service was there to do it.
        if (g.state() != Guard.State.STARTING) watch();
        if (g.incident() != null && camera == null) incident(g.incident());
        if (g.sounding()) ring();
        main.removeCallbacks(tick);
        main.post(tick);
        return START_STICKY;
    }

    private final Runnable tick = new Runnable() {
        public void run() {
            Guard g = guard(GuardService.this);
            if (g.isOff()) return;
            g.tick();
            // Not every phone announces that its card was taken out.
            if (watching && hadSim && ++turns % 4 == 0 && simAbsent(GuardService.this)) main.postDelayed(simGone, 3000);
            show();
            long soon = g.state() == Guard.State.STARTING ? g.startsIn() : g.alarmIn();
            main.postDelayed(this, soon > 0 ? Math.min(1000, soon + 5) : 1000);
        }
    };

    private final Runnable endTest = new Runnable() {
        public void run() {
            if (testing) {
                NosySnooperService.news.add("The test alarm stopped.");
                test(GuardService.this, false);
            }
        }
    };

    private void testOver() {
        main.removeCallbacks(endTest);
        if (!guard(this).isOff()) return;
        quiet();
        stopSelf();
    }

    private Notification notice() {
        Guard g = guard(this);
        Notification.Builder b = NotificationChannels.builder(this, QUIET).setSmallIcon(R.drawable.status).setContentIntent(open(this)).setOngoing(true);
        if (testing) return b.setContentTitle("NosySnooper").setContentText("Testing the alarm").build();
        return b.setContentTitle(g.line()).setContentText("Open NosySnooper to turn it off.").build();
    }

    private String shown = "";

    private void show() {
        String now = guard(this).line() + testing;
        if (now.equals(shown) || guard(this).isOff()) return;
        shown = now;
        notice(this, NOTICE, notice());
    }

    private void incident(String id) {
        // The first thing noticed can come before the watch has begun, after a restart.
        watch();
        final Guard g = guard(this);
        if (g.first() != null) {
            Notification.Builder b = NotificationChannels.builder(this, LOUD).setSmallIcon(R.drawable.status)
                    .setContentTitle("Intruder alert").setContentText(g.first().happened).setContentIntent(open(this))
                    .setCategory(Notification.CATEGORY_ALARM).setVisibility(Notification.VISIBILITY_PUBLIC).setOngoing(true);
            // Puts the PIN screen in front, over the lock screen too.
            if (g.rules().alarm) b.setFullScreenIntent(open(this), true);
            notice(this, ALERT, b.build());
        }
        if ("off".equals(g.rules().capture) || camera != null) return;
        if (checkSelfPermission("android.permission.CAMERA") != android.content.pm.PackageManager.PERMISSION_GRANTED) {
            records(this).problem(id, "Front camera: Android did not allow the camera. Allow it for NosySnooper");
            touch();
            return;
        }
        final FrontCamera mine = new FrontCamera(this, records(this), new FrontCamera.Upright() {
            public int degrees() {
                Senses s = senses;
                return s == null ? 0 : s.turned();
            }
        });
        camera = mine;
        mine.begin(id, g.rules(), new Runnable() {
            public void run() {
                touch();
                main.post(new Runnable() {
                    public void run() {
                        if (camera == mine) camera = null;
                        if (guard(GuardService.this).isOff()) leave();
                    }
                });
            }
        });
    }

    /** Protection was turned off. The camera closes its last file first. */
    private void finish() {
        unwatch();
        quiet();
        main.removeCallbacks(tick);
        ((NotificationManager) getSystemService(NOTIFICATION_SERVICE)).cancel(ALERT);
        if (camera != null) camera.end();
        else leave();
    }

    private void leave() {
        // Turned on again while the last file was being closed.
        if (!guard(this).isOff()) return;
        if (wake.isHeld()) wake.release();
        stopForeground(true);
        stopSelf();
    }

    @Override
    public void onDestroy() {
        unwatch();
        quiet();
        if (camera != null) camera.end();
        main.removeCallbacksAndMessages(null);
        if (wake.isHeld()) wake.release();
        testing = false;
        if (service == this) service = null;
    }

    // ---- alarm ----

    private void vibrate() {
        ((Vibrator) getSystemService(VIBRATOR_SERVICE)).vibrate(new long[] {0, 600, 400}, 0);
    }

    private final Runnable loud = new Runnable() {
        public void run() {
            if (player == null) return;
            Loudness.hold(GuardService.this, "phone");
            main.postDelayed(this, 500);
        }
    };

    private MediaPlayer play(File file) throws Exception {
        MediaPlayer m = new MediaPlayer();
        try {
            m.setAudioAttributes(new AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_ALARM).build());
            if (file == null) {
                m.setDataSource(this, RingtoneManager.getDefaultUri(RingtoneManager.TYPE_ALARM));
            } else {
                java.io.FileInputStream in = new java.io.FileInputStream(file);
                try {
                    m.setDataSource(in.getFD());
                } finally {
                    in.close();
                }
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

    private void ring() {
        if (player != null) return;
        // The computer's sound if there is one, then the phone's alarm tone, then a siren of our own.
        for (int turn = Store.sound(this).exists() ? 0 : 1; turn < 3 && player == null; turn++) {
            try {
                if (turn == 2) FrontCamera.write(new File(getCacheDir(), "siren.wav"), Protocol.sirenWav());
                player = play(turn == 0 ? Store.sound(this) : turn == 1 ? null : new File(getCacheDir(), "siren.wav"));
            } catch (Exception tryNext) {
                player = null;
            }
        }
        vibrate();
        if (player == null) {
            String id = guard(this).incident();
            if (id != null) records(this).problem(id, "The alarm could not play. The phone only vibrated.");
            NosySnooperService.news.add("The alarm could not play.");
            return;
        }
        loud.run();
    }

    private void quiet() {
        main.removeCallbacks(loud);
        ((Vibrator) getSystemService(VIBRATOR_SERVICE)).cancel();
        if (player == null) return;
        player.release();
        player = null;
        Loudness.release(this, "phone");
    }

    // ---- what is watched ----

    private boolean wanted(Rules.Trigger t) {
        return guard(this).rules().on(t);
    }

    private void signal(Rules.Trigger t, String about) {
        guard(this).signal(t, about);
    }

    private boolean inCall() {
        return ((AudioManager) getSystemService(AUDIO_SERVICE)).getMode() != AudioManager.MODE_NORMAL;
    }

    private void watch() {
        if (watching) return;
        watching = true;
        batteryTold = false;
        senses = new Senses(guard(this).rules().sensitivity, SystemClock.elapsedRealtime());
        hadSim = !simAbsent(this) && ((TelephonyManager) getSystemService(TELEPHONY_SERVICE)).getSimState() != TelephonyManager.SIM_STATE_UNKNOWN;
        cardsMounted = cards(this);
        jack = -1;

        IntentFilter f = new IntentFilter();
        for (String a : new String[] {Intent.ACTION_SCREEN_ON, Intent.ACTION_USER_PRESENT, Intent.ACTION_POWER_DISCONNECTED, Intent.ACTION_HEADSET_PLUG,
                Intent.ACTION_BATTERY_CHANGED, Intent.ACTION_AIRPLANE_MODE_CHANGED, "android.hardware.usb.action.USB_DEVICE_DETACHED",
                "android.intent.action.SIM_STATE_CHANGED", "android.media.VOLUME_CHANGED_ACTION", AudioManager.ACTION_AUDIO_BECOMING_NOISY,
                "android.bluetooth.device.action.ACL_DISCONNECTED", "android.bluetooth.adapter.action.STATE_CHANGED"}) f.addAction(a);
        registerReceiver(events, f);
        // Cards announce themselves with an address.
        IntentFilter card = new IntentFilter();
        for (String a : new String[] {Intent.ACTION_MEDIA_REMOVED, Intent.ACTION_MEDIA_BAD_REMOVAL, Intent.ACTION_MEDIA_UNMOUNTED, Intent.ACTION_MEDIA_EJECT}) card.addAction(a);
        card.addDataScheme("file");
        registerReceiver(events, card);

        SensorManager sensors = (SensorManager) getSystemService(SENSOR_SERVICE);
        // Also tells which way up the pictures are.
        listen(sensors, Sensor.TYPE_ACCELEROMETER);
        if (wanted(Rules.Trigger.POCKET)) listen(sensors, Sensor.TYPE_PROXIMITY);
        if (wanted(Rules.Trigger.VOLUME)) keys();
        ConnectivityManager net = (ConnectivityManager) getSystemService(CONNECTIVITY_SERVICE);
        onWifi = false;
        net.registerNetworkCallback(new NetworkRequest.Builder().addTransportType(NetworkCapabilities.TRANSPORT_WIFI).build(), network);
    }

    private void listen(SensorManager sensors, int type) {
        Sensor s = sensors.getDefaultSensor(type);
        if (s != null) sensors.registerListener(this, s, SensorManager.SENSOR_DELAY_UI, main);
    }

    private void unwatch() {
        if (!watching) return;
        watching = false;
        unregisterReceiver(events);
        ((SensorManager) getSystemService(SENSOR_SERVICE)).unregisterListener(this);
        ((ConnectivityManager) getSystemService(CONNECTIVITY_SERVICE)).unregisterNetworkCallback(network);
        main.removeCallbacks(wifiGone);
        main.removeCallbacks(simGone);
        if (keys != null) keys.release();
        keys = null;
    }

    /**
     * Receives the volume buttons themselves, with the screen off too and at
     * full volume. While it does, they cannot turn the alarm down.
     */
    private void keys() {
        keys = new MediaSession(this, "NosySnooper");
        keys.setPlaybackToRemote(new VolumeProvider(VolumeProvider.VOLUME_CONTROL_RELATIVE, 100, 50) {
            @Override
            public void onAdjustVolume(int direction) {
                // 0 is letting go of the button.
                if (direction != 0) signal(Rules.Trigger.VOLUME, null);
            }
        });
        keys.setPlaybackState(new PlaybackState.Builder().setState(PlaybackState.STATE_PLAYING, 0, 1).build());
        keys.setActive(true);
    }

    private final ConnectivityManager.NetworkCallback network = new ConnectivityManager.NetworkCallback() {
        @Override
        public void onAvailable(Network n) {
            onWifi = true;
            main.removeCallbacks(wifiGone);
        }

        @Override
        public void onLost(Network n) {
            if (onWifi) main.postDelayed(wifiGone, Senses.LOST_MS);
            onWifi = false;
        }
    };

    private final Runnable wifiGone = new Runnable() {
        public void run() {
            if (watching && !onWifi) signal(Rules.Trigger.WIFI, null);
        }
    };

    private final Runnable simGone = new Runnable() {
        public void run() {
            if (watching && Senses.simRemoved(hadSim, simAbsent(GuardService.this), flightMode(GuardService.this))) {
                hadSim = false;
                signal(Rules.Trigger.SIM, null);
            }
        }
    };

    private final BroadcastReceiver events = new BroadcastReceiver() {
        @Override
        public void onReceive(Context c, Intent i) {
            String a = i.getAction();
            final long now = SystemClock.elapsedRealtime();
            // Android repeats the latest state of some of these when asked to report them.
            boolean old = isInitialStickyBroadcast();
            if (Intent.ACTION_SCREEN_ON.equals(a)) {
                if (Senses.screenCounts(inCall(), noticeAt, now)) signal(Rules.Trigger.SCREEN, null);
            } else if (Intent.ACTION_USER_PRESENT.equals(a)) {
                signal(Rules.Trigger.UNLOCK, null);
            } else if (Intent.ACTION_POWER_DISCONNECTED.equals(a)) {
                signal(Rules.Trigger.CHARGER, null);
            } else if (Intent.ACTION_HEADSET_PLUG.equals(a)) {
                int in = i.getIntExtra("state", 0);
                if (jack == 1 && in == 0) signal(Rules.Trigger.HEADPHONES, null);
                if (jack >= 0 && jack != in) rerouted = now;
                jack = in;
            } else if (AudioManager.ACTION_AUDIO_BECOMING_NOISY.equals(a)) {
                rerouted = now;
            } else if (Intent.ACTION_BATTERY_CHANGED.equals(a)) {
                battery(i);
            } else if (Intent.ACTION_AIRPLANE_MODE_CHANGED.equals(a)) {
                if (i.getBooleanExtra("state", false)) signal(Rules.Trigger.FLIGHT, null);
            } else if ("android.hardware.usb.action.USB_DEVICE_DETACHED".equals(a)) {
                signal(Rules.Trigger.USB, null);
            } else if ("android.intent.action.SIM_STATE_CHANGED".equals(a)) {
                // Some phones report no card for a moment while they switch networks.
                main.removeCallbacks(simGone);
                if (!simAbsent(c) && ((TelephonyManager) getSystemService(TELEPHONY_SERVICE)).getSimState() != TelephonyManager.SIM_STATE_UNKNOWN) hadSim = true;
                else main.postDelayed(simGone, 3000);
            } else if ("android.media.VOLUME_CHANGED_ACTION".equals(a)) {
                volume(i, old);
            } else if ("android.bluetooth.device.action.ACL_DISCONNECTED".equals(a)) {
                rerouted = now;
                signal(Rules.Trigger.BLUETOOTH, null);
            } else if ("android.bluetooth.adapter.action.STATE_CHANGED".equals(a)) {
                // 10 is off.
                if (!old && i.getIntExtra("android.bluetooth.adapter.extra.STATE", 0) == 10) signal(Rules.Trigger.BLUETOOTH, "it was turned off");
            } else if (a != null && a.startsWith("android.intent.action.MEDIA_")) {
                // Several of these come for one card.
                if (cardsMounted > 0 && cards(c) < cardsMounted) {
                    cardsMounted = cards(c);
                    signal(Rules.Trigger.SD, null);
                }
            }
        }
    };

    /** For phones that change the volume without passing the button on. */
    private void volume(Intent i, boolean old) {
        int now = i.getIntExtra("android.media.EXTRA_VOLUME_STREAM_VALUE", -1), before = i.getIntExtra("android.media.EXTRA_PREV_VOLUME_STREAM_VALUE", -1);
        if (old || now == before) return;
        final boolean alarm = i.getIntExtra("android.media.EXTRA_VOLUME_STREAM_TYPE", -1) == AudioManager.STREAM_ALARM, ours = Loudness.ours();
        final long at = SystemClock.elapsedRealtime();
        // Unplugging headphones changes the volume too, and may be reported second.
        main.postDelayed(new Runnable() {
            public void run() {
                if (watching && Senses.volumeCounts(alarm, ours, rerouted, at)) signal(Rules.Trigger.VOLUME, null);
            }
        }, 600);
    }

    private void battery(Intent i) {
        int level = i.getIntExtra(BatteryManager.EXTRA_LEVEL, 100) * 100 / Math.max(1, i.getIntExtra(BatteryManager.EXTRA_SCALE, 100));
        boolean charging = i.getIntExtra(BatteryManager.EXTRA_PLUGGED, 0) != 0;
        if (charging) batteryTold = false;
        if (charging || level > 15 || batteryTold || !guard(this).rules().battery) return;
        batteryTold = true;
        guard(this).note("battery_low", "The phone's battery is at " + level + "% and it is not charging. Protection ends when it runs out.");
    }

    public void onSensorChanged(SensorEvent e) {
        Senses s = senses;
        if (!watching || s == null) return;
        long now = SystemClock.elapsedRealtime();
        if (e.sensor.getType() == Sensor.TYPE_ACCELEROMETER) {
            if (s.moved(e.values[0], e.values[1], e.values[2], now)) signal(Rules.Trigger.MOTION, null);
        } else if (s.uncovered(e.values[0] < Math.min(5, e.sensor.getMaximumRange()), now)) {
            signal(Rules.Trigger.POCKET, null);
        }
    }

    public void onAccuracyChanged(Sensor s, int accuracy) {
    }
}
