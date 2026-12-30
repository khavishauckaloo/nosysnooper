package io.github.khavishauckaloo.nosysnooper;

/**
 * Tells what matters from what does not in the phone's raw readings, so that a
 * phone lying on a table stays quiet. No Android imports, so it is tested on a
 * desktop JVM.
 */
final class Senses {
    /** Lets the phone come to rest once protection is active. */
    static final long SETTLE_MS = 1500;
    /** Something the app did itself, such as a notice, may light the screen this long. */
    static final long OWN_MS = 5000;
    /** A connection has to stay lost for this long. */
    static final long LOST_MS = 10000;

    private final double limit;
    private final long start;
    private double x, y, z, bx, by, bz;
    private boolean any;
    private int over;
    private long farSince;
    private boolean pocketed, pocketKnown, takenOut;

    Senses(String sensitivity, long now) {
        limit = "high".equals(sensitivity) ? 0.45 : "low".equals(sensitivity) ? 2.4 : 1.0;
        start = now;
    }

    /** Whether this acceleration means the phone was picked up, tilted or moved. */
    boolean moved(double ax, double ay, double az, long now) {
        if (!any) {
            any = true;
            x = ax;
            y = ay;
            z = az;
        }
        // Slow enough that a buzzing phone does not count, quick enough for a hand.
        x += (ax - x) * 0.25;
        y += (ay - y) * 0.25;
        z += (az - z) * 0.25;
        if (now - start < SETTLE_MS) {
            bx = x;
            by = y;
            bz = z;
            return false;
        }
        double off = Math.sqrt((x - bx) * (x - bx) + (y - by) * (y - by) + (z - bz) * (z - bz));
        if (off <= limit) {
            over = 0;
            // Sensors drift as they warm up.
            bx += (x - bx) * 0.002;
            by += (y - by) * 0.002;
            bz += (z - bz) * 0.002;
            return false;
        }
        if (++over < 3) return false;
        over = 0;
        bx = x;
        by = y;
        bz = z;
        return true;
    }

    /** Clockwise turn of the phone from upright: 0, 90, 180 or 270. */
    int turned() {
        if (!any || x * x + y * y < z * z / 4) return 0;
        int angle = 90 - (int) Math.round(Math.toDegrees(Math.atan2(y, -x)));
        return ((angle % 360 + 405) % 360) / 90 * 90;
    }

    /** Whether the phone, covered when protection became active, was uncovered. */
    boolean uncovered(boolean near, long now) {
        if (now - start < SETTLE_MS || !pocketKnown) {
            pocketed = near;
            pocketKnown = true;
            return false;
        }
        if (near) {
            pocketed = true;
            takenOut = false;
            farSince = 0;
            return false;
        }
        if (farSince == 0) farSince = now;
        if (!pocketed || takenOut || now - farSince < 400) return false;
        takenOut = true;
        return true;
    }

    /** Whether the screen coming on is someone's doing: not a call, nor our own notice. */
    static boolean screenCounts(boolean inCall, long ownNotice, long now) {
        return !inCall && (ownNotice == 0 || now - ownNotice > OWN_MS);
    }

    /** Whether a volume change is someone's doing: not our own alarm, nor plugging or unplugging something. */
    static boolean volumeCounts(boolean alarmStream, boolean ownSound, long rerouted, long now) {
        return !(alarmStream && ownSound) && (rerouted == 0 || Math.abs(now - rerouted) > 3000);
    }

    /** A SIM counts as removed only if there was one and it is not flight mode hiding it. */
    static boolean simRemoved(boolean had, boolean absent, boolean flightMode) {
        return had && absent && !flightMode;
    }
}
