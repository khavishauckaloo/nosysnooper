package io.github.khavishauckaloo.nosysnooper;

import android.app.Activity;
import android.app.AlertDialog;
import android.app.KeyguardManager;
import android.content.DialogInterface;
import android.content.Intent;
import android.content.pm.ActivityInfo;
import android.content.pm.PackageManager;
import android.content.res.Configuration;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.Shader;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.PowerManager;
import android.provider.Settings;
import android.text.InputType;
import android.util.Base64;
import android.view.Gravity;
import android.view.MotionEvent;
import android.view.View;
import android.view.WindowManager;
import android.widget.Button;
import android.widget.CompoundButton;
import android.widget.EditText;
import android.widget.FrameLayout;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.Switch;
import android.widget.TextView;
import android.widget.Toast;
import java.io.File;
import java.io.RandomAccessFile;
import java.text.DateFormat;
import java.util.Date;
import java.util.Map;
import org.json.JSONArray;
import org.json.JSONObject;

public class MainActivity extends Activity {
    private static final int AUTH_STOP = 1, AUTH_UNPAIR = 2, AUTH_OPEN = 3, AUTH_LOCK_OFF = 4;
    private static final String[] SECTIONS = {"Home", "Incidents", "Settings", "Help", "About"};
    /** On tablets and in landscape the content stays a readable width. */
    private static final int WIDEST = 620;
    private final Handler handler = new Handler();
    private LinearLayout root, page, drawer;
    private ScrollView scroll;
    private View scrim;
    private TextView heading;
    private Button menuButton;
    private boolean menuOpen;
    private String section = "Home";
    private String pairing = null;
    private String shown = "";
    /** The incident being looked at, or null. */
    private String viewing;
    private int at, listAt;
    private String filter = "All";
    /** What is happening with an arm or disarm request. */
    private String asking;
    private volatile boolean playing;
    private static final int ASK_CAMERA = 7;
    /** Set while the camera view is open. */
    private Scanner scanner;
    /** Why scanning did not work, shown on the pairing screen. */
    private String scanNote;
    /** The screen lock was passed since the app was last left. */
    private boolean unlocked, prompting, askedBattery;
    private String lastConnection = "";
    private TextView statusLine, dialogStatus;
    private final Runnable tick = new Runnable() {
        public void run() {
            announce();
            protection();
            render();
            // Quicker while counting down, so no second is skipped.
            boolean counting = NosySnooperService.startsAt > System.currentTimeMillis();
            handler.postDelayed(this, counting ? 200 : 500);
        }
    };

    private int tint(String state) {
        long now = System.currentTimeMillis();
        if (state.isEmpty() || now - NosySnooperService.heardAt >= Protocol.FRESH_MS || "off".equals(state)) return R.color.mut;
        if ("disarmed".equals(state) || "triggered".equals(state)) return R.color.bad;
        return Protocol.active(state, NosySnooperService.startsAt, now) ? R.color.ok : R.color.warn;
    }

    private void showState(TextView view) {
        String state = NosySnooperService.computerState;
        boolean known = !state.isEmpty() && Store.prefs(this).contains("pairing");
        view.setVisibility(known ? View.VISIBLE : View.GONE);
        if (!known) return;
        view.setText("● " + Protocol.describe(state, NosySnooperService.startsAt, NosySnooperService.heardAt, System.currentTimeMillis()));
        view.setTextColor(color(tint(state)));
    }

    /** Keeps every place that shows the status current. The sounds are the service's job. */
    private void protection() {
        showState(statusLine);
        if (dialogStatus != null) showState(dialogStatus);
    }

    @Override
    protected void onCreate(Bundle b) {
        super.onCreate(b);
        if (b != null) {
            section = b.getString("section", "Home");
            viewing = b.getString("viewing");
        }
        build();
        if (Build.VERSION.SDK_INT >= 33) {
            requestPermissions(new String[] {"android.permission.POST_NOTIFICATIONS"}, 0);
        }
        handle(getIntent());
    }

    @Override
    protected void onSaveInstanceState(Bundle b) {
        super.onSaveInstanceState(b);
        b.putString("section", section);
        b.putString("viewing", viewing);
    }

    @Override
    protected void onNewIntent(Intent i) {
        super.onNewIntent(i);
        setIntent(i);
        handle(i);
    }

    @Override
    protected void onResume() {
        super.onResume();
        if (Store.prefs(this).contains("pairing")) NosySnooperService.start(this, null);
        secure();
        if (askedBattery) {
            askedBattery = false;
            boolean allowed = ((PowerManager) getSystemService(POWER_SERVICE)).isIgnoringBatteryOptimizations(getPackageName());
            toast(allowed ? "Background delivery is allowed." : "Background delivery was not allowed. Alerts can be late.");
        }
        NosySnooperService.news.clear();
        shown = "";
        handler.post(tick);
        if (locked() && !prompting) {
            prompting = true;
            authenticate(AUTH_OPEN);
        }
    }

    @Override
    protected void onPause() {
        super.onPause();
        stopScan();
        playing = false;
        handler.removeCallbacks(tick);
    }

    @Override
    protected void onStop() {
        super.onStop();
        unlocked = false;
        closeMenu();
    }

    @Override
    public void onConfigurationChanged(Configuration now) {
        super.onConfigurationChanged(now);
        // Rotation and split screen: lay everything out again for the new size.
        if (scanner != null) {
            stopScan();
            shown = "";
            render();
            startScan();
            return;
        }
        playing = false;
        shown = "";
        render();
    }

    private void handle(Intent i) {
        final Uri u = i == null ? null : i.getData();
        if (u == null) return;
        // Pairing waits until the app is unlocked.
        if (locked()) return;
        i.setData(null);
        // Another app could open this link, so always ask first.
        new AlertDialog.Builder(this)
                .setTitle("Pair with a computer?")
                .setMessage("Only continue if you just scanned the code on your own computer."
                        + (Store.prefs(this).contains("pairing") ? " This replaces the current pairing." : ""))
                .setPositiveButton("Pair", new DialogInterface.OnClickListener() {
                    public void onClick(DialogInterface d, int w) {
                        pair(u.toString());
                    }
                })
                .setNegativeButton("Cancel", null)
                .show();
    }

    private void progress(final String text) {
        runOnUiThread(new Runnable() {
            public void run() {
                pairing = text;
                // Pairing is followed on Home, wherever the link was opened from.
                if (text != null) {
                    section = "Home";
                    viewing = null;
                }
                shown = "";
                render();
            }
        });
    }

