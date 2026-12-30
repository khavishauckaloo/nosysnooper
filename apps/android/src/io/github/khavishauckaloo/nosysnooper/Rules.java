package io.github.khavishauckaloo.nosysnooper;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

/** The owner's choices for protecting this phone. No Android imports, so it is tested on a desktop JVM. */
final class Rules {
    enum Trigger {
        VOLUME("volume_button", "Volume button pressed", "Volume buttons", true),
        SCREEN("screen_on", "Screen turned on", "Power button or screen turned on", true),
        UNLOCK("phone_unlocked", "Phone unlocked", "Phone unlocked", true),
        TOUCH("phone_touched", "Screen touched", "Touch on the Protected screen", true),
        MOTION("phone_moved", "Phone moved", "Picked up or moved", true),
        POCKET("out_of_pocket", "Taken out of a pocket or bag", "Taken out of a pocket or bag", false),
        WRONG_LOCK("wrong_unlock", "Wrong screen lock attempt", "Wrong screen lock attempts", false),
        CHARGER("charger_unplugged", "Charger unplugged", "Charger unplugged", true),
        HEADPHONES("headphones_unplugged", "Headphones unplugged", "Headphone jack unplugged", true),
        USB("usb_unplugged", "USB device unplugged", "USB device unplugged", true),
        SIM("sim_removed", "SIM card removed", "SIM card removed", true),
        SD("sd_card_unplugged", "SD card removed", "SD or memory card removed", true),
        FLIGHT("flight_mode", "Flight mode turned on", "Flight mode turned on", true),
        WIFI("wifi_lost", "Wi-Fi lost", "Wi-Fi lost", false),
        BLUETOOTH("bluetooth_lost", "Bluetooth lost", "Bluetooth lost", false);

        /** Sent to the computer and stored. */
        final String id;
        /** What happened, for an incident. */
        final String happened;
        /** Beside its switch. */
        final String option;
        final boolean first;

        Trigger(String id, String happened, String option, boolean first) {
            this.id = id;
            this.happened = happened;
            this.option = option;
            this.first = first;
        }
    }

    static final int MAX_GRACE = 600, MAX_DELAY = 60, MIN_INTERVAL = 2, MAX_INTERVAL = 3600, MAX_COUNT = 10000;

    private final JSONObject on;
    /** Seconds to put the phone down after turning protection on. */
    int grace = 10;
    /** Seconds to enter the PIN before the alarm sounds. */
    int delay = 0;
    boolean alarm = true;
    /** "photo", "video" or "off". */
    String capture = "photo";
    int interval = 5;
    /** 0 keeps going until protection is turned off. */
    int count = 0;
    /** "low", "medium" or "high". */
    String quality = "medium", sensitivity = "medium";
    /** Whether the paired computer is told. */
    boolean share = true;
    boolean battery = true;

    Rules(JSONObject saved) {
        JSONObject s = saved == null ? new JSONObject() : saved;
        JSONObject chosen = s.optJSONObject("on");
        on = chosen == null ? new JSONObject() : chosen;
        grace = within(s.optInt("grace", grace), 0, MAX_GRACE, grace);
        delay = within(s.optInt("delay", delay), 0, MAX_DELAY, delay);
        interval = within(s.optInt("interval", interval), MIN_INTERVAL, MAX_INTERVAL, interval);
        count = within(s.optInt("count", count), 0, MAX_COUNT, count);
        alarm = s.optBoolean("alarm", alarm);
        share = s.optBoolean("share", share);
        battery = s.optBoolean("battery", battery);
        capture = one(s.optString("capture"), capture, "photo", "video", "off");
        quality = one(s.optString("quality"), quality, "low", "medium", "high");
        sensitivity = one(s.optString("sensitivity"), sensitivity, "low", "medium", "high");
    }

    private static int within(int v, int min, int max, int otherwise) {
        return v < min || v > max ? otherwise : v;
    }

    private static String one(String v, String otherwise, String... allowed) {
        for (String a : allowed) if (a.equals(v)) return v;
        return otherwise;
    }

    boolean on(Trigger t) {
        return on.optBoolean(t.id, t.first);
    }

    void set(Trigger t, boolean value) {
        try {
            on.put(t.id, value);
        } catch (JSONException impossible) {
            throw new IllegalStateException(impossible);
        }
    }

    int chosen() {
        int n = 0;
        for (Trigger t : Trigger.values()) if (on(t)) n++;
        return n;
    }

    JSONObject save() {
        try {
            return new JSONObject().put("on", on).put("grace", grace).put("delay", delay).put("alarm", alarm)
                    .put("capture", capture).put("interval", interval).put("count", count).put("quality", quality)
                    .put("sensitivity", sensitivity).put("share", share).put("battery", battery);
        } catch (JSONException impossible) {
            throw new IllegalStateException(impossible);
        }
    }

    /** Why this text is not a whole number within limits, or null if it is. */
    static String wrongNumber(String text, int min, int max) {
        String t = text.trim();
        if (t.isEmpty()) return "Enter a whole number from " + min + " to " + max + ".";
        if (!t.matches("[0-9]{1,8}")) return "Only whole numbers, 0 or more. No minus signs, decimals or letters.";
        int n = Integer.parseInt(t);
        return n < min || n > max ? n + " is not possible. Enter a whole number from " + min + " to " + max + "." : null;
    }

    /** Why protection cannot be turned on with these choices, or null. */
    String problem() {
        return chosen() == 0 ? "Choose at least one thing that sets it off." : null;
    }

    String camera() {
        if ("off".equals(capture)) return "Off";
        if ("video".equals(capture)) return "Video";
        if (count == 1) return "One photo";
        return "Photo every " + interval + " s" + (count == 0 ? "" : ", " + count + " in total");
    }

    /** The choices as short lines, for the phone's Home and for the computer. */
    JSONArray rows() {
        StringBuilder what = new StringBuilder();
        for (Trigger t : Trigger.values()) {
            if (!on(t)) continue;
            what.append(what.length() == 0 ? "" : ", ").append(t.option);
        }
        JSONArray rows = new JSONArray();
        rows.put(pair("What sets it off", what.length() == 0 ? "Nothing" : what.toString()));
        rows.put(pair("Time to put it down", grace == 0 ? "None" : grace + " s"));
        rows.put(pair("Alarm", !alarm ? "Off" : delay == 0 ? "At once" : "After " + delay + " s"));
        rows.put(pair("Front camera", camera()));
        rows.put(pair("Battery warning", battery ? "On" : "Off"));
        return rows;
    }

    private static JSONArray pair(String name, String value) {
        return new JSONArray().put(name).put(value);
    }
}
