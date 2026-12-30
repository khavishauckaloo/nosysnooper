package io.github.khavishauckaloo.nosysnooper;

import android.app.AlertDialog;
import android.app.admin.DevicePolicyManager;
import android.content.DialogInterface;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.graphics.Bitmap;
import android.graphics.Typeface;
import android.os.Build;
import android.text.InputType;
import android.view.View;
import android.widget.Button;
import android.widget.CompoundButton;
import android.widget.EditText;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.MediaController;
import android.widget.Switch;
import android.widget.TextView;
import android.widget.VideoView;
import java.io.File;
import org.json.JSONArray;
import org.json.JSONObject;

/** The parts of the app about this phone's own protection. */
final class GuardPages {
    private static final int CAMERA_THEN_ARM = 20, CAMERA = 21, BLUETOOTH = 22, ADMIN = 23;
    private static final String BLUETOOTH_CONNECT = "android.permission.BLUETOOTH_CONNECT", CAMERA_PERMISSION = "android.permission.CAMERA";
    private final MainActivity a;
    private String filter = "All";
    private boolean trying;

    GuardPages(MainActivity a) {
        this.a = a;
    }

    private Guard guard() {
        return GuardService.guard(a);
    }

    private Records records() {
        return GuardService.records(a);
    }

    /** Whatever these parts show, so the screen is redrawn when it changes and not otherwise. */
    String key() {
        Guard g = guard();
        return " " + g.line() + records().version() + g.rules().save() + GuardService.testing + GuardService.pinSet(a) + Finger.on(a) + NosySnooperService.shared
                + filter + trying + camera() + AdminReceiver.allowed(a);
    }

    private boolean camera() {
        return a.checkSelfPermission(CAMERA_PERMISSION) == PackageManager.PERMISSION_GRANTED;
    }

    int unseen() {
        JSONArray all = records().all();
        long seen = Store.own(a).getLong("guard_seen", 0);
        int n = 0;
        for (int i = 0; i < all.length(); i++) if (all.optJSONObject(i).optLong("at_ms") > seen) n++;
        return n;
    }

    // ---- turning it on and off ----

    void banner() {
        if (guard().state() != Guard.State.ALARM) return;
        LinearLayout c = a.card();
        c.setBackground(a.shape(R.color.card, R.color.bad, 10));
        a.text(c, guard().line(), 17, R.color.bad, true);
        a.button(c, Finger.on(a) ? "Stop the alarm" : "Enter PIN to stop", true, new Runnable() {
            public void run() {
                open();
            }
        });
    }

    private void open() {
        a.startActivity(new Intent(a, GuardActivity.class));
    }

    void home() {
        LinearLayout c = a.card();
        a.text(c, "This phone", 12, R.color.mut, false);
        a.text(c, Build.MODEL, 20, R.color.fg, true);
        state(c);
        int unseen = unseen();
        if (unseen > 0) a.text(c, unseen == 1 ? "1 new phone incident" : unseen + " new phone incidents", 14, R.color.warn, true);
        a.button(c, "Phone incidents", false, new Runnable() {
            public void run() {
                a.go("Phone incidents");
            }
        });
        a.button(c, "Change what sets it off", false, new Runnable() {
            public void run() {
                a.go("Phone protection");
            }
        });
    }

    private void state(LinearLayout c) {
        Guard.State s = guard().state();
        a.text(c, "● " + guard().line(), 16, s == Guard.State.ON ? R.color.ok : s == Guard.State.STARTING ? R.color.warn : s == Guard.State.ALARM ? R.color.bad : R.color.mut, true);
        final boolean off = s == Guard.State.OFF;
        if (off) a.text(c, "Sounds the alarm when this phone is moved, unplugged or used.", 13, R.color.mut, false);
        if (Store.prefs(a).contains("pairing") && !NosySnooperService.shared.isEmpty()) a.text(c, NosySnooperService.shared, 13, R.color.warn, false);
        a.button(c, off ? "Protect this phone" : Finger.on(a) ? "Turn off" : "Turn off with PIN", off, new Runnable() {
            public void run() {
                if (off) start();
                else open();
            }
        });
    }

