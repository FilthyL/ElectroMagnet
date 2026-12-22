package app.electromagnet;

import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;

/** Carries on with unfinished downloads after the phone restarts or the app is updated. */
public class StartReceiver extends BroadcastReceiver {
    @Override
    public void onReceive(Context context, Intent intent) {
        String why = intent.getAction();
        if (!Intent.ACTION_BOOT_COMPLETED.equals(why) && !Intent.ACTION_MY_PACKAGE_REPLACED.equals(why)) return;
        if (DownloadService.wasDownloading(context)) context.startForegroundService(new Intent(context, DownloadService.class));
    }
}
