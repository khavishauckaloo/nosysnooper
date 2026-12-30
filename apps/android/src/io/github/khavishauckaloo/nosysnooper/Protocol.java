package io.github.khavishauckaloo.nosysnooper;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.net.URLDecoder;
import java.net.URLEncoder;
import java.security.MessageDigest;
import java.security.SecureRandom;
import java.security.cert.CertificateException;
import java.security.cert.X509Certificate;
import java.util.HashMap;
import java.util.Map;
import javax.crypto.Cipher;
import javax.crypto.spec.GCMParameterSpec;
import javax.crypto.spec.SecretKeySpec;
import javax.net.ssl.HostnameVerifier;
import javax.net.ssl.HttpsURLConnection;
import javax.net.ssl.SSLContext;
import javax.net.ssl.SSLSession;
import javax.net.ssl.TrustManager;
import javax.net.ssl.X509TrustManager;
import org.json.JSONObject;

/** Everything on the wire. No Android imports, so it is tested on a desktop JVM. */
final class Protocol {
    static final class HttpError extends IOException {
        final int status;
        HttpError(int status) {
            super("HTTP " + status);
            this.status = status;
        }
    }

    /** The nosysnooper://pair link from the QR code. */
    static Map<String, String> parsePairing(String uri) throws Exception {
        if (uri == null || !uri.startsWith("nosysnooper://pair?")) throw new IllegalArgumentException("Not a NosySnooper pairing link");
        Map<String, String> q = new HashMap<String, String>();
        for (String part : uri.substring(uri.indexOf('?') + 1).split("&")) {
            int eq = part.indexOf('=');
            if (eq > 0) q.put(part.substring(0, eq), URLDecoder.decode(part.substring(eq + 1), "UTF-8"));
        }
        for (String k : new String[] {"h", "p", "f", "c"}) {
            if (!q.containsKey(k) || q.get(k).isEmpty()) throw new IllegalArgumentException("Pairing link is incomplete");
        }
        if (!q.get("f").matches("[0-9a-f]{64}")) throw new IllegalArgumentException("Bad certificate fingerprint");
        for (String host : q.get("h").split(",")) {
            // Pairing only ever talks to an address on a local network.
            if (!host.matches("(10\\.|192\\.168\\.|172\\.(1[6-9]|2[0-9]|3[01])\\.|169\\.254\\.|100\\.(6[4-9]|[7-9][0-9]|1[01][0-9]|12[0-7])\\.|127\\.)[0-9.]+")) {
                throw new IllegalArgumentException("Pairing link points outside your local network");
            }
        }
        return q;
    }

    static String hex(byte[] b) {
        StringBuilder s = new StringBuilder();
        for (byte x : b) s.append(String.format("%02x", x & 0xff));
        return s.toString();
    }

    /** HTTPS to the computer, trusting exactly the certificate seen at pairing. */
    static byte[] lan(String host, int port, String fingerprint, String token, String method, String path,
                      JSONObject body, int readTimeoutMs) throws Exception {
        return lanBytes(host, port, fingerprint, token, method, path, body == null ? null : body.toString().getBytes("UTF-8"), readTimeoutMs);
    }

    static byte[] lanBytes(String host, int port, final String fingerprint, String token, String method, String path,
                           byte[] body, int readTimeoutMs) throws Exception {
        TrustManager pin = new X509TrustManager() {
            public void checkClientTrusted(X509Certificate[] c, String a) throws CertificateException {
                throw new CertificateException("not used");
            }
            public void checkServerTrusted(X509Certificate[] chain, String auth) throws CertificateException {
                try {
                    String got = hex(MessageDigest.getInstance("SHA-256").digest(chain[0].getEncoded()));
                    if (!got.equals(fingerprint)) throw new CertificateException("Certificate does not match the paired computer");
                } catch (java.security.NoSuchAlgorithmException e) {
                    throw new CertificateException(e);
                }
            }
            public X509Certificate[] getAcceptedIssuers() {
                return new X509Certificate[0];
            }
        };
        SSLContext ctx = SSLContext.getInstance("TLS");
        ctx.init(null, new TrustManager[] {pin}, new SecureRandom());
        HttpsURLConnection c = (HttpsURLConnection) new URL("https://" + host + ":" + port + path).openConnection(java.net.Proxy.NO_PROXY);
        c.setSSLSocketFactory(ctx.getSocketFactory());
        // The pin identifies the computer; its address changes between networks.
        c.setHostnameVerifier(new HostnameVerifier() {
            public boolean verify(String h, SSLSession s) {
                return true;
            }
        });
        return send(c, token, method, body, readTimeoutMs, null);
    }

