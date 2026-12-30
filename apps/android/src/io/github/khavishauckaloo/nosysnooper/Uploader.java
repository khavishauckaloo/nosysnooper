package io.github.khavishauckaloo.nosysnooper;

import java.io.IOException;
import java.io.RandomAccessFile;
import org.json.JSONArray;
import org.json.JSONObject;

/**
 * Tells the paired computer what happened to this phone, and copies pictures
 * and video to it. What did not get through is tried again. No Android imports,
 * so it is tested on a desktop JVM.
 */
final class Uploader {
    /** The way to the computer. */
    interface Link {
        /** The computer's answer, or null if it cannot answer this way. */
        JSONObject report(JSONObject body) throws Exception;

        /** False when only short messages get through, as over the relay. */
        boolean carriesFiles();

        /** Called between pieces, for news that cannot wait. */
        void between() throws Exception;

        JSONObject file(String query, byte[] piece) throws Exception;

        /** False once there is no point going on. */
        boolean wanted();
    }

    static final int PIECE = 256 * 1024;

    /** What the computer is sent about an incident. */
    static JSONObject wire(JSONObject r) throws Exception {
        StringBuilder detail = new StringBuilder(r.optString("detail"));
        JSONArray events = r.getJSONArray("events");
        java.text.SimpleDateFormat time = new java.text.SimpleDateFormat("HH:mm:ss", java.util.Locale.ROOT);
        for (int i = 0; i < events.length(); i++) {
            JSONObject e = events.getJSONObject(i);
            detail.append(i == 0 ? ". Then: " : ", ").append(e.getString("what")).append(" at ").append(time.format(new java.util.Date(e.getLong("at_ms"))));
        }
        return new JSONObject().put("id", r.getString("id")).put("kind", r.getString("kind")).put("at_ms", r.getLong("at_ms"))
                .put("trigger", r.getString("trigger")).put("detail", detail.toString()).put("capture", r.getJSONObject("capture"))
                .put("media", r.getString("media")).put("secs", r.getLong("secs")).put("repeats", r.getInt("repeats"))
                .put("alarm_at_ms", r.getLong("alarm_at_ms")).put("disarmed_at_ms", r.getLong("disarmed_at_ms"))
                .put("problems", r.getJSONArray("problems")).put("count", r.getJSONArray("files").length()).put("revision", r.getInt("edits"));
    }

    /**
     * Sends every incident, then the files still to go, newest first. Anything
     * that happens meanwhile goes ahead of the rest of the files. Returns how
     * many files were sent.
     */
    static int push(Records records, Link link, Encoder encoder) throws Exception {
        tell(records, link, encoder);
        int files = 0;
        JSONArray all = records.all();
        for (int i = 0; i < all.length() && link.carriesFiles() && link.wanted(); i++) {
            JSONObject r = records.get(all.getJSONObject(i).getString("id"));
            if (r != null && r.getInt("told") >= 0) files += files(records, r, link, encoder);
        }
        return files;
    }

    private static void tell(Records records, Link link, Encoder encoder) throws Exception {
        JSONArray all = records.all();
        for (int i = 0; i < all.length() && link.wanted(); i++) {
            JSONObject r = all.getJSONObject(i);
            String id = r.getString("id");
            int edits = r.getInt("edits"), told = r.getInt("told");
            if (told < 0 || edits == told) continue;
            JSONObject body = wire(r);
            // Small, so that a picture arrives even where files cannot.
            java.io.File thumb = records.thumb(id);
            if (thumb.length() > 0 && thumb.length() < 150000) body.put("photo", encoder.encode(Records.read(thumb)));
            JSONObject answer = link.report(new JSONObject().put("incident", body));
            // Deleted on the computer. Not sent again.
            if (answer != null && answer.optBoolean("gone")) records.unwanted(id);
            else records.told(id, edits, -1);
        }
    }

    private static int files(Records records, JSONObject r, Link link, Encoder encoder) throws Exception {
        String id = r.getString("id");
        int count = r.getJSONArray("files").length(), n = r.getInt("sent"), done = 0;
        while (n < count && link.wanted()) {
            java.io.File file = records.file(r, n);
            long size = file.length(), at = 0;
            if (size == 0) {
                // Deleted here in the meantime.
                if (records.get(id) == null) return done;
                n++;
                records.told(id, -1, n);
                continue;
            }
            RandomAccessFile f = new RandomAccessFile(file, "r");
            try {
                int turns = 0;
                while (at < size && link.wanted()) {
                    link.between();
                    tell(records, link, encoder);
                    byte[] piece = new byte[(int) Math.min(PIECE, size - at)];
                    f.seek(at);
                    f.readFully(piece);
                    JSONObject a = link.file("incident=" + id + "&name=" + file.getName() + "&size=" + size + "&offset=" + at, piece);
                    if (a.optBoolean("gone")) {
                        records.unwanted(id);
                        return done;
                    }
                    if (a.optBoolean("unknown")) {
                        // The message about it was lost on the way. Sent again first.
                        records.told(id, 0, -1);
                        return done;
                    }
                    long have = a.getLong("have");
                    // The computer says where it wants the next piece from.
                    if (have <= at && ++turns > 3) throw new IOException("The computer did not take the file");
                    at = have;
                }
            } finally {
                f.close();
            }
            if (at < size) return done;
            n++;
            done++;
            records.told(id, -1, n);
        }
        return done;
    }

    interface Encoder {
        String encode(byte[] data);
    }
}