    private void pair(final String link) {
        progress("Contacting your computer…");
        new Thread(new Runnable() {
            public void run() {
                try {
                    Map<String, String> q = Protocol.parsePairing(link);
                    int port = Integer.parseInt(q.get("p"));
                    JSONObject request = null;
                    String host = null;
                    for (String h : q.get("h").split(",")) {
                        try {
                            JSONObject body = new JSONObject().put("code", q.get("c")).put("name", Build.MODEL)
                                    .put("app_id", Store.appId(MainActivity.this));
                            request = new JSONObject(new String(Protocol.lan(h, port, q.get("f"), null, "POST", "/v1/pair", body, 10000), "UTF-8"));
                            host = h;
                            break;
                        } catch (Protocol.HttpError e) {
                            throw new Exception("The code has expired or was already used. Make a new one.");
                        } catch (java.io.IOException tryNext) {
                            // Another address may work.
                        }
                    }
                    if (request == null) throw new Exception("Cannot reach the computer. Are both on the same network?");
                    progress("Check that your computer shows\n\n" + request.getString("confirm") + "\n\nthen approve it there.");
                    for (int n = 0; n < 150; n++) {
                        Thread.sleep(2000);
                        JSONObject r;
                        try {
                            r = new JSONObject(new String(Protocol.lan(host, port, q.get("f"), null, "GET",
                                    "/v1/pair?request=" + request.getString("request"), null, 10000), "UTF-8"));
                        } catch (Protocol.HttpError e) {
                            throw new Exception("Pairing was declined or timed out.");
                        }
                        if ("approved".equals(r.getString("status"))) {
                            JSONObject saved = new JSONObject()
                                    .put("hosts", q.get("h")).put("port", port).put("fingerprint", q.get("f"))
                                    .put("name", q.containsKey("n") ? q.get("n") : "Computer")
                                    .put("token", r.getString("token")).put("relay", r.opt("relay"));
                            Store.savePairing(MainActivity.this, saved);
                            progress(null);
                            NosySnooperService.start(MainActivity.this, null);
                            message("Paired", r.optBoolean("replaced")
                                    ? "This phone was already paired with " + saved.optString("name") + ". Its entry was updated, not added twice."
                                    : "This phone is now paired with " + saved.optString("name") + ".");
                            return;
                        }
                    }
                    throw new Exception("Pairing timed out.");
                } catch (final Exception e) {
                    progress(null);
                    message("Pairing failed", e.getMessage());
                }
            }
        }).start();
    }

    private void message(final String title, final String text) {
        runOnUiThread(new Runnable() {
            public void run() {
                if (!isFinishing()) {
                    new AlertDialog.Builder(MainActivity.this).setTitle(title).setMessage(text).setPositiveButton("OK", null).show();
                }
            }
        });
    }

    private void toast(final String text) {
        runOnUiThread(new Runnable() {
            public void run() {
                Toast.makeText(MainActivity.this, text, Toast.LENGTH_LONG).show();
            }
        });
    }

    // ---- the frame: top bar, page and sidebar ----

    private void build() {
        final FrameLayout frame = new FrameLayout(this);
        frame.setFitsSystemWindows(true);

        page = new LinearLayout(this);
        page.setOrientation(LinearLayout.VERTICAL);
        page.setBackgroundColor(color(R.color.bg));
        LinearLayout bar = new LinearLayout(this);
        bar.setGravity(Gravity.CENTER_VERTICAL);
        bar.setPadding(dp(12), dp(8), dp(12), dp(8));
        menuButton = plain("☰", 22);
        menuButton.setContentDescription("Open menu");
        menuButton.setOnClickListener(new View.OnClickListener() {
            public void onClick(View v) {
                openMenu();
            }
        });
        bar.addView(menuButton, new LinearLayout.LayoutParams(dp(48), dp(48)));
        heading = text(bar, "", 18, R.color.fg, true);
        heading.setPadding(dp(14), 0, 0, 0);
        page.addView(bar);
        statusLine = text(page, "", 13, R.color.mut, true);
        statusLine.setPadding(dp(18), 0, dp(18), dp(8));
        statusLine.setVisibility(View.GONE);
        View rule = new View(this);
        rule.setBackgroundColor(color(R.color.line));
        page.addView(rule, new LinearLayout.LayoutParams(-1, Math.max(1, dp(1))));

        scroll = new ScrollView(this);
        scroll.setFillViewport(true);
        root = new LinearLayout(this) {
            @Override
            protected void onMeasure(int w, int h) {
                if (MeasureSpec.getSize(w) > dp(WIDEST)) w = MeasureSpec.makeMeasureSpec(dp(WIDEST), MeasureSpec.EXACTLY);
                super.onMeasure(w, h);
            }
        };
        root.setOrientation(LinearLayout.VERTICAL);
        root.setPadding(dp(18), dp(10), dp(18), dp(32));
        scroll.addView(root, new FrameLayout.LayoutParams(-1, -2, Gravity.CENTER_HORIZONTAL));
        page.addView(scroll, new LinearLayout.LayoutParams(-1, 0, 1));
        frame.addView(page, new FrameLayout.LayoutParams(-1, -1));

        scrim = new View(this);
        scrim.setBackgroundColor(0x99000000);
        scrim.setVisibility(View.GONE);
        scrim.setContentDescription("Close menu");
        scrim.setOnClickListener(new View.OnClickListener() {
            public void onClick(View v) {
                closeMenu();
            }
        });
        frame.addView(scrim, new FrameLayout.LayoutParams(-1, -1));

        drawer = new LinearLayout(this) {
            @Override
            protected void onMeasure(int w, int h) {
                // Never so wide that there is nothing left to tap outside it.
                int wide = Math.min(dp(300), MeasureSpec.getSize(w) * 82 / 100);
                super.onMeasure(MeasureSpec.makeMeasureSpec(wide, MeasureSpec.EXACTLY), h);
            }
        };
        drawer.setOrientation(LinearLayout.VERTICAL);
        drawer.setBackgroundColor(color(R.color.card));
        drawer.setClickable(true);
        drawer.setVisibility(View.GONE);
        frame.addView(drawer, new FrameLayout.LayoutParams(-2, -1, Gravity.LEFT));
        setContentView(frame);
    }