    static byte[] relay(String url, String secret, String token, String method, String path, String body) throws Exception {
        if (!url.startsWith("https://") && !url.startsWith("http://127.0.0.1")) throw new IOException("Relay must use https");
        HttpURLConnection c = (HttpURLConnection) new URL(url.replaceAll("/+$", "") + path).openConnection();
        return send(c, token, method, body == null ? null : body.getBytes("UTF-8"), 20000, secret);
    }

    private static byte[] send(HttpURLConnection c, String token, String method, byte[] body, int readTimeoutMs,
                               String secret) throws IOException {
        c.setRequestMethod(method);
        c.setInstanceFollowRedirects(false);
        c.setConnectTimeout(5000);
        c.setReadTimeout(readTimeoutMs);
        if (token != null) c.setRequestProperty("Authorization", "Bearer " + token);
        if (secret != null) c.setRequestProperty("X-Relay-Secret", secret);
        try {
            if (body != null) {
                c.setDoOutput(true);
                OutputStream o = c.getOutputStream();
                o.write(body);
                o.close();
            }
            int status = c.getResponseCode();
            if (status != 200) throw new HttpError(status);
            InputStream in = c.getInputStream();
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            byte[] buf = new byte[16384];
            for (int n; (n = in.read(buf)) > 0; ) {
                out.write(buf, 0, n);
                if (out.size() > 8 * 1024 * 1024) throw new IOException("Response too large");
            }
            in.close();
            return out.toByteArray();
        } finally {
            c.disconnect();
        }
    }

    /** A file or folder name sent by the computer, made safe to use here. */
    static String safeName(String name) {
        String s = name.replaceAll("[^A-Za-z0-9_.-]", "_");
        while (s.startsWith(".")) s = s.substring(1);
        return s.isEmpty() ? "file" : s.length() > 80 ? s.substring(s.length() - 80) : s;
    }

    /**
     * Copies one saved picture or video in pieces into {@code to}. A copy that
     * was interrupted carries on where it stopped.
     */
    static void download(String host, int port, String fingerprint, String token, String id, int index, File to) throws Exception {
        File part = new File(to.getPath() + ".part");
        while (true) {
            long have = part.length();
            byte[] piece = lan(host, port, fingerprint, token, "GET",
                    "/v1/file?id=" + URLEncoder.encode(id, "UTF-8") + "&index=" + index + "&offset=" + have, null, 20000);
            if (piece.length == 0) break;
            FileOutputStream out = new FileOutputStream(part, true);
            try {
                out.write(piece);
            } finally {
                out.close();
            }
            if (part.length() > 1500000000L) throw new IOException("File too large");
            if (piece.length < CHUNK) break;
        }
        if (!part.renameTo(to)) throw new IOException("Could not save " + to.getName());
    }

    static final int CHUNK = 1024 * 1024;

    /** Copies the alarm sound chosen on the computer into {@code to}. */
    static void downloadSound(String host, int port, String fingerprint, String token, String id, File to) throws Exception {
        File part = new File(to.getPath() + ".part");
        part.delete();
        while (true) {
            byte[] piece = lan(host, port, fingerprint, token, "GET",
                    "/v1/sound?id=" + URLEncoder.encode(id, "UTF-8") + "&offset=" + part.length(), null, 20000);
            FileOutputStream out = new FileOutputStream(part, true);
            try {
                out.write(piece);
            } finally {
                out.close();
            }
            if (part.length() > 25 * CHUNK) throw new IOException("Sound too large");
            if (piece.length < CHUNK) break;
        }
        if (part.length() == 0 || !part.renameTo(to)) throw new IOException("Could not save the alarm sound");
    }

    /** A request to turn protection on or off, for the relay. The PIN is only ever inside the sealed envelope. */
    static byte[] protectCommand(byte[] key, String channel, boolean arm, String pin, long at) throws Exception {
        String command = new JSONObject().put("cmd", "protect").put("arm", arm).put("pin", pin).put("at_ms", at).toString();
        return seal(key, channel + ":up", command.getBytes("UTF-8"));
    }

    /** A status older than this says nothing about the computer now. */
    static final long FRESH_MS = 180000;

    /**
     * Whether a test sent from the computer should ring: not if it is already
     * over, and never in place of a real alarm.
     */
    static boolean testRings(String id, java.util.Set<String> over, boolean ringing, boolean testing) {
        return !over.contains(id) && (!ringing || testing);
    }

    /**
     * The computer's latest status from the relay, or null if it is not newer than the one already seen (an old one played back).
     */
    static JSONObject relayState(byte[] blob, byte[] key, String channel, long seenAt) throws Exception {
        JSONObject state = new JSONObject(new String(open(key, channel + ":state", blob), "UTF-8"));
        return state.getLong("at_ms") >= seenAt ? state : null;
    }

