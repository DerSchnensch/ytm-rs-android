package com.ytmrs.app;

import android.app.PendingIntent;
import android.content.Context;
import android.content.Intent;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.media.MediaMetadata;
import android.media.session.MediaSession;
import android.media.session.PlaybackState;
import android.os.Handler;
import android.os.Looper;

import java.io.InputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.util.ArrayList;

/**
 * The song in Android's media controls: a MediaSession (the media panel, the lock screen,
 * headset and Bluetooth buttons) kept up from Rust (src/android/media.rs), and the buttons
 * pressed there queued for Rust to take.
 */
final class MediaBridge {
    private MediaBridge() {}

    private static final Handler MAIN = new Handler(Looper.getMainLooper());
    private static final ArrayList<String> EVENTS = new ArrayList<String>();

    private static MediaSession session;
    private static Context app;

    static volatile String title = "";
    static volatile String artist = "";
    static volatile String album = "";
    private static String cover = "";
    private static long durationMs = -1;
    /** 0 stopped, 1 paused, 2 playing. */
    static volatile int state = 0;
    private static long positionMs = 0;
    static volatile Bitmap art;
    static volatile boolean shuffle;
    /** 0 off, 1 all, 2 one. */
    static volatile int repeat;

    /** -1: unchanged. */
    static void setModes(int sh, int rp) {
        if (sh >= 0) {
            shuffle = sh == 1;
        }
        if (rp >= 0) {
            repeat = rp;
        }
        FloatingPlayer.refresh();
    }

    static synchronized MediaSession session(Context context) {
        if (session == null) {
            app = context.getApplicationContext();
            session = new MediaSession(app, "ytm-rs");
            session.setCallback(new MediaSession.Callback() {
                @Override public void onPlay() { push("play"); }
                @Override public void onPause() { push("pause"); }
                @Override public void onStop() { push("pause"); }
                @Override public void onSkipToNext() { push("next"); }
                @Override public void onSkipToPrevious() { push("prev"); }
                @Override public void onSeekTo(long pos) { push("seek:" + pos); }
                // A TV remote's (or headset's) fast-forward and rewind keys.
                @Override public void onFastForward() { push("ff"); }
                @Override public void onRewind() { push("rew"); }
            }, MAIN);
            Intent open = new Intent(app, MainActivity.class);
            open.setFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP | Intent.FLAG_ACTIVITY_REORDER_TO_FRONT);
            session.setSessionActivity(PendingIntent.getActivity(app, 0, open, PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT));
            session.setActive(true);
        }
        return session;
    }

    static MediaSession.Token token() {
        MediaSession s = session;
        return s == null ? null : s.getSessionToken();
    }

    static boolean hasSong() {
        return !title.isEmpty();
    }

    static void push(String event) {
        synchronized (EVENTS) {
            EVENTS.add(event);
        }
    }

    /** The buttons pressed since last asked, one a line, or null. */
    static String take() {
        synchronized (EVENTS) {
            if (EVENTS.isEmpty()) {
                return null;
            }
            StringBuilder b = new StringBuilder();
            for (String e : EVENTS) {
                b.append(e).append('\n');
            }
            EVENTS.clear();
            return b.toString();
        }
    }

    static void setMetadata(String t, String a, String al, String c, long ms) {
        boolean newCover;
        synchronized (MediaBridge.class) {
            title = t == null ? "" : t;
            artist = a == null ? "" : a;
            album = al == null ? "" : al;
            durationMs = ms;
            String cv = c == null ? "" : c;
            newCover = !cv.equals(cover);
            if (newCover) {
                cover = cv;
                art = null;
            }
        }
        if (newCover && !cover.isEmpty()) {
            loadArt(cover);
        }
        apply();
    }

    static void setPlayback(int st, long ms) {
        synchronized (MediaBridge.class) {
            state = st;
            if (ms >= 0) {
                positionMs = ms;
            }
        }
        apply();
    }

    private static void loadArt(final String from) {
        new Thread(new Runnable() {
            public void run() {
                Bitmap bmp = null;
                try {
                    if (from.startsWith("/")) {
                        bmp = BitmapFactory.decodeFile(from);
                    } else if (from.startsWith("file://")) {
                        bmp = BitmapFactory.decodeFile(from.substring(7));
                    } else {
                        HttpURLConnection conn = (HttpURLConnection) new URL(from).openConnection();
                        conn.setConnectTimeout(10000);
                        conn.setReadTimeout(15000);
                        InputStream in = conn.getInputStream();
                        try {
                            bmp = BitmapFactory.decodeStream(in);
                        } finally {
                            in.close();
                            conn.disconnect();
                        }
                    }
                    if (bmp != null && Math.max(bmp.getWidth(), bmp.getHeight()) > 512) {
                        float k = 512f / Math.max(bmp.getWidth(), bmp.getHeight());
                        bmp = Bitmap.createScaledBitmap(bmp, Math.round(bmp.getWidth() * k), Math.round(bmp.getHeight() * k), true);
                    }
                } catch (Exception e) {
                    android.util.Log.w("ytm-rs", "couldn't load the cover " + from, e);
                }
                synchronized (MediaBridge.class) {
                    if (!from.equals(cover)) {
                        return;
                    }
                    art = bmp;
                }
                apply();
            }
        }, "cover").start();
    }

    /** Shows the current song and state: the session, then the notification. */
    private static void apply() {
        MAIN.post(new Runnable() {
            public void run() {
                MediaSession s = session;
                if (s == null) {
                    return;
                }
                MediaMetadata.Builder m = new MediaMetadata.Builder()
                        .putString(MediaMetadata.METADATA_KEY_TITLE, title)
                        .putString(MediaMetadata.METADATA_KEY_ARTIST, artist)
                        .putString(MediaMetadata.METADATA_KEY_ALBUM, album);
                if (durationMs >= 0) {
                    m.putLong(MediaMetadata.METADATA_KEY_DURATION, durationMs);
                }
                if (art != null) {
                    m.putBitmap(MediaMetadata.METADATA_KEY_ALBUM_ART, art);
                }
                s.setMetadata(m.build());
                int st = state == 2 ? PlaybackState.STATE_PLAYING : state == 1 ? PlaybackState.STATE_PAUSED : PlaybackState.STATE_STOPPED;
                s.setPlaybackState(new PlaybackState.Builder()
                        .setActions(PlaybackState.ACTION_PLAY | PlaybackState.ACTION_PAUSE | PlaybackState.ACTION_PLAY_PAUSE
                                | PlaybackState.ACTION_SKIP_TO_NEXT | PlaybackState.ACTION_SKIP_TO_PREVIOUS
                                | PlaybackState.ACTION_SEEK_TO | PlaybackState.ACTION_STOP
                                | PlaybackState.ACTION_FAST_FORWARD | PlaybackState.ACTION_REWIND)
                        .setState(st, positionMs, state == 2 ? 1f : 0f)
                        .build());
                PlaybackService.refresh();
                FloatingPlayer.refresh();
                Context a = app;
                if (a != null) {
                    PlayerWidget.refresh(a);
                }
            }
        });
    }
}
