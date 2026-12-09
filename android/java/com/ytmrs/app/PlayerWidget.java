package com.ytmrs.app;

import android.app.PendingIntent;
import android.appwidget.AppWidgetManager;
import android.appwidget.AppWidgetProvider;
import android.content.BroadcastReceiver;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.BitmapShader;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.Paint;
import android.graphics.RectF;
import android.graphics.Shader;
import android.os.Build;
import android.os.Bundle;
import android.util.SizeF;
import android.widget.RemoteViews;

import java.io.File;
import java.io.FileOutputStream;
import java.util.HashMap;
import java.util.Map;

/**
 * The Now playing widget on the home screen: the song, its cover and previous, play/pause
 * and next, on a card tinted with the cover's color. Four layouts for its size (narrow,
 * wide, tall, big); Android 12 and up picks between them itself as it's resized. Only
 * the cover opens the app, as in the floating player, so a missed button doesn't.
 *
 * It's redrawn only when the song, the cover or play/pause changes (MediaBridge calls
 * {@link #refresh}), never on a timer. While the app is closed it shows the last song,
 * and its buttons open the app.
 */
public class PlayerWidget extends AppWidgetProvider {
    private static final String PREFS = "player_widget";
    private static final String COVER_FILE = "widget_cover.png";
    /** The cover as the widget shows it, px across. */
    private static final int COVER_PX = 240;
    private static final int GLYPH_PX = 96;
    private static final int DEFAULT_BG = 0xF21C1C1E;

    /** What was last drawn, so nothing is redrawn for no change. */
    private static String shown;
    private static Bitmap coverFor;
    private static Bitmap rounded;
    private static int tint = DEFAULT_BG;
    private static final HashMap<String, Bitmap> GLYPHS = new HashMap<String, Bitmap>();

    @Override
    public void onUpdate(Context context, AppWidgetManager manager, int[] ids) {
        draw(context, manager, ids);
    }

    @Override
    public void onAppWidgetOptionsChanged(Context context, AppWidgetManager manager, int id, Bundle options) {
        draw(context, manager, new int[] {id});
    }

    /** The widget's buttons. Not exported: only the widget's own taps reach it. */
    public static class Buttons extends BroadcastReceiver {
        @Override
        public void onReceive(Context context, Intent intent) {
            String what = intent.getStringExtra("what");
            if (what == null) {
                return;
            }
            if (MainActivity.instance != null) {
                MediaBridge.push(what);
            } else {
                // The app closed since the widget was drawn: open it, and draw the widget
                // for a closed app.
                try {
                    context.startActivity(open(context, what).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
                } catch (Exception e) {
                    android.util.Log.w("ytm-rs", "couldn't open the app from the widget", e);
                }
                refresh(context);
            }
        }
    }

    /** The song or its state changed, or the app opened or closed: redraw if it shows differently. */
    static void refresh(Context context) {
        Context app = context.getApplicationContext();
        AppWidgetManager manager = AppWidgetManager.getInstance(app);
        int[] ids = manager.getAppWidgetIds(new ComponentName(app, PlayerWidget.class));
        if (ids == null || ids.length == 0) {
            return;
        }
        boolean alive = MainActivity.instance != null;
        boolean playing = alive && MediaBridge.state == 2 && MediaBridge.hasSong();
        Bitmap art = MediaBridge.art;
        String key = MediaBridge.title + "\n" + MediaBridge.artist + "\n" + playing + "\n" + alive + "\n" + System.identityHashCode(art);
        if (key.equals(shown)) {
            return;
        }
        if (alive && MediaBridge.hasSong()) {
            remember(app, art);
        }
        draw(app, manager, ids);
    }