    /** Whole seconds left of the grace period, 0 once it is over. */
    static long secondsLeft(String state, long startsAt, long now) {
        return "armed".equals(state) && startsAt > now ? (startsAt - now + 999) / 1000 : 0;
    }

    /** On, past any grace period. */
    static boolean active(String state, long startsAt, long now) {
        return ("armed".equals(state) || "triggered".equals(state) || "alerting".equals(state)) && secondsLeft(state, startsAt, now) == 0;
    }

    /** Where protection stands while the information is current, otherwise when it was. */
    static String describe(String state, long startsAt, long heardAt, long now) {
        if (state.isEmpty()) return "";
        long left = secondsLeft(state, startsAt, now);
        String name = "off".equals(state) ? "NosySnooper not running"
                : "disarmed".equals(state) ? "Protection is inactive"
                : "arming".equals(state) ? "Protection is starting"
                : left > 0 ? "Protection starting in " + left + (left == 1 ? " second" : " seconds")
                : "degraded".equals(state) ? "Protection is not fully active"
                : "armed".equals(state) ? "Protection is active" : "Protection is active: activity detected";
        long age = now - heardAt;
        if (age < FRESH_MS) return name;
        long minutes = age / 60000;
        String ago = minutes < 60 ? minutes + " min" : minutes < 1440 ? minutes / 60 + " h" : minutes / 1440 + " d";
        return name + " (last heard " + ago + " ago)";
    }

    /** "Protection is active": three short rising blasts, the same sound the computer makes. */
    static byte[] readyWav() {
        int rate = 22050, n = rate * 3 / 2;
        java.nio.ByteBuffer out = java.nio.ByteBuffer.allocate(44 + n * 2).order(java.nio.ByteOrder.LITTLE_ENDIAN);
        out.put("RIFF".getBytes()).putInt(36 + n * 2).put("WAVEfmt ".getBytes()).putInt(16).putShort((short) 1).putShort((short) 1);
        out.putInt(rate).putInt(rate * 2).putShort((short) 2).putShort((short) 16).put("data".getBytes()).putInt(n * 2);
        double[] tones = {700, 950, 1250};
        double phase = 0;
        for (int i = 0; i < n; i++) {
            double at = (double) i / rate * 2, into = at - (int) at;
            phase += 2 * Math.PI * tones[Math.min((int) at, 2)] / rate;
            double tone = Math.max(-1, Math.min(1, Math.sin(phase) * 3));
            double fade = Math.max(0, Math.min(1, Math.min(into * 40, (0.8 - into) * 40)));
            out.putShort((short) (tone * fade * 30000));
        }
        return out.array();
    }

    /** A rising and falling siren, for a phone with no alarm tone that plays. */
    static byte[] sirenWav() {
        int rate = 22050, n = rate * 2;
        java.nio.ByteBuffer out = java.nio.ByteBuffer.allocate(44 + n * 2).order(java.nio.ByteOrder.LITTLE_ENDIAN);
        out.put("RIFF".getBytes()).putInt(36 + n * 2).put("WAVEfmt ".getBytes()).putInt(16).putShort((short) 1).putShort((short) 1);
        out.putInt(rate).putInt(rate * 2).putShort((short) 2).putShort((short) 16).put("data".getBytes()).putInt(n * 2);
        double phase = 0;
        for (int i = 0; i < n; i++) {
            phase += 2 * Math.PI * (1000 + 450 * Math.sin(2 * Math.PI * i / rate)) / rate;
            out.putShort((short) (Math.max(-1, Math.min(1, Math.sin(phase) * 3)) * 30000));
        }
        return out.array();
    }

    /** Relay envelope: 12 byte nonce then AES-256-GCM, bound to channel and direction. */
    static byte[] open(byte[] key, String aad, byte[] blob) throws Exception {
        Cipher c = Cipher.getInstance("AES/GCM/NoPadding");
        c.init(Cipher.DECRYPT_MODE, new SecretKeySpec(key, "AES"), new GCMParameterSpec(128, blob, 0, 12));
        c.updateAAD(aad.getBytes("UTF-8"));
        return c.doFinal(blob, 12, blob.length - 12);
    }

    static byte[] seal(byte[] key, String aad, byte[] data) throws Exception {
        byte[] nonce = new byte[12];
        new SecureRandom().nextBytes(nonce);
        Cipher c = Cipher.getInstance("AES/GCM/NoPadding");
        c.init(Cipher.ENCRYPT_MODE, new SecretKeySpec(key, "AES"), new GCMParameterSpec(128, nonce));
        c.updateAAD(aad.getBytes("UTF-8"));
        byte[] sealed = c.doFinal(data);
        byte[] out = new byte[12 + sealed.length];
        System.arraycopy(nonce, 0, out, 0, 12);
        System.arraycopy(sealed, 0, out, 12, sealed.length);
        return out;
    }
}