    private void start() {
        String problem = guard().rules().problem();
        if (problem != null) {
            a.message("Not protected", problem);
        } else if (!GuardService.pinSet(a)) {
            a.newPin(new Runnable() {
                public void run() {
                    start();
                }
            });
        } else if (!"off".equals(guard().rules().capture) && !camera()) {
            a.requestPermissions(new String[] {CAMERA_PERMISSION}, CAMERA_THEN_ARM);
        } else {
            arm();
        }
    }

    private void arm() {
        String no = GuardService.arm(a);
        if (no != null) {
            a.message("Not protected", no);
            return;
        }
        Rules r = guard().rules();
        if (!"off".equals(r.capture) && !camera()) a.toast("Protection is on, without pictures: the camera was not allowed.");
        else if (r.on(Rules.Trigger.WRONG_LOCK) && !AdminReceiver.allowed(a)) a.toast("Protection is on. Wrong screen lock attempts are not noticed: Android did not allow it.");
        else a.toast(r.grace == 0 ? "This phone is protected." : "Put the phone down. Protection starts in " + r.grace + " s.");
        open();
    }

    /** Whether the answer was to a question asked here. */
    boolean permission(int code, int[] results) {
        boolean yes = results.length > 0 && results[0] == PackageManager.PERMISSION_GRANTED;
        if (code == CAMERA_THEN_ARM) {
            // Everything else still works without pictures.
            arm();
        } else if (code == CAMERA) {
            if (yes) a.toast("The camera is allowed.");
            else a.message("The camera was not allowed", "Allow it in Android settings, under Apps, NosySnooper, Permissions.");
        } else if (code == BLUETOOTH) {
            if (yes) put(Rules.Trigger.BLUETOOTH, true);
            else a.message("Not turned on", "Android calls this permission Nearby devices. Without it the app cannot see Bluetooth connections end.");
        } else {
            return false;
        }
        redraw();
        return true;
    }

    boolean result(int code) {
        if (code != ADMIN) return false;
        if (AdminReceiver.allowed(a)) put(Rules.Trigger.WRONG_LOCK, true);
        else a.message("Not turned on", "Android needs your permission to tell NosySnooper about wrong attempts.");
        redraw();
        return true;
    }

    private void redraw() {
        a.shown = "";
        a.render();
    }

    // ---- choices ----

    private Rules copy() {
        return new Rules(guard().rules().save());
    }

    /** Saves at once, and says so. */
    private void save(Rules r) {
        String no = guard().change(r);
        if (no != null) {
            a.message("Not saved", no);
        } else {
            GuardService.save(a, "guard_rules", r.save());
            a.toast("Saved.");
        }
        redraw();
    }

    private void put(Rules.Trigger t, boolean on) {
        Rules r = copy();
        r.set(t, on);
        save(r);
    }

    private void choose(final Rules.Trigger t, boolean on) {
        if (on && t == Rules.Trigger.BLUETOOTH && Build.VERSION.SDK_INT >= 31 && a.checkSelfPermission(BLUETOOTH_CONNECT) != PackageManager.PERMISSION_GRANTED) {
            a.requestPermissions(new String[] {BLUETOOTH_CONNECT}, BLUETOOTH);
        } else if (on && t == Rules.Trigger.WRONG_LOCK && !AdminReceiver.allowed(a)) {
            a.startActivityForResult(new Intent(DevicePolicyManager.ACTION_ADD_DEVICE_ADMIN)
                    .putExtra(DevicePolicyManager.EXTRA_DEVICE_ADMIN, AdminReceiver.name(a))
                    .putExtra(DevicePolicyManager.EXTRA_ADD_EXPLANATION, "Used only to notice wrong attempts at your screen lock. Turn this option off before uninstalling NosySnooper."), ADMIN);
        } else {
            if (!on && t == Rules.Trigger.WRONG_LOCK) AdminReceiver.giveUp(a);
            put(t, on);
        }
        redraw();
    }

