package app.electromagnet;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertThrows;
import static org.junit.Assert.assertTrue;
import static org.robolectric.Shadows.shadowOf;

import android.app.Activity;
import android.app.Application;
import android.app.NotificationManager;
import android.content.Context;
import android.content.Intent;
import android.net.ConnectivityManager;
import android.net.NetworkCapabilities;
import android.net.Uri;
import android.os.BatteryManager;
import android.os.Looper;
import android.os.PowerManager;
import android.provider.Settings;
import android.view.View;
import android.webkit.WebResourceRequest;
import android.webkit.WebView;
import android.widget.TextView;

import org.json.JSONObject;
import org.junit.Before;
import org.junit.Test;
import org.junit.runner.RunWith;
import org.robolectric.Robolectric;
import org.robolectric.RobolectricTestRunner;
import org.robolectric.RuntimeEnvironment;
import org.robolectric.android.controller.ActivityController;
import org.robolectric.annotation.Config;
import org.robolectric.shadows.ShadowNetworkCapabilities;
import org.robolectric.shadows.ShadowPowerManager;
import org.robolectric.shadows.ShadowToast;

import java.io.ByteArrayInputStream;
import java.io.File;
import java.io.FileNotFoundException;
import java.nio.file.Files;
import java.time.Duration;
import java.util.ArrayList;
import java.util.Collections;
import java.util.IdentityHashMap;
import java.util.List;
import java.util.Set;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.stream.Collectors;
import java.util.stream.Stream;

@RunWith(RobolectricTestRunner.class)
@Config(sdk = {29, 34})
public class MainActivityTest {
    private static final String BASE = "http://127.0.0.1:8787";
    private static final String MAGNET = "magnet:?xt=urn:btih:dd8255ecdc7ca55fb0bbf81323d87062db1f6d1c&dn=Big+Buck+Bunny";

    private ActivityController<MainActivity> open(Intent intent) {
        return Robolectric.buildActivity(MainActivity.class, intent).setup();
    }

    /** Stands in for the engine, which can't run in these tests. */
    private void engineIsReady(String json) throws Exception {
        Engine.ready = new JSONObject(json);
        shadowOf(Looper.getMainLooper()).idleFor(Duration.ofSeconds(1));
    }

    private MainActivity openReady(Intent intent) throws Exception {
        MainActivity a = open(intent).get();
        engineIsReady("{\"port\":8787,\"key\":\"abc\"}");
        return a;
    }

    private static void finishLoading(WebView web) {
        shadowOf(web).getWebViewClient().onPageFinished(web, BASE + "/");
    }

    @Before
    public void noRealEngine() throws Exception {
        java.lang.reflect.Field started = Engine.class.getDeclaredField("started");
        started.setAccessible(true);
        started.set(null, true);
        Engine.ready = null;
        Engine.activity = () -> null;
    }

    @Test
    public void waitsForTheEngineThenSignsInByItself() throws Exception {
        MainActivity a = open(new Intent(Intent.ACTION_MAIN)).get();
        WebView web = a.findViewById(R.id.web);
        assertNull(shadowOf(web).getLastLoadedUrl());
        engineIsReady("{\"port\":8787,\"key\":\"abc\"}");
        assertEquals(BASE + "/#key=abc", shadowOf(web).getLastLoadedUrl());
        finishLoading(web);
        assertEquals(View.VISIBLE, web.getVisibility());
        assertEquals(View.GONE, a.findViewById(R.id.starting).getVisibility());
    }

    @Test
    public void saysSoIfTheEngineCannotStart() throws Exception {
        MainActivity a = open(new Intent(Intent.ACTION_MAIN)).get();
        engineIsReady("{\"error\":\"no\"}");
        assertEquals(a.getString(R.string.error_start), ((TextView) a.findViewById(R.id.error)).getText().toString());
    }

