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
import android.net.ConnectivityManager;
import android.net.Network;
import android.net.NetworkCapabilities;
import android.net.Uri;
import android.net.wifi.WifiManager;
import android.os.Build;
import android.os.Handler;
import android.os.IBinder;
import android.os.Looper;
import android.os.PowerManager;
import android.os.SystemClock;
import android.provider.Settings;
import android.service.notification.StatusBarNotification;
import android.text.format.Formatter;
import android.util.Log;

import org.json.JSONObject;

import java.util.Objects;

/** Keeps the phone awake and downloading, with a notification, for as long as something is downloading. */
public class DownloadService extends Service {
    private static final int ACTIVE = 1;
    private static final long CHECK_MS = 2000;
    private static final long NEW_TEXT_MS = 10_000;
    private static final long AWAKE_MS = 60_000;
    private static final String PAUSE = "app.electromagnet.PAUSE";
    private static final String RESUME = "app.electromagnet.RESUME";

    static boolean appVisible;

    private final Handler handler = new Handler(Looper.getMainLooper());
    private NotificationManager notifications;
    private PowerManager.WakeLock awake;
    private WifiManager.WifiLock wifi;
    private SharedPreferences prefs;
    private boolean inForeground;
    private boolean pausedHere;
    /** The title and the button of the notification now, its text, and since when. */
    private String shown;
    private String shownText;
    private long shownAt;
    /** Torrents may have to stop the moment Wi-Fi or a VPN goes away. */
    private final ConnectivityManager.NetworkCallback onNetwork = new ConnectivityManager.NetworkCallback() {
        @Override
        public void onCapabilitiesChanged(Network network, NetworkCapabilities now) {
            checkNow();
        }

        @Override
        public void onLost(Network network) {
            checkNow();
        }
    };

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
        getSystemService(ConnectivityManager.class).registerDefaultNetworkCallback(onNetwork, handler);
        handler.post(this::check);
    }

    @Override
    public int onStartCommand(Intent intent, int flags, int id) {
        String action = intent == null ? null : intent.getAction();
        if (PAUSE.equals(action) || RESUME.equals(action)) {
            pausedHere = PAUSE.equals(action);
            if (!pausedHere) keepGoing(getString(R.string.starting), null);
            Engine.pauser.accept(pausedHere);
            checkNow();
        }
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

    private void checkNow() {
        handler.removeCallbacksAndMessages(null);
        check();
    }

    private void check() {
        JSONObject status = Engine.status();
        if (status != null) {
            boolean vpn = PhoneRules.isOnVpn(this);
            if (status.isNull("vpn") || status.optBoolean("vpn") != vpn) Engine.network.accept(vpn);
            JSONObject rules = status.optJSONObject("rules");
            String reason = rules == null ? "" : PhoneRules.reason(this, rules);
            if (!reason.equals(status.optString("held").replace("null", ""))) {
                Engine.holder.accept(reason);
                status = Engine.status();
            }
        }
        if (status != null) {
            int downloading = status.optInt("downloading");
            int waiting = status.optInt("waiting");
            boolean busy = downloading > 0 || waiting > 0;
            if (wasDownloading(this) != busy) prefs.edit().putBoolean("downloading", busy).apply();
            if (downloading > 0) {
                keepGoing(getResources().getQuantityString(R.plurals.downloading, downloading, downloading),
                        getString(R.string.speed, Formatter.formatShortFileSize(this, roughly(status.optLong("speed")))));
                askToStayOn();
            } else if (waiting > 0) {
                // Stays ready to go on, but lets the phone sleep.
                letSleep();
                show(waitingFor(status.optString("held")), null, PAUSE);
            } else {
                rest();
                // Paused with the button of the notification: leave a way to go on.
                if (pausedHere && status.optInt("resting") > 0) {
                    if (isNew(getString(R.string.all_paused), null, RESUME)) notifications.notify(ACTIVE, notification(getString(R.string.all_paused), null, RESUME).build());
                } else if (pausedHere) {
                    notifications.cancel(ACTIVE);
                    shown = null;
                }
                pausedHere = pausedHere && status.optInt("resting") > 0;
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
        show(title, text, PAUSE);
    }

    private String waitingFor(String reason) {
        switch (reason) {
            case "vpn": return getString(R.string.waiting_vpn);
            case "charging": return getString(R.string.waiting_charging);
            case "battery": return getString(R.string.waiting_battery);
            default: return getString(R.string.waiting_wifi);
        }
    }

    /** With one button: pause or resume everything. */
    private Notification.Builder notification(String title, String text, String action) {
        Intent press = new Intent(this, DownloadService.class).setAction(action);
        PendingIntent pressed = PendingIntent.getForegroundService(this, 0, press, PendingIntent.FLAG_IMMUTABLE);
        String label = getString(PAUSE.equals(action) ? R.string.pause : R.string.resume);
        return new Notification.Builder(this, "active")
                .setSmallIcon(R.drawable.ic_notification)
                .setContentTitle(title)
                .setContentText(text)
                .setContentIntent(openApp())
                .setOnlyAlertOnce(true)
                .addAction(new Notification.Action.Builder(null, label, pressed).build());
    }

    /**
     * Whether the notification has to be drawn (again). A tap on its button can get lost while that
     * happens, so another title or button is shown at once, but another speed only now and then.
     */
    private boolean isNew(String title, String text, String action) {
        String now = title + "\n" + action;
        boolean soon = Objects.equals(text, shownText) || SystemClock.elapsedRealtime() - shownAt < NEW_TEXT_MS;
        // Android can take it away a moment after it was shown, when the service leaves the foreground.
        if (now.equals(shown) && soon && isShowing()) return false;
        shown = now;
        shownText = text;
        shownAt = SystemClock.elapsedRealtime();
        return true;
    }

    /** With two digits that mean something: 162345 is 160000. More would only flicker. */
    static long roughly(long bytes) {
        long step = 1;
        while (bytes / step >= 100) step *= 10;
        return (bytes + step / 2) / step * step;
    }

    private boolean isShowing() {
        for (StatusBarNotification one : notifications.getActiveNotifications()) if (one.getId() == ACTIVE) return true;
        return false;
    }

    private void show(String title, String text, String action) {
        boolean isNew = isNew(title, text, action);
        if (inForeground && !isNew) return;
        Notification n = notification(title, text, action).setOngoing(true).build();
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
        shown = null;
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
        getSystemService(ConnectivityManager.class).unregisterNetworkCallback(onNetwork);
        letSleep();
        super.onDestroy();
    }

    @Override
    public IBinder onBind(Intent intent) {
        return null;
    }
}