    private Switch toggle(LinearLayout c, String label, String hint, boolean on, boolean enabled, final Runnable flip) {
        Switch s = new Switch(a);
        s.setText(label);
        s.setTextSize(15);
        s.setTextColor(a.color(enabled ? R.color.fg : R.color.mut));
        s.setTypeface(Typeface.MONOSPACE);
        s.setMinHeight(a.dp(48));
        s.setChecked(on);
        s.setEnabled(enabled);
        s.setOnCheckedChangeListener(new CompoundButton.OnCheckedChangeListener() {
            public void onCheckedChanged(CompoundButton b, boolean now) {
                flip.run();
            }
        });
        c.addView(s, new LinearLayout.LayoutParams(-1, -2));
        if (hint != null) a.text(c, hint, 12, R.color.mut, false);
        return s;
    }

    private interface Number {
        void set(Rules r, int value);
    }

    /** A value, and a dialog that takes whole numbers within limits only. */
    private void number(LinearLayout c, final String label, final String hint, String shown, final int now, final int min, final int max, boolean enabled, final Number set) {
        a.text(c, label + ": " + shown, 15, R.color.fg, false);
        Button b = a.button(c, "Change", false, new Runnable() {
            public void run() {
                LinearLayout box = a.box();
                final EditText e = new EditText(a);
                e.setInputType(InputType.TYPE_CLASS_NUMBER);
                e.setText(String.valueOf(now));
                e.setSelectAllOnFocus(true);
                box.addView(e, new LinearLayout.LayoutParams(-1, -2));
                a.ask(label, hint, box, "Save", new Screen.Check() {
                    public String wrong() {
                        String no = Rules.wrongNumber(e.getText().toString(), min, max);
                        if (no != null) return no;
                        Rules r = copy();
                        set.set(r, Integer.parseInt(e.getText().toString().trim()));
                        save(r);
                        return null;
                    }
                });
            }
        });
        b.setEnabled(enabled);
        b.setContentDescription("Change " + label);
    }

    private interface Choice {
        void set(Rules r, String value);
    }

    private void choices(LinearLayout c, String label, String[][] options, String now, boolean enabled, final Choice set) {
        if (label != null) a.text(c, label, 15, R.color.fg, false);
        LinearLayout row = a.row(c);
        for (final String[] o : options) {
            a.chip(row, o[1], o[0].equals(now), new Runnable() {
                public void run() {
                    Rules r = copy();
                    set.set(r, o[0]);
                    save(r);
                }
            });
            row.getChildAt(row.getChildCount() - 1).setEnabled(enabled);
        }
    }

    private void heading(String s) {
        a.text(a.root, s, 17, R.color.fg, true).setPadding(0, a.dp(20), 0, 0);
    }

