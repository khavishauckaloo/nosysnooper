package io.github.khavishauckaloo.nosysnooper;

import android.app.Activity;
import android.content.DialogInterface;
import android.hardware.biometrics.BiometricPrompt;
import android.os.CancellationSignal;
import android.os.Handler;
import android.os.Looper;
import java.util.concurrent.Executor;
import javax.crypto.Cipher;

/** Apart from {@link Finger}, so that phones before Android 9 never load it. */
final class FingerPrompt {
    private static final int CANCELLED = 5, LOCKED = 7, LOCKED_FOR_LONG = 9, CLOSED = 10;

    static CancellationSignal show(Activity a, String title, Cipher cipher, final Finger.Answer answer) {
        final Handler main = new Handler(Looper.getMainLooper());
        Executor here = new Executor() {
            public void execute(Runnable r) {
                main.post(r);
            }
        };
        CancellationSignal cancel = new CancellationSignal();
        new BiometricPrompt.Builder(a).setTitle(title).setDescription("Or use your phone PIN.")
                .setNegativeButton("Use PIN", here, new DialogInterface.OnClickListener() {
                    public void onClick(DialogInterface d, int w) {
                        answer.no(null);
                    }
                }).build().authenticate(new BiometricPrompt.CryptoObject(cipher), cancel, here, new BiometricPrompt.AuthenticationCallback() {
                    @Override
                    public void onAuthenticationSucceeded(BiometricPrompt.AuthenticationResult r) {
                        try {
                            // Fails unless Android really released the key.
                            r.getCryptoObject().getCipher().doFinal(new byte[] {1});
                        } catch (Exception notReleased) {
                            answer.no("The fingerprint was not accepted. Enter your phone PIN.");
                            return;
                        }
                        answer.yes();
                    }

                    @Override
                    public void onAuthenticationError(int code, CharSequence message) {
                        answer.no(code == CANCELLED || code == CLOSED ? null
                                : code == LOCKED || code == LOCKED_FOR_LONG ? "Too many wrong fingerprints. Enter your phone PIN."
                                : "The fingerprint sensor could not be used. Enter your phone PIN.");
                    }
                });
        return cancel;
    }
}
