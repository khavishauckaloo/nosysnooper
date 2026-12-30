package io.github.khavishauckaloo.nosysnooper;

import android.content.Intent;
import android.graphics.Rect;
import android.os.Bundle;
import android.os.Handler;
import android.view.Gravity;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.View;
import android.view.WindowManager;
import android.view.inputmethod.EditorInfo;
import android.widget.Button;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;

/**
 * What is in front while this phone is protected, over the lock screen too: the
 * countdown, "Protected" and the alarm. It shows nothing else of the app, and
 * only the phone PIN leads out of it.
 */
public class GuardActivity extends Screen {
    private final Handler handler = new Handler();
    private TextView title, about, wrong;
    private EditText pin;
    private Button button, finger;
    private android.os.CancellationSignal question;
    /** The incident the fingerprint was asked for by itself, so that it is asked once. */
    private String asked;
    private View entry;
    private boolean entering;
    private Guard.State before;
    private final Runnable tick = new Runnable() {
        public void run() {
            show();
            handler.postDelayed(this, 200);
        }
    };

    @Override
    protected void onCreate(Bundle b) {
        super.onCreate(b);
        getWindow().addFlags(WindowManager.LayoutParams.FLAG_SHOW_WHEN_LOCKED | WindowManager.LayoutParams.FLAG_SECURE);
        ScrollView scroll = new ScrollView(this);
        scroll.setFillViewport(true);
        scroll.setBackgroundColor(color(R.color.bg));
        scroll.setFitsSystemWindows(true);
        root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setGravity(Gravity.CENTER);
        root.setPadding(dp(24), dp(24), dp(24), dp(24));
        scroll.addView(root);
        setContentView(scroll);
        logo();
        title = text(root, "", 26, R.color.fg, true);
        about = text(root, "", 15, R.color.mut, false);
        for (TextView t : new TextView[] {title, about}) {
            t.setGravity(Gravity.CENTER_HORIZONTAL);
            t.setLayoutParams(new LinearLayout.LayoutParams(-1, -2));
        }
        LinearLayout form = card();
        entry = form;
        pin = secret(form, "Phone PIN");
        pin.setImeOptions(EditorInfo.IME_ACTION_DONE);
        pin.setOnEditorActionListener(new TextView.OnEditorActionListener() {
            public boolean onEditorAction(TextView v, int action, KeyEvent e) {
                if (e == null || e.getAction() == KeyEvent.ACTION_DOWN) tryPin(pin.getText().toString(), false);
                return true;
            }
        });
        wrong = text(form, "", 13, R.color.bad, false);
        button = button(root, "Turn off with PIN", false, new Runnable() {
            public void run() {
                if (entering) {
                    tryPin(pin.getText().toString(), false);
                } else {
                    entering = true;
                    show();
                    if (Finger.on(GuardActivity.this)) fingerprint();
                    else pin.requestFocus();
                }
            }
        });
        finger = button(form, "Use fingerprint", false, new Runnable() {
            public void run() {
                fingerprint();
            }
        });
        button(form, "Forgot PIN?", false, new Runnable() {
            public void run() {
                forgot();
            }
        });
    }

    @Override
    protected void onResume() {
        super.onResume();
        handler.post(tick);
    }

    @Override
    protected void onPause() {
        super.onPause();
        handler.removeCallbacks(tick);
        if (question != null) question.cancel();
        question = null;
        entering = false;
        pin.setText("");
        wrong.setText("");
    }

