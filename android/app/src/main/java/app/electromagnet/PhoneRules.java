package app.electromagnet;

import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.net.ConnectivityManager;
import android.net.Network;
import android.net.NetworkCapabilities;
import android.os.BatteryManager;

import org.json.JSONObject;

/** Whether the phone is in a state in which its owner wants torrents to run. */
final class PhoneRules {
    private static final int LOW_BATTERY = 20;

    private PhoneRules() {}

    static boolean isOnVpn(Context context) {
        ConnectivityManager networks = context.getSystemService(ConnectivityManager.class);
        NetworkCapabilities now = networks.getNetworkCapabilities(networks.getActiveNetwork());
        return now != null && now.hasTransport(NetworkCapabilities.TRANSPORT_VPN);
    }

    /** Why nothing may run right now, or an empty text. `rules` are the settings, as the engine reports them. */
    static String reason(Context context, JSONObject rules) {
        ConnectivityManager networks = context.getSystemService(ConnectivityManager.class);
        Network network = networks.getActiveNetwork();
        NetworkCapabilities now = network == null ? null : networks.getNetworkCapabilities(network);
        boolean vpnOnly = rules.optBoolean("vpnOnly");
        boolean vpn = now != null && now.hasTransport(NetworkCapabilities.TRANSPORT_VPN);
        // Ties new connections to the VPN. If it drops, they fail instead of going around it.
        if (vpnOnly && vpn) networks.bindProcessToNetwork(network);
        else if (!vpnOnly && networks.getBoundNetworkForProcess() != null) networks.bindProcessToNetwork(null);

        if (vpnOnly && !vpn) return "vpn";
        // A VPN also says what it runs over.
        if (rules.optBoolean("wifiOnly") && (now == null
                || !(now.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) || now.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET)))) return "wifi";
        // What Android itself shows. Asking the battery directly gives odd answers on some phones.
        Intent battery = context.registerReceiver(null, new IntentFilter(Intent.ACTION_BATTERY_CHANGED));
        if (battery == null || battery.getIntExtra(BatteryManager.EXTRA_PLUGGED, 0) != 0) return "";
        if (rules.optBoolean("chargingOnly")) return "charging";
        int level = battery.getIntExtra(BatteryManager.EXTRA_LEVEL, -1) * 100 / Math.max(1, battery.getIntExtra(BatteryManager.EXTRA_SCALE, 100));
        return rules.optBoolean("batterySaver") && level >= 0 && level < LOW_BATTERY ? "battery" : "";
    }
}
