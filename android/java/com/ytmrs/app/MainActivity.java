package com.ytmrs.app;

import android.Manifest;
import android.app.NativeActivity;
import android.net.Uri;
import android.provider.Settings;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.os.Build;
import android.os.Bundle;
import android.view.Display;
import android.view.View;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.view.WindowManager;

/**
 * The app's window: Android's NativeActivity running libytm_rs.so (its android_main).
 * Besides that it keeps PlaybackService going while the app is open, so music goes
 * on with the screen off or another app in front.
 */
public class MainActivity extends NativeActivity {
    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        MainActivity running = instance;
        if (running != null && running != this && !running.isFinishing() && !running.isDestroyed()) {
            // A second copy (another task opened it): the app already runs, so that one
            // comes to the front and this one closes; the native side doesn't start twice.
            duplicate = true;
            try {
                ((android.app.ActivityManager) getSystemService(ACTIVITY_SERVICE)).moveTaskToFront(running.getTaskId(), 0);
            } catch (Exception e) {
                android.util.Log.w("ytm-rs", "couldn't bring the app forward: " + e);
            }
            finish();
            return;
        }
        instance = this;
        widgetPressed(getIntent());
        PlayerWidget.refresh(this);
        applyRefreshRate();
        applyStatusBar();
        watchInsets();
        if (Build.VERSION.SDK_INT >= 33
                && checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
            requestPermissions(new String[] {Manifest.permission.POST_NOTIFICATIONS}, 1);
        }
        startPlaybackService();
    }

    @Override
    protected void onResume() {
        super.onResume();
        applyRefreshRate();
        applyStatusBar();
        if (floatingWanted && FloatingPlayer.allowed(this)) {
            floatingWanted = false;
            openFloating();
        } else {
            // Back in the app: its own window is the player.
            floatingWanted = false;
            FloatingPlayer.hide();
        }
    }

    // Settings › Appearance › Show status bar: off (as it starts), the app has the whole
    // screen as Spotify's does; a swipe down from the top shows the bar a moment.

    private boolean statusBarShown() {
        return getSharedPreferences("ytm-rs", MODE_PRIVATE).getBoolean("status_bar", false);
    }

    public boolean ytmStatusBarShown() {
        return statusBarShown();
    }

    public void ytmSetStatusBarShown(boolean on) {
        getSharedPreferences("ytm-rs", MODE_PRIVATE).edit().putBoolean("status_bar", on).apply();
        runOnUiThread(new Runnable() {
            public void run() {
                applyStatusBar();
            }
        });
    }

    @Override
    public void onWindowFocusChanged(boolean hasFocus) {
        super.onWindowFocusChanged(hasFocus);
        // A dialog or the keyboard can bring the bar back.
        if (hasFocus) {
            applyStatusBar();
        }
    }

    private void applyStatusBar() {
        try {
            boolean shown = statusBarShown();
            android.view.Window w = getWindow();
            if (Build.VERSION.SDK_INT >= 28) {
                WindowManager.LayoutParams lp = w.getAttributes();
                int mode = shown ? WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_DEFAULT
                        : WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES;
                if (lp.layoutInDisplayCutoutMode != mode) {
                    lp.layoutInDisplayCutoutMode = mode;
                    w.setAttributes(lp);
                }
            }
            WindowInsetsController c = Build.VERSION.SDK_INT >= 30 ? w.getInsetsController() : null;
            if (c != null) {
                if (shown) {
                    c.show(WindowInsets.Type.statusBars());
                } else {
                    c.setSystemBarsBehavior(WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE);
                    c.hide(WindowInsets.Type.statusBars());
                }
            } else {
                int flags = shown ? 0 : View.SYSTEM_UI_FLAG_FULLSCREEN | View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY;
                w.getDecorView().setSystemUiVisibility(flags);
                if (shown) {
                    w.clearFlags(WindowManager.LayoutParams.FLAG_FULLSCREEN);
                } else {
                    w.addFlags(WindowManager.LayoutParams.FLAG_FULLSCREEN);
                }
            }
            w.getDecorView().requestApplyInsets();
        } catch (Exception e) {
            android.util.Log.w("ytm-rs", "couldn't set the status bar", e);
        }
    }

    private boolean highRefreshRate() {
        return getSharedPreferences("ytm-rs", MODE_PRIVATE).getBoolean("high_refresh_rate", true);
    }

    public boolean ytmHighRefreshRate() {
        return highRefreshRate();
    }

    public void ytmSetHighRefreshRate(final boolean on) {
        getSharedPreferences("ytm-rs", MODE_PRIVATE).edit().putBoolean("high_refresh_rate", on).apply();
        runOnUiThread(new Runnable() {
            public void run() {
                applyRefreshRate();
            }
        });
    }

    /**
     * Android runs apps at 60 Hz unless they ask for more. With Settings › Appearance ›
     * High refresh rate on, ask for the screen's fastest mode at its current resolution
     * (120 Hz and the like); off, for the one nearest 60 Hz.
     */
    private void applyRefreshRate() {
        try {
            Display display = Build.VERSION.SDK_INT >= 30 ? getDisplay() : getWindowManager().getDefaultDisplay();
            if (display == null) {
                return;
            }
            boolean high = highRefreshRate();
            Display.Mode current = display.getMode();
            Display.Mode best = current;
            for (Display.Mode mode : display.getSupportedModes()) {
                if (mode.getPhysicalWidth() != current.getPhysicalWidth()
                        || mode.getPhysicalHeight() != current.getPhysicalHeight()) {
                    continue;
                }
                boolean better = high
                        ? mode.getRefreshRate() > best.getRefreshRate()
                        : Math.abs(mode.getRefreshRate() - 60f) < Math.abs(best.getRefreshRate() - 60f);
                if (better) {
                    best = mode;
                }
            }
            WindowManager.LayoutParams params = getWindow().getAttributes();
            if (params.preferredDisplayModeId != best.getModeId()) {
                params.preferredDisplayModeId = best.getModeId();
                params.preferredRefreshRate = best.getRefreshRate();
                getWindow().setAttributes(params);
            }
        } catch (Exception e) {
            android.util.Log.w("ytm-rs", "couldn't pick a refresh rate", e);
        }
    }

    /** The status bar's, navigation bar's and camera cutout's room on each side, in pixels. */
    private static volatile int insetLeft, insetTop, insetRight, insetBottom;

    private void watchInsets() {
        getWindow().getDecorView().setOnApplyWindowInsetsListener(new View.OnApplyWindowInsetsListener() {
            public WindowInsets onApplyWindowInsets(View view, WindowInsets insets) {
                int l, t, r, b;
                if (Build.VERSION.SDK_INT >= 30) {
                    // The status bar's room only while it's meant to show: swiped in for
                    // a moment over the full-screen app, nothing moves.
                    int types = WindowInsets.Type.navigationBars() | WindowInsets.Type.displayCutout();
                    if (statusBarShown()) {
                        types |= WindowInsets.Type.statusBars();
                    }
                    android.graphics.Insets i = insets.getInsets(types);
                    l = i.left;
                    t = i.top;
                    r = i.right;
                    b = i.bottom;
                } else {
                    l = insets.getSystemWindowInsetLeft();
                    t = insets.getSystemWindowInsetTop();
                    r = insets.getSystemWindowInsetRight();
                    b = insets.getSystemWindowInsetBottom();
                }
                if (Build.VERSION.SDK_INT >= 28 && insets.getDisplayCutout() != null) {
                    l = Math.max(l, insets.getDisplayCutout().getSafeInsetLeft());
                    t = Math.max(t, insets.getDisplayCutout().getSafeInsetTop());
                    r = Math.max(r, insets.getDisplayCutout().getSafeInsetRight());
                    b = Math.max(b, insets.getDisplayCutout().getSafeInsetBottom());
                }
                insetLeft = l;
                insetTop = t;
                insetRight = r;
                insetBottom = b;
                return view.onApplyWindowInsets(insets);
            }
        });
        getWindow().getDecorView().requestApplyInsets();
    }

    // Called from Rust (src/android/mod.rs) on the activity itself, so no class lookup
    // is needed from Rust's threads.

    public void ytmStartSignIn(String start, String home, String cookie, boolean google) {
        Bridge.startSignIn(this, start, home, cookie, google);
    }

    /** The sign-in's answer once there is one (see Bridge), else null. */
    public String ytmTakeSignInResult() {
        return Bridge.takeSignInResult();
    }

    // Android's file picker, for Rust's "open a file" (src/android/mod.rs, pick_file): the
    // file picked is copied into the app's cache, and its path is asked for until there is
    // one ("" when nothing was picked).

    // Updates: the APK the app downloaded goes to the system's installer through a
    // session (no browser, no file in Downloads), which asks to install it over this copy.

    private static final String INSTALLED = "com.ytmrs.app.UPDATE_INSTALLED";
    private static boolean installReceiver;

    public void ytmInstallApk(final String path) {
        runOnUiThread(new Runnable() {
            public void run() {
                // Not allowed to install apps yet: the switch for it, then Install again.
                if (Build.VERSION.SDK_INT >= 26 && !getPackageManager().canRequestPackageInstalls()) {
                    try {
                        startActivity(new Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:" + getPackageName())));
                    } catch (Exception e) {
                        android.util.Log.w("ytm-rs", "no install-apps setting", e);
                    }
                    android.widget.Toast.makeText(MainActivity.this, "Allow ytm-rs to install apps, then tap Install again", android.widget.Toast.LENGTH_LONG).show();
                    return;
                }
                if (!installReceiver) {
                    installReceiver = true;
                    android.content.BroadcastReceiver r = new android.content.BroadcastReceiver() {
                        public void onReceive(android.content.Context c, Intent i) {
                            int status = i.getIntExtra(android.content.pm.PackageInstaller.EXTRA_STATUS, -999);
                            if (status == android.content.pm.PackageInstaller.STATUS_PENDING_USER_ACTION) {
                                Intent confirm = (Intent) i.getParcelableExtra(Intent.EXTRA_INTENT);
                                if (confirm != null) {
                                    confirm.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
                                    c.startActivity(confirm);
                                }
                            } else if (status != android.content.pm.PackageInstaller.STATUS_SUCCESS) {
                                String msg = i.getStringExtra(android.content.pm.PackageInstaller.EXTRA_STATUS_MESSAGE);
                                android.util.Log.w("ytm-rs", "update not installed: " + status + " " + msg);
                                if (status != android.content.pm.PackageInstaller.STATUS_FAILURE_ABORTED) {
                                    android.widget.Toast.makeText(c, "The update couldn't be installed", android.widget.Toast.LENGTH_LONG).show();
                                }
                            }
                        }
                    };
                    android.content.IntentFilter f = new android.content.IntentFilter(INSTALLED);
                    if (Build.VERSION.SDK_INT >= 33) {
                        getApplicationContext().registerReceiver(r, f, android.content.Context.RECEIVER_NOT_EXPORTED);
                    } else {
                        getApplicationContext().registerReceiver(r, f);
                    }
                }
                // The 20 MB copy into the session off the UI thread.
                final android.content.Context app = getApplicationContext();
                new Thread(new Runnable() {
                    public void run() {
                        android.content.pm.PackageInstaller pi = app.getPackageManager().getPackageInstaller();
                        android.content.pm.PackageInstaller.Session session = null;
                        try {
                            android.content.pm.PackageInstaller.SessionParams params = new android.content.pm.PackageInstaller.SessionParams(android.content.pm.PackageInstaller.SessionParams.MODE_FULL_INSTALL);
                            params.setAppPackageName(app.getPackageName());
                            java.io.File apk = new java.io.File(path);
                            params.setSize(apk.length());
                            session = pi.openSession(pi.createSession(params));
                            java.io.InputStream in = new java.io.FileInputStream(apk);
                            java.io.OutputStream out = session.openWrite("update.apk", 0, apk.length());
                            byte[] buf = new byte[1 << 16];
                            int n;
                            while ((n = in.read(buf)) > 0) {
                                out.write(buf, 0, n);
                            }
                            session.fsync(out);
                            out.close();
                            in.close();
                            Intent done = new Intent(INSTALLED).setPackage(app.getPackageName());
                            int flags = android.app.PendingIntent.FLAG_UPDATE_CURRENT | (Build.VERSION.SDK_INT >= 31 ? android.app.PendingIntent.FLAG_MUTABLE : 0);
                            session.commit(android.app.PendingIntent.getBroadcast(app, 1, done, flags).getIntentSender());
                            session.close();
                        } catch (Exception e) {
                            android.util.Log.w("ytm-rs", "couldn't start installing the update", e);
                            if (session != null) {
                                session.abandon();
                            }
                        }
                    }
                }, "update-install").start();
            }
        });
    }

    private static final int PICK_FILE = 4711;
    private static volatile String pickedFile;

    public void ytmPickFile() {
        pickedFile = null;
        runOnUiThread(new Runnable() {
            public void run() {
                try {
                    Intent pick = new Intent(Intent.ACTION_OPEN_DOCUMENT);
                    pick.addCategory(Intent.CATEGORY_OPENABLE);
                    pick.setType("*/*");
                    startActivityForResult(pick, PICK_FILE);
                } catch (Exception e) {
                    android.util.Log.w("ytm-rs", "no file picker", e);
                    pickedFile = "";
                }
            }
        });
    }

    /** The picked file's path once there is an answer ("" for none), else null. */
    public String ytmTakePickedFile() {
        String s = pickedFile;
        if (s != null) {
            pickedFile = null;
        }
        return s;
    }

    @Override
    protected void onActivityResult(int request, int result, Intent data) {
        super.onActivityResult(request, result, data);
        if (request != PICK_FILE) {
            return;
        }
        if (result != RESULT_OK || data == null || data.getData() == null) {
            pickedFile = "";
            return;
        }
        final Uri uri = data.getData();
        new Thread(new Runnable() {
            public void run() {
                pickedFile = copyToCache(uri);
            }
        }).start();
    }

    /** The picked file, copied under its own name into cache/picked; "" if it can't be read. */
    private String copyToCache(Uri uri) {
        String name = "picked";
        android.database.Cursor c = null;
        try {
            c = getContentResolver().query(uri, new String[] {android.provider.OpenableColumns.DISPLAY_NAME}, null, null, null);
            if (c != null && c.moveToFirst() && c.getString(0) != null) {
                name = c.getString(0).replaceAll("[/\\:*?\"<>|]", "_");
            }
        } catch (Exception e) {
            android.util.Log.w("ytm-rs", "picked file's name", e);
        } finally {
            if (c != null) {
                c.close();
            }
        }
        java.io.File dir = new java.io.File(getCacheDir(), "picked");
        dir.mkdirs();
        java.io.File out = new java.io.File(dir, name);
        java.io.InputStream in = null;
        java.io.OutputStream os = null;
        try {
            in = getContentResolver().openInputStream(uri);
            os = new java.io.FileOutputStream(out);
            byte[] buf = new byte[64 * 1024];
            int n;
            while ((n = in.read(buf)) > 0) {
                os.write(buf, 0, n);
            }
            return out.getAbsolutePath();
        } catch (Exception e) {
            android.util.Log.w("ytm-rs", "couldn't read the picked file", e);
            return "";
        } finally {
            try {
                if (in != null) in.close();
                if (os != null) os.close();
            } catch (java.io.IOException ignored) {
            }
        }
    }

    /** Left, top, right, bottom, in pixels: what the system bars cover of the app. */
    public int[] ytmInsets() {
        return new int[] {insetLeft, insetTop, insetRight, insetBottom};
    }

    // The mini player: a floating window over other apps (FloatingPlayer).

    static volatile MainActivity instance;
    /** The mini player was asked for while "Display over other apps" wasn't allowed yet. */
    private boolean floatingWanted;

    public void ytmFloatingPlayer(final boolean on) {
        runOnUiThread(new Runnable() {
            public void run() {
                FloatingPlayer.setWanted(MainActivity.this, on);
                if (!on) {
                    FloatingPlayer.hide();
                    return;
                }
                if (FloatingPlayer.allowed(MainActivity.this)) {
                    openFloating();
                } else {
                    // Android's own page for it; the player opens on the way back.
                    floatingWanted = true;
                    try {
                        startActivity(new Intent(Settings.ACTION_MANAGE_OVERLAY_PERMISSION, Uri.parse("package:" + getPackageName())));
                    } catch (Exception e) {
                        android.util.Log.w("ytm-rs", "no overlay settings", e);
                    }
                }
            }
        });
    }

    /** The floater over whatever's below, the app out of the way, as YouTube's mini player. */
    private void openFloating() {
        if (FloatingPlayer.show(this)) {
            moveTaskToBack(true);
        }
    }

    /** The name people know this device by: the one set in Settings › About phone, else its model. */
    public String ytmDeviceName() {
        String name = null;
        try {
            name = Settings.Global.getString(getContentResolver(), "device_name");
        } catch (Exception e) {
            // Not every maker keeps it there.
        }
        if (name == null || name.trim().isEmpty()) {
            name = Build.MODEL;
        }
        return name == null ? "Android" : name.trim();
    }

    private android.net.wifi.WifiManager.MulticastLock multicast;

    /**
     * Lets the app hear other devices on the Wi-Fi announce themselves (mDNS): Android
     * drops multicast packets for apps that don't hold this.
     */
    public synchronized void ytmMulticast(boolean on) {
        try {
            if (on && multicast == null) {
                android.net.wifi.WifiManager wifi = (android.net.wifi.WifiManager) getApplicationContext().getSystemService(WIFI_SERVICE);
                if (wifi == null) {
                    return;
                }
                multicast = wifi.createMulticastLock("ytm-rs");
                multicast.setReferenceCounted(false);
                multicast.acquire();
            } else if (!on && multicast != null) {
                multicast.release();
                multicast = null;
            }
        } catch (Exception e) {
            android.util.Log.w("ytm-rs", "multicast lock: " + e);
        }
    }

    /**
     * Settings › App icon: the launcher entry with icon `id` (one of `all`, comma-separated)
     * is turned on, then the others off, so the app is never without one.
     */
    public void ytmSetIcon(String id, String all) {
        try {
            PackageManager pm = getPackageManager();
            String[] ids = all.split(",");
            for (int pass = 0; pass < 2; pass++) {
                for (String v : ids) {
                    boolean want = v.equals(id);
                    if ((pass == 0) != want) {
                        continue;
                    }
                    android.content.ComponentName c = new android.content.ComponentName(this, "com.ytmrs.app.Icon_" + v);
                    int now = pm.getComponentEnabledSetting(c);
                    boolean on = now == PackageManager.COMPONENT_ENABLED_STATE_ENABLED || (now == PackageManager.COMPONENT_ENABLED_STATE_DEFAULT && v.equals("classic"));
                    if (on != want) {
                        pm.setComponentEnabledSetting(c, want ? PackageManager.COMPONENT_ENABLED_STATE_ENABLED : PackageManager.COMPONENT_ENABLED_STATE_DISABLED, PackageManager.DONT_KILL_APP);
                    }
                }
            }
        } catch (Exception e) {
            android.util.Log.w("ytm-rs", "app icon: " + e);
        }
    }

    /**
     * Settings › App icon › Your own picture: a home-screen icon showing `png` that opens
     * the app. Once it's there, a new picture changes it in place.
     */
    public void ytmPinIcon(final byte[] png) {
        runOnUiThread(new Runnable() {
            public void run() {
                try {
                    android.content.pm.ShortcutManager sm = getSystemService(android.content.pm.ShortcutManager.class);
                    if (sm == null || !sm.isRequestPinShortcutSupported()) {
                        android.widget.Toast.makeText(MainActivity.this, "Your home screen can't add icons from apps", android.widget.Toast.LENGTH_LONG).show();
                        return;
                    }
                    android.graphics.Bitmap bmp = android.graphics.BitmapFactory.decodeByteArray(png, 0, png.length);
                    Intent open = new Intent(MainActivity.this, MainActivity.class).setAction(Intent.ACTION_MAIN);
                    android.content.pm.ShortcutInfo info = new android.content.pm.ShortcutInfo.Builder(MainActivity.this, "own_icon")
                            .setShortLabel("YT Music")
                            .setIcon(android.graphics.drawable.Icon.createWithAdaptiveBitmap(bmp))
                            .setIntent(open)
                            .build();
                    boolean pinned = false;
                    for (android.content.pm.ShortcutInfo s : sm.getPinnedShortcuts()) {
                        pinned |= s.getId().equals("own_icon");
                    }
                    if (pinned) {
                        sm.updateShortcuts(java.util.Collections.singletonList(info));
                        android.widget.Toast.makeText(MainActivity.this, "Changed your home-screen icon", android.widget.Toast.LENGTH_SHORT).show();
                    } else {
                        sm.requestPinShortcut(info, null);
                    }
                } catch (Exception e) {
                    android.util.Log.w("ytm-rs", "own icon: " + e);
                    android.widget.Toast.makeText(MainActivity.this, "Couldn't add the icon", android.widget.Toast.LENGTH_LONG).show();
                }
            }
        });
    }

    /** Whether this is a TV (Android TV / Google TV), driven with a remote's D-pad. */
    /** The rate Android's own mixer runs at (48000 on most phones and TVs), or 0. */
    public int ytmOutputRate() {
        android.media.AudioManager am = (android.media.AudioManager) getSystemService(AUDIO_SERVICE);
        String rate = am == null ? null : am.getProperty(android.media.AudioManager.PROPERTY_OUTPUT_SAMPLE_RATE);
        try {
            return rate == null ? 0 : Integer.parseInt(rate);
        } catch (NumberFormatException e) {
            return 0;
        }
    }

    public boolean ytmIsTv() {
        android.app.UiModeManager ui = (android.app.UiModeManager) getSystemService(UI_MODE_SERVICE);
        return (ui != null && ui.getCurrentModeType() == android.content.res.Configuration.UI_MODE_TYPE_TELEVISION)
                || getPackageManager().hasSystemFeature(PackageManager.FEATURE_LEANBACK);
    }

    public boolean ytmStopOnClose() {
        return FloatingPlayer.stopOnClose(this);
    }

    public void ytmSetStopOnClose(boolean on) {
        FloatingPlayer.setStopOnClose(this, on);
    }

    public boolean ytmAutoFloating() {
        return FloatingPlayer.auto(this);
    }

    public void ytmSetAutoFloating(final boolean on) {
        FloatingPlayer.setAuto(this, on);
        if (on) {
            runOnUiThread(new Runnable() {
                public void run() {
                    // It needs "Display over other apps" too: Android's page for it, now.
                    if (!FloatingPlayer.allowed(MainActivity.this)) {
                        try {
                            startActivity(new Intent(Settings.ACTION_MANAGE_OVERLAY_PERMISSION, Uri.parse("package:" + getPackageName())));
                        } catch (Exception e) {
                            android.util.Log.w("ytm-rs", "no overlay settings", e);
                        }
                    }
                }
            });
        }
    }

    /**
     * The app left (home, another app, the screen off): the mini player floats if it's on,
     * or a song plays and Settings › Mini player › Show when leaving the app is on.
     */
    @Override
    protected void onStop() {
        super.onStop();
        if (isFinishing() || !FloatingPlayer.allowed(this)) {
            return;
        }
        boolean playing = MediaBridge.state == 2 && MediaBridge.hasSong();
        if (FloatingPlayer.wanted(this) || (FloatingPlayer.auto(this) && playing)) {
            FloatingPlayer.show(this);
        }
    }

    /** The floater's ♡, pressed since last asked. */
    public boolean ytmTakeLike() {
        return FloatingPlayer.takeLike();
    }

    public void ytmSetMiniColor(int argb) {
        FloatingPlayer.setColor(argb);
    }

    public void ytmSetLiked(boolean liked) {
        FloatingPlayer.setLiked(liked);
    }

    // The song in Android's media controls (src/android/media.rs, MediaBridge).

    public void ytmMediaMetadata(String title, String artist, String album, String cover, long durationMs) {
        MediaBridge.setMetadata(title, artist, album, cover, durationMs);
    }

    public void ytmMediaPlayback(int state, long positionMs) {
        MediaBridge.setPlayback(state, positionMs);
    }

    public void ytmMediaModes(int shuffle, int repeat) {
        MediaBridge.setModes(shuffle, repeat);
    }

    public String ytmTakeMediaEvents() {
        return MediaBridge.take();
    }

    public void ytmToBackground() {
        runOnUiThread(new Runnable() {
            public void run() {
                moveTaskToBack(true);
            }
        });
    }

    public void ytmOpenUrl(String url) {
        Bridge.openUrl(this, url);
    }

    public void ytmClearCookies() {
        Bridge.clearCookies();
    }

    private void startPlaybackService() {
        Intent intent = new Intent(this, PlaybackService.class);
        try {
            if (Build.VERSION.SDK_INT >= 26) {
                startForegroundService(intent);
            } else {
                startService(intent);
            }
        } catch (Exception e) {
            android.util.Log.w("ytm-rs", "couldn't start the playback service", e);
        }
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        widgetPressed(intent);
    }

    /** A home-screen widget button pressed while the app was closed: pressed now. */
    private void widgetPressed(Intent intent) {
        String what = intent == null ? null : intent.getStringExtra("widget");
        if (what != null) {
            intent.removeExtra("widget");
            MediaBridge.push(what);
        }
    }

    /** A second copy that closed itself at once (see onCreate). */
    private boolean duplicate;

    @Override
    protected void onDestroy() {
        if (duplicate) {
            super.onDestroy();
            return;
        }
        if (instance == this) {
            instance = null;
            PlayerWidget.refresh(this);
        }
        stopService(new Intent(this, PlaybackService.class));
        super.onDestroy();
    }
}
