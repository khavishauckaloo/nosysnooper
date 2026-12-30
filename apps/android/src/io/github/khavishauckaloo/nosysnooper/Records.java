package io.github.khavishauckaloo.nosysnooper;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

/**
 * Incidents that happened to this phone, with their pictures and video, kept in
 * the app's private storage. Separate from what the computer sends. No Android
 * imports, so it is tested on a desktop JVM.
 */
final class Records {
    interface Edit {
        void edit(JSONObject record) throws JSONException;
    }

    private static final int KEEP = 100;
    private final File dir;
    private JSONArray list;
    /** Changes with every change, for the screen. */
    private int version;

    Records(File dir) {
        this.dir = dir;
        dir.mkdirs();
        try {
            list = new JSONArray(new String(read(new File(dir, "records.json")), "UTF-8"));
        } catch (Exception noneYet) {
            list = new JSONArray();
        }
    }

    static byte[] read(File f) throws IOException {
        FileInputStream in = new FileInputStream(f);
        try {
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            byte[] buf = new byte[16384];
            for (int n; (n = in.read(buf)) > 0; ) out.write(buf, 0, n);
            return out.toByteArray();
        } finally {
            in.close();
        }
    }

    static JSONObject fresh(String kind, long at, String phone, String trigger, String detail, String capture) {
        try {
            return new JSONObject().put("id", "p" + Long.toHexString(at) + "-" + java.util.UUID.randomUUID().toString().substring(0, 8))
                    .put("kind", kind).put("at_ms", at).put("device_name", phone).put("trigger", trigger).put("detail", detail)
                    .put("capture", new JSONObject().put("status", capture)).put("media", "").put("secs", 0).put("repeats", 0)
                    .put("alarm_at_ms", 0).put("disarmed_at_ms", 0).put("problems", new JSONArray()).put("events", new JSONArray())
                    .put("files", new JSONArray()).put("edits", 1).put("told", 0).put("sent", 0);
        } catch (JSONException impossible) {
            throw new IllegalStateException(impossible);
        }
    }

    /** Written beside the old file and swapped in, so a crash leaves one of the two. */
    private void save() {
        version++;
        File tmp = new File(dir, "records.tmp");
        try {
            FileOutputStream out = new FileOutputStream(tmp);
            try {
                out.write(list.toString().getBytes("UTF-8"));
                out.getFD().sync();
            } finally {
                out.close();
            }
            tmp.renameTo(new File(dir, "records.json"));
        } catch (IOException full) {
            // Still held in memory, and written with the next change.
        }
    }

    synchronized int version() {
        return version;
    }

    synchronized String add(JSONObject record) {
        JSONArray next = new JSONArray().put(record);
        for (int i = 0; i < list.length(); i++) {
            JSONObject o = list.optJSONObject(i);
            if (next.length() < KEEP) next.put(o);
            else erase(folder(o.optString("id")));
        }
        list = next;
        save();
        return record.optString("id");
    }

    private JSONObject find(String id) {
        for (int i = 0; i < list.length(); i++) {
            JSONObject o = list.optJSONObject(i);
            if (o.optString("id").equals(id)) return o;
        }
        return null;
    }

    /** A copy, or null if it was deleted. */
    synchronized JSONObject get(String id) {
        JSONObject o = id == null ? null : find(id);
        return o == null ? null : copy(o);
    }

    private static JSONObject copy(JSONObject o) {
        try {
            return new JSONObject(o.toString());
        } catch (JSONException impossible) {
            throw new IllegalStateException(impossible);
        }
    }

    /** Newest first. */
    synchronized JSONArray all() {
        try {
            return new JSONArray(list.toString());
        } catch (JSONException impossible) {
            throw new IllegalStateException(impossible);
        }
    }

    /** A deleted record stays deleted. */
    synchronized boolean update(String id, Edit e) {
        JSONObject o = id == null ? null : find(id);
        if (o == null) return false;
        try {
            e.edit(o);
            o.put("edits", o.optInt("edits") + 1);
        } catch (JSONException impossible) {
            throw new IllegalStateException(impossible);
        }
        save();
        return true;
    }

