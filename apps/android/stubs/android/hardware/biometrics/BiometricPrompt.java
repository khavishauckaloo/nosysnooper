package android.hardware.biometrics;

import android.content.Context;
import android.content.DialogInterface;
import android.os.CancellationSignal;
import java.util.concurrent.Executor;
import javax.crypto.Cipher;

/**
 * The shape of Android 9's class, for compiling only: the SDK used here stops
 * at API 23. It is not part of the app. The phone brings its own.
 */
public class BiometricPrompt {
    public static class Builder {
        public Builder(Context c) {
            throw new RuntimeException("Stub!");
        }

        public Builder setTitle(CharSequence s) {
            throw new RuntimeException("Stub!");
        }

        public Builder setDescription(CharSequence s) {
            throw new RuntimeException("Stub!");
        }

        public Builder setNegativeButton(CharSequence s, Executor e, DialogInterface.OnClickListener l) {
            throw new RuntimeException("Stub!");
        }

        public BiometricPrompt build() {
            throw new RuntimeException("Stub!");
        }
    }

    public static final class CryptoObject {
        public CryptoObject(Cipher c) {
            throw new RuntimeException("Stub!");
        }

        public Cipher getCipher() {
            throw new RuntimeException("Stub!");
        }
    }

    public static class AuthenticationResult {
        public CryptoObject getCryptoObject() {
            throw new RuntimeException("Stub!");
        }
    }

    public abstract static class AuthenticationCallback {
        public void onAuthenticationError(int code, CharSequence message) {
        }

        public void onAuthenticationSucceeded(AuthenticationResult r) {
        }
    }

    public void authenticate(CryptoObject o, CancellationSignal s, Executor e, AuthenticationCallback c) {
        throw new RuntimeException("Stub!");
    }
}
