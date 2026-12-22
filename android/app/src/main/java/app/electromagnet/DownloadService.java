package app.electromagnet;

import android.annotation.SuppressLint;
import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.ActivityNotFoundException;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.content.pm.ServiceInfo;
import android.net.Uri;
import android.net.wifi.WifiManager;
import android.os.Build;
import android.os.Handler;
import android.os.IBinder;
import android.os.Looper;
import android.os.PowerManager;
import android.provider.Settings;
import android.text.format.Formatter;
import android.util.Log;

import org.json.JSONObject;

/** Keeps the phone awake and downloading, with a notification, for as long as something is downloading. */
public class DownloadService extends Service {
    private static final int ACTIVE = 1;
    private static final long CHECK_MS = 2000;
    private static final long AWAKE_MS = 60_000;

    static boolean appVisible;

    private final Handler handler = new Handler(Looper.getMainLooper());
    private NotificationManager notifications;
    private PowerManager.WakeLock awake;
    private WifiManager.WifiLock wifi;
    private SharedPreferences prefs;
    private boolean inForeground;

    @Override
    public void onCreate() {
        super.onCreate();
        prefs = prefs(this);
        notifications = getSystemService(NotificationManager.class);
        notifications.createNotificationChannel(new NotificationChannel("active", getString(R.string.channel_active), NotificationManager.IMPORTANCE_LOW));
        notifications.createNotificationChannel(new NotificationChannel("done", getString(R.string.channel_done), NotificationManager.IMPORTANCE_DEFAULT));
        awake = getSystemService(PowerManager.class).newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "electromagnet:download");
        awake.setReferenceCounted(false);
        wifi = fullSpeedWifi();
        // Restarted by Android, or by the phone: say so at once, because that is only allowed in the first moments.
        if (wasDownloading(this)) keepGoing(getString(R.string.starting), null);
        Engine.start(this);
        handler.post(this::check);
    }

    @Override
    public int onStartCommand(Intent intent, int flags, int id) {
        return START_STICKY; // comes back by itself if Android needed the memory
    }

    private static SharedPreferences prefs(Context context) {
        return context.getSharedPreferences("downloads", MODE_PRIVATE);
    }

    /** Whether something was still downloading when the app last ran. */
    static boolean wasDownloading(Context context) {
        return prefs(context).getBoolean("downloading", false);
    }

    @SuppressWarnings("deprecation") // newer versions of Android decide this themselves
    private WifiManager.WifiLock fullSpeedWifi() {
        WifiManager.WifiLock lock = getSystemService(WifiManager.class).createWifiLock(WifiManager.WIFI_MODE_FULL_HIGH_PERF, "electromagnet:download");
        lock.setReferenceCounted(false);
        return lock;
    }

    private void check() {
        JSONObject status = Engine.status();
        if (status != null) {
            int downloading = status.optInt("downloading");
            if (wasDownloading(this) != downloading > 0) prefs.edit().putBoolean("downloading", downloading > 0).apply();
            if (downloading > 0) {
                keepGoing(getResources().getQuantityString(R.plurals.downloading, downloading, downloading),
                        getString(R.string.speed, Formatter.formatShortFileSize(this, status.optLong("speed"))));
                askToStayOn();
            } else {
                rest();
            }
            announce(status.optJSONObject("done"));
        }
        handler.postDelayed(this::check, CHECK_MS);
    }

    /** With the first download, asks once whether Android may leave the app running. */
    private void askToStayOn() {
        if (!appVisible || prefs.getBoolean("asked", false)) return;
        prefs.edit().putBoolean("asked", true).apply();
        askToStayOn(this);
    }

    /** False if it is already allowed, or this phone has no such setting. */
    @SuppressLint("BatteryLife") // downloading for hours in the background is what this app is for
    static boolean askToStayOn(Context context) {
        if (context.getSystemService(PowerManager.class).isIgnoringBatteryOptimizations(context.getPackageName())) return false;
        try {
            context.startActivity(new Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, Uri.parse("package:" + context.getPackageName()))
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
            return true;
        } catch (ActivityNotFoundException e) {
            return false;
        }
    }

    private void keepGoing(String title, String text) {
        awake.acquire(AWAKE_MS); // renewed by the next check, so it can't be left on
        if (!wifi.isHeld()) wifi.acquire();
        Notification n = new Notification.Builder(this, "active")
                .setSmallIcon(R.drawable.ic_notification)
                .setContentTitle(title)
                .setContentText(text)
                .setContentIntent(openApp())
                .setOnlyAlertOnce(true)
                .setOngoing(true)
                .build();
        if (inForeground) {
            notifications.notify(ACTIVE, n);
            return;
        }
        try {
            if (Build.VERSION.SDK_INT >= 34) startForeground(ACTIVE, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE);
            else startForeground(ACTIVE, n);
            inForeground = true;
        } catch (IllegalStateException e) {
            // Android only allows this while the app is open. It is tried again at the next check.
            Log.w("downloads", "not allowed to run in the background yet");
        }
    }

    private void rest() {
        letSleep();
        if (!inForeground) return;
        stopForeground(STOP_FOREGROUND_REMOVE);
        inForeground = false;
    }

    private void letSleep() {
        if (awake.isHeld()) awake.release();
        if (wifi.isHeld()) wifi.release();
    }

    private void announce(JSONObject done) {
        if (done == null) return;
        long at = done.optLong("at");
        if (at <= prefs.getLong("announced", 0)) return;
        prefs.edit().putLong("announced", at).apply();
        if (appVisible) return;
        notifications.notify(done.optString("id"), ACTIVE, new Notification.Builder(this, "done")
                .setSmallIcon(R.drawable.ic_notification)
                .setContentTitle(getString(R.string.finished))
                .setContentText(done.optString("name"))
                .setContentIntent(openApp())
                .setAutoCancel(true)
                .build());
    }

    private PendingIntent openApp() {
        return PendingIntent.getActivity(this, 0, new Intent(this, MainActivity.class), PendingIntent.FLAG_IMMUTABLE);
    }

    @Override
    public void onDestroy() {
        handler.removeCallbacksAndMessages(null);
        letSleep();
        super.onDestroy();
    }

    @Override
    public IBinder onBind(Intent intent) {
        return null;
    }
}
