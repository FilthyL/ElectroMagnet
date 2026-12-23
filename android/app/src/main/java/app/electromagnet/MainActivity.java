package app.electromagnet;

import android.Manifest;
import android.app.Activity;
import android.content.ActivityNotFoundException;
import android.content.Context;
import android.content.Intent;
import android.content.res.Configuration;
import android.content.pm.ApplicationInfo;
import android.content.pm.PackageManager;
import android.database.Cursor;
import android.graphics.Bitmap;
import android.graphics.Color;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.provider.DocumentsContract;
import android.provider.OpenableColumns;
import android.provider.Settings;
import android.util.Base64;
import android.util.Log;
import android.view.View;
import android.view.ViewGroup;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.webkit.CookieManager;
import android.webkit.RenderProcessGoneDetail;
import android.webkit.ValueCallback;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceError;
import android.webkit.WebResourceRequest;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.FrameLayout;
import android.widget.TextView;
import android.widget.Toast;

import org.json.JSONObject;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.util.regex.Pattern;

/**
 * Shows the app's screens, which come from the torrent engine running inside
 * this same app (see Engine), and hands them magnet links and .torrent files
 * opened elsewhere on the phone. The page gets no access to the phone: there
 * is no JavaScript bridge, and only the engine's own address can be opened.
 */
public class MainActivity extends Activity {
    private static final int PICK_FILE = 1;
    private static final int ASK_NOTIFICATIONS = 2;
    private static final int PICK_FOLDER = 3;
    private static final int SAVE_FILE = 4;
    private static final long POLL_MS = 100;
    private static final String FILE_LINK = "electromagnet-file";
    private static final String BACKGROUND_LINK = "electromagnet-background";
    private static final String VPN_LINK = "electromagnet-vpn";
    private static final String LOOK_LINK = "electromagnet-look";
    private static final String FOLDER_LINK = "electromagnet-folder";
    private static final String SAVE_LINK = "electromagnet-save";
    /** The only two things that can be saved this way: a copy of the list, and a .torrent file. */
    private static final Pattern SAVEABLE = Pattern.compile("(?:backup|torrents/[0-9a-f]{40}/torrent)");
    private static final int MAX_MAGNET = 8192;
    private static final int MAX_TORRENT = 2 * 1024 * 1024;
    // Lets Back close whatever is open on the page, and says what it found.
    private static final String BACK_SCRIPT = "(() => {"
            + "if (document.querySelector('.sheet:not([hidden]), .viewer:not([hidden])')) {"
            + "document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' })); return 'closed' }"
            + "return 'home' })()";