    private void fillMenu() {
        drawer.removeAllViews();
        drawer.setPadding(dp(14), dp(12), dp(14), dp(12));
        LinearLayout top = new LinearLayout(this);
        top.setGravity(Gravity.CENTER_VERTICAL);
        ImageView logo = new ImageView(this);
        logo.setImageResource(R.drawable.icon);
        top.addView(logo, new LinearLayout.LayoutParams(dp(36), dp(36)));
        TextView name = text(top, "NosySnooper", 18, R.color.fg, true);
        name.setPadding(dp(10), 0, 0, 0);
        name.setLayoutParams(new LinearLayout.LayoutParams(0, -2, 1));
        Button close = plain("✕", 18);
        close.setContentDescription("Close menu");
        close.setOnClickListener(new View.OnClickListener() {
            public void onClick(View v) {
                closeMenu();
            }
        });
        top.addView(close, new LinearLayout.LayoutParams(dp(48), dp(48)));
        drawer.addView(top);

        // The list scrolls by itself on a short screen; the version stays put.
        ScrollView list = new ScrollView(this);
        LinearLayout items = new LinearLayout(this);
        items.setOrientation(LinearLayout.VERTICAL);
        list.addView(items);
        for (final String s : SECTIONS) {
            int unseen = "Incidents".equals(s) ? Store.prefs(this).getInt("unseen", 0) : 0;
            Button b = button(items, unseen > 0 ? s + "  (" + unseen + " new)" : s, false, new Runnable() {
                public void run() {
                    go(s);
                    closeMenu();
                }
            });
            b.setGravity(Gravity.CENTER_VERTICAL | Gravity.LEFT);
            boolean here = s.equals(section);
            b.setSelected(here);
            b.setBackground(shape(here ? R.color.ac2 : R.color.card, here ? R.color.line : R.color.card, 10));
        }
        drawer.addView(list, new LinearLayout.LayoutParams(-1, 0, 1));
        View rule = new View(this);
        rule.setBackgroundColor(color(R.color.line));
        drawer.addView(rule, new LinearLayout.LayoutParams(-1, Math.max(1, dp(1))));
        TextView v = text(drawer, "v" + version(), 12, R.color.mut, false);
        v.setPadding(dp(4), dp(10), 0, 0);
    }

    private void openMenu() {
        if (menuOpen || scanner != null || locked()) return;
        menuOpen = true;
        fillMenu();
        scrim.setVisibility(View.VISIBLE);
        scrim.setAlpha(0);
        scrim.animate().alpha(1).setDuration(220);
        drawer.setVisibility(View.VISIBLE);
        drawer.setTranslationX(-dp(300));
        drawer.animate().translationX(0).setDuration(220).withEndAction(null);
        blur(true);
    }

    private void closeMenu() {
        if (!menuOpen) return;
        menuOpen = false;
        scrim.animate().alpha(0).setDuration(200);
        drawer.animate().translationX(-drawer.getWidth()).setDuration(200).withEndAction(new Runnable() {
            public void run() {
                if (menuOpen) return;
                drawer.setVisibility(View.GONE);
                scrim.setVisibility(View.GONE);
            }
        });
        blur(false);
    }

    /** Android 12 can blur the page behind the menu. Older versions dim it. */
    private void blur(boolean on) {
        try {
            Class<?> effect = Class.forName("android.graphics.RenderEffect");
            Object e = on ? effect.getMethod("createBlurEffect", float.class, float.class, Shader.TileMode.class)
                    .invoke(null, (float) dp(6), (float) dp(6), Shader.TileMode.CLAMP) : null;
            View.class.getMethod("setRenderEffect", effect).invoke(page, e);
        } catch (Exception olderAndroid) {
            // The dimming is enough.
        }
    }

    private void go(String s) {
        section = s;
        viewing = null;
        playing = false;
        shown = "";
        render();
        toTop();
    }

    private void toTop() {
        scroll.scrollTo(0, 0);
    }

    private String version() {
        try {
            return getPackageManager().getPackageInfo(getPackageName(), 0).versionName;
        } catch (PackageManager.NameNotFoundException e) {
            return "";
        }
    }

    /** Says what has happened since the last look. */
    private void announce() {
        String next;
        while (!locked() && (next = NosySnooperService.news.poll()) != null) toast(next);
        String now = NosySnooperService.connection;
        if (now.equals(lastConnection) || now.startsWith("Connecting")) return;
        boolean was = "Connected".equals(lastConnection) || "Via relay".equals(lastConnection);
        if ("Connected".equals(now)) toast("Connected to your computer.");
        else if ("Via relay".equals(now)) toast("Connected to your computer through the relay.");
        else if (was && Store.prefs(this).contains("pairing")) toast("Lost the connection to your computer.");
        lastConnection = now;
    }

    // ---- app lock ----

    private boolean locked() {
        if (unlocked || !Store.own(this).getBoolean("app_lock", false)) return false;
        // With the screen lock removed from the phone there is nothing to ask for.
        return ((KeyguardManager) getSystemService(KEYGUARD_SERVICE)).isDeviceSecure();
    }

    /** With app lock on, the recent apps list shows nothing of it either. */
    private void secure() {
        if (Store.own(this).getBoolean("app_lock", false)) {
            getWindow().addFlags(WindowManager.LayoutParams.FLAG_SECURE);
        } else {
            getWindow().clearFlags(WindowManager.LayoutParams.FLAG_SECURE);
        }
    }

    // ---- views ----

    private int dp(int v) {
        return Math.round(v * getResources().getDisplayMetrics().density);
    }

    private int color(int res) {
        return getResources().getColor(res);
    }

    private GradientDrawable shape(int fill, int stroke, int radius) {
        GradientDrawable g = new GradientDrawable();
        g.setColor(color(fill));
        g.setStroke(dp(1), color(stroke));
        g.setCornerRadius(dp(radius));
        return g;
    }

    private TextView text(LinearLayout parent, String s, int sp, int colorRes, boolean bold) {
        TextView t = new TextView(this);
        t.setText(s);
        t.setTextSize(sp);
        t.setTextColor(color(colorRes));
        t.setTypeface(Typeface.MONOSPACE, bold ? Typeface.BOLD : Typeface.NORMAL);
        t.setPadding(0, dp(3), 0, dp(3));
        parent.addView(t);
        return t;
    }

    private Button plain(String label, int sp) {
        Button b = new Button(this);
        b.setText(label);
        b.setTextSize(sp);
        b.setTextColor(color(R.color.fg));
        b.setBackground(shape(R.color.card, R.color.line, 10));
        b.setStateListAnimator(null);
        b.setPadding(0, 0, 0, 0);
        b.setMinWidth(0);
        b.setMinimumWidth(0);
        return b;
    }

    private Button button(LinearLayout parent, String label, boolean primary, final Runnable action) {
        Button b = new Button(this);
        b.setText(label);
        b.setAllCaps(false);
        b.setTypeface(Typeface.MONOSPACE, Typeface.BOLD);
        b.setTextColor(color(primary ? R.color.on : R.color.fg));
        b.setBackground(shape(primary ? R.color.ac : R.color.card, primary ? R.color.ac : R.color.line, 24));
        b.setStateListAnimator(null);
        // Grows with its words, for narrow screens and large text.
        b.setMinHeight(dp(48));
        b.setMinimumHeight(dp(48));
        b.setPadding(dp(16), dp(10), dp(16), dp(10));
        b.setOnClickListener(new View.OnClickListener() {
            public void onClick(View v) {
                action.run();
            }
        });
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(-1, -2);
        lp.topMargin = dp(10);
        parent.addView(b, lp);
        return b;
    }

    private LinearLayout card() {
        LinearLayout c = new LinearLayout(this);
        c.setOrientation(LinearLayout.VERTICAL);
        c.setBackground(shape(R.color.card, R.color.line, 10));
        c.setPadding(dp(16), dp(14), dp(16), dp(14));
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(-1, -2);
        lp.topMargin = dp(14);
        root.addView(c, lp);
        return c;
    }