    @Test
    public void onlyDownloadedFilesCanBeOpened() throws Exception {
        Context app = RuntimeEnvironment.getApplication();
        File root = Engine.downloads(app);
        assertTrue(new File(root, "Film").mkdirs());
        Files.write(new File(root, "Film/a film.mp4").toPath(), new byte[]{1});
        File secret = new File(root.getParentFile(), "secret.txt");
        Files.write(secret.toPath(), new byte[]{1});
        assertNotNull(FilesProvider.uriFor(app, "Film/a film.mp4"));
        for (String bad : new String[]{"../secret.txt", "Film/../../secret.txt", "Film", "", "missing.mp4", secret.getPath()}) {
            assertNull(bad, FilesProvider.uriFor(app, bad));
        }
        assertThrows(FileNotFoundException.class, () -> new FilesProviderIn(app).openFile(Uri.parse("content://app.electromagnet.files/..%2Fsecret.txt"), "r"));
        assertThrows(FileNotFoundException.class, () -> new FilesProviderIn(app).openFile(FilesProvider.uriFor(app, "Film/a film.mp4"), "rw"));
    }

    private static class FilesProviderIn extends FilesProvider {
        FilesProviderIn(Context context) {
            attachInfo(context, new android.content.pm.ProviderInfo());
        }
    }

    @Test
    public void staysAwakeOnlyWhileDownloading() throws Exception {
        Context app = RuntimeEnvironment.getApplication();
        DownloadService.appVisible = false;
        DownloadService s = Robolectric.buildService(DownloadService.class).create().get();
        Engine.activity = () -> "{\"downloading\":2,\"speed\":1000,\"done\":null}";
        shadowOf(Looper.getMainLooper()).idleFor(Duration.ofSeconds(3));
        assertNotNull(shadowOf(s).getLastForegroundNotification());
        assertTrue(ShadowPowerManager.getLatestWakeLock().isHeld());
        Engine.activity = () -> "{\"downloading\":0,\"speed\":0,\"done\":{\"id\":\"x\",\"name\":\"Film\",\"at\":5}}";
        shadowOf(Looper.getMainLooper()).idleFor(Duration.ofSeconds(3));
        assertTrue(shadowOf(s).isForegroundStopped());
        assertFalse(ShadowPowerManager.getLatestWakeLock().isHeld());
        assertFalse(DownloadService.wasDownloading(app));
        assertEquals(1, shadowOf(app.getSystemService(android.app.NotificationManager.class)).size());
    }

    @Test
    public void downloadsCarryOnAfterThePhoneRestarts() {
        Application app = RuntimeEnvironment.getApplication();
        new StartReceiver().onReceive(app, new Intent(Intent.ACTION_BOOT_COMPLETED));
        assertNull(shadowOf(app).getNextStartedService());
        app.getSharedPreferences("downloads", Context.MODE_PRIVATE).edit().putBoolean("downloading", true).commit();
        new StartReceiver().onReceive(app, new Intent(Intent.ACTION_BOOT_COMPLETED));
        assertNotNull(shadowOf(app).getNextStartedService());
        // It shows its notification at once, before the engine has started.
        DownloadService s = Robolectric.buildService(DownloadService.class).create().get();
        assertNotNull(shadowOf(s).getLastForegroundNotification());
        assertTrue(ShadowPowerManager.getLatestWakeLock().isHeld());
    }

    @Test
    public void asksOnceToRunInTheBackground() {
        Application app = RuntimeEnvironment.getApplication();
        Engine.activity = () -> "{\"downloading\":1,\"speed\":0,\"done\":null}";
        DownloadService.appVisible = true;
        DownloadService s = Robolectric.buildService(DownloadService.class).create().get();
        shadowOf(Looper.getMainLooper()).idleFor(Duration.ofSeconds(5));
        assertEquals(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, shadowOf(s).getNextStartedActivity().getAction());
        assertNull(shadowOf(s).getNextStartedActivity());
        shadowOf(app.getSystemService(PowerManager.class)).setIgnoringBatteryOptimizations(app.getPackageName(), true);
        assertFalse(DownloadService.askToStayOn(app));
    }

