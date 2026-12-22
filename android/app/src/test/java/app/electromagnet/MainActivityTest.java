package app.electromagnet;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;
import static org.robolectric.Shadows.shadowOf;

import android.content.Context;
import android.content.Intent;
import android.net.Uri;
import android.view.View;
import android.webkit.WebView;
import android.widget.EditText;
import android.widget.TextView;

import org.junit.Test;
import org.junit.runner.RunWith;
import org.robolectric.Robolectric;
import org.robolectric.RobolectricTestRunner;
import org.robolectric.RuntimeEnvironment;
import org.robolectric.android.controller.ActivityController;
import org.robolectric.annotation.Config;

import java.io.ByteArrayInputStream;

@RunWith(RobolectricTestRunner.class)
@Config(sdk = {29, 34})
public class MainActivityTest {
    private static final String BASE = "http://192.168.1.20:8787";
    private static final String MAGNET = "magnet:?xt=urn:btih:dd8255ecdc7ca55fb0bbf81323d87062db1f6d1c&dn=Big+Buck+Bunny";

    private ActivityController<MainActivity> open(Intent intent) {
        return Robolectric.buildActivity(MainActivity.class, intent).setup();
    }

    private void remember() {
        RuntimeEnvironment.getApplication().getSharedPreferences("server", Context.MODE_PRIVATE).edit().putString("origin", BASE).commit();
    }

    private static void finishLoading(WebView web) {
        shadowOf(web).getWebViewClient().onPageFinished(web, BASE + "/");
    }

    @Test
    public void firstRunAsksForTheComputerThenConnects() {
        MainActivity a = open(new Intent(Intent.ACTION_MAIN)).get();
        WebView web = a.findViewById(R.id.web);
        assertEquals(View.VISIBLE, a.findViewById(R.id.connect).getVisibility());

        ((EditText) a.findViewById(R.id.address)).setText("example.com");
        a.findViewById(R.id.go).performClick();
        assertEquals(a.getString(R.string.error_insecure), ((TextView) a.findViewById(R.id.error)).getText().toString());
        assertNull(shadowOf(web).getLastLoadedUrl());

        ((EditText) a.findViewById(R.id.address)).setText("192.168.1.20");
        a.findViewById(R.id.go).performClick();
        assertEquals(BASE + "/", shadowOf(web).getLastLoadedUrl());
        assertEquals(View.GONE, a.findViewById(R.id.connect).getVisibility());
    }

    @Test
    public void magnetLinksWaitForThePageThenAreOffered() {
        remember();
        MainActivity a = open(new Intent(Intent.ACTION_VIEW, Uri.parse(MAGNET))).get();
        WebView web = a.findViewById(R.id.web);
        assertEquals(BASE + "/", shadowOf(web).getLastLoadedUrl());
        finishLoading(web);
        assertEquals(BASE + "/#add=" + Uri.encode(MAGNET), shadowOf(web).getLastLoadedUrl());
    }

    @Test
    public void sharedTextIsIgnoredUnlessItIsAMagnetLink() {
        remember();
        ActivityController<MainActivity> c = open(new Intent(Intent.ACTION_MAIN));
        WebView web = c.get().findViewById(R.id.web);
        finishLoading(web);
        c.newIntent(new Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, "javascript:alert(1)"));
        assertEquals(BASE + "/", shadowOf(web).getLastLoadedUrl());
        c.newIntent(new Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, MAGNET));
        assertEquals(BASE + "/#add=" + Uri.encode(MAGNET), shadowOf(web).getLastLoadedUrl());
    }

    @Test
    public void torrentFilesAreHandedToThePageAsData() {
        remember();
        Uri uri = Uri.parse("content://files/1");
        shadowOf(RuntimeEnvironment.getApplication().getContentResolver()).registerInputStream(uri, new ByteArrayInputStream("d4:infoe".getBytes()));
        MainActivity a = open(new Intent(Intent.ACTION_VIEW).setDataAndType(uri, "application/x-bittorrent")).get();
        WebView web = a.findViewById(R.id.web);
        finishLoading(web);
        String script = shadowOf(web).getLastEvaluatedJavascript();
        assertTrue(script, script.contains("electromagnet:torrent") && script.contains("ZDQ6aW5mb2U="));
    }

    @Test
    public void theWebViewIsLockedDown() {
        remember();
        MainActivity a = open(new Intent(Intent.ACTION_MAIN)).get();
        WebView web = a.findViewById(R.id.web);
        assertFalse(web.getSettings().getAllowFileAccess());
        assertFalse(web.getSettings().getAllowContentAccess());
    }
}