    private LinearLayout row(LinearLayout parent) {
        LinearLayout r = new LinearLayout(this);
        r.setOrientation(LinearLayout.HORIZONTAL);
        parent.addView(r, new LinearLayout.LayoutParams(-1, -2));
        return r;
    }

    private void chip(LinearLayout row, String label, boolean on, Runnable action) {
        Button b = button(row, label, on, action);
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(0, -2, 1);
        lp.topMargin = dp(8);
        lp.rightMargin = dp(6);
        b.setPadding(dp(4), dp(8), dp(4), dp(8));
        b.setMinWidth(0);
        b.setMinimumWidth(0);
        b.setLayoutParams(lp);
    }

    private void picture(LinearLayout parent, Bitmap bitmap, String description) {
        if (bitmap == null) return;
        ImageView img = new ImageView(this);
        img.setImageBitmap(bitmap);
        img.setAdjustViewBounds(true);
        img.setMaxHeight(getResources().getDisplayMetrics().heightPixels / 2);
        img.setContentDescription(description);
        parent.addView(img, new LinearLayout.LayoutParams(-1, -2));
    }

    private static BitmapFactory.Options sample(int by) {
        BitmapFactory.Options o = new BitmapFactory.Options();
        o.inSampleSize = by;
        return o;
    }

    private static String time(long ms) {
        return DateFormat.getDateTimeInstance().format(new Date(ms));
    }

    // ---- sections ----

    private void render() {
        // A video redraws itself; rebuilding the screen would stop it.
        if (playing || scanner != null) return;
        JSONObject p = Store.pairing(this);
        JSONArray incidents = Store.incidents(this);
        PowerManager pm = (PowerManager) getSystemService(POWER_SERVICE);
        boolean restricted = !pm.isIgnoringBatteryOptimizations(getPackageName());
        boolean muted = Build.VERSION.SDK_INT >= 33
                && checkSelfPermission("android.permission.POST_NOTIFICATIONS") != PackageManager.PERMISSION_GRANTED;
        boolean locked = locked();
        // Rebuild only when something visible changed, so scrolling is not disturbed.
        String key = NosySnooperService.startsAt + " " + pairing + (p != null) + NosySnooperService.connection + NosySnooperService.address + NosySnooperService.computerState
                + Protocol.describe(NosySnooperService.computerState, NosySnooperService.startsAt, NosySnooperService.heardAt, System.currentTimeMillis())
                + NosySnooperService.ringing + NosySnooperService.testing + incidents.toString().hashCode() + restricted + muted + asking
                + section + viewing + at + filter + locked + Store.prefs(this).getInt("unseen", 0)
                + Store.own(this).getBoolean("app_lock", false) + Store.sound(this).exists() + Store.own(this).getBoolean("active_sound", true)
                + Store.prefs(this).getString("response", "") + Store.media(this).toString() + copies() + scanNote;
        if (key.equals(shown)) return;
        shown = key;
        root.removeAllViews();
        menuButton.setVisibility(locked ? View.INVISIBLE : View.VISIBLE);
        heading.setText(locked ? "NosySnooper" : viewing != null ? "Incident" : section);
        if (NosySnooperService.ringing) alarmBanner();
        if (locked) {
            lockScreen();
            return;
        }
        if (viewing != null) {
            detail();
        } else if ("Incidents".equals(section)) {
            incidents(incidents);
        } else if ("Settings".equals(section)) {
            settings(restricted, muted);
        } else if ("Help".equals(section)) {
            help();
        } else if ("About".equals(section)) {
            about();
        } else {
            home(p, incidents, restricted, muted);
        }
    }

    private void alarmBanner() {
        LinearLayout c = card();
        c.setBackground(shape(R.color.card, R.color.bad, 10));
        text(c, NosySnooperService.testing ? "Testing the alarm" : "The alarm is ringing", 17, R.color.bad, true);
        button(c, NosySnooperService.testing ? "Stop the test" : "Silence this phone", true, new Runnable() {
            public void run() {
                if (NosySnooperService.testing) {
                    NosySnooperService.start(MainActivity.this, NosySnooperService.STOP_ALARM);
                    toast("Test alarm stopped.");
                } else {
                    authenticate(AUTH_STOP);
                }
            }
        });
    }

    private void lockScreen() {
        logo();
        centred("NosySnooper is locked", 20, R.color.fg, true);
        centred("Use your phone's screen lock to open it.", 14, R.color.mut, false);
        button(root, "Unlock", true, new Runnable() {
            public void run() {
                authenticate(AUTH_OPEN);
            }
        });
    }

    private void logo() {
        ImageView icon = new ImageView(this);
        icon.setImageResource(R.drawable.icon);
        icon.setContentDescription("NosySnooper icon");
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(dp(84), dp(84));
        lp.gravity = Gravity.CENTER_HORIZONTAL;
        lp.topMargin = dp(12);
        root.addView(icon, lp);
    }

    private void centred(String s, int sp, int colorRes, boolean bold) {
        TextView t = text(root, s, sp, colorRes, bold);
        t.setGravity(Gravity.CENTER_HORIZONTAL);
        t.setLayoutParams(new LinearLayout.LayoutParams(-1, -2));
    }

    private void home(JSONObject p, JSONArray incidents, boolean restricted, boolean muted) {
        logo();
        centred("NosySnooper", 28, R.color.fg, true);
        centred("Catches the nosy ones.", 14, R.color.mut, false);
        if (pairing != null) {
            text(card(), pairing, 18, R.color.fg, false);
            return;
        }
        if (p == null) {
            pairScreen();
            return;
        }
        LinearLayout c = card();
        String state = NosySnooperService.computerState;
        text(c, "My computer", 12, R.color.mut, false);
        text(c, p.optString("name"), 20, R.color.fg, true);
        text(c, NosySnooperService.connection, 14, R.color.mut, false);
        if (!NosySnooperService.address.isEmpty()) text(c, NosySnooperService.address, 13, R.color.mut, false);
        if (!state.isEmpty()) text(c, "● " + Protocol.describe(state, NosySnooperService.startsAt, NosySnooperService.heardAt, System.currentTimeMillis()), 16, tint(state), true);
        final boolean armed = !state.isEmpty() && !"disarmed".equals(state) && !"off".equals(state);
        Button toggle = button(c, armed ? "Disarm protection" : "Arm protection", !armed, new Runnable() {
            public void run() {
                askPin(!armed);
            }
        });
        toggle.setEnabled(asking == null);
        if (asking != null) text(c, asking, 13, R.color.warn, false);
        button(c, "Unpair this phone", false, new Runnable() {
            public void run() {
                confirmUnpair();
            }
        }).setTextColor(color(R.color.bad));

        LinearLayout news = card();
        JSONObject last = incidents.optJSONObject(0);
        if (last == null) {
            text(news, "No incidents received.", 14, R.color.mut, false);
        } else {
            int unseen = Store.prefs(this).getInt("unseen", 0);
            text(news, unseen > 1 ? unseen + " new incidents" : unseen == 1 ? "New incident" : "Latest incident", 16,
                    unseen > 0 ? R.color.warn : R.color.fg, true);
            text(news, Store.label(last.optString("trigger")) + " at " + time(last.optLong("at_ms")) + ".", 14, R.color.fg, false);
            button(news, "View in Incidents", false, new Runnable() {
                public void run() {
                    go("Incidents");
                }
            });
        }
        response();
        warnings(restricted, muted);
    }