    /** The song and its cover kept, for the widget to show after the app closes. */
    private static void remember(Context app, final Bitmap art) {
        SharedPreferences p = app.getSharedPreferences(PREFS, Context.MODE_PRIVATE);
        p.edit().putString("title", MediaBridge.title).putString("artist", MediaBridge.artist).apply();
        if (art != null && art != coverFor) {
            setCover(art);
            final File file = new File(app.getFilesDir(), COVER_FILE);
            final Bitmap keep = rounded;
            new Thread(new Runnable() {
                public void run() {
                    try {
                        FileOutputStream out = new FileOutputStream(file);
                        try {
                            keep.compress(Bitmap.CompressFormat.PNG, 100, out);
                        } finally {
                            out.close();
                        }
                    } catch (Exception e) {
                        android.util.Log.w("ytm-rs", "couldn't keep the widget's cover", e);
                    }
                }
            }, "widget-cover").start();
        } else if (art == null && MediaBridge.hasSong()) {
            // A song with no cover (yet): the app's icon, and no old cover's tint.
            coverFor = null;
            rounded = null;
            tint = DEFAULT_BG;
        }
    }

    private static void setCover(Bitmap art) {
        coverFor = art;
        rounded = round(art);
        tint = tintOf(art);
    }

    private static void draw(Context context, AppWidgetManager manager, int[] ids) {
        Context app = context.getApplicationContext();
        boolean alive = MainActivity.instance != null;
        boolean playing = alive && MediaBridge.state == 2 && MediaBridge.hasSong();
        String title;
        String artist;
        if (alive && MediaBridge.hasSong()) {
            title = MediaBridge.title;
            artist = MediaBridge.artist;
        } else {
            SharedPreferences p = app.getSharedPreferences(PREFS, Context.MODE_PRIVATE);
            title = p.getString("title", "");
            artist = p.getString("artist", "");
            if (rounded == null && !title.isEmpty()) {
                // Started fresh (a reboot, the app closed): the cover kept last time.
                Bitmap kept = BitmapFactory.decodeFile(new File(app.getFilesDir(), COVER_FILE).getPath());
                if (kept != null) {
                    coverFor = kept;
                    rounded = kept;
                    tint = tintOf(kept);
                }
            }
        }
        if (title.isEmpty()) {
            title = "Nothing playing";
            artist = "Tap the cover to open YT Music";
        }
        shown = MediaBridge.title + "\n" + MediaBridge.artist + "\n" + playing + "\n" + alive + "\n" + System.identityHashCode(MediaBridge.art);
        for (int id : ids) {
            RemoteViews views;
            if (Build.VERSION.SDK_INT >= 31) {
                // Android picks the biggest that fits, again as the widget's resized.
                Map<SizeF, RemoteViews> sizes = new HashMap<SizeF, RemoteViews>();
                sizes.put(new SizeF(100f, 40f), views(app, "widget_player_small", title, artist, playing, alive));
                sizes.put(new SizeF(220f, 40f), views(app, "widget_player_wide", title, artist, playing, alive));
                sizes.put(new SizeF(220f, 120f), views(app, "widget_player_large", title, artist, playing, alive));
                sizes.put(new SizeF(330f, 200f), views(app, "widget_player_xlarge", title, artist, playing, alive));
                views = new RemoteViews(sizes);
            } else {
                Bundle o = manager.getAppWidgetOptions(id);
                int w = o.getInt(AppWidgetManager.OPTION_APPWIDGET_MIN_WIDTH, 250);
                int h = o.getInt(AppWidgetManager.OPTION_APPWIDGET_MAX_HEIGHT, 60);
                String layout = w < 220 ? "widget_player_small"
                        : w >= 330 && h >= 200 ? "widget_player_xlarge"
                        : h >= 120 ? "widget_player_large"
                        : "widget_player_wide";
                views = views(app, layout, title, artist, playing, alive);
            }
            try {
                manager.updateAppWidget(id, views);
            } catch (Exception e) {
                android.util.Log.w("ytm-rs", "couldn't update the widget", e);
            }
        }
    }