    void protection() {
        final Rules r = guard().rules();
        final boolean off = guard().isOff();
        state(a.card());
        a.text(a.root, off ? "Changes are saved as you make them." : "Turn phone protection off to change these.", 13, off ? R.color.mut : R.color.warn, false);

        heading("What sets it off");
        group("Touch and movement", off, Rules.Trigger.VOLUME, Rules.Trigger.SCREEN, Rules.Trigger.UNLOCK, Rules.Trigger.TOUCH, Rules.Trigger.MOTION, Rules.Trigger.POCKET, Rules.Trigger.WRONG_LOCK);
        if (r.on(Rules.Trigger.MOTION)) {
            LinearLayout c = a.card();
            choices(c, "How easily movement counts", new String[][] {{"low", "Less"}, {"medium", "Normal"}, {"high", "More"}}, r.sensitivity, off, new Choice() {
                public void set(Rules n, String v) {
                    n.sensitivity = v;
                }
            });
        }
        group("Cables and cards", off, Rules.Trigger.CHARGER, Rules.Trigger.HEADPHONES, Rules.Trigger.USB, Rules.Trigger.SIM, Rules.Trigger.SD);
        group("Connections", off, Rules.Trigger.FLIGHT, Rules.Trigger.WIFI, Rules.Trigger.BLUETOOTH);

        heading("Time and alarm");
        LinearLayout time = a.card();
        number(time, "Time to put it down", "Seconds after you press Protect this phone. 0 starts at once.", r.grace == 0 ? "none" : r.grace + " s", r.grace, 0, Rules.MAX_GRACE, off, new Number() {
            public void set(Rules n, int v) {
                n.grace = v;
            }
        });
        toggle(time, "Alarm", "Rings at full volume until you enter your phone PIN.", r.alarm, off, new Runnable() {
            public void run() {
                Rules n = copy();
                n.alarm = !n.alarm;
                save(n);
            }
        });
        if (r.alarm) {
            number(time, "Time to enter your PIN first", "Seconds before the alarm sounds. 0 sounds at once. Pictures are never delayed.", r.delay == 0 ? "none" : r.delay + " s", r.delay, 0, Rules.MAX_DELAY, off, new Number() {
                public void set(Rules n, int v) {
                    n.delay = v;
                }
            });
        }
        if (off) {
            Button b = a.button(time, GuardService.testing ? "Stop alarm test" : "Test the alarm", false, new Runnable() {
                public void run() {
                    boolean on = !GuardService.testing;
                    GuardService.test(a, on);
                    a.toast(on ? "Testing the alarm. It stops by itself after 30 seconds." : "Test alarm stopped.");
                }
            });
            if (GuardService.testing) {
                b.setTextColor(a.color(R.color.bad));
                b.setBackground(a.shape(R.color.card, R.color.bad, 24));
            }
        }

        heading("Front camera");
        LinearLayout cam = a.card();
        if (!FrontCamera.present(a)) a.text(cam, "This phone has no front camera.", 13, R.color.warn, false);
        choices(cam, null, new String[][] {{"photo", "Photos"}, {"video", "Video"}, {"off", "Off"}}, r.capture, off, new Choice() {
            public void set(Rules n, String v) {
                n.capture = v;
            }
        });
        if (!"off".equals(r.capture)) {
            a.text(cam, "Works from the first thing noticed, with the screen on or off. Android shows its camera sign meanwhile. No sound is recorded.", 12, R.color.mut, false);
            if ("photo".equals(r.capture)) {
                number(cam, "Time between pictures", "Seconds, " + Rules.MIN_INTERVAL + " to " + Rules.MAX_INTERVAL + ".", r.interval + " s", r.interval, Rules.MIN_INTERVAL, Rules.MAX_INTERVAL, off, new Number() {
                    public void set(Rules n, int v) {
                        n.interval = v;
                    }
                });
                number(cam, "Number of pictures", "0 keeps going until protection is off.", r.count == 0 ? "until turned off" : String.valueOf(r.count), r.count, 0, Rules.MAX_COUNT, off, new Number() {
                    public void set(Rules n, int v) {
                        n.count = v;
                    }
                });
            }
            choices(cam, "Quality", new String[][] {{"low", "480p"}, {"medium", "720p"}, {"high", "1080p"}}, r.quality, off, new Choice() {
                public void set(Rules n, String v) {
                    n.quality = v;
                }
            });
            if (!camera()) {
                a.text(cam, "The camera is not allowed yet.", 13, R.color.warn, false);
                a.button(cam, "Allow the camera", false, new Runnable() {
                    public void run() {
                        a.requestPermissions(new String[] {CAMERA_PERMISSION}, CAMERA);
                    }
                });
            } else if (off) {
                a.button(cam, trying ? "Taking a picture…" : "Test the front camera", false, new Runnable() {
                    public void run() {
                        tryCamera();
                    }
                }).setEnabled(!trying);
            }
        }

        heading("Also");
        LinearLayout more = a.card();
        toggle(more, "Warn when the battery is low", "At 15% while protected and not charging.", r.battery, off, new Runnable() {
            public void run() {
                Rules n = copy();
                n.battery = !n.battery;
                save(n);
            }
        });
        toggle(more, "Tell my computer", "Your paired computer shows this phone's protection, and keeps a copy of its incidents, pictures and video.", r.share, off, new Runnable() {
            public void run() {
                Rules n = copy();
                n.share = !n.share;
                save(n);
            }
        });

        heading("Phone PIN");
        LinearLayout pin = a.card();
        a.text(pin, GuardService.pinSet(a) ? "A phone PIN is set." : "You choose one when you first protect this phone.", 13, R.color.mut, false);
        Button change = a.button(pin, GuardService.pinSet(a) ? "Change phone PIN" : "Create phone PIN", false, new Runnable() {
            public void run() {
                changePin();
            }
        });
        change.setEnabled(off);
        final boolean print = Finger.on(a);
        String missing = Finger.missing(a);
        toggle(pin, "Turn off with fingerprint", missing != null ? missing
                : "Any fingerprint added to this phone works. If one is added later, this switches off until you turn it on again. The PIN always works too.", print, off && (missing == null || print), new Runnable() {
            public void run() {
                if (print) {
                    Finger.off(a);
                    a.toast("Fingerprint is off. Use your phone PIN.");
                    redraw();
                } else {
                    useFinger();
                }
            }
        });
        a.button(pin, "Reset phone protection to defaults", false, new Runnable() {
            public void run() {
                new AlertDialog.Builder(a).setTitle("Reset to defaults?").setMessage("Every choice on this page goes back to how it was at first. The phone PIN and incidents are kept.")
                        .setPositiveButton("Reset", new DialogInterface.OnClickListener() {
                            public void onClick(DialogInterface d, int w) {
                                AdminReceiver.giveUp(a);
                                Finger.off(a);
                                save(new Rules(null));
                            }
                        }).setNegativeButton("Cancel", null).show();
            }
        }).setEnabled(off);
    }

