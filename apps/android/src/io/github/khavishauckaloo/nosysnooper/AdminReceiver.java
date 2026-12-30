package io.github.khavishauckaloo.nosysnooper;

import android.app.admin.DeviceAdminReceiver;
import android.app.admin.DevicePolicyManager;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;

/**
 * Told by Android about wrong tries at the screen lock. That is all it asks
 * for: it cannot lock, wipe or change the phone.
 */
public class AdminReceiver extends DeviceAdminReceiver {
    static ComponentName name(Context c) {
        return new ComponentName(c, AdminReceiver.class);
    }

    static boolean allowed(Context c) {
        return ((DevicePolicyManager) c.getSystemService(Context.DEVICE_POLICY_SERVICE)).isAdminActive(name(c));
    }

    static void giveUp(Context c) {
        if (allowed(c)) ((DevicePolicyManager) c.getSystemService(Context.DEVICE_POLICY_SERVICE)).removeActiveAdmin(name(c));
    }

    @Override
    public void onPasswordFailed(Context c, Intent i) {
        GuardService.guard(c).signal(Rules.Trigger.WRONG_LOCK, null);
    }
}
