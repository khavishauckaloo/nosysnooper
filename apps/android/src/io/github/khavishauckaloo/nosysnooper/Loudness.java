package io.github.khavishauckaloo.nosysnooper;

import android.content.Context;
import android.content.SharedPreferences;
import android.media.AudioManager;
import android.os.SystemClock;

/**
 * Full alarm volume while anything here is sounding, and the owner's own volume
 * afterwards. The computer's alarm and this phone's own can sound together, so
 * the volume goes back only when the last one stops.
 */
final class Loudness {
    private static final java.util.HashSet<String> users = new java.util.HashSet<String>();
    private static long changedAt;

    static synchronized void hold(Context c, String who) {
        users.add(who);
        AudioManager audio = (AudioManager) c.getSystemService(Context.AUDIO_SERVICE);
        changedAt = SystemClock.elapsedRealtime();
        try {
            SharedPreferences p = Store.own(c);
            int now = audio.getStreamVolume(AudioManager.STREAM_ALARM), max = audio.getStreamMaxVolume(AudioManager.STREAM_ALARM);
            if (!p.contains("volume_before")) p.edit().putInt("volume_before", now).apply();
            audio.adjustStreamVolume(AudioManager.STREAM_ALARM, AudioManager.ADJUST_UNMUTE, 0);
            if (now != max) audio.setStreamVolume(AudioManager.STREAM_ALARM, max, 0);
        } catch (SecurityException doNotDisturb) {
            // Android does not let an app change it in this mode.
        }
    }

    static synchronized void release(Context c, String who) {
        users.remove(who);
        if (users.isEmpty()) restore(c);
    }

    /** Also after Android ended the app while it was sounding. */
    static synchronized void restoreIfIdle(Context c) {
        if (users.isEmpty()) restore(c);
    }

    private static void restore(Context c) {
        SharedPreferences p = Store.own(c);
        if (!p.contains("volume_before")) return;
        changedAt = SystemClock.elapsedRealtime();
        try {
            ((AudioManager) c.getSystemService(Context.AUDIO_SERVICE)).setStreamVolume(AudioManager.STREAM_ALARM, p.getInt("volume_before", 0), 0);
        } catch (SecurityException doNotDisturb) {
            // Left as it is.
        }
        p.edit().remove("volume_before").apply();
    }

    /** Whether a change of the alarm volume now is most likely our own. */
    static synchronized boolean ours() {
        return !users.isEmpty() || changedAt != 0 && SystemClock.elapsedRealtime() - changedAt < 3000;
    }
}