    private void warnings(boolean restricted, boolean muted) {
        if (muted) {
            LinearLayout c = card();
            text(c, "Notifications are off, so this phone cannot warn you.", 13, R.color.warn, false);
            button(c, "Open notification settings", false, new Runnable() {
                public void run() {
                    startActivity(new Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:" + getPackageName())));
                }
            });
        }
        if (restricted) {
            LinearLayout c = card();
            text(c, "Battery optimisation can delay alerts.", 13, R.color.warn, false);
            button(c, "Allow background delivery", false, new Runnable() {
                public void run() {
                    askedBattery = true;
                    startActivity(new Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, Uri.parse("package:" + getPackageName())));
                }
            });
        }
    }

    private void pairScreen() {
        centred("Not paired", 16, R.color.mut, false);
        LinearLayout c = card();
        text(c, "On your computer open NosySnooper, choose Devices, then Pair a phone. Tap Scan code and point this phone at the code.", 14, R.color.fg, false);
        final EditText link = new EditText(this);
        link.setHint("or paste the nosysnooper:// link");
        link.setTextColor(color(R.color.fg));
        link.setHintTextColor(color(R.color.mut));
        link.setTextSize(13);
        link.setSingleLine();
        c.addView(link);
        button(c, "Scan code", true, new Runnable() {
            public void run() {
                askToScan();
            }
        });
        button(c, "Pair with link", false, new Runnable() {
            public void run() {
                String typed = link.getText().toString().trim();
                if (typed.isEmpty()) message("Nothing to pair with", "Paste the nosysnooper:// link first, or scan the code.");
                else pair(typed);
            }
        });
        if (scanNote != null) text(c, scanNote, 13, R.color.warn, false);
    }

    /** The computer's "Response" box, as it stands now. */
    private void response() {
        JSONArray rows;
        try {
            rows = new JSONArray(Store.prefs(this).getString("response", "[]"));
        } catch (Exception e) {
            return;
        }
        if (rows.length() == 0) return;
        LinearLayout c = card();
        text(c, "Response", 17, R.color.fg, true);
        for (int i = 0; i < rows.length(); i++) {
            JSONArray pair = rows.optJSONArray(i);
            if (pair == null) continue;
            LinearLayout line = row(c);
            TextView k = text(line, pair.optString(0), 13, R.color.mut, false);
            k.setLayoutParams(new LinearLayout.LayoutParams(0, -2, 2));
            TextView v = text(line, pair.optString(1), 13, R.color.fg, false);
            v.setLayoutParams(new LinearLayout.LayoutParams(0, -2, 3));
        }
    }

    private void incidents(JSONArray incidents) {
        if (Store.prefs(this).getInt("unseen", 0) > 0) Store.prefs(this).edit().putInt("unseen", 0).apply();
        LinearLayout chips = row(root);
        for (final String f : new String[] {"All", "Photos", "Videos"}) {
            chip(chips, f, f.equals(filter), new Runnable() {
                public void run() {
                    filter = f;
                    render();
                }
            });
        }
        text(root, "Delete incidents on your computer. This phone then removes its copies.", 12, R.color.mut, false);
        JSONObject media = Store.media(this);
        int listed = 0;
        for (int i = 0; i < incidents.length(); i++) {
            JSONObject x = incidents.optJSONObject(i);
            if (x == null) continue;
            final String id = x.optString("id");
            JSONObject m = media.optJSONObject(id);
            String kind = m != null ? m.optString("media") : x.optString("media");
            if ("Photos".equals(filter) && !"photo".equals(kind) || "Videos".equals(filter) && !"video".equals(kind)) continue;
            listed++;
            LinearLayout card = card();
            File f = Store.photo(this, id);
            if (f.exists()) picture(card, BitmapFactory.decodeFile(f.getPath(), sample(2)), "Incident picture");
            text(card, Store.label(x.optString("trigger")), 16, R.color.fg, true);
            text(card, time(x.optLong("at_ms")), 13, R.color.mut, false);
            text(card, note(x, m), 13, R.color.mut, false);
            final Runnable open = new Runnable() {
                public void run() {
                    listAt = scroll.getScrollY();
                    viewing = id;
                    at = 0;
                    render();
                    toTop();
                }
            };
            card.setOnClickListener(new View.OnClickListener() {
                public void onClick(View v) {
                    open.run();
                }
            });
            button(card, "Open", false, open);
        }
        if (listed == 0) {
            text(root, incidents.length() == 0 ? "Nothing received yet." : "No incidents of this kind.", 14, R.color.mut, false);
        }
    }

    private String note(JSONObject x, JSONObject m) {
        if (m != null) {
            int n = m.optJSONArray("files").length(), here = 0;
            for (int i = 0; i < n; i++) if (Store.mediaFile(this, m, i).exists()) here++;
            String what = "video".equals(m.optString("media")) ? "Video, " + m.optInt("secs") + " s" + (n > 1 ? ", " + n + " parts" : "")
                    : n == 1 ? "1 picture" : n + " pictures in " + m.optInt("secs") + " s";
            String folder = ("video".equals(m.optString("media")) ? "Videos/" : "Photos/") + m.optString("folder");
            if (m.optString("folder").equals("Photos") || m.optString("folder").equals("Videos")) folder = m.optString("folder");
            return what + (here < n ? " (" + here + " of " + n + " received)" : "") + "\n" + folder;
        }
        JSONObject capture = x.optJSONObject("capture");
        return "diagnostic".equals(x.optString("kind")) ? x.optString("detail")
                : capture != null && "failed".equals(capture.optString("status")) ? "No photo or video: " + capture.optString("reason")
                : "video".equals(x.optString("media")) ? "Video recorded on the computer. Input: " + x.optString("detail")
                : "Input: " + x.optString("detail");
    }

    /** How many copies are on the phone, so the screen follows as they arrive. */
    private int copies() {
        if (viewing == null) return NosySnooperService.changes;
        String[] names = Store.mediaDir(this, viewing).list();
        return names == null ? 0 : names.length;
    }

    private JSONObject incident(String id) {
        JSONArray all = Store.incidents(this);
        for (int i = 0; i < all.length(); i++) {
            JSONObject o = all.optJSONObject(i);
            if (o != null && id.equals(o.optString("id"))) return o;
        }
        return null;
    }

