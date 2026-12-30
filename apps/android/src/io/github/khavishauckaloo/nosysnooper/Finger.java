package io.github.khavishauckaloo.nosysnooper;

import android.app.Activity;
import android.content.Context;
import android.hardware.fingerprint.FingerprintManager;
import android.os.Build;
import android.os.CancellationSignal;
import android.security.keystore.KeyGenParameterSpec;
import android.security.keystore.KeyPermanentlyInvalidatedException;
import android.security.keystore.KeyProperties;
import java.security.KeyStore;
import javax.crypto.Cipher;
import javax.crypto.KeyGenerator;
import javax.crypto.SecretKey;

/**
 * Turning phone protection off with a fingerprint, if the owner wants that. It
 * is tied to a key that Android releases only for a fingerprint, and destroys
 * when a fingerprint is added to the phone. The phone PIN always works too.
 */
final class Finger {
    private static final String ALIAS = "nosysnooper-finger", ON = "guard_finger";
    static final String CHANGED = "The fingerprints on this phone have changed. Enter your phone PIN, then turn the fingerprint option on again.";

    interface Answer {
        void yes();

        /** {@code why} is null when the owner closed the question. */
        void no(String why);
    }

    static boolean on(Context c) {
        return Store.own(c).getBoolean(ON, false) && missing(c) == null;
    }

    /** Why a fingerprint cannot be used on this phone now, or null. */
    static String missing(Context c) {
        if (Build.VERSION.SDK_INT < 28) return "Needs Android 9 or newer.";
        try {
            FingerprintManager m = (FingerprintManager) c.getSystemService(Context.FINGERPRINT_SERVICE);
            if (m == null || !m.isHardwareDetected()) return "This phone has no fingerprint sensor.";
            return m.hasEnrolledFingerprints() ? null : "Add a fingerprint in Android settings first.";
        } catch (RuntimeException e) {
            return "The fingerprint sensor cannot be used.";
        }
    }

    /** Makes the key. The option counts as on only after {@link #keep}. */
    static void prepare() throws Exception {
        KeyGenerator g = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore");
        g.init(new KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM).setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setUserAuthenticationRequired(true).build());
        g.generateKey();
    }

    static void keep(Context c) {
        Store.own(c).edit().putBoolean(ON, true).commit();
    }

    static void off(Context c) {
        Store.own(c).edit().remove(ON).commit();
        try {
            KeyStore ks = KeyStore.getInstance("AndroidKeyStore");
            ks.load(null);
            ks.deleteEntry(ALIAS);
        } catch (Exception noKey) {
            // The option is off either way.
        }
    }

    private static Cipher locked() throws Exception {
        KeyStore ks = KeyStore.getInstance("AndroidKeyStore");
        ks.load(null);
        SecretKey key = (SecretKey) ks.getKey(ALIAS, null);
        if (key == null) throw new KeyPermanentlyInvalidatedException();
        Cipher c = Cipher.getInstance("AES/GCM/NoPadding");
        c.init(Cipher.ENCRYPT_MODE, key);
        return c;
    }

    /** Shows Android's fingerprint question. Returns a way to take it back, or null if it was not shown. */
    static CancellationSignal ask(Activity a, String title, Answer answer) {
        Cipher cipher;
        try {
            cipher = locked();
        } catch (KeyPermanentlyInvalidatedException added) {
            off(a);
            answer.no(CHANGED);
            return null;
        } catch (Exception e) {
            answer.no("The fingerprint sensor could not be used. Enter your phone PIN.");
            return null;
        }
        return FingerPrompt.show(a, title, cipher, answer);
    }
}