    private void group(String name, boolean off, Rules.Trigger... list) {
        LinearLayout c = a.card();
        a.text(c, name, 13, R.color.mut, false);
        Rules r = guard().rules();
        for (final Rules.Trigger t : list) {
            final boolean on = r.on(t);
            String hint = GuardService.missing(a, t);
            if (hint == null) hint = hint(t);
            toggle(c, t.option, hint, on, off, new Runnable() {
                public void run() {
                    choose(t, !on);
                }
            });
        }
    }

    private static String hint(Rules.Trigger t) {
        switch (t) {
            case VOLUME:
                return "Some phones may miss presses while another app plays music.";
            case SCREEN:
                return "Calls do not count. A long press can still switch the phone off.";
            case TOUCH:
                return "While that screen is showing.";
            case POCKET:
                return "Only if the phone was covered when protection started.";
            case WRONG_LOCK:
                return "Android asks you to allow this.";
            case CHARGER:
                return "Only if it was plugged in.";
            case WIFI:
                return "After 10 seconds without Wi-Fi. It can also drop by itself.";
            case BLUETOOTH:
                return "A device disconnected, or Bluetooth turned off. It can also drop by itself.";
            default:
                return null;
        }
    }

    /** Needs the PIN first, then a fingerprint, so that only the owner turns it on. */
    private void useFinger() {
        redraw();
        if (!GuardService.pinSet(a)) {
            a.newPin(new Runnable() {
                public void run() {
                    tryFinger();
                }
            });
            return;
        }
        LinearLayout box = a.box();
        final EditText pin = a.secret(box, "Phone PIN");
        a.ask("Use your fingerprint?", "Enter your phone PIN first.", box, "Continue", new Screen.Check() {
            public String wrong() {
                String no = GuardService.check(a, pin.getText().toString(), false);
                if (no == null) tryFinger();
                return no;
            }
        });
    }

