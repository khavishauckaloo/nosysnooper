package io.github.khavishauckaloo.nosysnooper;

import android.content.Context;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.ImageFormat;
import android.graphics.Matrix;
import android.hardware.camera2.CameraAccessException;
import android.hardware.camera2.CameraCaptureSession;
import android.hardware.camera2.CameraCharacteristics;
import android.hardware.camera2.CameraDevice;
import android.hardware.camera2.CameraManager;
import android.hardware.camera2.CaptureRequest;
import android.media.ExifInterface;
import android.media.Image;
import android.media.ImageReader;
import android.media.MediaMetadataRetriever;
import android.media.MediaRecorder;
import android.os.Handler;
import android.os.HandlerThread;
import android.os.SystemClock;
import android.util.Size;
import android.view.Surface;
import java.io.File;
import java.io.FileOutputStream;
import java.nio.ByteBuffer;
import java.util.ArrayList;
import java.util.Collections;
import java.util.List;
import java.util.concurrent.ArrayBlockingQueue;
import java.util.concurrent.TimeUnit;

/**
 * Pictures or video from the front camera while an incident lasts, with the
 * screen on or off. Android shows its own camera sign meanwhile. No sound is
 * recorded.
 */
final class FrontCamera {
    /** Video is cut this often, so that it reaches the computer while recording goes on. */
    private static final long PART_MS = 30000;
    /** Between pictures further apart than this the camera is closed. */
    private static final int KEEP_OPEN_SECS = 15;
    /** Recording stops rather than filling the phone. */
    static final long RESERVE = 300000000L;

    /** Which way up the phone is: 0, 90, 180 or 270. */
    interface Upright {
        int degrees();
    }

    private final Context context;
    private final Records records;
    private final Upright upright;
    private volatile boolean stop;
    private Thread thread;
    private HandlerThread callbacks;
    private Handler handler;
    private CameraDevice device;
    private CameraCaptureSession session;
    private ImageReader jpeg, warm;
    private int sensor;
    private boolean front;
    private volatile String lost;

    FrontCamera(Context context, Records records, Upright upright) {
        this.context = context;
        this.records = records;
        this.upright = upright;
    }

    static boolean present(Context c) {
        try {
            return find((CameraManager) c.getSystemService(Context.CAMERA_SERVICE)) != null;
        } catch (Exception e) {
            return false;
        }
    }

    /** The front camera, or null. */
    private static String find(CameraManager m) throws CameraAccessException {
        for (String id : m.getCameraIdList()) {
            Integer facing = m.getCameraCharacteristics(id).get(CameraCharacteristics.LENS_FACING);
            if (facing != null && facing == CameraCharacteristics.LENS_FACING_FRONT) return id;
        }
        return null;
    }

    /** Works on its own thread until {@link #end}. {@code done} runs once the last file is complete. */
    void begin(final String incident, final Rules rules, final Runnable done) {
        thread = new Thread(new Runnable() {
            public void run() {
                try {
                    if ("video".equals(rules.capture)) video(incident, rules);
                    else pictures(incident, rules);
                } catch (InterruptedException stopped) {
                    // Turned off.
                } finally {
                    close();
                    if (callbacks != null) callbacks.quitSafely();
                    records.finished(incident);
                    done.run();
                }
            }
        }, "front camera");
        thread.start();
    }

    void end() {
        stop = true;
        if (thread != null) thread.interrupt();
    }

    /** One picture for the owner to look at. Not kept. */
    byte[] tryOut(Rules rules) throws Exception {
        try {
            open();
            stills(rules);
            return shoot();
        } finally {
            close();
            if (callbacks != null) callbacks.quitSafely();
        }
    }

    private static final class Trouble extends Exception {
        Trouble(String message) {
            super(message);
        }
    }

    static String full(File dir) {
        return dir.getUsableSpace() < RESERVE ? "This phone's storage is almost full." : null;
    }

