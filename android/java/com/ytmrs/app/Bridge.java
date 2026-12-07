package com.ytmrs.app;

import android.app.Activity;
import android.content.ActivityNotFoundException;
import android.content.Intent;
import android.net.Uri;
import android.os.Handler;
import android.os.Looper;
import android.webkit.CookieManager;

/** What the Rust side (src/android/mod.rs) asks of Android, and how answers get back to it. */
public final class Bridge {
    private Bridge() {}

    /** The sign-in's answer, until Rust takes it: "0\n<cookie>" signed in, "1\n" cancelled, "2\n<why>" failed. */
    private static String signInResult;

    static synchronized void setSignInResult(int status, String value) {
        signInResult = status + "\n" + (value == null ? "" : value);
    }

    static synchronized String takeSignInResult() {
        String r = signInResult;
        signInResult = null;
        return r;
    }

    public static void openUrl(final Activity activity, final String url) {
        activity.runOnUiThread(new Runnable() { public void run() {
            try {
                Uri uri = url.startsWith("/") ? Uri.parse("file://" + url) : Uri.parse(url);
                Intent intent = new Intent(Intent.ACTION_VIEW, uri);
                intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
                activity.startActivity(intent);
            } catch (ActivityNotFoundException | SecurityException e) {
                android.util.Log.w("ytm-rs", "couldn't open " + url, e);
            }
        }});
    }

    public static void clearCookies() {
        new Handler(Looper.getMainLooper()).post(new Runnable() { public void run() {
            CookieManager cookies = CookieManager.getInstance();
            cookies.removeAllCookies(null);
            cookies.flush();
        }});
    }

    public static void startSignIn(final Activity activity, String start, String home, String cookie, boolean google) {
        takeSignInResult();
        Intent intent = new Intent(activity, LoginActivity.class);
        intent.putExtra(LoginActivity.START, start);
        intent.putExtra(LoginActivity.HOME, home);
        intent.putExtra(LoginActivity.COOKIE, cookie);
        intent.putExtra(LoginActivity.GOOGLE, google);
        activity.runOnUiThread(new Runnable() { public void run() {
            try {
                activity.startActivity(intent);
            } catch (Exception e) {
                setSignInResult(2, "couldn't open the sign-in page: " + e);
            }
        }});
    }
}
