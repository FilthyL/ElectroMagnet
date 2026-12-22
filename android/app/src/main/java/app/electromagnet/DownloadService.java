package app.electromagnet;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.Intent;
import android.content.SharedPreferences;
import android.content.pm.ServiceInfo;
import android.os.Build;
import android.os.Handler;
import android.os.IBinder;
import android.os.Looper;
import android.os.PowerManager;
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
    private SharedPreferences prefs;
    private boolean inForeground;

    @Override
    public void onCreate() {
        super.onCreate();
        prefs = getSharedPreferences("downloads", MODE_PRIVATE);
        notifications = getSystemService(NotificationManager.class);
        notifications.createNotificationChannel(new NotificationChannel("active", getString(R.string.channel_active), NotificationManager.IMPORTANCE_LOW));
        notifications.createNotificationChannel(new NotificationChannel("done", getString(R.string.channel_done), NotificationManager.IMPORTANCE_DEFAULT));
        awake = getSystemService(PowerManager.class).newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "electromagnet:download");
        awake.setReferenceCounted(false);
        Engine.start(this);
        handler.post(this::check);
    }

    @Override
    public int onStartCommand(Intent intent, int flags, int id) {
        return START_STICKY; // comes back by itself if Android needed the memory
    }

    private void check() {
        JSONObject status = Engine.status(this);
        if (status != null) {
            int downloading = status.optInt("downloading");
            if (downloading > 0) keepGoing(downloading, status.optLong("speed"));
            else rest();
            announce(status.optJSONObject("done"));
        }
        handler.postDelayed(this::check, CHECK_MS);
    }

    private void keepGoing(int count, long speed) {
        awake.acquire(AWAKE_MS); // renewed by the next check, so it can't be left on
        Notification n = new Notification.Builder(this, "active")
                .setSmallIcon(R.drawable.ic_notification)
                .setContentTitle(getResources().getQuantityString(R.plurals.downloading, count, count))
                .setContentText(getString(R.string.speed, Formatter.formatShortFileSize(this, speed)))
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
        if (awake.isHeld()) awake.release();
        if (!inForeground) return;
        stopForeground(STOP_FOREGROUND_REMOVE);
        inForeground = false;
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
        if (awake.isHeld()) awake.release();
        super.onDestroy();
    }

    @Override
    public IBinder onBind(Intent intent) {
        return null;
    }
}