    private void back() {
        playing = false;
        viewing = null;
        render();
        scroll.post(new Runnable() {
            public void run() {
                scroll.scrollTo(0, listAt);
            }
        });
    }

    /** One incident, with its pictures or video in the order they were taken. */
    private void detail() {
        button(root, "‹ Back to all incidents", false, new Runnable() {
            public void run() {
                back();
            }
        });
        final JSONObject x = incident(viewing);
        final JSONObject m = Store.media(this).optJSONObject(viewing);
        if (x == null && m == null) {
            text(root, "This incident was removed.", 14, R.color.mut, false);
            return;
        }
        if (x != null) {
            text(root, Store.label(x.optString("trigger")), 20, R.color.fg, true);
            text(root, time(x.optLong("at_ms")), 13, R.color.mut, false);
        }
        text(root, note(x == null ? new JSONObject() : x, m), 14, R.color.fg, false);
        if (m == null) {
            File still = Store.photo(this, viewing);
            if (still.exists()) picture(card(), BitmapFactory.decodeFile(still.getPath()), "Incident picture");
            return;
        }
        final int count = m.optJSONArray("files").length();
        at = Math.max(0, Math.min(at, count - 1));
        final boolean video = "video".equals(m.optString("media"));
        final File file = Store.mediaFile(this, m, at);
        LinearLayout c = card();
        final ImageView view = new ImageView(this);
        view.setAdjustViewBounds(true);
        view.setMinimumHeight(dp(160));
        view.setMaxHeight(getResources().getDisplayMetrics().heightPixels * 3 / 5);
        view.setContentDescription(video ? "Video" : "Picture " + (at + 1) + " of " + count);
        c.addView(view, new LinearLayout.LayoutParams(-1, -2));
        swipe(view, count);
        if (!file.exists()) {
            text(c, "Still to arrive. Stay on the same network as the computer.", 13, R.color.warn, false);
        } else if (video) {
            show(view, file, 0);
            button(c, "Play", true, new Runnable() {
                public void run() {
                    play(view, file);
                }
            });
        } else {
            view.setImageBitmap(BitmapFactory.decodeFile(file.getPath()));
        }
        text(c, (video ? "Part " : "") + (at + 1) + " of " + count + ": " + file.getName(), 13, R.color.mut, false);
        if (count > 1) {
            LinearLayout arrows = row(c);
            chip(arrows, "‹ Previous", false, new Runnable() {
                public void run() {
                    step(-1, count);
                }
            });
            chip(arrows, "Next ›", false, new Runnable() {
                public void run() {
                    step(1, count);
                }
            });
        }
    }

    private void settings(boolean restricted, boolean muted) {
        LinearLayout lock = card();
        Switch s = new Switch(this);
        s.setText("App lock");
        s.setTextSize(16);
        s.setTextColor(color(R.color.fg));
        s.setTypeface(Typeface.MONOSPACE, Typeface.BOLD);
        s.setMinHeight(dp(48));
        s.setChecked(Store.own(this).getBoolean("app_lock", false));
        s.setOnCheckedChangeListener(new CompoundButton.OnCheckedChangeListener() {
            public void onCheckedChanged(CompoundButton b, boolean on) {
                setAppLock(on);
            }
        });
        lock.addView(s, new LinearLayout.LayoutParams(-1, -2));
        text(lock, "Ask for your phone's screen lock to open NosySnooper. Its pictures then stay out of notifications too.", 13, R.color.mut, false);

        LinearLayout cue = card();
        Switch active = new Switch(this);
        active.setText("Sound when protection starts");
        active.setTextSize(16);
        active.setTextColor(color(R.color.fg));
        active.setTypeface(Typeface.MONOSPACE, Typeface.BOLD);
        active.setMinHeight(dp(48));
        active.setChecked(Store.own(this).getBoolean("active_sound", true));
        active.setOnCheckedChangeListener(new CompoundButton.OnCheckedChangeListener() {
            public void onCheckedChanged(CompoundButton b, boolean on) {
                Store.own(MainActivity.this).edit().putBoolean("active_sound", on).apply();
            }
        });
        cue.addView(active, new LinearLayout.LayoutParams(-1, -2));
        text(cue, "A short alarm on this phone when your computer's protection becomes active. It does not change the computer's sound.", 13, R.color.mut, false);

        LinearLayout alarm = card();
        text(alarm, "Alarm on this phone", 16, R.color.fg, true);
        text(alarm, Store.sound(this).exists() ? "Uses the same sound as your computer."
                : "Uses this phone's alarm tone until the computer's sound is copied over your local network.", 13, R.color.mut, false);
        text(alarm, "It always rings at full alarm volume, and your volume is put back afterwards. Whether it rings is chosen on the computer, under Protection.", 13, R.color.mut, false);
        if (!NosySnooperService.ringing) {
            button(alarm, "Test the alarm", false, new Runnable() {
                public void run() {
                    if (Store.pairing(MainActivity.this) == null) {
                        message("Not paired", "Pair this phone with your computer first.");
                        return;
                    }
                    NosySnooperService.start(MainActivity.this, NosySnooperService.TEST_ALARM);
                }
            });
        } else if (NosySnooperService.testing) {
            Button stop = button(alarm, "Stop test", false, new Runnable() {
                public void run() {
                    NosySnooperService.start(MainActivity.this, NosySnooperService.STOP_ALARM);
                    toast("Test alarm stopped.");
                }
            });
            stop.setTextColor(color(R.color.bad));
            stop.setBackground(shape(R.color.card, R.color.bad, 24));
        }
        warnings(restricted, muted);
        if (!restricted && !muted) text(card(), "Notifications and background delivery are allowed.", 13, R.color.ok, false);
    }

    private void setAppLock(boolean on) {
        KeyguardManager k = (KeyguardManager) getSystemService(KEYGUARD_SERVICE);
        if (on && !k.isDeviceSecure()) {
            message("App lock was not turned on", "Set a screen lock (PIN, pattern, password or fingerprint) on this phone first.");
        } else if (on) {
            unlocked = true;
            Store.own(this).edit().putBoolean("app_lock", true).apply();
            secure();
            toast("App lock is on.");
        } else {
            authenticate(AUTH_LOCK_OFF);
        }
        shown = "";
        render();
    }

    private void help() {
        topic("Pair this phone", "1. On the computer, open Devices and press Pair a phone.\n2. Here, tap Scan code.\n3. Check that both show the same six digits.\n4. Approve on the computer.");
        topic("Arm and disarm", "Use the button under My computer on Home. Enter the PIN you set on the computer. The line under the title shows whether protection is on, and counts down during the grace period.");
        topic("Sounds", "Sound when protection starts (in Settings) is a short alarm on this phone only.\nThe intrusion alarm follows the computer: Protection, Alarm on paired phones. Turning it off there also stops a ringing phone.");
        topic("What raises an alert", "Keyboard, mouse and touch. Lid, charger, ports and cables, network. A covered camera. Each can be chosen on the computer. An alert is also sent if protection is stopped on the computer while armed.");
        topic("Pictures and video", "They arrive when Send media live to phones is on and both are on the same network. This app only shows them. Delete them on the computer.");
        topic("Silence the alarm", "Press the button on the alarm and unlock your phone. Disarming on the computer also stops it. Do Not Disturb set to total silence blocks all alarms.");
        topic("Lost contact", "If an armed computer cannot be heard for two minutes, this phone says so. It may have lost the network, slept or been switched off.");
        topic("Keep alerts coming", "Allow notifications and background delivery for NosySnooper in Settings.");
        topic("Not connecting", "Check that both are on the same network and NosySnooper is running on the computer. If the computer's address changed, unpair and pair again.");
    }