    /** Notes what has reached the computer. Not itself a change to tell it about. */
    synchronized void told(String id, int edits, int files) {
        JSONObject o = find(id);
        if (o == null) return;
        try {
            if (edits >= 0) o.put("told", edits);
            if (files >= 0) o.put("sent", files);
        } catch (JSONException impossible) {
            throw new IllegalStateException(impossible);
        }
        save();
    }

    /** Deleted on the computer: never offered to it again. */
    synchronized void unwanted(String id) {
        JSONObject o = find(id);
        if (o == null) return;
        try {
            o.put("told", -1);
        } catch (JSONException impossible) {
            throw new IllegalStateException(impossible);
        }
        save();
    }

    /** A new computer has seen none of these. */
    synchronized void newComputer() {
        for (int i = 0; i < list.length(); i++) {
            JSONObject o = list.optJSONObject(i);
            try {
                o.put("told", 0).put("sent", 0);
            } catch (JSONException impossible) {
                throw new IllegalStateException(impossible);
            }
        }
        save();
    }

    synchronized int delete(JSONArray ids) {
        java.util.HashSet<String> gone = new java.util.HashSet<String>();
        for (int i = 0; ids != null && i < ids.length(); i++) if (find(ids.optString(i)) != null) gone.add(ids.optString(i));
        if (gone.isEmpty()) return 0;
        JSONArray next = new JSONArray();
        for (int i = 0; i < list.length(); i++) {
            JSONObject o = list.optJSONObject(i);
            if (!gone.contains(o.optString("id"))) next.put(o);
        }
        list = next;
        save();
        for (String id : gone) erase(folder(id));
        return gone.size();
    }

    File folder(String id) {
        return new File(new File(dir, "files"), Protocol.safeName(id));
    }

    /** Where the next picture or part of a video goes, before it is complete. */
    File next(String id, String ext) {
        File folder = folder(id);
        folder.mkdirs();
        for (int n = 1; ; n++) {
            File f = new File(folder, String.format(java.util.Locale.ROOT, "%05d.%s", n, ext));
            if (!f.exists()) return f;
        }
    }

    /** A picture or part of a video is complete. */
    synchronized void saved(String id, final File file, final String media, final long tookMs) {
        if (find(id) == null) {
            file.delete();
            return;
        }
        update(id, new Edit() {
            public void edit(JSONObject r) throws JSONException {
                r.optJSONArray("files").put(new JSONObject().put("name", file.getName()).put("size", file.length()));
                r.put("media", media).put("secs", tookMs / 1000);
                r.put("capture", new JSONObject().put("status", "video".equals(media) ? "recording" : "captured"));
            }
        });
    }

    /** The camera has finished. */
    void finished(String id) {
        JSONObject now = get(id);
        if (now == null || "failed".equals(now.optJSONObject("capture").optString("status"))) return;
        final boolean any = now.optJSONArray("files").length() > 0;
        update(id, new Edit() {
            public void edit(JSONObject r) throws JSONException {
                r.put("capture", any ? new JSONObject().put("status", "captured")
                        : new JSONObject().put("status", "failed").put("reason", "Protection was turned off before the camera was ready"));
            }
        });
    }

    /** Something went wrong. With nothing saved so far, the capture failed. */
    void problem(String id, final String message) {
        JSONObject now = get(id);
        if (now == null || now.optJSONArray("problems").toString().contains(JSONObject.quote(message))) return;
        update(id, new Edit() {
            public void edit(JSONObject r) throws JSONException {
                if (r.optJSONArray("problems").length() < 10) r.optJSONArray("problems").put(message);
                if (r.optJSONArray("files").length() == 0) {
                    r.put("capture", new JSONObject().put("status", "failed").put("reason", message));
                }
            }
        });
    }

    File file(JSONObject record, int n) {
        return new File(folder(record.optString("id")), Protocol.safeName(record.optJSONArray("files").optJSONObject(n).optString("name")));
    }

    /** A small picture for lists, and for the computer when files cannot be sent. */
    File thumb(String id) {
        return new File(folder(id), "thumb");
    }

    long size() {
        return size(new File(dir, "files"));
    }

    private static long size(File f) {
        File[] inside = f.listFiles();
        if (inside == null) return f.length();
        long n = 0;
        for (File x : inside) n += size(x);
        return n;
    }

    private static void erase(File f) {
        File[] inside = f.listFiles();
        if (inside != null) for (File x : inside) erase(x);
        f.delete();
    }
}
