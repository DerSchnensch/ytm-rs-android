package com.ytmrs.app;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.Context;
import android.content.Intent;
import android.content.pm.ServiceInfo;
import android.graphics.drawable.Icon;
import android.media.session.MediaSession;
import android.net.wifi.WifiManager;
import android.os.Build;
import android.os.IBinder;
import android.os.PowerManager;

/**
 * Keeps the app running while it's open, so music plays on with the screen off or
 * another app in front: Android stops apps in the background that have nothing like
 * this. Holds the CPU and Wi-Fi awake meanwhile, so the next song can load. Its
 * notification is the media player: the song, its cover, and previous, play/pause and
 * next (MediaBridge keeps the song).
 */
public class PlaybackService extends Service {
    private static final String CHANNEL = "playback";
    private PowerManager.WakeLock wake;
    private WifiManager.WifiLock wifi;

    @Override
    public void onCreate() {
        super.onCreate();
        NotificationManager nm = (NotificationManager) getSystemService(Context.NOTIFICATION_SERVICE);
        if (Build.VERSION.SDK_INT >= 26) {
            NotificationChannel channel = new NotificationChannel(CHANNEL, "Playback", NotificationManager.IMPORTANCE_LOW);
            channel.setShowBadge(false);
            nm.createNotificationChannel(channel);
        }
        instance = this;
        MediaBridge.session(this);
        Notification n = build();
        if (Build.VERSION.SDK_INT >= 29) {
            startForeground(1, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK);
        } else {
            startForeground(1, n);
        }

        PowerManager pm = (PowerManager) getSystemService(Context.POWER_SERVICE);
        wake = pm.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "ytm-rs:playback");
        wake.setReferenceCounted(false);
        wake.acquire();
        WifiManager wm = (WifiManager) getApplicationContext().getSystemService(Context.WIFI_SERVICE);
        if (wm != null) {
            wifi = wm.createWifiLock(Build.VERSION.SDK_INT >= 29 ? WifiManager.WIFI_MODE_FULL_LOW_LATENCY : WifiManager.WIFI_MODE_FULL_HIGH_PERF, "ytm-rs:playback");
            wifi.setReferenceCounted(false);
            wifi.acquire();
        }
    }

    private static volatile PlaybackService instance;

    /** The notification again, for a new song or state. */
    static void refresh() {
        PlaybackService s = instance;
        if (s == null) {
            return;
        }
        NotificationManager nm = (NotificationManager) s.getSystemService(Context.NOTIFICATION_SERVICE);
        nm.notify(1, s.build());
    }

    private PendingIntent button(String action, int code) {
        Intent i = new Intent(this, PlaybackService.class).setAction(action);
        return PendingIntent.getService(this, code, i, PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
    }

    private Notification.Action action(int icon, String name, String what, int code) {
        return new Notification.Action.Builder(Icon.createWithResource(this, icon), name, button(what, code)).build();
    }

    private Notification build() {
        Intent open = new Intent(this, MainActivity.class);
        open.setFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP | Intent.FLAG_ACTIVITY_REORDER_TO_FRONT);
        PendingIntent tap = PendingIntent.getActivity(this, 0, open, PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
        Notification.Builder b = Build.VERSION.SDK_INT >= 26 ? new Notification.Builder(this, CHANNEL) : new Notification.Builder(this);
        int icon = getResources().getIdentifier("ic_notification", "drawable", getPackageName());
        b.setSmallIcon(icon != 0 ? icon : getApplicationInfo().icon)
                .setContentIntent(tap)
                .setOngoing(true)
                .setShowWhen(false)
                .setVisibility(Notification.VISIBILITY_PUBLIC);
        MediaSession.Token token = MediaBridge.token();
        if (!MediaBridge.hasSong() || token == null) {
            return b.setContentTitle("YT Music").setContentText("Nothing playing").build();
        }
        boolean playing = MediaBridge.state == 2;
        b.setContentTitle(MediaBridge.title).setContentText(MediaBridge.artist);
        if (MediaBridge.art != null) {
            b.setLargeIcon(MediaBridge.art);
        }
        b.addAction(action(android.R.drawable.ic_media_previous, "Previous", "prev", 1));
        b.addAction(playing
                ? action(android.R.drawable.ic_media_pause, "Pause", "pause", 2)
                : action(android.R.drawable.ic_media_play, "Play", "play", 2));
        b.addAction(action(android.R.drawable.ic_media_next, "Next", "next", 3));
        b.setStyle(new Notification.MediaStyle().setMediaSession(token).setShowActionsInCompactView(0, 1, 2));
        return b.build();
    }

    /** The notification's buttons. */
    @Override
    public int onStartCommand(Intent intent, int flags, int startId) {
        String what = intent == null ? null : intent.getAction();
        if (what != null) {
            MediaBridge.push(what);
        }
        return START_NOT_STICKY;
    }

    @Override
    public void onTaskRemoved(Intent rootIntent) {
        // Swiped away from recents: the app is closed, so is the music. The widget shows
        // that first: its buttons open the app again.
        MainActivity.instance = null;
        PlayerWidget.refresh(this);
        stopSelf();
        android.os.Process.killProcess(android.os.Process.myPid());
    }

    @Override
    public void onDestroy() {
        instance = null;
        if (wake != null && wake.isHeld()) {
            wake.release();
        }
        if (wifi != null && wifi.isHeld()) {
            wifi.release();
        }
        super.onDestroy();
    }

    @Override
    public IBinder onBind(Intent intent) {
        return null;
    }
}
