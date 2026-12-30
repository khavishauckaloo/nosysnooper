package io.github.khavishauckaloo.nosysnooper;

import android.app.Activity;
import android.app.AlertDialog;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.text.InputType;
import android.view.Gravity;
import android.view.View;
import android.widget.Button;
import android.widget.EditText;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.TextView;
import android.widget.Toast;
import java.text.DateFormat;
import java.util.Date;

/** How every screen of the app looks. */
abstract class Screen extends Activity {
    /** Where cards are added. */
    LinearLayout root;

    void message(final String title, final String text) {
        runOnUiThread(new Runnable() {
            public void run() {
                if (!isFinishing()) {
                    new AlertDialog.Builder(Screen.this).setTitle(title).setMessage(text).setPositiveButton("OK", null).show();
                }
            }
        });
    }

    void toast(final String text) {
        runOnUiThread(new Runnable() {
            public void run() {
                Toast.makeText(Screen.this, text, Toast.LENGTH_LONG).show();
            }
        });
    }

    int dp(int v) {
        return Math.round(v * getResources().getDisplayMetrics().density);
    }

    int color(int res) {
        return getResources().getColor(res);
    }

    GradientDrawable shape(int fill, int stroke, int radius) {
        GradientDrawable g = new GradientDrawable();
        g.setColor(color(fill));
        g.setStroke(dp(1), color(stroke));
        g.setCornerRadius(dp(radius));
        return g;
    }

    TextView text(LinearLayout parent, String s, int sp, int colorRes, boolean bold) {
        TextView t = new TextView(this);
        t.setText(s);
        t.setTextSize(sp);
        t.setTextColor(color(colorRes));
        t.setTypeface(Typeface.MONOSPACE, bold ? Typeface.BOLD : Typeface.NORMAL);
        t.setPadding(0, dp(3), 0, dp(3));
        parent.addView(t);
        return t;
    }

    Button plain(String label, int sp) {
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

    Button button(LinearLayout parent, String label, boolean primary, final Runnable action) {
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

    LinearLayout card() {
        LinearLayout c = new LinearLayout(this);
        c.setOrientation(LinearLayout.VERTICAL);
        c.setBackground(shape(R.color.card, R.color.line, 10));
        c.setPadding(dp(16), dp(14), dp(16), dp(14));
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(-1, -2);
        lp.topMargin = dp(14);
        root.addView(c, lp);
        return c;
    }

    LinearLayout row(LinearLayout parent) {
        LinearLayout r = new LinearLayout(this);
        r.setOrientation(LinearLayout.HORIZONTAL);
        parent.addView(r, new LinearLayout.LayoutParams(-1, -2));
        return r;
    }

    void chip(LinearLayout row, String label, boolean on, Runnable action) {
        Button b = button(row, label, on, action);
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(0, -2, 1);
        lp.topMargin = dp(8);
        lp.rightMargin = dp(6);
        b.setPadding(dp(4), dp(8), dp(4), dp(8));
        b.setMinWidth(0);
        b.setMinimumWidth(0);
        b.setLayoutParams(lp);
    }

    void picture(LinearLayout parent, Bitmap bitmap, String description) {
        if (bitmap == null) return;
        ImageView img = new ImageView(this);
        img.setImageBitmap(bitmap);
        img.setAdjustViewBounds(true);
        img.setMaxHeight(getResources().getDisplayMetrics().heightPixels / 2);
        img.setContentDescription(description);
        parent.addView(img, new LinearLayout.LayoutParams(-1, -2));
    }

    static BitmapFactory.Options sample(int by) {
        BitmapFactory.Options o = new BitmapFactory.Options();
        o.inSampleSize = by;
        return o;
    }

    static String time(long ms) {
        return DateFormat.getDateTimeInstance().format(new Date(ms));
    }

    void logo() {
        ImageView icon = new ImageView(this);
        icon.setImageResource(R.drawable.icon);
        icon.setContentDescription("NosySnooper icon");
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(dp(84), dp(84));
        lp.gravity = Gravity.CENTER_HORIZONTAL;
        lp.topMargin = dp(12);
        root.addView(icon, lp);
    }

    void centred(String s, int sp, int colorRes, boolean bold) {
        TextView t = text(root, s, sp, colorRes, bold);
        t.setGravity(Gravity.CENTER_HORIZONTAL);
        t.setLayoutParams(new LinearLayout.LayoutParams(-1, -2));
    }

    EditText secret(LinearLayout parent, String hint) {
        EditText e = new EditText(this);
        e.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_PASSWORD);
        e.setHint(hint);
        e.setSingleLine();
        e.setTextColor(color(R.color.fg));
        e.setHintTextColor(color(R.color.mut));
        parent.addView(e, new LinearLayout.LayoutParams(-1, -2));
        return e;
    }

    LinearLayout box() {
        LinearLayout box = new LinearLayout(this);
        box.setOrientation(LinearLayout.VERTICAL);
        box.setPadding(dp(20), dp(8), dp(20), 0);
        return box;
    }

    /** A dialog that stays open, saying what is wrong, until {@code check} returns null. */
    void ask(String title, String message, final View view, String yes, final Check check) {
        final AlertDialog d = new AlertDialog.Builder(this).setTitle(title).setMessage(message).setView(view)
                .setPositiveButton(yes, null).setNegativeButton("Cancel", null).show();
        final TextView wrong = new TextView(this);
        wrong.setTextColor(color(R.color.bad));
        wrong.setTypeface(Typeface.MONOSPACE);
        ((LinearLayout) view).addView(wrong);
        d.getButton(AlertDialog.BUTTON_POSITIVE).setOnClickListener(new View.OnClickListener() {
            public void onClick(View v) {
                String no = check.wrong();
                if (no == null) {
                    d.dismiss();
                } else {
                    wrong.setText(no);
                    wrong.announceForAccessibility(no);
                }
            }
        });
    }

    interface Check {
        /** Does what was asked. Returns why it could not, or null. */
        String wrong();
    }

    /** Asks for a new phone PIN twice, then shows its recovery code once. */
    void newPin(final Runnable then) {
        LinearLayout box = box();
        final EditText pin = secret(box, "New phone PIN"), again = secret(box, "New phone PIN again");
        ask("Create a phone PIN", "It turns phone protection off. 4 to 64 characters. It is separate from the PIN on your computer.", box, "Save", new Check() {
            public String wrong() {
                String no = Pin.wrong(pin.getText().toString(), again.getText().toString());
                if (no != null) return no;
                try {
                    String code = GuardService.setPin(Screen.this, pin.getText().toString());
                    LinearLayout shown = box();
                    text(shown, code, 18, R.color.warn, true).setTextIsSelectable(true);
                    new AlertDialog.Builder(Screen.this).setTitle("Write down your recovery code")
                            .setMessage("It is the only way back in if you forget the phone PIN. It is shown once.")
                            .setView(shown).setCancelable(false).setPositiveButton("I have saved it", new android.content.DialogInterface.OnClickListener() {
                                public void onClick(android.content.DialogInterface d, int w) {
                                    if (then != null) then.run();
                                }
                            }).show();
                    return null;
                } catch (Exception e) {
                    return "The PIN could not be saved. Try again.";
                }
            }
        });
    }
}
