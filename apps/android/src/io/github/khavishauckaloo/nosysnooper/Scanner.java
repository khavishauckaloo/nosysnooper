package io.github.khavishauckaloo.nosysnooper;

import android.app.Activity;
import android.graphics.SurfaceTexture;
import android.hardware.Camera;
import android.os.Handler;
import android.view.Surface;
import android.view.TextureView;
import android.view.View;

/**
 * The live camera view that looks for a pairing code. The camera runs only while
 * this view is on screen, and no frame is stored or sent anywhere.
 */
@SuppressWarnings("deprecation")
final class Scanner implements TextureView.SurfaceTextureListener, Camera.PreviewCallback {
    /** Told about each code seen, on the main thread, and if the camera cannot be used. */
    interface Listener {
        void found(String text);

        void failed();
    }

    final TextureView view;
    private final Activity activity;
    private final Listener listener;
    private final Handler main = new Handler();
    private Camera camera;
    private int width, height, rotation;
    private volatile boolean running = true;

    Scanner(Activity activity, Listener listener) {
        this.activity = activity;
        this.listener = listener;
        view = new TextureView(activity);
        view.setSurfaceTextureListener(this);
        // A tap focuses again, for cameras without continuous focus.
        view.setOnClickListener(new View.OnClickListener() {
            public void onClick(View v) {
                focus();
            }
        });
    }

    /** Height divided by width of the upright preview, once the camera is open. */
    float shape() {
        return width == 0 ? 4f / 3f : rotation % 180 == 0 ? (float) height / width : (float) width / height;
    }

    /** Opens the back camera, or whichever there is. False if none can be used. */
    boolean open() {
        try {
            Camera.CameraInfo info = new Camera.CameraInfo();
            int id = 0;
            for (int i = 0; i < Camera.getNumberOfCameras(); i++) {
                Camera.getCameraInfo(i, info);
                if (info.facing == Camera.CameraInfo.CAMERA_FACING_BACK) {
                    id = i;
                    break;
                }
            }
            Camera.getCameraInfo(id, info);
            camera = Camera.open(id);
            int turned = activity.getWindowManager().getDefaultDisplay().getRotation();
            int degrees = turned == Surface.ROTATION_90 ? 90 : turned == Surface.ROTATION_180 ? 180
                    : turned == Surface.ROTATION_270 ? 270 : 0;
            rotation = info.facing == Camera.CameraInfo.CAMERA_FACING_BACK
                    ? (info.orientation - degrees + 360) % 360
                    : (360 - (info.orientation + degrees) % 360) % 360;
            camera.setDisplayOrientation(rotation);
            Camera.Parameters p = camera.getParameters();
            // About 1280 wide: enough to read the code, quick enough to search.
            Camera.Size best = p.getPreviewSize();
            for (Camera.Size s : p.getSupportedPreviewSizes()) {
                if (Math.abs(s.width - 1280) < Math.abs(best.width - 1280)) best = s;
            }
            p.setPreviewSize(best.width, best.height);
            if (p.getSupportedFocusModes().contains(Camera.Parameters.FOCUS_MODE_CONTINUOUS_PICTURE)) {
                p.setFocusMode(Camera.Parameters.FOCUS_MODE_CONTINUOUS_PICTURE);
            }
            camera.setParameters(p);
            width = best.width;
            height = best.height;
            return true;
        } catch (Exception e) {
            close();
            return false;
        }
    }

    private void focus() {
        try {
            if (camera != null) camera.autoFocus(null);
        } catch (RuntimeException ignored) {
            // Fixed focus: nothing to do.
        }
    }

    void close() {
        running = false;
        if (camera == null) return;
        try {
            camera.setPreviewCallbackWithBuffer(null);
            camera.stopPreview();
        } catch (RuntimeException ignored) {
            // Already stopped.
        }
        camera.release();
        camera = null;
    }

    public void onSurfaceTextureAvailable(SurfaceTexture surface, int w, int h) {
        if (camera == null) return;
        try {
            camera.setPreviewTexture(surface);
            camera.addCallbackBuffer(new byte[width * height * 3 / 2]);
            camera.setPreviewCallbackWithBuffer(this);
            camera.startPreview();
            focus();
        } catch (Exception e) {
            close();
            listener.failed();
        }
    }

    public void onPreviewFrame(final byte[] frame, Camera c) {
        // One buffer is in use at a time, so frames are skipped while this one is searched.
        new Thread(new Runnable() {
            public void run() {
                final String text = Qr.read(frame, width, height);
                main.post(new Runnable() {
                    public void run() {
                        if (!running) return;
                        if (text != null) listener.found(text);
                        if (running && camera != null) camera.addCallbackBuffer(frame);
                    }
                });
            }
        }).start();
    }

    public void onSurfaceTextureSizeChanged(SurfaceTexture s, int w, int h) {}

    public boolean onSurfaceTextureDestroyed(SurfaceTexture s) {
        close();
        return true;
    }

    public void onSurfaceTextureUpdated(SurfaceTexture s) {}
}
