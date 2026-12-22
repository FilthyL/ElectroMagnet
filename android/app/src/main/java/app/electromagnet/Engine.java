package app.electromagnet;

import android.content.Context;
import android.content.pm.PackageManager;
import android.os.Build;
import android.os.Environment;
import android.system.ErrnoException;
import android.system.Os;
import android.util.Log;

import org.json.JSONException;
import org.json.JSONObject;

import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;

/**
 * The torrent engine, running inside this app. It answers only on 127.0.0.1,
 * and only to whoever has its key, which is kept in the app's private storage.
 */
final class Engine {
    private static final String TAG = "engine";
    private static boolean started;

    private Engine() {}

    private static native int run(String[] args);

    /** Starts the engine once. It then runs for as long as Android keeps the app alive. */
    static synchronized void start(Context context) {
        if (started) return;
        started = true;
        Context app = context.getApplicationContext();
        File status = statusFolder(app);
        // Left over from last time; the new engine writes its own.
        for (String name : new String[]{"ready.json", "status.json"}) new File(status, name).delete();
        new Thread(null, () -> {
            try {
                File code = unpack(app);
                File data = new File(app.getNoBackupFilesDir(), "data");
                Os.setenv("TMPDIR", app.getCacheDir().getPath(), true);
                Os.setenv("HOME", app.getFilesDir().getPath(), true);
                System.loadLibrary("node");
                System.loadLibrary("engine");
                run(new String[]{"node", new File(code, "engine.mjs").getPath(), data.getPath(), downloads(app).getPath(),
                        new File(code, "public").getPath(), status.getPath()});
                fail(status, "stopped");
            } catch (IOException | ErrnoException | PackageManager.NameNotFoundException | LinkageError e) {
                Log.e(TAG, "could not start", e);
                fail(status, "could not start");
            }
        }, "engine", 8 << 20).start();
    }

    /** Where to reach the engine: {port, key}, or {error}. Null while it is starting. */
    static JSONObject ready(Context context) {
        return read(new File(statusFolder(context), "ready.json"));
    }

    /** What it is doing: {downloading, speed, done}. Null if unknown. */
    static JSONObject status(Context context) {
        return read(new File(statusFolder(context), "status.json"));
    }

    /** The public Downloads folder, so finished files show up in any file app. */
    static File downloads(Context context) {
        // Android 10 only lets apps write to their own folder this way.
        if (Build.VERSION.SDK_INT < 30) return context.getExternalFilesDir(Environment.DIRECTORY_DOWNLOADS);
        return new File(Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS), "Electromagnet");
    }

    static File statusFolder(Context context) {
        File dir = new File(context.getNoBackupFilesDir(), "status");
        dir.mkdirs();
        return dir;
    }

    private static JSONObject read(File file) {
        try {
            return new JSONObject(new String(Files.readAllBytes(file.toPath()), StandardCharsets.UTF_8));
        } catch (IOException | JSONException e) {
            return null;
        }
    }

    private static void fail(File status, String why) {
        try (OutputStream out = new FileOutputStream(new File(status, "ready.json"))) {
            out.write(("{\"error\":\"" + why + "\"}").getBytes(StandardCharsets.UTF_8));
        } catch (IOException e) {
            Log.e(TAG, "could not report", e);
        }
    }

    /** Copies the engine's files out of the APK, once for each installed version. */
    private static File unpack(Context app) throws IOException, PackageManager.NameNotFoundException {
        long installed = app.getPackageManager().getPackageInfo(app.getPackageName(), 0).lastUpdateTime;
        File dir = new File(app.getNoBackupFilesDir(), "engine");
        File mark = new File(dir, "installed-" + installed);
        if (mark.exists()) return dir;
        delete(dir);
        copyAssets(app, "engine", dir);
        if (!mark.createNewFile()) throw new IOException("could not finish unpacking");
        return dir;
    }

    private static void copyAssets(Context app, String from, File to) throws IOException {
        String[] names = app.getAssets().list(from);
        if (names != null && names.length > 0) {
            if (!to.isDirectory() && !to.mkdirs()) throw new IOException("could not create " + to);
            for (String name : names) copyAssets(app, from + "/" + name, new File(to, name));
            return;
        }
        try (InputStream in = app.getAssets().open(from); OutputStream out = new FileOutputStream(to)) {
            byte[] buffer = new byte[16384];
            for (int n; (n = in.read(buffer)) > 0; ) out.write(buffer, 0, n);
        }
    }

    private static void delete(File file) {
        File[] inside = file.listFiles();
        if (inside != null) for (File f : inside) delete(f);
        file.delete();
    }
}
