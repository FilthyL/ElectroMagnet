package app.electromagnet;

import android.app.Activity;
import android.app.DownloadManager;
import android.content.ActivityNotFoundException;
import android.content.Intent;
import android.content.SharedPreferences;
import android.content.pm.ApplicationInfo;
import android.database.Cursor;
import android.graphics.Bitmap;
import android.graphics.Color;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.Environment;
import android.provider.OpenableColumns;
import android.util.Base64;
import android.view.View;
import android.view.ViewGroup;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.view.inputmethod.InputMethodManager;
import android.webkit.CookieManager;
import android.webkit.RenderProcessGoneDetail;
import android.webkit.URLUtil;
import android.webkit.ValueCallback;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceError;
import android.webkit.WebResourceRequest;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.EditText;
import android.widget.FrameLayout;
import android.widget.TextView;
import android.widget.Toast;

import org.json.JSONObject;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;

/**
 * Shows the Electromagnet web app from your computer, and hands it magnet links
 * and .torrent files opened elsewhere on the phone. The page gets no access to
 * the phone: there is no JavaScript bridge, and only your computer's own
 * address can be opened here.
 */
public class MainActivity extends Activity {
    private static final int PICK_FILE = 1;
    private static final int MAX_MAGNET = 8192;
    private static final int MAX_TORRENT = 2 * 1024 * 1024;
    // Lets Back close whatever is open on the page, and says what it found.
    private static final String BACK_SCRIPT = "(() => {"
            + "if (document.querySelector('.sheet:not([hidden]), .viewer:not([hidden])')) {"
            + "document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' })); return 'closed' }"
            + "return document.querySelector('#app:not([hidden])') ? 'home' : 'login' })()";

    private SharedPreferences prefs;
    private WebView web;
    private View connect;
    private EditText addressField;
    private TextView error;
    private ServerAddress server;
    private boolean pageReady;
    private String pendingMagnet;
    private String pendingTorrentScript;
    private ValueCallback<Uri[]> fileCallback;
    private View fullscreen;
    private WebChromeClient.CustomViewCallback fullscreenCallback;

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        setContentView(R.layout.main);
        prefs = getSharedPreferences("server", MODE_PRIVATE);
        web = findViewById(R.id.web);
        connect = findViewById(R.id.connect);
        addressField = findViewById(R.id.address);
        error = findViewById(R.id.error);
        fitSystemBars();
        setUpWeb();
        findViewById(R.id.go).setOnClickListener(v -> connectTo(addressField.getText().toString()));
        addressField.setOnEditorActionListener((v, action, event) -> {
            connectTo(addressField.getText().toString());
            return true;
        });

