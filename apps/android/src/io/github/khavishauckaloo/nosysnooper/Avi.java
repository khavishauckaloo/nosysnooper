package io.github.khavishauckaloo.nosysnooper;

import java.io.IOException;
import java.io.RandomAccessFile;
import java.util.ArrayList;
import java.util.List;

/**
 * The computer records video as a series of JPEG pictures in an AVI file. Most
 * phones cannot play that, so the app reads the pictures out and shows them.
 */
final class Avi {
    final List<long[]> frames = new ArrayList<long[]>();
    /** Milliseconds each picture is shown. */
    long frameMs = 100;

    static Avi open(String path) throws IOException {
        Avi avi = new Avi();
        RandomAccessFile f = new RandomAccessFile(path, "r");
        try {
            byte[] head = new byte[(int) Math.min(f.length(), 4096)];
            f.readFully(head);
            String text = new String(head, "ISO-8859-1");
            if (!text.startsWith("RIFF") || text.length() < 12 || !"AVI ".equals(text.substring(8, 12))) {
                throw new IOException("Not a video from NosySnooper");
            }
            int strh = text.indexOf("strh");
            if (strh >= 0 && strh + 36 <= head.length) {
                long scale = le(head, strh + 28), rate = le(head, strh + 32);
                if (scale > 0 && rate > 0) avi.frameMs = Math.max(20, Math.min(2000, 1000 * scale / rate));
            }
            int movi = text.indexOf("movi");
            if (movi < 0) throw new IOException("The video has no pictures");
            byte[] chunk = new byte[8];
            for (long at = movi + 4; at + 8 <= f.length(); ) {
                f.seek(at);
                f.readFully(chunk);
                long size = le(chunk, 4);
                if (!"00dc".equals(new String(chunk, 0, 4, "ISO-8859-1")) || at + 8 + size > f.length()) break;
                avi.frames.add(new long[] {at + 8, size});
                at += 8 + size + size % 2;
            }
        } finally {
            f.close();
        }
        return avi;
    }

    byte[] frame(RandomAccessFile f, int n) throws IOException {
        byte[] jpeg = new byte[(int) frames.get(n)[1]];
        f.seek(frames.get(n)[0]);
        f.readFully(jpeg);
        return jpeg;
    }

    private static long le(byte[] b, int at) {
        return (b[at] & 0xffL) | (b[at + 1] & 0xffL) << 8 | (b[at + 2] & 0xffL) << 16 | (b[at + 3] & 0xffL) << 24;
    }
}