    private static RemoteViews views(Context app, String layout, String title, String artist, boolean playing, boolean alive) {
        RemoteViews v = new RemoteViews(app.getPackageName(), res(app, layout, "layout"));
        v.setTextViewText(id(app, "widget_title"), title);
        v.setTextViewText(id(app, "widget_artist"), artist);
        v.setInt(id(app, "widget_bg"), "setColorFilter", tint);
        int c = id(app, "widget_cover");
        if (rounded != null) {
            v.setImageViewBitmap(c, rounded);
        } else {
            v.setImageViewResource(c, res(app, "ic_launcher", "mipmap"));
        }
        v.setImageViewBitmap(id(app, "widget_prev"), glyph(Glyph.PREV, Color.WHITE, 0));
        v.setImageViewBitmap(id(app, "widget_next"), glyph(Glyph.NEXT, Color.WHITE, 0));
        v.setImageViewBitmap(id(app, "widget_play"), glyph(playing ? Glyph.PAUSE : Glyph.PLAY, 0xFF121212, Color.WHITE));
        v.setOnClickPendingIntent(c, PendingIntent.getActivity(app, 10, open(app, null), PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT));
        v.setOnClickPendingIntent(id(app, "widget_prev"), button(app, "prev", 11, alive));
        v.setOnClickPendingIntent(id(app, "widget_play"), button(app, "toggle", 12, alive));
        v.setOnClickPendingIntent(id(app, "widget_next"), button(app, "next", 13, alive));
        return v;
    }

    /** A button: to the running app, or opening it (and pressing it there) while it's closed. */
    private static PendingIntent button(Context app, String what, int code, boolean alive) {
        if (alive) {
            Intent i = new Intent(app, Buttons.class).putExtra("what", what);
            return PendingIntent.getBroadcast(app, code, i, PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
        }
        return PendingIntent.getActivity(app, code, open(app, what), PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
    }

    /** The app, brought up; `what`, a button to press once it's going (or null). */
    static Intent open(Context app, String what) {
        Intent i = new Intent(app, MainActivity.class);
        i.setFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP | Intent.FLAG_ACTIVITY_REORDER_TO_FRONT);
        if (what != null) {
            i.putExtra("widget", what);
        }
        return i;
    }

    private static int res(Context app, String name, String type) {
        return app.getResources().getIdentifier(name, type, app.getPackageName());
    }

    private static int id(Context app, String name) {
        return res(app, name, "id");
    }

    private static Bitmap glyph(int kind, int color, int disc) {
        String key = kind + ":" + color + ":" + disc;
        Bitmap b = GLYPHS.get(key);
        if (b == null) {
            b = Bitmap.createBitmap(GLYPH_PX, GLYPH_PX, Bitmap.Config.ARGB_8888);
            Glyph g = new Glyph(kind, color, disc);
            g.setBounds(0, 0, GLYPH_PX, GLYPH_PX);
            g.draw(new Canvas(b));
            GLYPHS.put(key, b);
        }
        return b;
    }

    /** The cover's middle square, small, with rounded corners. */
    private static Bitmap round(Bitmap art) {
        int side = Math.min(art.getWidth(), art.getHeight());
        Bitmap square = Bitmap.createBitmap(art, (art.getWidth() - side) / 2, (art.getHeight() - side) / 2, side, side);
        Bitmap small = Bitmap.createScaledBitmap(square, COVER_PX, COVER_PX, true);
        Bitmap out = Bitmap.createBitmap(COVER_PX, COVER_PX, Bitmap.Config.ARGB_8888);
        Paint p = new Paint(Paint.ANTI_ALIAS_FLAG);
        p.setShader(new BitmapShader(small, Shader.TileMode.CLAMP, Shader.TileMode.CLAMP));
        float r = COVER_PX * 0.12f;
        new Canvas(out).drawRoundRect(new RectF(0, 0, COVER_PX, COVER_PX), r, r, p);
        return out;
    }

    /** The card's color: the cover's average, darkened so white text reads on it. */
    private static int tintOf(Bitmap art) {
        Bitmap one = Bitmap.createScaledBitmap(art, 1, 1, true);
        int c = one.getPixel(0, 0);
        float[] hsv = new float[3];
        Color.colorToHSV(c, hsv);
        hsv[1] = Math.min(hsv[1], 0.75f);
        hsv[2] = Math.min(hsv[2], 0.28f);
        return Color.HSVToColor(0xF2, hsv);
    }
}