    private void topic(String title, String body) {
        LinearLayout c = card();
        text(c, title, 16, R.color.fg, true);
        text(c, body, 14, R.color.mut, false);
    }

    private void about() {
        logo();
        centred("NosySnooper " + version(), 18, R.color.fg, true);
        centred("Catches the nosy ones.", 14, R.color.mut, false);
        centred("Built by Khavish Auckaloo. Apache License 2.0.", 13, R.color.mut, false);
        LinearLayout c = card();
        text(c, "Reads QR codes with ZXing, under the Apache License 2.0.", 13, R.color.mut, false);
    }

    // ---- looking at pictures and video ----

    private void step(int by, int count) {
        playing = false;
        at = Math.max(0, Math.min(count - 1, at + by));
        render();
    }

    private void swipe(View view, final int count) {
        final float[] from = new float[1];
        view.setOnTouchListener(new View.OnTouchListener() {
            public boolean onTouch(View v, MotionEvent e) {
                if (e.getAction() == MotionEvent.ACTION_DOWN) {
                    from[0] = e.getX();
                    v.getParent().requestDisallowInterceptTouchEvent(true);
                } else if (e.getAction() == MotionEvent.ACTION_UP) {
                    float moved = e.getX() - from[0];
                    if (Math.abs(moved) > dp(40)) step(moved < 0 ? 1 : -1, count);
                }
                return true;
            }
        });
    }

    private void show(ImageView view, File file, int frame) {
        try {
            Avi avi = Avi.open(file.getPath());
            RandomAccessFile f = new RandomAccessFile(file, "r");
            try {
                byte[] jpeg = avi.frame(f, frame);
                view.setImageBitmap(BitmapFactory.decodeByteArray(jpeg, 0, jpeg.length));
            } finally {
                f.close();
            }
        } catch (Exception e) {
            view.setContentDescription("This video cannot be shown");
        }
    }

    private void play(final ImageView view, final File file) {
        if (playing) return;
        playing = true;
        new Thread(new Runnable() {
            public void run() {
                try {
                    Avi avi = Avi.open(file.getPath());
                    RandomAccessFile f = new RandomAccessFile(file, "r");
                    try {
                        for (int n = 0; n < avi.frames.size() && playing; n++) {
                            byte[] jpeg = avi.frame(f, n);
                            final Bitmap picture = BitmapFactory.decodeByteArray(jpeg, 0, jpeg.length);
                            runOnUiThread(new Runnable() {
                                public void run() {
                                    view.setImageBitmap(picture);
                                }
                            });
                            Thread.sleep(avi.frameMs);
                        }
                    } finally {
                        f.close();
                    }
                } catch (Exception e) {
                    // A damaged or deleted file simply stops.
                }
                playing = false;
            }
        }).start();
    }

    private void askToScan() {
        scanNote = null;
        if (checkSelfPermission("android.permission.CAMERA") == PackageManager.PERMISSION_GRANTED) {
            startScan();
        } else {
            requestPermissions(new String[] {"android.permission.CAMERA"}, ASK_CAMERA);
        }
    }

    @Override
    public void onRequestPermissionsResult(int code, String[] permissions, int[] results) {
        if (code != ASK_CAMERA || results.length == 0) return;
        if (results[0] == PackageManager.PERMISSION_GRANTED) {
            startScan();
            return;
        }
        scanNote = "The camera was not allowed. Allow it in Android settings, under Apps, NosySnooper, "
                + "Permissions, or paste the link instead.";
        render();
    }

    private void startScan() {
        final TextView[] hint = new TextView[1];
        Scanner s = new Scanner(this, new Scanner.Listener() {
            public void found(String code) {
                try {
                    Protocol.parsePairing(code);
                } catch (Exception e) {
                    hint[0].setText("That code is not a NosySnooper pairing code.");
                    return;
                }
                stopScan();
                pair(code);
            }

            public void failed() {
                cameraFailed();
            }
        });
        if (!s.open()) {
            cameraFailed();
            return;
        }
        scanner = s;
        closeMenu();
        menuButton.setVisibility(View.GONE);
        // Turning the phone would rebuild the screen and close the camera.
        setRequestedOrientation(ActivityInfo.SCREEN_ORIENTATION_LOCKED);
        root.removeAllViews();
        text(root, "Scan code", 24, R.color.fg, true);
        hint[0] = text(root, "Point at the code on your computer. Tap the picture to focus.", 14, R.color.mut, false);
        int wide = Math.min(getResources().getDisplayMetrics().widthPixels, dp(620)) - dp(40);
        int high = Math.round(wide * s.shape());
        int most = getResources().getDisplayMetrics().heightPixels * 3 / 5;
        if (high > most) {
            high = most;
            wide = Math.round(high / s.shape());
        }
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(wide, high);
        lp.gravity = Gravity.CENTER_HORIZONTAL;
        lp.topMargin = dp(12);
        root.addView(s.view, lp);
        button(root, "Cancel", false, new Runnable() {
            public void run() {
                stopScan();
                render();
            }
        });
        toTop();
    }

    private void cameraFailed() {
        stopScan();
        scanNote = "The camera could not be opened. Close other camera apps, or paste the link instead.";
        render();
    }

    private void stopScan() {
        if (scanner == null) return;
        scanner.close();
        scanner = null;
        menuButton.setVisibility(View.VISIBLE);
        shown = "";
        setRequestedOrientation(ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED);
    }

    @Override
    public void onBackPressed() {
        if (scanner != null) {
            stopScan();
            render();
        } else if (menuOpen) {
            closeMenu();
        } else if (viewing != null) {
            back();
        } else if (!"Home".equals(section)) {
            go("Home");
        } else {
            super.onBackPressed();
        }
    }

    // ---- arm and disarm ----