    @Test
    public void magnetLinksWaitForThePageThenAreOffered() throws Exception {
        MainActivity a = openReady(new Intent(Intent.ACTION_VIEW, Uri.parse(MAGNET)));
        WebView web = a.findViewById(R.id.web);
        finishLoading(web);
        assertEquals(BASE + "/#add=" + Uri.encode(MAGNET), shadowOf(web).getLastLoadedUrl());
    }

    @Test
    public void sharedTextIsIgnoredUnlessItIsAMagnetLink() throws Exception {
        ActivityController<MainActivity> c = open(new Intent(Intent.ACTION_MAIN));
        engineIsReady("{\"port\":8787,\"key\":\"abc\"}");
        WebView web = c.get().findViewById(R.id.web);
        finishLoading(web);
        c.newIntent(new Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, "javascript:alert(1)"));
        assertEquals(BASE + "/#key=abc", shadowOf(web).getLastLoadedUrl());
        c.newIntent(new Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, MAGNET));
        assertEquals(BASE + "/#add=" + Uri.encode(MAGNET), shadowOf(web).getLastLoadedUrl());
    }

    @Test
    public void torrentFilesAreHandedToThePageAsData() throws Exception {
        Uri uri = Uri.parse("content://files/1");
        shadowOf(RuntimeEnvironment.getApplication().getContentResolver()).registerInputStream(uri, new ByteArrayInputStream("d4:infoe".getBytes()));
        MainActivity a = openReady(new Intent(Intent.ACTION_VIEW).setDataAndType(uri, "application/x-bittorrent"));
        WebView web = a.findViewById(R.id.web);
        finishLoading(web);
        String script = shadowOf(web).getLastEvaluatedJavascript();
        assertTrue(script, script.contains("electromagnet:torrent") && script.contains("ZDQ6aW5mb2U="));
    }

    @Test
    public void theWebViewIsLockedDown() throws Exception {
        MainActivity a = openReady(new Intent(Intent.ACTION_MAIN));
        WebView web = a.findViewById(R.id.web);
        assertFalse(web.getSettings().getAllowFileAccess());
        assertFalse(web.getSettings().getAllowContentAccess());
        assertTrue(shadowOf(web).getWebViewClient().shouldOverrideUrlLoading(web, request("http://127.0.0.1:87870/")));
        assertTrue(shadowOf(web).getWebViewClient().shouldOverrideUrlLoading(web, request("https://example.com/")));
        assertFalse(shadowOf(web).getWebViewClient().shouldOverrideUrlLoading(web, request(BASE + "/")));
    }

    @Test
    public void aFolderIsChosenWithThePhonesPicker() throws Exception {
        List<String> chosen = new ArrayList<>();
        Engine.folder = (id, label) -> chosen.add(id + " " + label);
        ActivityController<MainActivity> c = open(new Intent(Intent.ACTION_MAIN));
        engineIsReady("{\"port\":8787,\"key\":\"abc\"}");
        MainActivity a = c.get();
        WebView web = a.findViewById(R.id.web);
        finishLoading(web);
        assertTrue(shadowOf(web).getWebViewClient().shouldOverrideUrlLoading(web, request("electromagnet-folder:pick")));
        Intent pick = shadowOf(a).getNextStartedActivity();
        assertEquals(Intent.ACTION_OPEN_DOCUMENT_TREE, pick.getAction());

        // Only the phone's own storage and memory cards will do.
        shadowOf(a).receiveResult(pick, Activity.RESULT_OK, new Intent().setData(Uri.parse("content://cloud.example/tree/x")));
        assertEquals(0, chosen.size());
        assertEquals(a.getString(R.string.error_folder), ShadowToast.getTextOfLatestToast());

        Uri tree = Uri.parse("content://com.android.externalstorage.documents/tree/primary%3AMovies%2FTorrents");
        web.loadUrl(BASE + "/");
        shadowOf(web).getWebViewClient().shouldOverrideUrlLoading(web, request("electromagnet-folder:pick"));
        shadowOf(a).receiveResult(shadowOf(a).getNextStartedActivity(), Activity.RESULT_OK, new Intent().setData(tree));
        assertEquals(List.of(tree + " Movies/Torrents"), chosen);
        assertEquals(tree, a.getContentResolver().getPersistedUriPermissions().get(0).getUri());
        assertTrue(shadowOf(web).getLastEvaluatedJavascript().contains("electromagnet:folder"));

        shadowOf(web).getWebViewClient().shouldOverrideUrlLoading(web, request("electromagnet-folder:normal"));
        assertEquals(" ", chosen.get(1));
    }

    @Test
    @Config(qualifiers = "night")
    public void theStripsFollowTheGreyDarkMode() throws Exception {
        MainActivity a = openReady(new Intent(Intent.ACTION_MAIN));
        WebView web = a.findViewById(R.id.web);
        assertEquals(0xFF000000, behindThePage(a));
        assertTrue("the page is told", web.getSettings().getUserAgentString().endsWith(" Night ElectromagnetPhone"));
        assertTrue(shadowOf(web).getWebViewClient().shouldOverrideUrlLoading(web, request("electromagnet-look:grey")));
        assertEquals(0xFF252628, behindThePage(a));
        shadowOf(web).getWebViewClient().shouldOverrideUrlLoading(web, request("electromagnet-look:pink"));
        assertEquals("only what is known", 0xFF252628, behindThePage(a));
        assertEquals("also after opening it again", 0xFF252628, behindThePage(openReady(new Intent(Intent.ACTION_MAIN))));
        shadowOf(web).getWebViewClient().shouldOverrideUrlLoading(web, request("electromagnet-look:black"));
        assertEquals(0xFF000000, behindThePage(a));
    }

    private static int behindThePage(MainActivity a) {
        return ((android.graphics.drawable.ColorDrawable) a.findViewById(R.id.root).getBackground()).getColor();
    }

    @Test
    public void theVpnSettingsCanBeOpened() throws Exception {
        MainActivity a = openReady(new Intent(Intent.ACTION_MAIN));
        while (shadowOf(a).getNextStartedActivity() != null) { /* such as the question about notifications */ }
        WebView web = a.findViewById(R.id.web);
        assertTrue(shadowOf(web).getWebViewClient().shouldOverrideUrlLoading(web, request("electromagnet-vpn:")));
        assertEquals(android.provider.Settings.ACTION_VPN_SETTINGS, shadowOf(a).getNextStartedActivity().getAction());
    }

    @Test
    public void rulesAboutThePhoneAreFollowed() throws Exception {
        Application app = RuntimeEnvironment.getApplication();
        ConnectivityManager networks = app.getSystemService(ConnectivityManager.class);
        NetworkCapabilities now = ShadowNetworkCapabilities.newInstance();
        shadowOf(networks).setNetworkCapabilities(networks.getActiveNetwork(), now);
        shadowOf(now).addTransportType(NetworkCapabilities.TRANSPORT_CELLULAR);
        assertEquals("", PhoneRules.reason(app, new JSONObject()));
        assertEquals("wifi", PhoneRules.reason(app, new JSONObject("{\"wifiOnly\":true}")));
        assertEquals("vpn", PhoneRules.reason(app, new JSONObject("{\"vpnOnly\":true,\"wifiOnly\":true}")));
        shadowOf(now).addTransportType(NetworkCapabilities.TRANSPORT_WIFI);
        assertEquals("", PhoneRules.reason(app, new JSONObject("{\"wifiOnly\":true}")));
        assertEquals("vpn", PhoneRules.reason(app, new JSONObject("{\"vpnOnly\":true}")));
        assertFalse(PhoneRules.isOnVpn(app));
        shadowOf(now).addTransportType(NetworkCapabilities.TRANSPORT_VPN);
        assertTrue(PhoneRules.isOnVpn(app));
        assertEquals("", PhoneRules.reason(app, new JSONObject("{\"vpnOnly\":true,\"wifiOnly\":true}")));
        assertEquals("new connections stay inside it", networks.getActiveNetwork(), networks.getBoundNetworkForProcess());
        PhoneRules.reason(app, new JSONObject());
        assertNull(networks.getBoundNetworkForProcess());

        Intent battery = new Intent(Intent.ACTION_BATTERY_CHANGED).putExtra(BatteryManager.EXTRA_SCALE, 100);
        app.sendStickyBroadcast(battery.putExtra(BatteryManager.EXTRA_PLUGGED, 0).putExtra(BatteryManager.EXTRA_LEVEL, 19));
        assertEquals("charging", PhoneRules.reason(app, new JSONObject("{\"chargingOnly\":true}")));
        assertEquals("battery", PhoneRules.reason(app, new JSONObject("{\"batterySaver\":true}")));
        app.sendStickyBroadcast(battery.putExtra(BatteryManager.EXTRA_LEVEL, 20));
        assertEquals("", PhoneRules.reason(app, new JSONObject("{\"batterySaver\":true}")));
        app.sendStickyBroadcast(battery.putExtra(BatteryManager.EXTRA_LEVEL, 5).putExtra(BatteryManager.EXTRA_PLUGGED, BatteryManager.BATTERY_PLUGGED_USB));
        assertEquals("", PhoneRules.reason(app, new JSONObject("{\"batterySaver\":true,\"chargingOnly\":true}")));
    }

    @Test
    public void theNotificationCanPauseAndWaitsForWifi() throws Exception {
        List<String> told = new ArrayList<>();
        Engine.holder = reason -> told.add("hold " + reason);
        Engine.pauser = pause -> told.add("pause " + pause);
        List<Boolean> vpn = new ArrayList<>();
        Engine.network = vpn::add;
        Engine.activity = () -> told.isEmpty()
                ? "{\"downloading\":1,\"speed\":0,\"done\":null,\"held\":null,\"rules\":{\"vpnOnly\":true}}"
                : "{\"downloading\":0,\"waiting\":1,\"speed\":0,\"done\":null,\"held\":\"vpn\",\"rules\":{\"vpnOnly\":true}}";
        DownloadService.appVisible = false;
        DownloadService s = Robolectric.buildService(DownloadService.class).create().get();
        shadowOf(Looper.getMainLooper()).idleFor(Duration.ofSeconds(3));
        assertEquals(List.of("hold vpn"), told);
        assertTrue("the engine knows there is no VPN", !vpn.isEmpty() && !vpn.contains(true));
        android.app.Notification shown = shadowOf(s).getLastForegroundNotification();
        assertEquals(s.getString(R.string.waiting_vpn), shown.extras.getString(android.app.Notification.EXTRA_TITLE));
        assertFalse("the phone may sleep", ShadowPowerManager.getLatestWakeLock() != null && ShadowPowerManager.getLatestWakeLock().isHeld());
        assertTrue("it goes on after the phone restarts", DownloadService.wasDownloading(s));
        s.onStartCommand(shadowOf(shown.actions[0].actionIntent).getSavedIntent(), 0, 1);
        assertEquals("pause true", told.get(1));
    }

    @Test
    public void theNotificationStandsStillForAFinger() {
        AtomicInteger speed = new AtomicInteger(100_000);
        AtomicInteger loading = new AtomicInteger(1);
        Engine.holder = reason -> {};
        Engine.network = vpn -> {};
        Engine.activity = () -> "{\"downloading\":" + loading + ",\"speed\":" + speed.addAndGet(50_000) + ",\"done\":null,\"held\":null,\"rules\":{}}";
        DownloadService.appVisible = false;
        DownloadService s = Robolectric.buildService(DownloadService.class).create().get();
        NotificationManager all = s.getSystemService(NotificationManager.class);
        shadowOf(Looper.getMainLooper()).idleFor(Duration.ofSeconds(1));
        Set<android.app.Notification> drawn = Collections.newSetFromMap(new IdentityHashMap<>());
        for (int i = 0; i < 40; i++) {
            shadowOf(Looper.getMainLooper()).idleFor(Duration.ofSeconds(1));
            drawn.add(all.getActiveNotifications()[0].getNotification());
        }
        assertTrue("another speed every two seconds, but drawn " + drawn.size() + " times", drawn.size() >= 3 && drawn.size() <= 5);
        loading.set(2);
        shadowOf(Looper.getMainLooper()).idleFor(Duration.ofSeconds(2));
        assertEquals("another title at once", s.getResources().getQuantityString(R.plurals.downloading, 2, 2),
                all.getActiveNotifications()[0].getNotification().extras.getString(android.app.Notification.EXTRA_TITLE));
        all.cancelAll();
        shadowOf(Looper.getMainLooper()).idleFor(Duration.ofSeconds(2));
        assertEquals("and back if Android took it away", 1, all.getActiveNotifications().length);
        assertEquals(List.of(0L, 7L, 99L, 160_000L, 1_000_000L, 14_000_000L),
                Stream.of(0L, 7L, 99L, 162_345L, 996_000L, 14_340_000L).map(DownloadService::roughly).collect(Collectors.toList()));
    }

    @Test
    public void onlyTheListAndTorrentFilesCanBeSaved() throws Exception {
        MainActivity a = openReady(new Intent(Intent.ACTION_MAIN));
        WebView web = a.findViewById(R.id.web);
        while (shadowOf(a).getNextStartedActivity() != null) { /* such as the question about notifications */ }
        for (String bad : new String[]{"settings\nx", "../secret\nx", "backup", "torrents/x/torrent\nx"}) {
            shadowOf(web).getWebViewClient().shouldOverrideUrlLoading(web, request("electromagnet-save:" + Uri.encode(bad)));
            assertNull(bad, shadowOf(a).getNextStartedActivity());
        }
        shadowOf(web).getWebViewClient().shouldOverrideUrlLoading(web, request("electromagnet-save:" + Uri.encode("backup\nMy list.json")));
        Intent save = shadowOf(a).getNextStartedActivity();
        assertEquals(Intent.ACTION_CREATE_DOCUMENT, save.getAction());
        assertEquals("My list.json", save.getStringExtra(Intent.EXTRA_TITLE));
    }

    @Test
    public void memoryCardsAreCalledThat() {
        Context app = RuntimeEnvironment.getApplication();
        assertEquals("Memory card/Films", ChosenFolder.label(app, Uri.parse("content://com.android.externalstorage.documents/tree/1234-ABCD%3AFilms")));
        assertEquals("Memory card", ChosenFolder.label(app, Uri.parse("content://com.android.externalstorage.documents/tree/1234-ABCD%3A")));
    }

    @Test
    public void foldersThatWereNeverChosenCannotBeReached() {
        Context app = RuntimeEnvironment.getApplication();
        String folder = "content://com.android.externalstorage.documents/tree/primary%3ADocuments";
        assertEquals(-android.system.OsConstants.ENODEV, ChosenFolder.open(app, folder, "a.txt", true));
        assertThrows(FileNotFoundException.class, () -> ChosenFolder.read(app, folder, "a.txt"));
        assertNull(FilesProvider.uriFor(app, folder + "\na.txt"));
    }

    private static WebResourceRequest request(String url) {
        return new WebResourceRequest() {
            public Uri getUrl() { return Uri.parse(url); }
            public boolean isForMainFrame() { return true; }
            public boolean isRedirect() { return false; }
            public boolean hasGesture() { return true; }
            public String getMethod() { return "GET"; }
            public java.util.Map<String, String> getRequestHeaders() { return null; }
        };
    }
}
