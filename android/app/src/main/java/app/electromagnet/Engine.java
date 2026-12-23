package app.electromagnet;

import android.content.Context;
import android.os.Build;
import android.os.Environment;
import android.util.Log;

import org.json.JSONException;
import org.json.JSONObject;

import java.io.File;
import java.util.function.BiConsumer;
import java.util.function.Consumer;
import java.util.function.Supplier;

/**
 * The torrent engine, running inside this app. It answers only on 127.0.0.1,
 * and only to whoever has its key, which is kept in the app's private storage.
 */
final class Engine {
    private static boolean started;
    // Not private, so tests can stand in for the engine.
    /** Where to reach the engine: {port, key}, or {error}. Null while it is starting. */
    static volatile JSONObject ready;
    static volatile Supplier<String> activity = () -> null;
    static volatile BiConsumer<String, String> folder = (id, label) -> {};
    static volatile Consumer<String> holder = reason -> {};
    static volatile Consumer<Boolean> network = vpn -> {};
    static volatile Consumer<Boolean> pauser = pause -> {};

    private Engine() {}

    /** Starts it and returns {port, key}, or {error}. */
    private static native String begin(String data, String downloads);

    private static native String activity();

    /** New torrents go to this folder from now on. An empty one means the normal folder. */
    static native void choose(String folder, String label);

    /** Why nothing may run right now: "wifi", "vpn", "charging" or "battery". Empty if all is well. */
    static native void hold(String reason);

    /** Whether a VPN is on. The engine never opens a port on the router while one is. */
    static native void vpn(boolean on);

    static native void pauseAll(boolean pause);

    private static Context app;

    // The next two are called by the engine, for files in a chosen folder.

    static int open(String folder, String path, boolean create) {
        return ChosenFolder.open(app, folder, path, create);
    }

    static int delete(String folder, String path, boolean isFolder) {
        return ChosenFolder.delete(app, folder, path, isFolder);
    }

    /** Starts the engine once. It then runs for as long as Android keeps the app alive. */
    static synchronized void start(Context context) {
        if (started) return;
        started = true;
        app = context.getApplicationContext();
        new Thread(() -> {
            JSONObject answer;
            try {
                System.loadLibrary("electromagnet");
                answer = parse(begin(new File(app.getNoBackupFilesDir(), "data").getPath(), downloads(app).getPath()));
                activity = Engine::activity;
                folder = Engine::choose;
                holder = Engine::hold;
                network = Engine::vpn;
                pauser = Engine::pauseAll;
            } catch (LinkageError e) {
                Log.e("engine", "could not start", e);
                answer = parse("{\"error\":\"could not start\"}");
            }
            ready = answer;
            // Earlier versions unpacked their engine here.
            for (String old : new String[]{"engine", "status"}) delete(new File(app.getNoBackupFilesDir(), old));
        }, "engine").start();
    }

    /** What it is doing: {downloading, speed, done}. Null while it is starting. */
    static JSONObject status() {
        return parse(activity.get());
    }

    /** The public Downloads folder, so finished files show up in any file app. */
    static File downloads(Context context) {
        // Android 10 only lets apps write to their own folder this way.
        if (Build.VERSION.SDK_INT < 30) return context.getExternalFilesDir(Environment.DIRECTORY_DOWNLOADS);
        return new File(Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS), "ElectroMagnet");
    }

    private static JSONObject parse(String json) {
        try {
            return json == null ? null : new JSONObject(json);
        } catch (JSONException e) {
            return null;
        }
    }

    private static void delete(File file) {
        File[] inside = file.listFiles();
        if (inside != null) for (File f : inside) delete(f);
        file.delete();
    }
}
