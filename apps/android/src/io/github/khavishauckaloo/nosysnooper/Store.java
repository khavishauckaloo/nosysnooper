package io.github.khavishauckaloo.nosysnooper;

import android.content.Context;
import android.content.SharedPreferences;
import android.security.keystore.KeyGenParameterSpec;
import android.security.keystore.KeyProperties;
import android.util.Base64;
import java.io.File;
import java.io.FileOutputStream;
import java.security.KeyStore;
import javax.crypto.Cipher;
import javax.crypto.KeyGenerator;
import javax.crypto.SecretKey;
import javax.crypto.spec.GCMParameterSpec;
import org.json.JSONArray;
import org.json.JSONObject;

/** Pairing credentials (wrapped by an Android Keystore key) and incident history. */
final class Store {
    private static final String ALIAS = "nosysnooper";
    private static final int KEEP = 100;

    static SharedPreferences prefs(Context c) {
        return c.getSharedPreferences("nosysnooper", Context.MODE_PRIVATE);
    }

    /** Choices and facts that belong to this phone, not to a pairing. */
    static SharedPreferences own(Context c) {
        return c.getSharedPreferences("nosysnooper-id", Context.MODE_PRIVATE);
    }

    /** The computer's alarm sound, once copied here. */
    static File sound(Context c) {
        return new File(c.getFilesDir(), "alarm-sound");
    }

    static synchronized boolean isRemoved(Context c, String id) {
        return prefs(c).getString("removed", "").contains("," + id + ",");
    }

    private static synchronized void markRemoved(Context c, String id) {
        String list = prefs(c).getString("removed", ",");
        if (list.contains("," + id + ",")) return;
        list += id + ",";
        while (list.length() > 20000) list = list.substring(list.indexOf(',', 1));
        prefs(c).edit().putString("removed", list).apply();
    }

    /**
     * Deletes this phone's copies of incidents the owner deleted on the
     * computer. Returns how many were here.
     */
    static synchronized int forget(Context c, JSONArray ids) {
        if (ids == null || ids.length() == 0) return 0;
        java.util.HashSet<String> gone = new java.util.HashSet<>();
        for (int i = 0; i < ids.length(); i++) {
            String id = ids.optString(i);
            if (!isRemoved(c, id) || has(c, id)) gone.add(id);
        }
        if (gone.isEmpty()) return 0;
        JSONArray old = incidents(c), next = new JSONArray();
        int count = 0;
        for (int i = 0; i < old.length(); i++) {
            JSONObject o = old.optJSONObject(i);
            if (o != null && gone.contains(o.optString("id"))) count++;
            else next.put(o);
        }
        if (count > 0) prefs(c).edit().putString("incidents", next.toString()).apply();
        for (String id : gone) {
            photo(c, id).delete();
            removeMedia(c, id);
        }
        return count;
    }

    /** Tells this installation apart from other phones. Kept when unpairing. */
    static String appId(Context c) {
        SharedPreferences p = c.getSharedPreferences("nosysnooper-id", Context.MODE_PRIVATE);
        String id = p.getString("id", null);
        if (id == null) {
            id = java.util.UUID.randomUUID().toString();
            p.edit().putString("id", id).apply();
        }
        return id;
    }