    private void askPin(final boolean arm) {
        final EditText pin = new EditText(this);
        pin.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_PASSWORD);
        pin.setHint("NosySnooper PIN");
        pin.setSingleLine();
        new AlertDialog.Builder(this)
                .setTitle(arm ? "Arm protection?" : "Disarm protection?")
                .setMessage("Enter the PIN set on your computer.")
                .setView(withStatus(pin))
                .setPositiveButton(arm ? "Arm" : "Disarm", new DialogInterface.OnClickListener() {
                    public void onClick(DialogInterface d, int w) {
                        protect(arm, pin.getText().toString());
                    }
                })
                .setNegativeButton("Cancel", null)
                .show()
                .setOnDismissListener(new DialogInterface.OnDismissListener() {
                    public void onDismiss(DialogInterface d) {
                        dialogStatus = null;
                    }
                });
    }

    /** The PIN box with the computer's live status above it. */
    private View withStatus(EditText pin) {
        LinearLayout box = new LinearLayout(this);
        box.setOrientation(LinearLayout.VERTICAL);
        box.setPadding(dp(20), 0, dp(20), 0);
        dialogStatus = text(box, "", 14, R.color.mut, true);
        showState(dialogStatus);
        box.addView(pin);
        return box;
    }

    private void asking(final String text, final String title, final String message) {
        runOnUiThread(new Runnable() {
            public void run() {
                asking = text;
                render();
                if (title != null && !isFinishing()) {
                    new AlertDialog.Builder(MainActivity.this).setTitle(title).setMessage(message).setPositiveButton("OK", null).show();
                }
            }
        });
    }

    /** Sends the request over the local network, or else through the relay, and reports only what the computer answered. */
    private void protect(final boolean arm, final String pin) {
        final JSONObject p = Store.pairing(this);
        if (p == null) return;
        if (pin.isEmpty()) {
            message(arm ? "Not armed" : "Not disarmed", "Enter the PIN set on your computer.");
            return;
        }
        asking(arm ? "Arming…" : "Disarming…", null, null);
        final String failed = arm ? "Not armed" : "Not disarmed";
        new Thread(new Runnable() {
            public void run() {
                try {
                    JSONObject reply = null;
                    for (String host : p.getString("hosts").split(",")) {
                        try {
                            JSONObject body = new JSONObject().put("arm", arm).put("pin", pin);
                            reply = new JSONObject(new String(Protocol.lan(host, p.getInt("port"), p.getString("fingerprint"),
                                    p.getString("token"), "POST", "/v1/protect", body, 35000), "UTF-8"));
                            break;
                        } catch (Protocol.HttpError e) {
                            throw new Exception(e.status == 401 ? "This phone was removed on the computer." : "The computer refused the request.");
                        } catch (java.io.IOException tryNext) {
                            // Another address, or the relay.
                        }
                    }
                    if (reply == null) reply = throughRelay(p, arm, pin);
                    if (reply.optBoolean("ok")) {
                        // How long the countdown is comes with the computer's next answer.
                        NosySnooperService.startsAt = 0;
                        NosySnooperService.computerState = arm ? "arming" : "disarmed";
                        NosySnooperService.heardAt = System.currentTimeMillis();
                        asking(null, null, null);
                        toast(arm ? "Protection armed." : "Protection is inactive.");
                        runOnUiThread(new Runnable() {
                            public void run() {
                                NosySnooperService.start(MainActivity.this, null);
                            }
                        });
                    } else {
                        asking(null, failed, reply.optString("error", "The computer did not say why."));
                    }
                } catch (Exception e) {
                    asking(null, failed, e.getMessage());
                }
            }
        }).start();
    }

    private JSONObject throughRelay(JSONObject p, boolean arm, String pin) throws Exception {
        JSONObject relay = p.optJSONObject("relay");
        if (relay == null) throw new Exception("The computer cannot be reached, and no relay is set up.");
        String channel = relay.getString("channel"), read = relay.getString("read"), url = relay.getString("url");
        String secret = relay.isNull("secret") ? null : relay.getString("secret");
        byte[] key = Base64.decode(relay.getString("key"), Base64.DEFAULT);
        long sent = System.currentTimeMillis();
        Protocol.relay(url, secret, read, "POST", "/c/" + channel + "/up",
                Base64.encodeToString(Protocol.protectCommand(key, channel, arm, pin, sent), Base64.NO_WRAP));
        for (int n = 0; n < 20; n++) {
            Thread.sleep(2000);
            JSONObject state = new JSONObject(new String(Protocol.relay(url, secret, read, "GET", "/c/" + channel + "/state", null), "UTF-8"));
            if (state.isNull("data")) continue;
            JSONObject now = Protocol.relayState(Base64.decode(state.getString("data"), Base64.DEFAULT), key, channel, 0);
            JSONObject reply = now == null ? null : now.optJSONObject("reply");
            if (reply != null && reply.optLong("to") == sent) return reply;
        }
        throw new Exception("The computer has not answered through the relay. Check the state above before relying on it.");
    }

    // ---- screen lock and unpairing ----

    /** Asks for the screen lock, so whoever picks the phone up cannot act as you. */
    private void authenticate(int what) {
        KeyguardManager k = (KeyguardManager) getSystemService(KEYGUARD_SERVICE);
        Intent i = k.isDeviceSecure() ? k.createConfirmDeviceCredentialIntent("NosySnooper", "Confirm it is you") : null;
        if (i == null) authorised(what);
        else startActivityForResult(i, what);
    }

    @Override
    protected void onActivityResult(int request, int result, Intent data) {
        shown = "";
        if (result == RESULT_OK) {
            authorised(request);
        } else if (request == AUTH_LOCK_OFF) {
            toast("App lock is still on.");
        } else if (request == AUTH_STOP) {
            toast("The alarm was not silenced.");
        } else if (request == AUTH_UNPAIR) {
            toast("This phone is still paired.");
        } else if (request == AUTH_OPEN) {
            toast("NosySnooper is still locked.");
        }
    }

    private void confirmUnpair() {
        new AlertDialog.Builder(this)
                .setTitle("Unpair this phone?")
                .setMessage("It stops receiving alerts, and the incidents and pictures on this phone are deleted. Those on the computer are kept.")
                .setPositiveButton("Unpair", new DialogInterface.OnClickListener() {
                    public void onClick(DialogInterface d, int w) {
                        authenticate(AUTH_UNPAIR);
                    }
                })
                .setNegativeButton("Cancel", null)
                .show();
    }

    private void authorised(int what) {
        // Having just proved who they are, the owner is not asked twice.
        unlocked = true;
        shown = "";
        if (what == AUTH_OPEN) {
            prompting = false;
            handle(getIntent());
        } else if (what == AUTH_STOP) {
            NosySnooperService.start(this, NosySnooperService.STOP_ALARM);
            toast("The alarm on this phone is silenced.");
        } else if (what == AUTH_LOCK_OFF) {
            Store.own(this).edit().putBoolean("app_lock", false).apply();
            secure();
            toast("App lock is off.");
        } else {
            stopService(new Intent(this, NosySnooperService.class));
            Store.unpair(this);
            NosySnooperService.computerState = "";
            NosySnooperService.address = "";
            NosySnooperService.connection = "Connecting…";
            lastConnection = "";
            message("Unpaired", "This phone no longer receives anything. Also remove it on the computer, under Devices.");
        }
        render();
    }
}