    private void pictures(String incident, Rules rules) throws InterruptedException {
        int taken = 0;
        long began = SystemClock.elapsedRealtime();
        while (!stop) {
            String full = full(context.getFilesDir());
            if (full != null) {
                records.problem(incident, "Pictures stopped. " + full);
                return;
            }
            try {
                if (device == null || lost != null) {
                    close();
                    open();
                    stills(rules);
                }
                byte[] data = shoot();
                File file = records.next(incident, "jpg");
                write(file, data);
                records.saved(incident, file, "photo", SystemClock.elapsedRealtime() - began);
                if (taken++ == 0) thumb(incident, load(file, 640));
            } catch (InterruptedException e) {
                throw e;
            } catch (Exception e) {
                close();
                // Said once. The camera is tried again at the next turn.
                records.problem(incident, "Front camera: " + why(e));
            }
            if (rules.count > 0 && taken >= rules.count) return;
            if (rules.interval > KEEP_OPEN_SECS) close();
            Thread.sleep(rules.interval * 1000L);
        }
    }

    private void video(String incident, Rules rules) throws InterruptedException {
        long recorded = 0;
        boolean pictured = false;
        while (!stop) {
            String full = full(context.getFilesDir());
            if (full != null) {
                records.problem(incident, "Video stopped. " + full);
                return;
            }
            MediaRecorder recorder = null;
            File file = records.next(incident, "mp4");
            File part = new File(file.getPath() + ".part");
            boolean started = false;
            InterruptedException stopped = null;
            long from = 0;
            try {
                if (device == null || lost != null) {
                    close();
                    open();
                }
                Size size = pick(characteristics().get(CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP).getOutputSizes(MediaRecorder.class), height(rules));
                recorder = new MediaRecorder();
                recorder.setVideoSource(MediaRecorder.VideoSource.SURFACE);
                recorder.setOutputFormat(MediaRecorder.OutputFormat.MPEG_4);
                recorder.setOutputFile(part.getPath());
                recorder.setVideoEncodingBitRate(size.getHeight() >= 1080 ? 6000000 : size.getHeight() >= 720 ? 3000000 : 1500000);
                recorder.setVideoFrameRate(30);
                recorder.setVideoSize(size.getWidth(), size.getHeight());
                recorder.setVideoEncoder(MediaRecorder.VideoEncoder.H264);
                recorder.setOrientationHint(rotation());
                recorder.prepare();
                start(Collections.singletonList(recorder.getSurface()));
                CaptureRequest.Builder request = device.createCaptureRequest(CameraDevice.TEMPLATE_RECORD);
                request.addTarget(recorder.getSurface());
                session.setRepeatingRequest(request.build(), null, handler);
                recorder.start();
                started = true;
                from = SystemClock.elapsedRealtime();
                while (!stop && lost == null && SystemClock.elapsedRealtime() - from < PART_MS) Thread.sleep(200);
            } catch (InterruptedException e) {
                stopped = e;
            } catch (Exception e) {
                records.problem(incident, "Front camera: " + why(e));
            }
            boolean good = false;
            if (recorder != null) {
                try {
                    if (started) {
                        recorder.stop();
                        good = true;
                    }
                } catch (RuntimeException nothingRecorded) {
                    // Stopped before the first picture arrived.
                }
                recorder.release();
            }
            endSession();
            if (good && part.renameTo(file)) {
                recorded += SystemClock.elapsedRealtime() - from;
                records.saved(incident, file, "video", recorded);
                if (!pictured) {
                    thumb(incident, frame(file));
                    pictured = true;
                }
            } else {
                part.delete();
                close();
                if (stopped == null && !stop) Thread.sleep(3000);
            }
            if (stopped != null) throw stopped;
        }
    }

    // ---- camera ----

    private static String why(Exception e) {
        if (e instanceof Trouble) return e.getMessage();
        if (e instanceof SecurityException) return "Android did not allow the camera. Allow it for NosySnooper, then turn protection on from the app";
        if (e instanceof CameraAccessException) {
            int reason = ((CameraAccessException) e).getReason();
            return reason == CameraAccessException.CAMERA_IN_USE || reason == CameraAccessException.MAX_CAMERAS_IN_USE ? "Another app is using it"
                    : reason == CameraAccessException.CAMERA_DISABLED ? "Android has turned the camera off for this app" : "It could not be used";
        }
        return "It could not be used";
    }

    private CameraCharacteristics characteristics() throws CameraAccessException {
        return ((CameraManager) context.getSystemService(Context.CAMERA_SERVICE)).getCameraCharacteristics(device.getId());
    }

