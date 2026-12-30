package io.github.khavishauckaloo.nosysnooper;

import org.json.JSONException;
import org.json.JSONObject;

/**
 * Decides when this phone is protected, what counts as an incident and when the
 * alarm sounds. The Android service carries the decisions out. No Android
 * imports, so every path is tested on a desktop JVM.
 */
final class Guard {
    enum State { OFF, STARTING, ON, ALARM }

    /** What the guard needs done. Called with no lock that a reply could need. */
    interface Host {
        /** Milliseconds since 1970, for showing. */
        long wall();

        /** Milliseconds that only ever go forward, for measuring. */
        long mono();

        /** Which start of the phone this is. */
        long boot();

        void changed();

        /** The countdown has ended. */
        void active();

        /** The first thing noticed since protection was turned on. */
        void began(String incident);

        void alarm(boolean on);

        /** Protection was turned off. */
        void ended(String incident);

        void save(JSONObject state);
    }

    /** The same thing again within this time is one event. */
    static final long SAME_MS = 1500;
    private static final int MAX_EVENTS = 30;

    private final Host host;
    private final Records records;
    private final String phone;
    private Rules rules;
    private State state = State.OFF;
    private long armedWall, activeMono, alarmMono, beatWall;
    private boolean sounding;
    private String incident;
    private Rules.Trigger first;
    private final java.util.HashMap<Rules.Trigger, Long> seen = new java.util.HashMap<Rules.Trigger, Long>();

    Guard(Host host, Records records, Rules rules, String phone) {
        this.host = host;
        this.records = records;
        this.rules = rules;
        this.phone = phone;
    }

    synchronized State state() {
        return state;
    }

    synchronized boolean isOff() {
        return state == State.OFF;
    }

    synchronized boolean sounding() {
        return sounding;
    }

    synchronized String incident() {
        return incident;
    }

    synchronized Rules.Trigger first() {
        return first;
    }

    synchronized long since() {
        return armedWall;
    }

    synchronized Rules rules() {
        return rules;
    }

    /** What is left of the time to put the phone down. */
    synchronized long startsIn() {
        return state == State.STARTING ? Math.max(0, activeMono - host.mono()) : 0;
    }

    /** What is left of the time to enter the PIN, or 0. */
    synchronized long alarmIn() {
        return state == State.ALARM && rules.alarm && !sounding ? Math.max(0, alarmMono - host.mono()) : 0;
    }

    /** Choices are fixed while protection is on. Returns why not, or null. */
    synchronized String change(Rules next) {
        if (state != State.OFF) return "Turn phone protection off before changing this.";
        rules = next;
        host.changed();
        return null;
    }

    /** Turns protection on. Returns why not, or null. */
    synchronized String arm() {
        if (state != State.OFF) return "This phone is already protected.";
        String problem = rules.problem();
        if (problem != null) return problem;
        armedWall = beatWall = host.wall();
        activeMono = host.mono() + rules.grace * 1000L;
        incident = null;
        first = null;
        sounding = false;
        seen.clear();
        state = State.STARTING;
        save();
        host.changed();
        tick();
        return null;
    }

    /** Called about once a second, and whenever something was due. */
    synchronized void tick() {
        long now = host.mono();
        if (state == State.STARTING && now >= activeMono) {
            state = State.ON;
            save();
            host.active();
            host.changed();
        }
        if (state == State.ALARM && !sounding && rules.alarm && now >= alarmMono) {
            sounding = true;
            final long at = host.wall();
            records.update(incident, new Records.Edit() {
                public void edit(JSONObject r) throws JSONException {
                    r.put("alarm_at_ms", at);
                }
            });
            host.alarm(true);
            host.changed();
        }
        if (state != State.OFF && host.wall() - beatWall > 30000) {
            beatWall = host.wall();
            save();
        }
    }

    /** Something was noticed. Returns whether it counted. */
    synchronized boolean signal(final Rules.Trigger what, String about) {
        if (state == State.STARTING) tick();
        if (state != State.ON && state != State.ALARM || !rules.on(what)) return false;
        long now = host.mono();
        Long last = seen.get(what);
        seen.put(what, now);
        if (last != null && now - last < SAME_MS) return false;
        final long at = host.wall();
        final String detail = about == null || about.isEmpty() ? what.happened : what.happened + ": " + about;
        if (state == State.ON) {
            state = State.ALARM;
            first = what;
            alarmMono = now + rules.delay * 1000L;
            incident = records.add(Records.fresh("interaction", at, phone, what.id, detail, "off".equals(rules.capture) ? "disabled" : "pending"));
            save();
            host.began(incident);
            tick();
        } else {
            records.update(incident, new Records.Edit() {
                public void edit(JSONObject r) throws JSONException {
                    r.put("repeats", r.optInt("repeats") + 1);
                    if (r.optJSONArray("events").length() < MAX_EVENTS) {
                        r.optJSONArray("events").put(new JSONObject().put("at_ms", at).put("what", detail));
                    }
                }
            });
        }
        host.changed();
        return true;
    }