    private void tryFinger() {
        try {
            Finger.prepare();
        } catch (Exception e) {
            a.message("Fingerprint was not turned on", "Check that this phone has a screen lock and a fingerprint, then try again.");
            return;
        }
        Finger.ask(a, "Confirm your fingerprint", new Finger.Answer() {
            public void yes() {
                Finger.keep(a);
                a.toast("Fingerprint is on. Your phone PIN still works.");
                redraw();
            }

            public void no(String why) {
                Finger.off(a);
                if (why != null) a.message("Fingerprint was not turned on", why);
                else a.toast("Fingerprint was not turned on.");
                redraw();
            }
        });
    }

    private void changePin() {
        if (!GuardService.pinSet(a)) {
            a.newPin(null);
            return;
        }
        LinearLayout box = a.box();
        final EditText now = a.secret(box, "Current phone PIN or recovery code");
        a.ask("Change phone PIN", "Enter the current one first.", box, "Continue", new Screen.Check() {
            public String wrong() {
                String typed = now.getText().toString();
                // A recovery code is four groups of four.
                String no = GuardService.check(a, typed, typed.trim().matches("(?i)[A-Z0-9]{4}(-[A-Z0-9]{4}){3}"));
                if (no != null) return no;
                a.newPin(new Runnable() {
                    public void run() {
                        a.toast("Phone PIN changed.");
                    }
                });
                return null;
            }
        });
    }

    private void tryCamera() {
        trying = true;
        redraw();
        final Rules r = guard().rules();
        new Thread(new Runnable() {
            public void run() {
                Bitmap picture = null;
                String problem = null;
                File file = new File(a.getCacheDir(), "try.jpg");
                try {
                    FrontCamera.write(file, new FrontCamera(a, records(), new FrontCamera.Upright() {
                        public int degrees() {
                            return 0;
                        }
                    }).tryOut(r));
                    picture = FrontCamera.load(file, 800);
                } catch (Exception e) {
                    problem = "Close other camera apps and try again. " + (e.getMessage() == null ? "" : e.getMessage() + ".");
                }
                file.delete();
                final Bitmap got = picture;
                final String why = problem;
                a.runOnUiThread(new Runnable() {
                    public void run() {
                        trying = false;
                        redraw();
                        if (a.isFinishing()) return;
                        if (got == null) {
                            a.message("No picture", why == null ? "The picture could not be read." : why);
                            return;
                        }
                        ImageView v = new ImageView(a);
                        v.setImageBitmap(got);
                        v.setAdjustViewBounds(true);
                        new AlertDialog.Builder(a).setTitle("The front camera works").setMessage("This picture is not saved.").setView(v).setPositiveButton("OK", null).show();
                    }
                });
            }
        }).start();
    }

    // ---- incidents ----

    private static String label(JSONObject x) {
        for (Rules.Trigger t : Rules.Trigger.values()) if (t.id.equals(x.optString("trigger"))) return t.happened;
        String s = x.optString("trigger");
        return "phone_restarted".equals(s) ? "Phone restarted while protected" : "phone_interrupted".equals(s) ? "Protection interrupted"
                : "battery_low".equals(s) ? "Battery low" : s;
    }

    private static String evidence(JSONObject x) {
        int n = x.optJSONArray("files").length();
        String status = x.optJSONObject("capture").optString("status");
        if (n > 0) {
            String secs = Guard.duration(x.optLong("secs") * 1000);
            return "video".equals(x.optString("media")) ? "Video, " + secs + (n > 1 ? ", " + n + " parts" : "") + ("recording".equals(status) ? ", still recording" : "")
                    : n == 1 ? "1 picture" : n + " pictures in " + secs;
        }
        return "failed".equals(status) ? "No picture or video: " + x.optJSONObject("capture").optString("reason")
                : "pending".equals(status) ? "Using the front camera…" : "diagnostic".equals(x.optString("kind")) ? x.optString("detail") : "Front camera off";
    }

