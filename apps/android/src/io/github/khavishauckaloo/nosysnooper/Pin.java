package io.github.khavishauckaloo.nosysnooper;

import java.security.MessageDigest;
import java.security.SecureRandom;
import javax.crypto.SecretKeyFactory;
import javax.crypto.spec.PBEKeySpec;
import org.json.JSONObject;

/**
 * The PIN that turns phone protection off. It belongs to this phone and works
 * without a computer. Only salted hashes are kept. No Android imports, so it is
 * tested on a desktop JVM.
 */
final class Pin {
    static final int TRIES = 5;
    static final long LOCK_MS = 60000;
    private static final int ROUNDS = 60000;
    /** Easy to read out: nothing that looks like something else. */
    private static final String LETTERS = "ABCDEFGHJKLMNPQRSTUVWXYZ23456789";

    static String recoveryCode() {
        SecureRandom r = new SecureRandom();
        StringBuilder s = new StringBuilder();
        for (int i = 0; i < 16; i++) {
            if (i > 0 && i % 4 == 0) s.append('-');
            s.append(LETTERS.charAt(r.nextInt(LETTERS.length())));
        }
        return s.toString();
    }

    /** Why this cannot be a PIN, or null. */
    static String wrong(String pin, String again) {
        if (pin.length() < 4 || pin.length() > 64) return "Use 4 to 64 characters.";
        return pin.equals(again) ? null : "The two PINs do not match.";
    }

    static JSONObject create(String pin, String recovery) throws Exception {
        byte[] salt = new byte[16];
        new SecureRandom().nextBytes(salt);
        return new JSONObject().put("salt", Protocol.hex(salt)).put("pin", hash(pin, salt)).put("recovery", hash(clean(recovery), salt))
                .put("fails", 0).put("until", 0);
    }

    private static String clean(String code) {
        return code.trim().toUpperCase(java.util.Locale.ROOT).replaceAll("[^A-Z0-9]", "");
    }

    private static String hash(String secret, byte[] salt) throws Exception {
        return Protocol.hex(SecretKeyFactory.getInstance("PBKDF2WithHmacSHA256")
                .generateSecret(new PBEKeySpec(secret.toCharArray(), salt, ROUNDS, 256)).getEncoded());
    }

    /**
     * Checks an attempt and notes it in {@code saved}, which the caller stores.
     * Returns why it was refused, or null. {@code now} must not follow the
     * clock, which anyone holding the phone can change.
     */
    static String check(JSONObject saved, String entered, boolean recovery, long now) throws Exception {
        long wait = saved.optLong("until") - now;
        // Started again since: the count of milliseconds began anew.
        if (wait > LOCK_MS) saved.put("until", now + LOCK_MS);
        if (wait > 0) return "Too many wrong attempts. Try again in " + (Math.min(wait, LOCK_MS) / 1000 + 1) + " seconds.";
        if (entered.isEmpty()) return recovery ? "Enter your recovery code." : "Enter your phone PIN.";
        byte[] salt = new byte[16];
        for (int i = 0; i < 16; i++) salt[i] = (byte) Integer.parseInt(saved.getString("salt").substring(2 * i, 2 * i + 2), 16);
        String want = saved.getString(recovery ? "recovery" : "pin");
        String got = hash(recovery ? clean(entered) : entered, salt);
        if (MessageDigest.isEqual(want.getBytes("UTF-8"), got.getBytes("UTF-8"))) {
            saved.put("fails", 0).put("until", 0);
            return null;
        }
        int fails = saved.optInt("fails") + 1;
        saved.put("fails", fails % TRIES);
        if (fails < TRIES) {
            int left = TRIES - fails;
            return "That is not correct. " + left + (left == 1 ? " try" : " tries") + " left.";
        }
        saved.put("until", now + LOCK_MS);
        return "Too many wrong attempts. Try again in 60 seconds.";
    }
}