        // A recreated activity would otherwise offer the same link twice.
        if (state == null) readIntent(getIntent());
        String saved = prefs.getString("origin", null);
        if (saved == null) showConnect(0);
        else connectTo(saved);
    }

    // ---------- connecting ----------

    private void connectTo(String text) {
        try {
            server = ServerAddress.parse(text);
        } catch (ServerAddress.AddressException e) {
            showConnect(e.problem == ServerAddress.Problem.INSECURE ? R.string.error_insecure : R.string.error_address);
            return;
        }
        prefs.edit().putString("origin", server.origin).apply();
        addressField.setText(server.origin.replaceFirst("^http://", ""));
        error.setText("");
        getSystemService(InputMethodManager.class).hideSoftInputFromWindow(addressField.getWindowToken(), 0);
        web.setVisibility(View.VISIBLE);
        connect.setVisibility(View.GONE);
        pageReady = false;
        web.loadUrl(server.origin + "/" + (server.key == null ? "" : "#key=" + server.key));
    }

    private void showConnect(int message) {
        pageReady = false;
        web.stopLoading();
        web.setVisibility(View.GONE);
        connect.setVisibility(View.VISIBLE);
        error.setText(message == 0 ? "" : getString(message));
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
        if (!pageReady || !server.owns(web.getUrl())) return;
        if (pendingMagnet != null) {
            web.loadUrl(server.origin + "/#add=" + Uri.encode(pendingMagnet));
            pendingMagnet = null;
        }
        if (pendingTorrentScript != null) {
            web.evaluateJavascript(pendingTorrentScript, null);
            pendingTorrentScript = null;
        }
    }

    // ---------- web view ----------

    @SuppressWarnings("SetJavaScriptEnabled") // the app's own page, from your computer
    private void setUpWeb() {
        WebSettings s = web.getSettings();
        s.setJavaScriptEnabled(true);
        s.setAllowFileAccess(false);
        s.setAllowContentAccess(false);
        s.setGeolocationEnabled(false);
        s.setMixedContentMode(WebSettings.MIXED_CONTENT_NEVER_ALLOW);
        s.setTextZoom(100);
        web.setBackgroundColor(getColor(R.color.canvas));
        CookieManager.getInstance().setAcceptThirdPartyCookies(web, false);
        WebView.setWebContentsDebuggingEnabled((getApplicationInfo().flags & ApplicationInfo.FLAG_DEBUGGABLE) != 0);

        web.setWebViewClient(new WebViewClient() {
            @Override
            public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest request) {
                return !server.owns(request.getUrl().toString()); // anything else is not opened
            }

            @Override
            public void onPageStarted(WebView view, String url, Bitmap icon) {
                pageReady = false;
            }

            @Override
            public void onPageFinished(WebView view, String url) {
                if (web.getVisibility() != View.VISIBLE || !server.owns(url)) return;
                pageReady = true;
                deliverPending();
            }

            @Override
            public void onReceivedError(WebView view, WebResourceRequest request, WebResourceError e) {
                if (request.isForMainFrame()) showConnect(R.string.error_unreachable);
            }

            @Override
            public boolean onRenderProcessGone(WebView view, RenderProcessGoneDetail detail) {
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

        web.setDownloadListener((url, agent, disposition, type, length) -> {
            if (!server.owns(url)) return;
            String name = URLUtil.guessFileName(url, disposition, type);
            DownloadManager.Request request = new DownloadManager.Request(Uri.parse(url))
                    .setTitle(name)
                    .setMimeType(type)
                    .setNotificationVisibility(DownloadManager.Request.VISIBILITY_VISIBLE_NOTIFY_COMPLETED)
                    .setDestinationInExternalPublicDir(Environment.DIRECTORY_DOWNLOADS, name);
            String cookie = CookieManager.getInstance().getCookie(server.origin);
            if (cookie != null) request.addRequestHeader("Cookie", cookie);
            getSystemService(DownloadManager.class).enqueue(request);
            Toast.makeText(this, R.string.saving, Toast.LENGTH_SHORT).show();
        });
    }

    @Override
    protected void onActivityResult(int code, int result, Intent data) {
        super.onActivityResult(code, result, data);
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
        } else if (connect.getVisibility() == View.VISIBLE || !pageReady) {
            super.onBackPressed();
        } else {
            web.evaluateJavascript(BACK_SCRIPT, found -> {
                if ("\"login\"".equals(found)) showConnect(0); // pick another computer
                else if (!"\"closed\"".equals(found)) moveTaskToBack(true);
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

    /** Draws edge to edge, with coloured strips behind the status and navigation bars. */
    @SuppressWarnings("deprecation") // the old calls are only used on Android 10
    private void fitSystemBars() {
        View root = findViewById(R.id.root);
        View top = findViewById(R.id.top_strip);
        View bottom = findViewById(R.id.bottom_strip);
        if (Build.VERSION.SDK_INT >= 30) getWindow().setDecorFitsSystemWindows(false);
        else root.setSystemUiVisibility(View.SYSTEM_UI_FLAG_LAYOUT_STABLE | View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN | View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION);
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
    protected void onPause() {
        super.onPause();
        web.onPause();
        CookieManager.getInstance().flush(); // stay signed in if Android closes the app
    }

    @Override
    protected void onResume() {
        super.onResume();
        web.onResume();
    }

    @Override
    protected void onDestroy() {
        if (fileCallback != null) fileCallback.onReceiveValue(null);
        ((ViewGroup) web.getParent()).removeView(web);
        web.destroy();
        super.onDestroy();
    }
}