    private static SecretKey key() throws Exception {
        KeyStore ks = KeyStore.getInstance("AndroidKeyStore");
        ks.load(null);
        if (!ks.containsAlias(ALIAS)) {
            KeyGenerator g = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore");
            g.init(new KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT | KeyProperties.PURPOSE_DECRYPT)
                    .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                    .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE).build());
            return g.generateKey();
        }
        return (SecretKey) ks.getKey(ALIAS, null);
    }

    static void savePairing(Context c, JSONObject pairing) throws Exception {
        Cipher e = Cipher.getInstance("AES/GCM/NoPadding");
        e.init(Cipher.ENCRYPT_MODE, key());
        byte[] ct = e.doFinal(pairing.toString().getBytes("UTF-8"));
        prefs(c).edit()
                .putString("iv", Base64.encodeToString(e.getIV(), Base64.NO_WRAP))
                .putString("pairing", Base64.encodeToString(ct, Base64.NO_WRAP))
                .putLong("seq", 0).putLong("relay_n", 0).remove("response").remove("sound_id").apply();
        sound(c).delete();
    }

    /** Null when not paired or unreadable. */
    static JSONObject pairing(Context c) {
        String iv = prefs(c).getString("iv", null), data = prefs(c).getString("pairing", null);
        if (iv == null || data == null) return null;
        try {
            Cipher d = Cipher.getInstance("AES/GCM/NoPadding");
            d.init(Cipher.DECRYPT_MODE, key(), new GCMParameterSpec(128, Base64.decode(iv, Base64.NO_WRAP)));
            return new JSONObject(new String(d.doFinal(Base64.decode(data, Base64.NO_WRAP)), "UTF-8"));
        } catch (Exception e) {
            return null;
        }
    }

    static void unpair(Context c) {
        prefs(c).edit().clear().apply();
        File[] files = c.getFilesDir().listFiles();
        if (files != null) for (File f : files) delete(f);
    }

    private static void delete(File f) {
        File[] inside = f.listFiles();
        if (inside != null) for (File x : inside) delete(x);
        f.delete();
    }

    // ---- pictures and video copied from the computer ----

    /** Incident id to {at_ms, media, folder, secs, files}. */
    static synchronized JSONObject media(Context c) {
        try {
            return new JSONObject(prefs(c).getString("media", "{}"));
        } catch (Exception e) {
            return new JSONObject();
        }
    }

    static synchronized void saveMedia(Context c, JSONArray list) throws Exception {
        JSONObject all = media(c);
        for (int i = 0; i < list.length(); i++) {
            JSONObject m = list.getJSONObject(i);
            if (!isRemoved(c, m.getString("id"))) all.put(m.getString("id"), m);
        }
        prefs(c).edit().putString("media", all.toString()).apply();
    }

    static File mediaDir(Context c, String id) {
        return new File(new File(c.getFilesDir(), "media"), Protocol.safeName(id));
    }

    /** Where file {@code n} of an incident is kept on this phone. */
    static File mediaFile(Context c, JSONObject m, int n) {
        return new File(mediaDir(c, m.optString("id")), Protocol.safeName(m.optJSONArray("files").optString(n)));
    }

    static synchronized void removeMedia(Context c, String id) {
        JSONObject all = media(c);
        all.remove(id);
        prefs(c).edit().putString("media", all.toString()).apply();
        // Remembered, so a late message does not bring it straight back.
        markRemoved(c, id);
        delete(mediaDir(c, id));
    }

    static synchronized JSONArray incidents(Context c) {
        try {
            return new JSONArray(prefs(c).getString("incidents", "[]"));
        } catch (Exception e) {
            return new JSONArray();
        }
    }

    static File photo(Context c, String id) {
        return new File(c.getFilesDir(), id.replaceAll("[^A-Za-z0-9_-]", "") + ".jpg");
    }

    /** Returns false if this incident was already received. */
    static synchronized boolean add(Context c, JSONObject incident, byte[] photo) throws Exception {
        String id = incident.getString("id");
        if (isRemoved(c, id)) return false;
        JSONArray old = incidents(c), next = new JSONArray();
        next.put(incident);
        for (int i = 0; i < old.length(); i++) {
            JSONObject o = old.getJSONObject(i);
            if (o.getString("id").equals(id)) return false;
            if (next.length() < KEEP) next.put(o);
            else {
                photo(c, o.getString("id")).delete();
                removeMedia(c, o.getString("id"));
            }
        }
        if (photo != null) {
            FileOutputStream f = new FileOutputStream(photo(c, id));
            f.write(photo);
            f.close();
        }
        prefs(c).edit().putString("incidents", next.toString()).putInt("unseen", prefs(c).getInt("unseen", 0) + 1).apply();
        return true;
    }

    static boolean has(Context c, String id) {
        JSONArray a = incidents(c);
        for (int i = 0; i < a.length(); i++) {
            JSONObject o = a.optJSONObject(i);
            if (o != null && id.equals(o.optString("id"))) return true;
        }
        return false;
    }

    static String label(String trigger) {
        String s = trigger.replace('_', ' ');
        if ("camera blocked".equals(s)) return "Camera view blocked";
        if ("service stopped".equals(s)) return "Protection stopped";
        if ("usb plugged".equals(s)) return "USB device plugged in";
        if ("usb unplugged".equals(s)) return "USB device unplugged";
        if ("display plugged".equals(s)) return "Screen cable plugged in";
        if ("display unplugged".equals(s)) return "Screen cable unplugged";
        if ("headphones plugged".equals(s)) return "Headphones plugged in";
        if ("headphones unplugged".equals(s)) return "Headphones unplugged";
        if ("cable plugged".equals(s)) return "Network cable plugged in";
        if ("cable unplugged".equals(s)) return "Network cable unplugged";
        if ("sd card plugged".equals(s)) return "SD card inserted";
        if ("sd card unplugged".equals(s)) return "SD card removed";
        if ("type c plugged".equals(s)) return "Type-C device plugged in";
        if ("type c unplugged".equals(s)) return "Type-C device unplugged";
        if ("key".equals(s)) return "Key press";
        if ("click".equals(s)) return "Mouse click";
        if ("motion".equals(s)) return "Mouse movement";
        return s.isEmpty() ? s : Character.toUpperCase(s.charAt(0)) + s.substring(1);
    }
}