    private void show() {
        Guard g = GuardService.guard(this);
        Guard.State s = g.state();
        if (s == Guard.State.OFF) {
            finish();
            return;
        }
        if (s != before && s == Guard.State.ALARM) entering = true;
        before = s;
        boolean alarm = s == Guard.State.ALARM;
        long secs = (g.startsIn() + 999) / 1000, left = (g.alarmIn() + 999) / 1000;
        title.setText(alarm ? "Intruder alert" : s == Guard.State.ON ? "Protected" : "Starting in " + secs + " s");
        title.setTextColor(color(alarm ? R.color.bad : s == Guard.State.ON ? R.color.ok : R.color.warn));
        about.setText(alarm ? g.first() == null ? "" : g.first().happened + (left > 0 ? "\nThe alarm sounds in " + left + " s" : "")
                : s == Guard.State.ON ? "Since " + java.text.DateFormat.getTimeInstance(java.text.DateFormat.SHORT).format(new java.util.Date(g.since()))
                : "Put the phone down and leave it.");
        entry.setVisibility(entering ? View.VISIBLE : View.GONE);
        boolean print = Finger.on(this);
        finger.setVisibility(print ? View.VISIBLE : View.GONE);
        if (alarm && print && !String.valueOf(g.incident()).equals(asked)) {
            asked = String.valueOf(g.incident());
            fingerprint();
        }
        button.setText(!entering ? print ? "Turn off" : "Turn off with PIN" : alarm ? "Stop alarm" : "Turn off");
    }

    private void tryPin(String entered, boolean recovery) {
        String no = GuardService.check(this, entered, recovery);
        pin.setText("");
        if (no != null) {
            wrong.setText(no);
            wrong.announceForAccessibility(no);
            return;
        }
        off();
        finish();
    }

    private void fingerprint() {
        if (question != null) return;
        wrong.setText("");
        final boolean[] over = new boolean[1];
        question = Finger.ask(this, "Turn off phone protection", new Finger.Answer() {
            public void yes() {
                over[0] = true;
                question = null;
                // Turned off with the PIN in the meantime.
                if (GuardService.guard(GuardActivity.this).isOff()) return;
                off();
                finish();
            }

            public void no(String why) {
                over[0] = true;
                question = null;
                if (why != null) {
                    wrong.setText(why);
                    wrong.announceForAccessibility(why);
                }
            }
        });
        if (over[0]) question = null;
    }

    private void off() {
        boolean had = GuardService.guard(this).incident() != null;
        GuardService.guard(this).disarm();
        toast(had ? "Phone protection is off. See Phone incidents for what happened." : "Phone protection is off.");
        // Only where the phone itself is unlocked. Behind the lock screen nothing more is shown.
        if (!((android.app.KeyguardManager) getSystemService(KEYGUARD_SERVICE)).isKeyguardLocked()) startActivity(new Intent(this, MainActivity.class));
    }

    private void forgot() {
        LinearLayout box = box();
        final EditText code = secret(box, "Recovery code");
        ask("Forgot the phone PIN?", "Enter the recovery code you wrote down. Protection turns off and you choose a new PIN.", box, "Turn off", new Check() {
            public String wrong() {
                String no = GuardService.check(GuardActivity.this, code.getText().toString(), true);
                if (no != null) return no;
                handler.removeCallbacks(tick);
                GuardService.guard(GuardActivity.this).disarm();
                newPin(new Runnable() {
                    public void run() {
                        toast("Phone protection is off and the PIN was changed.");
                        finish();
                    }
                });
                return null;
            }
        });
    }

    /** Any touch counts, except on the way to turning protection off. */
    @Override
    public boolean dispatchTouchEvent(MotionEvent e) {
        if (e.getAction() == MotionEvent.ACTION_DOWN && !entering) {
            Rect r = new Rect();
            button.getGlobalVisibleRect(r);
            if (!r.contains((int) e.getRawX(), (int) e.getRawY())) GuardService.guard(this).signal(Rules.Trigger.TOUCH, null);
        }
        return super.dispatchTouchEvent(e);
    }

    @Override
    public boolean dispatchKeyEvent(KeyEvent e) {
        int k = e.getKeyCode();
        if (k != KeyEvent.KEYCODE_VOLUME_UP && k != KeyEvent.KEYCODE_VOLUME_DOWN && k != KeyEvent.KEYCODE_VOLUME_MUTE) return super.dispatchKeyEvent(e);
        if (e.getAction() == KeyEvent.ACTION_DOWN && e.getRepeatCount() == 0) GuardService.guard(this).signal(Rules.Trigger.VOLUME, null);
        // Not passed on, so the alarm cannot be turned down here.
        return true;
    }

    @Override
    public void onBackPressed() {
        moveTaskToBack(true);
    }
}