    void incidents() {
        JSONArray all = records().all();
        if (all.length() > 0 && all.optJSONObject(0).optLong("at_ms") > Store.own(a).getLong("guard_seen", 0)) {
            Store.own(a).edit().putLong("guard_seen", all.optJSONObject(0).optLong("at_ms")).apply();
        }
        LinearLayout chips = a.row(a.root);
        for (final String f : new String[] {"All", "Photos", "Videos"}) {
            a.chip(chips, f, f.equals(filter), new Runnable() {
                public void run() {
                    filter = f;
                    a.render();
                }
            });
        }
        a.text(a.root, "What happened to this phone while it was protected.", 12, R.color.mut, false);
        int listed = 0;
        for (int i = 0; i < all.length(); i++) {
            final JSONObject x = all.optJSONObject(i);
            final String id = x.optString("id");
            if ("Photos".equals(filter) && !"photo".equals(x.optString("media")) || "Videos".equals(filter) && !"video".equals(x.optString("media"))) continue;
            listed++;
            LinearLayout c = a.card();
            File thumb = records().thumb(id);
            if (thumb.exists()) a.picture(c, FrontCamera.load(thumb, 640), "Incident picture");
            a.text(c, label(x), 16, R.color.fg, true);
            a.text(c, MainActivity.time(x.optLong("at_ms")), 13, R.color.mut, false);
            a.text(c, evidence(x), 13, R.color.mut, false);
            a.button(c, "Open", false, new Runnable() {
                public void run() {
                    a.listAt = a.scroll.getScrollY();
                    a.viewing = id;
                    a.at = 0;
                    a.render();
                    a.toTop();
                }
            });
        }
        if (listed == 0) {
            a.text(a.root, all.length() == 0 ? "Nothing has happened to this phone." : "No incidents of this kind.", 14, R.color.mut, false);
        } else {
            erase(a.root, "Delete all phone incidents", all);
        }
    }

    void detail(final String id) {
        a.button(a.root, "‹ Back to phone incidents", false, new Runnable() {
            public void run() {
                a.back();
            }
        });
        final JSONObject x = records().get(id);
        if (x == null) {
            a.text(a.root, "This incident was deleted.", 14, R.color.mut, false);
            return;
        }
        a.text(a.root, label(x), 20, R.color.fg, true);
        a.text(a.root, MainActivity.time(x.optLong("at_ms")), 13, R.color.mut, false);
        a.text(a.root, evidence(x), 14, R.color.fg, false);
        if ("interaction".equals(x.optString("kind"))) a.text(a.root, "This records that something happened. It does not say who did it.", 12, R.color.mut, false);
        final int count = x.optJSONArray("files").length();
        if (count > 0) files(x, count);

        LinearLayout c = a.card();
        if (x.optLong("alarm_at_ms") > 0) line(c, "Alarm started", MainActivity.time(x.optLong("alarm_at_ms")));
        if (x.optLong("disarmed_at_ms") > 0) line(c, "Turned off", MainActivity.time(x.optLong("disarmed_at_ms")));
        JSONArray events = x.optJSONArray("events");
        for (int i = 0; i < events.length(); i++) {
            line(c, java.text.DateFormat.getTimeInstance(java.text.DateFormat.MEDIUM).format(new java.util.Date(events.optJSONObject(i).optLong("at_ms"))), events.optJSONObject(i).optString("what"));
        }
        int more = x.optInt("repeats") - events.length();
        if (more > 0) line(c, "More", more + (more == 1 ? " further event" : " further events"));
        JSONArray problems = x.optJSONArray("problems");
        for (int i = 0; i < problems.length(); i++) a.text(c, problems.optString(i), 13, R.color.bad, false);
        if (Store.prefs(a).contains("pairing") && guard().rules().share && x.optInt("told") >= 0) {
            int sent = x.optInt("sent");
            line(c, "On your computer", x.optInt("told") == 0 ? "Waiting to be sent" : count == 0 || sent >= count ? "Yes" : sent + " of " + count + " files");
        }
        erase(c, "Delete this incident", new JSONArray().put(x));
    }