    private void open() throws Exception {
        if (callbacks == null) {
            callbacks = new HandlerThread("camera callbacks");
            callbacks.start();
            handler = new Handler(callbacks.getLooper());
        }
        CameraManager m = (CameraManager) context.getSystemService(Context.CAMERA_SERVICE);
        String id = find(m);
        if (id == null) throw new Trouble("This phone has no front camera");
        lost = null;
        final ArrayBlockingQueue<Object> result = new ArrayBlockingQueue<Object>(1);
        final boolean[] late = new boolean[1];
        m.openCamera(id, new CameraDevice.StateCallback() {
            public void onOpened(CameraDevice d) {
                synchronized (late) {
                    if (late[0]) d.close();
                    else result.offer(d);
                }
            }

            public void onDisconnected(CameraDevice d) {
                lost = "Another app took it";
                result.offer(lost);
                d.close();
            }

            public void onError(CameraDevice d, int code) {
                lost = code == ERROR_CAMERA_IN_USE || code == ERROR_MAX_CAMERAS_IN_USE ? "Another app is using it"
                        : code == ERROR_CAMERA_DISABLED ? "Android has turned the camera off for this app" : "It stopped working";
                result.offer(lost);
                d.close();
            }
        }, handler);
        Object got;
        try {
            got = result.poll(6, TimeUnit.SECONDS);
        } finally {
            synchronized (late) {
                late[0] = true;
            }
        }
        if (got == null) got = result.poll();
        if (!(got instanceof CameraDevice)) throw new Trouble(got == null ? "It did not answer" : got.toString());
        device = (CameraDevice) got;
        Integer turn = characteristics().get(CameraCharacteristics.SENSOR_ORIENTATION);
        sensor = turn == null ? 270 : turn;
    }

    private void start(List<Surface> surfaces) throws Exception {
        endSession();
        final ArrayBlockingQueue<Object> result = new ArrayBlockingQueue<Object>(1);
        device.createCaptureSession(surfaces, new CameraCaptureSession.StateCallback() {
            public void onConfigured(CameraCaptureSession s) {
                result.offer(s);
            }

            public void onConfigureFailed(CameraCaptureSession s) {
                result.offer("");
            }
        }, handler);
        Object got = result.poll(6, TimeUnit.SECONDS);
        if (!(got instanceof CameraCaptureSession)) throw new Trouble("It did not start");
        session = (CameraCaptureSession) got;
    }

    private static int height(Rules rules) {
        return "high".equals(rules.quality) ? 1080 : "low".equals(rules.quality) ? 480 : 720;
    }

    /** The size nearest to the height asked for, preferring the wider of two. */
    private static Size pick(Size[] sizes, int height) throws Trouble {
        Size best = null;
        for (Size s : sizes) {
            if (s.getWidth() > 1920 && best != null) continue;
            int off = Math.abs(Math.min(s.getWidth(), s.getHeight()) - height);
            int so = best == null ? Integer.MAX_VALUE : Math.abs(Math.min(best.getWidth(), best.getHeight()) - height);
            if (off < so || off == so && s.getWidth() > best.getWidth()) best = s;
        }
        if (best == null) throw new Trouble("It offers no usable size");
        return best;
    }

    /** Runs the camera so that its brightness has settled before a picture is taken. */
    private void stills(Rules rules) throws Exception {
        android.hardware.camera2.params.StreamConfigurationMap map = characteristics().get(CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP);
        Size size = pick(map.getOutputSizes(ImageFormat.JPEG), height(rules));
        Size small = pick(map.getOutputSizes(ImageFormat.YUV_420_888), 240);
        jpeg = ImageReader.newInstance(size.getWidth(), size.getHeight(), ImageFormat.JPEG, 2);
        warm = ImageReader.newInstance(small.getWidth(), small.getHeight(), ImageFormat.YUV_420_888, 2);
        warm.setOnImageAvailableListener(new ImageReader.OnImageAvailableListener() {
            public void onImageAvailable(ImageReader r) {
                try {
                    Image i = r.acquireLatestImage();
                    if (i != null) i.close();
                } catch (IllegalStateException closing) {
                    // The camera is being closed.
                }
            }
        }, handler);
        List<Surface> surfaces = new ArrayList<Surface>();
        surfaces.add(jpeg.getSurface());
        surfaces.add(warm.getSurface());
        start(surfaces);
        CaptureRequest.Builder request = device.createCaptureRequest(CameraDevice.TEMPLATE_PREVIEW);
        request.addTarget(warm.getSurface());
        session.setRepeatingRequest(request.build(), null, handler);
        Thread.sleep(700);
    }

