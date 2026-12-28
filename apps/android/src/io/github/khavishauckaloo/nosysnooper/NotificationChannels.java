package io.github.khavishauckaloo.nosysnooper;

import android.app.Notification;
import android.app.NotificationManager;
import android.content.Context;
import android.content.Intent;

/**
 * The few Android 8 calls NosySnooper needs. The distribution SDK used to build
 * this app stops at API 23, so they are reached by reflection; minSdk 26
 * guarantees they exist.
 */
final class NotificationChannels {
    static void create(Context c, String id, String name, int importance) {
        try {
            Class<?> channel = Class.forName("android.app.NotificationChannel");
            Object ch = channel.getConstructor(String.class, CharSequence.class, int.class).newInstance(id, name, importance);
            NotificationManager.class.getMethod("createNotificationChannel", channel)
                    .invoke(c.getSystemService(Context.NOTIFICATION_SERVICE), ch);
        } catch (ReflectiveOperationException e) {
            throw new IllegalStateException(e);
        }
    }

    static Notification.Builder builder(Context c, String channel) {
        try {
            Notification.Builder b = new Notification.Builder(c);
            Notification.Builder.class.getMethod("setChannelId", String.class).invoke(b, channel);
            return b;
        } catch (ReflectiveOperationException e) {
            throw new IllegalStateException(e);
        }
    }

    static void startForegroundService(Context c, Intent i) {
        try {
            Context.class.getMethod("startForegroundService", Intent.class).invoke(c, i);
        } catch (ReflectiveOperationException e) {
            throw new IllegalStateException(e);
        }
    }
}
