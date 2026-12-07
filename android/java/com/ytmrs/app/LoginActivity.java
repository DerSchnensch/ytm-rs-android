package com.ytmrs.app;

import android.app.Activity;
import android.graphics.Bitmap;
import android.os.Bundle;
import android.webkit.CookieManager;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;

/**
 * The Google or Spotify sign-in page. Once the flow lands on the service's own site with
 * a signed-in session, the cookies go to the app (Bridge.setSignInResult) and the
 * page closes. Back closes it without signing in.
 */
public class LoginActivity extends Activity {
    static final String START = "start";
    static final String HOME = "home";
    static final String COOKIE = "cookie";
    static final String GOOGLE = "google";

    private WebView web;
    private String home;
    private String sessionCookie;
    private boolean google;
    private boolean answered;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        String start = getIntent().getStringExtra(START);
        home = getIntent().getStringExtra(HOME);
        sessionCookie = getIntent().getStringExtra(COOKIE);
        google = getIntent().getBooleanExtra(GOOGLE, true);

        CookieManager cookies = CookieManager.getInstance();
        cookies.setAcceptCookie(true);

        web = new WebView(this);
        cookies.setAcceptThirdPartyCookies(web, true);
        WebSettings settings = web.getSettings();
        settings.setJavaScriptEnabled(true);
        settings.setDomStorageEnabled(true);
        settings.setDatabaseEnabled(true);
        settings.setJavaScriptCanOpenWindowsAutomatically(true);
        // The WebView's own user agent, unchanged: Google checks it against the client
        // hints the WebView sends, and turns a mismatch away as an unsafe browser.
        web.setWebViewClient(new WebViewClient() {
            @Override
            public void onPageStarted(WebView view, String url, Bitmap favicon) {
                check(url);
            }

            @Override
            public void onPageFinished(WebView view, String url) {
                check(url);
            }

            // YouTube Music moves between pages without loading them.
            @Override
            public void doUpdateVisitedHistory(WebView view, String url, boolean isReload) {
                check(url);
            }
        });
        setContentView(web);
        setTitle(google ? "Sign in with Google" : "Sign in to Spotify");
        web.loadUrl(start);
    }

    private void check(String url) {
        if (answered || url == null || !url.startsWith(home)) {
            return;
        }
        CookieManager cookies = CookieManager.getInstance();
        cookies.flush();
        String all = cookies.getCookie(home);
        if (all == null) {
            return;
        }
        String value = null;
        for (String part : all.split(";")) {
            String p = part.trim();
            if (p.startsWith(sessionCookie + "=")) {
                value = p.substring(sessionCookie.length() + 1);
            }
        }
        if (value == null || value.isEmpty()) {
            return;
        }
        answer(0, google ? all : value);
        finish();
    }

    private void answer(int status, String value) {
        if (!answered) {
            answered = true;
            Bridge.setSignInResult(status, value);
        }
    }

    @Override
    public void onBackPressed() {
        if (web != null && web.canGoBack()) {
            web.goBack();
            return;
        }
        answer(1, null);
        super.onBackPressed();
    }

    @Override
    protected void onDestroy() {
        answer(1, null);
        if (web != null) {
            web.destroy();
        }
        super.onDestroy();
    }
}