    private byte[] shoot() throws Exception {
        final ArrayBlockingQueue<byte[]> result = new ArrayBlockingQueue<byte[]>(1);
        jpeg.setOnImageAvailableListener(new ImageReader.OnImageAvailableListener() {
            public void onImageAvailable(ImageReader r) {
                try {
                    Image i = r.acquireNextImage();
                    if (i == null) return;
                    ByteBuffer b = i.getPlanes()[0].getBuffer();
                    byte[] data = new byte[b.remaining()];
                    b.get(data);
                    i.close();
                    result.offer(data);
                } catch (IllegalStateException closing) {
                    // The camera is being closed.
                }
            }
        }, handler);
        CaptureRequest.Builder request = device.createCaptureRequest(CameraDevice.TEMPLATE_STILL_CAPTURE);
        request.addTarget(jpeg.getSurface());
        request.set(CaptureRequest.JPEG_ORIENTATION, rotation());
        request.set(CaptureRequest.JPEG_QUALITY, (byte) 88);
        session.capture(request.build(), null, handler);
        byte[] data = result.poll(6, TimeUnit.SECONDS);
        if (data == null) throw new Trouble(lost != null ? lost : "It did not deliver a picture");
        return data;
    }

    private int rotation() {
        return (sensor - upright.degrees() + 360) % 360;
    }

    private void endSession() {
        if (session == null) return;
        try {
            session.close();
        } catch (RuntimeException alreadyClosed) {
            // Nothing left to close.
        }
        session = null;
    }

    private void close() {
        endSession();
        if (device != null) device.close();
        device = null;
        if (jpeg != null) jpeg.close();
        if (warm != null) warm.close();
        jpeg = null;
        warm = null;
    }

    // ---- pictures ----

    static void write(File file, byte[] data) throws java.io.IOException {
        FileOutputStream out = new FileOutputStream(file);
        try {
            out.write(data);
        } finally {
            out.close();
        }
    }

    /** The right way up, and no wider or higher than about {@code most}. Null if it cannot be read. */
    static Bitmap load(File file, int most) {
        BitmapFactory.Options o = new BitmapFactory.Options();
        o.inJustDecodeBounds = true;
        BitmapFactory.decodeFile(file.getPath(), o);
        o.inJustDecodeBounds = false;
        o.inSampleSize = 1;
        while (Math.max(o.outWidth, o.outHeight) / o.inSampleSize > most * 3 / 2) o.inSampleSize *= 2;
        Bitmap b = BitmapFactory.decodeFile(file.getPath(), o);
        if (b == null) return null;
        int turn = 0;
        try {
            int how = new ExifInterface(file.getPath()).getAttributeInt(ExifInterface.TAG_ORIENTATION, 1);
            turn = how == ExifInterface.ORIENTATION_ROTATE_90 ? 90 : how == ExifInterface.ORIENTATION_ROTATE_180 ? 180
                    : how == ExifInterface.ORIENTATION_ROTATE_270 ? 270 : 0;
        } catch (java.io.IOException plain) {
            // Shown as it is.
        }
        if (turn == 0) return b;
        Matrix m = new Matrix();
        m.postRotate(turn);
        return Bitmap.createBitmap(b, 0, 0, b.getWidth(), b.getHeight(), m, true);
    }

    static Bitmap frame(File video) {
        MediaMetadataRetriever r = new MediaMetadataRetriever();
        try {
            r.setDataSource(video.getPath());
            return r.getFrameAtTime(0);
        } catch (RuntimeException unreadable) {
            return null;
        } finally {
            try {
                r.release();
            } catch (Exception ignored) {
                // Some versions declare that this can fail.
            }
        }
    }

    private void thumb(String incident, Bitmap b) {
        if (b == null || records.get(incident) == null) return;
        try {
            int wide = b.getWidth(), high = b.getHeight(), most = Math.max(wide, high);
            Bitmap small = most <= 640 ? b : Bitmap.createScaledBitmap(b, wide * 640 / most, high * 640 / most, true);
            java.io.ByteArrayOutputStream out = new java.io.ByteArrayOutputStream();
            small.compress(Bitmap.CompressFormat.JPEG, 70, out);
            write(records.thumb(incident), out.toByteArray());
            // Tells the computer, and the screen, that there is one now.
            records.update(incident, new Records.Edit() {
                public void edit(org.json.JSONObject r) {
                }
            });
            GuardService.touch();
        } catch (java.io.IOException noThumb) {
            // The files themselves are still there.
        }
    }
}