    private void line(LinearLayout c, String k, String v) {
        LinearLayout row = a.row(c);
        a.text(row, k, 13, R.color.mut, false).setLayoutParams(new LinearLayout.LayoutParams(0, -2, 2));
        a.text(row, v, 13, R.color.fg, false).setLayoutParams(new LinearLayout.LayoutParams(0, -2, 3));
    }

    private void files(JSONObject x, final int count) {
        a.at = Math.max(0, Math.min(a.at, count - 1));
        final File file = records().file(x, a.at);
        boolean video = "video".equals(x.optString("media"));
        final LinearLayout c = a.card();
        final ImageView view = new ImageView(a);
        view.setAdjustViewBounds(true);
        view.setMaxHeight(a.getResources().getDisplayMetrics().heightPixels * 3 / 5);
        view.setContentDescription(video ? "Video, part " + (a.at + 1) + " of " + count : "Picture " + (a.at + 1) + " of " + count);
        c.addView(view, new LinearLayout.LayoutParams(-1, -2));
        a.swipe(view, count);
        view.setImageBitmap(video ? FrontCamera.frame(file) : FrontCamera.load(file, 1600));
        if (video) {
            a.button(c, "Play", true, new Runnable() {
                public void run() {
                    play(c, view, file);
                }
            });
        }
        a.text(c, (video ? "Part " : "") + (a.at + 1) + " of " + count, 13, R.color.mut, false);
        if (count > 1) {
            LinearLayout arrows = a.row(c);
            a.chip(arrows, "‹ Previous", false, new Runnable() {
                public void run() {
                    a.step(-1, count);
                }
            });
            a.chip(arrows, "Next ›", false, new Runnable() {
                public void run() {
                    a.step(1, count);
                }
            });
        }
    }

    private void play(LinearLayout c, ImageView still, File file) {
        if (a.playing) return;
        a.playing = true;
        final VideoView v = new VideoView(a);
        int at = c.indexOfChild(still);
        int high = Math.max(a.dp(200), still.getHeight());
        c.removeView(still);
        c.addView(v, at, new LinearLayout.LayoutParams(-1, high));
        v.setMediaController(new MediaController(a));
        v.setOnCompletionListener(new android.media.MediaPlayer.OnCompletionListener() {
            public void onCompletion(android.media.MediaPlayer m) {
                a.playing = false;
                redraw();
            }
        });
        v.setOnErrorListener(new android.media.MediaPlayer.OnErrorListener() {
            public boolean onError(android.media.MediaPlayer m, int what, int extra) {
                a.playing = false;
                a.toast("This video could not be played.");
                redraw();
                return true;
            }
        });
        v.setVideoPath(file.getPath());
        v.start();
    }

    private void erase(LinearLayout parent, String label, final JSONArray list) {
        Button b = a.button(parent, label, false, new Runnable() {
            public void run() {
                if (!guard().isOff()) {
                    a.message("Not deleted", "Turn phone protection off first.");
                    return;
                }
                LinearLayout box = a.box();
                final EditText pin = a.secret(box, "Phone PIN");
                a.ask("Delete from this phone?", "Pictures and video go too. Copies already on your computer are kept.", box, "Delete", new Screen.Check() {
                    public String wrong() {
                        String no = GuardService.check(a, pin.getText().toString(), false);
                        if (no != null) return no;
                        JSONArray ids = new JSONArray();
                        for (int i = 0; i < list.length(); i++) ids.put(list.optJSONObject(i).optString("id"));
                        int n = records().delete(ids);
                        a.viewing = null;
                        a.toast(n == 1 ? "Incident deleted." : n + " incidents deleted.");
                        redraw();
                        return null;
                    }
                });
            }
        });
        b.setTextColor(a.color(R.color.bad));
    }
}