    private final Handler handler = new Handler(Looper.getMainLooper());
    private WebView web;
    private View starting;
    private TextView error;
    private String origin;
    private boolean pageReady;
    private String pendingMagnet;
    private String pendingTorrentScript;
    private ValueCallback<Uri[]> fileCallback;
    private String saving;
    private View fullscreen;
    private WebChromeClient.CustomViewCallback fullscreenCallback;

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        setContentView(R.layout.main);
        web = findViewById(R.id.web);
        starting = findViewById(R.id.starting);
        error = findViewById(R.id.error);
        fitSystemBars();
        setUpWeb();
        // A recreated activity would otherwise offer the same link twice.
        if (state == null) readIntent(getIntent());
        Engine.start(this);
        openWhenReady();
    }

    /** The engine takes a moment to start the first time. */
    private void openWhenReady() {
        JSONObject ready = Engine.ready;
        if (ready == null) {
            handler.postDelayed(this::openWhenReady, POLL_MS);
        } else if (ready.has("error")) {
            error.setText(R.string.error_start);
        } else {
            origin = "http://127.0.0.1:" + ready.optInt("port");
            web.loadUrl(origin + "/#key=" + ready.optString("key"));
        }
    }

    private boolean owns(String url) {
        return origin != null && url != null && url.startsWith(origin + "/");
    }

    // ---------- links and files from other apps ----------

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        setIntent(intent);
        readIntent(intent);
        deliverPending();
    }

    /** Nothing is ever added by itself: the page shows it and you confirm. */
    private void readIntent(Intent intent) {
        if (intent == null) return;
        if (Intent.ACTION_SEND.equals(intent.getAction())) {
            takeMagnet(intent.getStringExtra(Intent.EXTRA_TEXT));
        } else if (Intent.ACTION_VIEW.equals(intent.getAction()) && intent.getData() != null) {
            Uri data = intent.getData();
            if ("magnet".equalsIgnoreCase(data.getScheme())) takeMagnet(data.toString());
            else if ("content".equalsIgnoreCase(data.getScheme())) takeTorrent(data);
        }
    }

    private void takeMagnet(String text) {
        if (text == null) return;
        String magnet = text.trim();
        if (magnet.length() <= MAX_MAGNET && magnet.regionMatches(true, 0, "magnet:?", 0, 8)) pendingMagnet = magnet;
    }

    private void takeTorrent(Uri uri) {
        try (InputStream in = getContentResolver().openInputStream(uri)) {
            if (in == null) throw new IOException("no data");
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            byte[] buffer = new byte[16384];
            for (int n; (n = in.read(buffer)) > 0; ) {
                out.write(buffer, 0, n);
                if (out.size() > MAX_TORRENT) throw new IOException("too large");
            }
            // JSONObject.quote keeps the name and data inside plain strings.
            pendingTorrentScript = "dispatchEvent(new CustomEvent('electromagnet:torrent', { detail: { name: "
                    + JSONObject.quote(nameOf(uri)) + ", data: "
                    + JSONObject.quote(Base64.encodeToString(out.toByteArray(), Base64.NO_WRAP)) + " } }))";
        } catch (IOException | RuntimeException e) {
            Toast.makeText(this, R.string.error_torrent, Toast.LENGTH_LONG).show();
        }
    }

    private String nameOf(Uri uri) {
        try (Cursor c = getContentResolver().query(uri, new String[]{OpenableColumns.DISPLAY_NAME}, null, null, null)) {
            if (c != null && c.moveToFirst() && c.getString(0) != null) return c.getString(0);
        }
        return "download.torrent";
    }

    private void deliverPending() {
        if (!pageReady || !owns(web.getUrl())) return;
        if (pendingMagnet != null) {
            web.loadUrl(origin + "/#add=" + Uri.encode(pendingMagnet));
            pendingMagnet = null;
        }
        if (pendingTorrentScript != null) {
            web.evaluateJavascript(pendingTorrentScript, null);
            pendingTorrentScript = null;
        }
    }

    // ---------- web view ----------

    @SuppressWarnings("SetJavaScriptEnabled") // the app's own page
    private void setUpWeb() {
        WebSettings s = web.getSettings();
        s.setJavaScriptEnabled(true);
        s.setAllowFileAccess(false);
        s.setAllowContentAccess(false);
        s.setGeolocationEnabled(false);
        s.setDomStorageEnabled(true); // so the page can remember the order of the list, and whether to ask for files
        s.setMixedContentMode(WebSettings.MIXED_CONTENT_NEVER_ALLOW);
        s.setTextZoom(100);
        // The page leaves out what only makes sense on a computer, and follows the phone's dark mode.
        boolean night = (getResources().getConfiguration().uiMode & Configuration.UI_MODE_NIGHT_MASK) == Configuration.UI_MODE_NIGHT_YES;
        s.setUserAgentString(s.getUserAgentString() + (night ? " Night" : "") + " ElectromagnetPhone");
        paint();
        CookieManager.getInstance().setAcceptThirdPartyCookies(web, false);
        WebView.setWebContentsDebuggingEnabled((getApplicationInfo().flags & ApplicationInfo.FLAG_DEBUGGABLE) != 0);

        web.setWebViewClient(new WebViewClient() {
            @Override
            public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest request) {
                Uri url = request.getUrl();
                if (FILE_LINK.equals(url.getScheme()) && request.hasGesture()) openFile(url.getSchemeSpecificPart());
                if (BACKGROUND_LINK.equals(url.getScheme()) && request.hasGesture() && !DownloadService.askToStayOn(MainActivity.this)) {
                    Toast.makeText(MainActivity.this, R.string.always_on, Toast.LENGTH_SHORT).show();
                }
                if (VPN_LINK.equals(url.getScheme()) && request.hasGesture()) showVpnSettings();
                if (LOOK_LINK.equals(url.getScheme()) && request.hasGesture()) changeLook(url.getSchemeSpecificPart());
                if (FOLDER_LINK.equals(url.getScheme()) && request.hasGesture()) chooseFolder("pick".equals(url.getSchemeSpecificPart()));
                if (SAVE_LINK.equals(url.getScheme()) && request.hasGesture()) chooseWhereToSave(url.getSchemeSpecificPart());
                return !owns(url.toString()); // anything else is not opened
            }

            @Override
            public void onPageStarted(WebView view, String url, Bitmap icon) {
                pageReady = false;
            }

            @Override
            public void onPageFinished(WebView view, String url) {
                if (!owns(url)) return;
                pageReady = true;
                web.setVisibility(View.VISIBLE);
                starting.setVisibility(View.GONE);
                deliverPending();
            }

            @Override
            public void onReceivedError(WebView view, WebResourceRequest request, WebResourceError e) {
                if (request.isForMainFrame()) showError();
            }

            @Override
            public boolean onRenderProcessGone(WebView view, RenderProcessGoneDetail detail) {
                Log.w("page", "the web viewer is gone, crashed: " + detail.didCrash());
                recreate();
                return true;
            }
        });

        web.setWebChromeClient(new WebChromeClient() {
            @Override
            public boolean onShowFileChooser(WebView view, ValueCallback<Uri[]> callback, FileChooserParams params) {
                if (fileCallback != null) fileCallback.onReceiveValue(null);
                fileCallback = callback;
                // Many file apps don't know the .torrent type, so show every file.
                Intent pick = new Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType("*/*");
                try {
                    startActivityForResult(pick, PICK_FILE);
                } catch (ActivityNotFoundException e) {
                    fileCallback = null;
                    Toast.makeText(MainActivity.this, R.string.error_no_picker, Toast.LENGTH_LONG).show();
                    return false;
                }
                return true;
            }

            @Override
            public void onShowCustomView(View view, CustomViewCallback callback) {
                if (fullscreen != null) {
                    callback.onCustomViewHidden();
                    return;
                }
                fullscreen = view;
                fullscreenCallback = callback;
                view.setBackgroundColor(Color.BLACK);
                ((ViewGroup) getWindow().getDecorView()).addView(view, new FrameLayout.LayoutParams(-1, -1));
                showSystemBars(false);
            }

            @Override
            public void onHideCustomView() {
                leaveFullscreen();
            }
        });

    }

    private void showError() {
        pageReady = false;
        web.setVisibility(View.INVISIBLE);
        starting.setVisibility(View.VISIBLE);
        error.setText(R.string.error_start);
    }

    /** The dark mode is black, or grey if the page says so. The light one stays as it is. */
    private void changeLook(String look) {
        if (!"grey".equals(look) && !"black".equals(look)) return;
        getSharedPreferences("look", MODE_PRIVATE).edit().putBoolean("grey", "grey".equals(look)).apply();
        paint();
    }

    /** Everything around the page: behind the system bars, and before it is there. */
    private void paint() {
        int color = getColor(getSharedPreferences("look", MODE_PRIVATE).getBoolean("grey", false) ? R.color.canvas_grey : R.color.canvas);
        getWindow().getDecorView().setBackgroundColor(color);
        findViewById(R.id.root).setBackgroundColor(color);
        web.setBackgroundColor(color);
    }

    private void showVpnSettings() {
        try {
            startActivity(new Intent(Settings.ACTION_VPN_SETTINGS));
        } catch (ActivityNotFoundException e) {
            Toast.makeText(this, R.string.no_vpn_settings, Toast.LENGTH_LONG).show();
        }
    }

    /** Opens the phone's own folder picker, or goes back to the normal folder. */
    private void chooseFolder(boolean pick) {
        if (!pick) {
            useFolder("", "");
            return;
        }
        // Starts in the phone's storage. "Downloads" in the picker's menu is only a view of it.
        Uri start = DocumentsContract.buildDocumentUri("com.android.externalstorage.documents", "primary:Download");
        Intent choose = new Intent(Intent.ACTION_OPEN_DOCUMENT_TREE).putExtra(DocumentsContract.EXTRA_INITIAL_URI, start);
        try {
            startActivityForResult(choose, PICK_FOLDER);
        } catch (ActivityNotFoundException e) {
            Toast.makeText(this, R.string.error_no_picker, Toast.LENGTH_LONG).show();
        }
    }

    /** `what` is a path of the engine and a file name, on two lines. */
    private void chooseWhereToSave(String what) {
        String[] parts = what.split("\n", 2);
        if (parts.length < 2 || !SAVEABLE.matcher(parts[0]).matches()) return;
        saving = parts[0];
        String type = saving.equals("backup") ? "application/json" : "application/x-bittorrent";
        try {
            startActivityForResult(new Intent(Intent.ACTION_CREATE_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE)
                    .setType(type).putExtra(Intent.EXTRA_TITLE, parts[1]), SAVE_FILE);
        } catch (ActivityNotFoundException e) {
            Toast.makeText(this, R.string.error_no_picker, Toast.LENGTH_LONG).show();
        }
    }

    private void save(String path, Uri to) {
        String address = origin + "/api/" + path;
        String session = CookieManager.getInstance().getCookie(origin);
        Context app = getApplicationContext();
        new Thread(() -> {
            boolean done = false;
            try {
                HttpURLConnection connection = (HttpURLConnection) new URL(address).openConnection();
                connection.setRequestProperty("Cookie", session);
                try (InputStream in = connection.getInputStream(); OutputStream out = app.getContentResolver().openOutputStream(to, "wt")) {
                    byte[] buffer = new byte[16384];
                    for (int n; (n = in.read(buffer)) > 0; ) out.write(buffer, 0, n);
                    done = true;
                } finally {
                    connection.disconnect();
                }
            } catch (IOException | RuntimeException e) {
                Log.w("save", "could not save", e);
            }
            int message = done ? R.string.saved : R.string.error_save;
            handler.post(() -> Toast.makeText(app, message, Toast.LENGTH_LONG).show());
        }, "save").start();
    }

    private void folderPicked(Uri tree) {
        if (!ChosenFolder.isUsable(tree)) {
            Toast.makeText(this, R.string.error_folder, Toast.LENGTH_LONG).show();
            return;
        }
        ChosenFolder.keep(this, tree);
        useFolder(tree.toString(), ChosenFolder.label(this, tree));
    }

    private void useFolder(String folder, String label) {
        Engine.folder.accept(folder, label);
        if (owns(web.getUrl())) web.evaluateJavascript("dispatchEvent(new CustomEvent('electromagnet:folder'))", null);
    }

    /** Opens a finished file in the app you choose. */
    private void openFile(String path) {
        Uri uri = FilesProvider.uriFor(this, path);
        try {
            if (uri == null) throw new ActivityNotFoundException();
            startActivity(new Intent(Intent.ACTION_VIEW)
                    .setDataAndType(uri, getContentResolver().getType(uri))
                    .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION));
        } catch (ActivityNotFoundException | SecurityException e) {
            Toast.makeText(this, R.string.error_open, Toast.LENGTH_LONG).show();
        }
    }

    @Override
    protected void onActivityResult(int code, int result, Intent data) {
        super.onActivityResult(code, result, data);
        if (code == SAVE_FILE && result == RESULT_OK && data != null && data.getData() != null && saving != null) save(saving, data.getData());
        if (code == PICK_FOLDER && result == RESULT_OK && data != null) folderPicked(data.getData());
        if (code != PICK_FILE || fileCallback == null) return;
        fileCallback.onReceiveValue(result == RESULT_OK && data != null && data.getData() != null ? new Uri[]{data.getData()} : null);
        fileCallback = null;
    }

    // ---------- back, system bars ----------

    @Override
    @SuppressWarnings("deprecation") // works on every supported version; see enableOnBackInvokedCallback
    public void onBackPressed() {
        if (fullscreen != null) {
            leaveFullscreen();
        } else if (!pageReady) {
            super.onBackPressed();
        } else {
            web.evaluateJavascript(BACK_SCRIPT, found -> {
                if (!"\"closed\"".equals(found)) moveTaskToBack(true);
            });
        }
    }

    private void leaveFullscreen() {
        if (fullscreen == null) return;
        ((ViewGroup) fullscreen.getParent()).removeView(fullscreen);
        fullscreen = null;
        showSystemBars(true);
        fullscreenCallback.onCustomViewHidden();
        fullscreenCallback = null;
    }

    @SuppressWarnings("deprecation") // the old calls are only used on Android 10
    private void showSystemBars(boolean show) {
        if (Build.VERSION.SDK_INT >= 30) {
            WindowInsetsController bars = getWindow().getInsetsController();
            if (bars == null) return;
            bars.setSystemBarsBehavior(WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE);
            if (show) bars.show(WindowInsets.Type.systemBars());
            else bars.hide(WindowInsets.Type.systemBars());
        } else {
            View decor = getWindow().getDecorView();
            int hidden = View.SYSTEM_UI_FLAG_FULLSCREEN | View.SYSTEM_UI_FLAG_HIDE_NAVIGATION | View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY;
            int flags = decor.getSystemUiVisibility();
            decor.setSystemUiVisibility(show ? flags & ~hidden : flags | hidden);
        }
    }

    /** Draws edge to edge, keeping the page clear of the status and navigation bars. */
    @SuppressWarnings("deprecation") // the old calls are only used on Android 10
    private void fitSystemBars() {
        View root = findViewById(R.id.root);
        View top = findViewById(R.id.top_strip);
        View bottom = findViewById(R.id.bottom_strip);
        if (Build.VERSION.SDK_INT >= 30) getWindow().setDecorFitsSystemWindows(false);
        else root.setSystemUiVisibility(View.SYSTEM_UI_FLAG_LAYOUT_STABLE | View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN | View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION);
        getWindow().setNavigationBarContrastEnforced(false); // or Android darkens the strip behind its buttons
        root.setOnApplyWindowInsetsListener((v, insets) -> {
            int left, up, right, down;
            if (Build.VERSION.SDK_INT >= 30) {
                android.graphics.Insets i = insets.getInsets(WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout() | WindowInsets.Type.ime());
                left = i.left; up = i.top; right = i.right; down = i.bottom;
            } else {
                left = insets.getSystemWindowInsetLeft();
                up = insets.getSystemWindowInsetTop();
                right = insets.getSystemWindowInsetRight();
                down = insets.getSystemWindowInsetBottom();
            }
            root.setPadding(left, 0, right, 0);
            setHeight(top, up);
            setHeight(bottom, down);
            return insets;
        });
    }

    private static void setHeight(View view, int height) {
        ViewGroup.LayoutParams p = view.getLayoutParams();
        if (p.height == height) return;
        p.height = height;
        view.setLayoutParams(p);
    }

    @Override
    protected void onStart() {
        super.onStart();
        DownloadService.appVisible = true;
        startService(new Intent(this, DownloadService.class));
        if (Build.VERSION.SDK_INT >= 33 && checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
            requestPermissions(new String[]{Manifest.permission.POST_NOTIFICATIONS}, ASK_NOTIFICATIONS); // Android stops asking after two refusals
        }
    }

    @Override
    protected void onStop() {
        super.onStop();
        DownloadService.appVisible = false;
    }

    @Override
    protected void onPause() {
        super.onPause();
        web.onPause();
    }

    @Override
    protected void onResume() {
        super.onResume();
        web.onResume();
    }

    @Override
    protected void onDestroy() {
        handler.removeCallbacksAndMessages(null);
        if (fileCallback != null) fileCallback.onReceiveValue(null);
        ((ViewGroup) web.getParent()).removeView(web);
        web.destroy();
        super.onDestroy();
    }
}