    /** Something worth knowing that is not an intruder. No alarm, no camera. */
    synchronized String note(String trigger, String detail) {
        String id = records.add(Records.fresh("diagnostic", host.wall(), phone, trigger, detail, "disabled"));
        host.changed();
        return id;
    }

    synchronized void disarm() {
        if (state == State.OFF) return;
        String last = incident;
        final long at = host.wall();
        if (last != null) {
            records.update(last, new Records.Edit() {
                public void edit(JSONObject r) throws JSONException {
                    r.put("disarmed_at_ms", at);
                }
            });
        }
        boolean rang = sounding;
        state = State.OFF;
        sounding = false;
        incident = null;
        first = null;
        save();
        if (rang) host.alarm(false);
        host.ended(last);
        host.changed();
    }

    private void save() {
        try {
            host.save(new JSONObject().put("state", state.name()).put("since", armedWall).put("beat", beatWall)
                    .put("boot", host.boot()).put("incident", incident == null ? JSONObject.NULL : incident)
                    .put("first", first == null ? JSONObject.NULL : first.name()));
        } catch (JSONException impossible) {
            throw new IllegalStateException(impossible);
        }
    }

    /**
     * Picks up where the app left off. If only the app was stopped, the same
     * session goes on. After the phone itself was restarted protection stays
     * off, because turning it on is always the owner's own act. Returns whether
     * protection is on.
     */
    synchronized boolean resume(JSONObject saved) {
        if (state != State.OFF) return true;
        if (saved == null || "OFF".equals(saved.optString("state", "OFF"))) return false;
        long gap = Math.max(0, host.wall() - saved.optLong("beat"));
        String last = saved.isNull("incident") ? null : saved.optString("incident");
        if (saved.optLong("boot") != host.boot()) {
            save();
            if (last != null) {
                records.update(last, new Records.Edit() {
                    public void edit(JSONObject r) throws JSONException {
                        r.put("disarmed_at_ms", host.wall());
                    }
                });
            }
            note("phone_restarted", "The phone was restarted while protected. It is not protected until you turn protection on again.");
            return false;
        }
        armedWall = saved.optLong("since");
        beatWall = host.wall();
        activeMono = host.mono();
        incident = last;
        if (gap > 45000) note("phone_interrupted", "Phone protection was interrupted for about " + duration(gap) + ". It is on again.");
        if (last == null) {
            state = State.ON;
            host.active();
        } else {
            state = State.ALARM;
            for (Rules.Trigger t : Rules.Trigger.values()) if (t.name().equals(saved.optString("first"))) first = t;
            alarmMono = host.mono();
            host.active();
            host.began(last);
            tick();
        }
        save();
        host.changed();
        return true;
    }

    static String duration(long ms) {
        long s = ms / 1000;
        return s < 120 ? s + (s == 1 ? " second" : " seconds") : s < 7200 ? s / 60 + " minutes" : s / 3600 + " hours";
    }

    /** What the computer is told. */
    synchronized JSONObject status(int battery, boolean charging) {
        try {
            JSONObject o = new JSONObject().put("at_ms", host.wall());
            if (!rules.share) return o.put("state", "private");
            return o.put("state", state.name().toLowerCase(java.util.Locale.ROOT)).put("since_ms", state == State.OFF ? 0 : armedWall)
                    .put("starts_in_ms", startsIn()).put("battery", battery).put("charging", charging)
                    .put("trigger", first == null ? "" : first.id).put("rows", rules.rows());
        } catch (JSONException impossible) {
            throw new IllegalStateException(impossible);
        }
    }

    /** One line for the screen and the notification. */
    synchronized String line() {
        switch (state) {
            case STARTING:
                long left = (startsIn() + 999) / 1000;
                return "Phone protection starting in " + left + (left == 1 ? " second" : " seconds");
            case ON:
                return "This phone is protected";
            case ALARM:
                return "Intruder alert" + (first == null ? "" : ": " + first.happened);
            default:
                return "This phone is not protected";
        }
    }
}
