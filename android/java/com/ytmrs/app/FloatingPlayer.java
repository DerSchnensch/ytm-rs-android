package com.ytmrs.app;

import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.Outline;
import android.graphics.Paint;
import android.graphics.PixelFormat;
import android.graphics.Point;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.os.Build;
import android.os.Handler;
import android.os.Looper;
import android.provider.Settings;
import android.text.TextUtils;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.MotionEvent;
import android.view.ScaleGestureDetector;
import android.view.View;
import android.view.ViewConfiguration;
import android.view.ViewGroup;
import android.view.ViewOutlineProvider;
import android.view.animation.DecelerateInterpolator;
import android.view.animation.OvershootInterpolator;
import android.view.WindowManager;
import android.widget.ImageView;
import android.widget.TextView;

/**
 * The mini player on Android: a small window of its own over other apps, as Spotify's
 * and YouTube's. Cover, title and artist, ♡ ⏮ ▶ ⏭, ✕ and back to the app. Dragged
 * anywhere; resized to any shape from its corner, or with two fingers. Wide, it's a
 * strip (cover at the left); squarer, a card (cover on top). The song comes from
 * MediaBridge; its buttons go back through it, as the notification's do.
 */
final class FloatingPlayer {
    private FloatingPlayer() {}

    private static final Handler MAIN = new Handler(Looper.getMainLooper());
    private static FloatingView view;
    private static WindowManager wm;
    private static volatile boolean liked;
    private static volatile boolean likePressed;

    private static SharedPreferences prefs(Context c) {
        return c.getApplicationContext().getSharedPreferences("ytm-rs-floating", Context.MODE_PRIVATE);
    }

    /** The mini player is on: it floats whenever the app is left (until its ✕). */
    static boolean wanted(Context c) {
        return prefs(c).getBoolean("wanted", false);
    }

    static void setWanted(Context c, boolean on) {
        prefs(c).edit().putBoolean("wanted", on).apply();
    }

    /** Settings › Mini player › Show when leaving the app: while a song plays. */
    static boolean auto(Context c) {
        return prefs(c).getBoolean("auto", false);
    }

    static void setAuto(Context c, boolean on) {
        prefs(c).edit().putBoolean("auto", on).apply();
    }

    /** Settings › Mini player › Stop music when closed: ✕ closes the app (on) or only the mini player (off). */
    static boolean stopOnClose(Context c) {
        return prefs(c).getBoolean("stop_on_close", true);
    }

    static void setStopOnClose(Context c, boolean on) {
        prefs(c).edit().putBoolean("stop_on_close", on).apply();
    }

    static boolean allowed(Context c) {
        return Settings.canDrawOverlays(c);
    }

    static boolean showing() {
        return view != null;
    }

    /** On the main thread. Whether it's up. */
    static boolean show(Context c) {
        if (view != null) {
            return true;
        }
        if (!allowed(c)) {
            return false;
        }
        Context app = c.getApplicationContext();
        wm = (WindowManager) app.getSystemService(Context.WINDOW_SERVICE);
        view = new FloatingView(app);
        try {
            wm.addView(view, view.params());
        } catch (Exception e) {
            android.util.Log.w("ytm-rs", "couldn't show the floating player", e);
            view = null;
            return false;
        }
        view.refresh();
        // In: grows out of a little smaller, with a small overshoot.
        view.setAlpha(0f);
        view.setScaleX(0.85f);
        view.setScaleY(0.85f);
        view.animate().alpha(1f).scaleX(1f).scaleY(1f).setDuration(280).setInterpolator(new OvershootInterpolator(1.3f)).start();
        return true;
    }

    /** On the main thread. It fades and shrinks away first. */
    static void hide() {
        if (view == null) {
            return;
        }
        final FloatingView v = view;
        v.save();
        view = null;
        v.animate().alpha(0f).scaleX(0.88f).scaleY(0.88f).setDuration(160).setInterpolator(new DecelerateInterpolator())
                .withEndAction(new Runnable() {
                    public void run() {
                        try {
                            wm.removeView(v);
                        } catch (Exception e) {
                            android.util.Log.w("ytm-rs", "couldn't remove the floating player", e);
                        }
                    }
                }).start();
    }

    /** Which way the next song slides in: +1 from the right (next), -1 from the left. */
    static int direction = 1;

    static void refresh() {
        MAIN.post(new Runnable() {
            public void run() {
                if (view != null) {
                    view.refresh();
                }
            }
        });
    }

    /**
     * The mini player's ✕: the app closes, music and all. It's asked to quit first (it
     * saves the queue and settings as it does on the way out), then it's ended for sure.
     */
    static void quitApp(final Context c) {
        MediaBridge.push("quit");
        MAIN.postDelayed(new Runnable() {
            public void run() {
                c.getApplicationContext().stopService(new Intent(c.getApplicationContext(), PlaybackService.class));
                MainActivity a = MainActivity.instance;
                if (a != null) {
                    a.finishAndRemoveTask();
                }
                android.os.Process.killProcess(android.os.Process.myPid());
            }
        }, 1500);
    }

    static boolean takeLike() {
        boolean p = likePressed;
        likePressed = false;
        return p;
    }

    /** Settings › Appearance › Mini player color (or the accent). */
    private static volatile int color = 0xFF1ED760;

    static void setColor(int argb) {
        color = argb;
        refresh();
    }

    /** Dark on a light colour, white on a dark one. */
    private static int onColor(int argb) {
        double l = 0.2126 * ((argb >> 16) & 0xFF) + 0.7152 * ((argb >> 8) & 0xFF) + 0.0722 * (argb & 0xFF);
        return l > 160 ? 0xFF121212 : Color.WHITE;
    }

    static void setLiked(boolean l) {
        liked = l;
        refresh();
    }

    private static final class FloatingView extends ViewGroup {
        private final float d;
        private final WindowManager.LayoutParams lp;
        private final ImageView art;
        private final TextView title, artist;
        private final View like, shuffle, prev, play, next, repeat, close, expand;
        private final Glyph likeGlyph, playGlyph, shuffleGlyph, repeatGlyph;
        private final Paint grip = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final ScaleGestureDetector scaler;
        private final int slop;

        // A touch: where it started, the window then, and what it's doing.
        private float downX, downY;
        private int x0, y0, w0, h0;
        private static final int NONE = 0, MOVE = 1, RESIZE = 2, PINCH = 3;
        private int mode = NONE;
        private boolean moved;
        /** The touch began on the cover: a tap there (and only there) opens the app. */
        private boolean onArt;
        private float pinch = 1f;

        FloatingView(Context c) {
            super(c);
            d = getResources().getDisplayMetrics().density;
            slop = ViewConfiguration.get(c).getScaledTouchSlop();
            setWillNotDraw(false);
            GradientDrawable bg = new GradientDrawable();
            bg.setColor(0xF2161616);
            bg.setCornerRadius(16 * d);
            bg.setStroke(Math.max(1, Math.round(d)), 0x22FFFFFF);
            setBackground(bg);
            setElevation(10 * d);
            setOutlineProvider(ViewOutlineProvider.BACKGROUND);
            setClipToOutline(true);
            grip.setColor(0x66FFFFFF);
            grip.setStrokeWidth(1.5f * d);
            grip.setStrokeCap(Paint.Cap.ROUND);

            art = new ImageView(c);
            art.setScaleType(ImageView.ScaleType.CENTER_CROP);
            art.setOutlineProvider(new ViewOutlineProvider() {
                @Override
                public void getOutline(View v, Outline o) {
                    o.setRoundRect(0, 0, v.getWidth(), v.getHeight(), 8 * d);
                }
            });
            art.setClipToOutline(true);
            addView(art);

            title = text(c, Color.WHITE, true);
            artist = text(c, 0xFFB3B3B3, false);
            addView(title);
            addView(artist);

            likeGlyph = new Glyph(Glyph.HEART, Color.WHITE, 0);
            playGlyph = new Glyph(Glyph.PLAY, 0xFF121212, Color.WHITE);
            like = button(c, likeGlyph, new Runnable() {
                public void run() {
                    likePressed = true;
                    liked = !liked;
                    refresh();
                }
            });
            shuffleGlyph = new Glyph(Glyph.SHUFFLE, 0xFFB3B3B3, 0);
            shuffle = button(c, shuffleGlyph, new Runnable() {
                public void run() {
                    MediaBridge.shuffle = !MediaBridge.shuffle;
                    MediaBridge.push("shuffle:" + (MediaBridge.shuffle ? 1 : 0));
                    refresh();
                }
            });
            prev = button(c, new Glyph(Glyph.PREV, Color.WHITE, 0), new Runnable() {
                public void run() {
                    direction = -1;
                    MediaBridge.push("prev");
                }
            });
            play = button(c, playGlyph, new Runnable() {
                public void run() {
                    MediaBridge.push("toggle");
                    // At once: the app's answer may come only when it's next in front.
                    MediaBridge.state = MediaBridge.state == 2 ? 1 : 2;
                    refresh();
                }
            });
            next = button(c, new Glyph(Glyph.NEXT, Color.WHITE, 0), new Runnable() {
                public void run() {
                    direction = 1;
                    MediaBridge.push("next");
                }
            });
            repeatGlyph = new Glyph(Glyph.REPEAT, 0xFFB3B3B3, 0);
            repeat = button(c, repeatGlyph, new Runnable() {
                public void run() {
                    // Off, all, one, off: as the app's own button.
                    MediaBridge.repeat = (MediaBridge.repeat + 1) % 3;
                    MediaBridge.push("repeat:" + MediaBridge.repeat);
                    refresh();
                }
            });
            close = button(c, new Glyph(Glyph.CLOSE, 0xCCFFFFFF, 0), new Runnable() {
                public void run() {
                    setWanted(getContext(), false);
                    hide();
                    // Off: the music plays on, only the mini player goes.
                    if (stopOnClose(getContext())) {
                        quitApp(getContext());
                    }
                }
            });
            expand = button(c, new Glyph(Glyph.EXPAND, 0xCCFFFFFF, 0), new Runnable() {
                public void run() {
                    openApp();
                }
            });

            scaler = new ScaleGestureDetector(c, new ScaleGestureDetector.SimpleOnScaleGestureListener() {
                @Override
                public boolean onScale(ScaleGestureDetector g) {
                    pinch *= g.getScaleFactor();
                    resizeTo(Math.round(w0 * pinch), Math.round(h0 * pinch));
                    return true;
                }
            });

            SharedPreferences p = prefs();
            Point screen = screen();
            int w = p.getInt("w", Math.round(340 * d));
            int h = p.getInt("h", Math.round(112 * d));
            lp = new WindowManager.LayoutParams(w, h, WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY,
                    WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE, PixelFormat.TRANSLUCENT);
            lp.gravity = Gravity.TOP | Gravity.LEFT;
            lp.x = p.getInt("x", screen.x - w - Math.round(24 * d));
            lp.y = p.getInt("y", Math.round(screen.y * 0.6f));
            clamp();
        }

        WindowManager.LayoutParams params() {
            return lp;
        }

        private SharedPreferences prefs() {
            return getContext().getSharedPreferences("ytm-rs-floating", Context.MODE_PRIVATE);
        }

        void save() {
            prefs().edit().putInt("x", lp.x).putInt("y", lp.y).putInt("w", lp.width).putInt("h", lp.height).apply();
        }

        private Point screen() {
            Point s = new Point();
            if (Build.VERSION.SDK_INT >= 30) {
                android.graphics.Rect b = ((WindowManager) getContext().getSystemService(Context.WINDOW_SERVICE)).getCurrentWindowMetrics().getBounds();
                s.set(b.width(), b.height());
            } else {
                ((WindowManager) getContext().getSystemService(Context.WINDOW_SERVICE)).getDefaultDisplay().getRealSize(s);
            }
            return s;
        }

        private void clamp() {
            Point s = screen();
            lp.width = Math.max(Math.round(150 * d), Math.min(lp.width, s.x));
            lp.height = Math.max(Math.round(56 * d), Math.min(lp.height, s.y));
            lp.x = Math.max(0, Math.min(lp.x, s.x - lp.width));
            lp.y = Math.max(0, Math.min(lp.y, s.y - lp.height));
        }

        private static TextView text(Context c, int color, boolean bold) {
            TextView t = new TextView(c);
            t.setTextColor(color);
            t.setSingleLine(true);
            t.setEllipsize(TextUtils.TruncateAt.END);
            t.setIncludeFontPadding(false);
            if (bold) {
                t.setTypeface(Typeface.DEFAULT_BOLD);
            }
            return t;
        }

        private View button(Context c, Glyph g, final Runnable onClick) {
            final View b = new View(c);
            b.setBackground(g);
            b.setClickable(true);
            b.setOnClickListener(new OnClickListener() {
                public void onClick(View v) {
                    onClick.run();
                }
            });
            // Squishes under the finger and springs back past its size when let go.
            b.setOnTouchListener(new OnTouchListener() {
                public boolean onTouch(View v, MotionEvent e) {
                    switch (e.getActionMasked()) {
                        case MotionEvent.ACTION_DOWN:
                            v.animate().scaleX(0.82f).scaleY(0.82f).setDuration(90).setInterpolator(new DecelerateInterpolator()).start();
                            break;
                        case MotionEvent.ACTION_UP:
                        case MotionEvent.ACTION_CANCEL:
                            v.animate().scaleX(1f).scaleY(1f).setDuration(320).setInterpolator(new OvershootInterpolator(3f)).start();
                            break;
                        default:
                            break;
                    }
                    return false;
                }
            });
            addView(b);
            return b;
        }

        private static Runnable push(final String what) {
            return new Runnable() {
                public void run() {
                    MediaBridge.push(what);
                }
            };
        }

        private void openApp() {
            Intent i = new Intent(getContext(), MainActivity.class);
            i.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_REORDER_TO_FRONT | Intent.FLAG_ACTIVITY_SINGLE_TOP);
            getContext().startActivity(i);
            hide();
        }

        private String shownTitle = null;
        private int shownState = -1;
        private boolean shownLiked;

        void refresh() {
            boolean song = MediaBridge.hasSong();
            String newTitle = song ? MediaBridge.title : "Nothing playing";
            // A new song: the cover and words slide in from the side it was skipped to.
            if (shownTitle != null && !shownTitle.equals(newTitle)) {
                float dx = direction * 28 * d;
                for (View v : new View[] {art, title, artist}) {
                    v.setTranslationX(dx);
                    v.setAlpha(0f);
                    v.animate().translationX(0f).alpha(1f).setDuration(360).setInterpolator(new OvershootInterpolator(1.2f)).start();
                }
                direction = 1;
            }
            shownTitle = newTitle;
            // Play and pause: a pop as one turns into the other.
            if (shownState != -1 && shownState != MediaBridge.state) {
                pop(play, 1.18f);
            }
            shownState = MediaBridge.state;
            if (shownLiked != liked && liked) {
                pop(like, 1.35f);
            }
            shownLiked = liked;
            title.setText(newTitle);
            artist.setText(song ? MediaBridge.artist : "YT Music");
            if (MediaBridge.art != null) {
                art.setImageBitmap(MediaBridge.art);
                art.setBackgroundColor(Color.TRANSPARENT);
            } else {
                art.setImageDrawable(null);
                art.setBackgroundColor(0xFF2A2A2A);
            }
            playGlyph.setKind(MediaBridge.state == 2 ? Glyph.PAUSE : Glyph.PLAY);
            playGlyph.setColors(onColor(color), color);
            likeGlyph.setKind(liked ? Glyph.HEART_FILLED : Glyph.HEART);
            likeGlyph.setOnColor(color);
            likeGlyph.setActive(liked);
            shuffleGlyph.setOnColor(color);
            repeatGlyph.setOnColor(color);
            shuffleGlyph.setActive(MediaBridge.shuffle);
            repeatGlyph.setKind(MediaBridge.repeat == 2 ? Glyph.REPEAT_ONE : Glyph.REPEAT);
            repeatGlyph.setActive(MediaBridge.repeat != 0);
        }

        /** Grows to `to` and settles back, with a bounce. */
        private void pop(final View v, float to) {
            v.animate().scaleX(to).scaleY(to).setDuration(110).setInterpolator(new DecelerateInterpolator()).withEndAction(new Runnable() {
                public void run() {
                    v.animate().scaleX(1f).scaleY(1f).setDuration(360).setInterpolator(new OvershootInterpolator(3f)).start();
                }
            }).start();
        }

        // Layout: a strip when wide, a card when squarer; everything scales with the size.

        private static void place(View v, float l, float t, float size) {
            place(v, l, t, size, size);
        }

        private static void place(View v, float l, float t, float w, float h) {
            int L = Math.round(l), T = Math.round(t), W = Math.max(0, Math.round(w)), H = Math.max(0, Math.round(h));
            v.setVisibility(W > 0 && H > 0 ? VISIBLE : GONE);
            v.measure(MeasureSpec.makeMeasureSpec(W, MeasureSpec.EXACTLY), MeasureSpec.makeMeasureSpec(H, MeasureSpec.EXACTLY));
            v.layout(L, T, L + W, T + H);
        }

        private static void gone(View... vs) {
            for (View v : vs) {
                v.setVisibility(GONE);
            }
        }

        @Override
        protected void onMeasure(int wSpec, int hSpec) {
            setMeasuredDimension(MeasureSpec.getSize(wSpec), MeasureSpec.getSize(hSpec));
        }

        @Override
        protected void onLayout(boolean changed, int l, int t, int r, int b) {
            float w = r - l, h = b - t, pad = 10 * d;
            for (int i = 0; i < getChildCount(); i++) {
                getChildAt(i).setVisibility(VISIBLE);
            }
            if (w >= 1.7f * h) {
                strip(w, h, pad);
            } else {
                card(w, h, pad);
            }
        }

        /**
         * Wide. Short: one row, the cover, the words, ▶ ⏭ (✕ in the corner). Taller: the
         * cover and the words on top (⤢ ✕ beside them), the buttons across underneath.
         */
        private void strip(float w, float h, float pad) {
            float small = Math.min(18 * d, h * 0.2f);
            if (h < 88 * d) {
                float a = h - 2 * pad;
                place(art, pad, pad, a);
                float x0 = pad + a + 10 * d, right = w - pad;
                float ps = Math.min(40 * d, h - 2 * pad), ns = ps * 0.7f;
                place(close, w - small - 4 * d, 4 * d, small);
                place(next, right - small - ns, (h - ns) / 2, ns);
                place(play, right - small - ns - 6 * d - ps, (h - ps) / 2, ps);
                gone(like, shuffle, prev, repeat, expand);
                float tw = right - small - ns - 16 * d - ps - x0;
                words(x0, h / 2, tw, Math.max(12 * d, Math.min(h * 0.22f, 17 * d)), true);
            } else {
                float top = Math.max(40 * d, Math.min(h * 0.5f, 96 * d));
                float a = top - pad;
                place(art, pad, pad, a);
                float x0 = pad + a + 10 * d;
                place(close, w - small - 8 * d, 8 * d, small);
                place(expand, w - 2 * small - 18 * d, 8 * d, small);
                float ts = Math.max(13 * d, Math.min(a * 0.3f, 22 * d));
                words(x0, pad + a / 2, w - x0 - 2 * small - 26 * d, ts, true);
                float rest = h - top - pad;
                float ps = Math.max(28 * d, Math.min(48 * d, rest * 0.85f));
                controls(pad, w - pad, top + rest / 2, ps);
            }
        }

        /** Squarer: ⤢ and ✕ on top, the cover, the words, ♡ ⏮ ▶ ⏭. */
        private void card(float w, float h, float pad) {
            float small = Math.max(16 * d, Math.min(22 * d, w * 0.08f));
            place(expand, pad, pad * 0.7f, small);
            place(close, w - pad - small, pad * 0.7f, small);
            float ps = Math.max(36 * d, Math.min(56 * d, Math.min(w, h) * 0.17f));
            float ts = Math.max(13 * d, Math.min(w * 0.06f, 24 * d));
            float controlsTop = h - pad - ps;
            float wordsH = ts * 2.4f + 6 * d;
            float top = pad * 0.7f + small + 6 * d;
            float a = Math.min(w - 2 * pad, controlsTop - wordsH - 8 * d - top);
            if (a >= 40 * d) {
                place(art, (w - a) / 2, top, a);
                words(pad, top + a + 8 * d + ts * 0.6f, w - 2 * pad, ts, false);
            } else {
                gone(art);
                words(pad, (top + controlsTop) / 2 - ts * 0.6f, w - 2 * pad, ts, false);
            }
            controls(pad, w - pad, h - pad - ps / 2, ps);
        }

        /** Title and artist from (x, y): one line each, or side by side in a row. */
        private void words(float x, float y, float w, float ts, boolean centered) {
            if (w < 24 * d) {
                gone(title, artist);
                return;
            }
            title.setTextSize(TypedValue.COMPLEX_UNIT_PX, ts);
            artist.setTextSize(TypedValue.COMPLEX_UNIT_PX, ts * 0.82f);
            float th = ts * 1.3f, ah = ts * 1.1f;
            float top = centered ? y - (th + ah) / 2 : y - ts * 0.6f;
            place(title, x, top, w, th);
            place(artist, x, top + th + 2 * d, w, ah);
        }

        /**
         * ♡ 🔀 ⏮ ▶ ⏭ 🔁 across [l, r] around `cy`, ▶ `ps` big; with less room ♡ ⏮ ▶ ⏭, then
         * ⏮ ▶ ⏭, then ▶ ⏭.
         */
        private void controls(float l, float r, float cy, float ps) {
            float s = ps * 0.62f;
            float room = r - l;
            View[][] options = {
                {like, shuffle, prev, play, next, repeat},
                {like, prev, play, next},
                {prev, play, next},
                {play, next},
            };
            View[] row = options[options.length - 1];
            for (View[] o : options) {
                if (room >= ps + (o.length - 1) * (s + 12 * d)) {
                    row = o;
                    break;
                }
            }
            for (View v : new View[] {like, shuffle, prev, repeat}) {
                boolean in = false;
                for (View w : row) {
                    in |= w == v;
                }
                if (!in) {
                    gone(v);
                }
            }
            float total = 0;
            for (View v : row) {
                total += v == play ? ps : s;
            }
            float gap = Math.min(24 * d, (room - total) / (row.length + 1));
            float x = l + (room - total - gap * (row.length - 1)) / 2;
            for (View v : row) {
                float size = v == play ? ps : s;
                place(v, x, cy - size / 2, size);
                x += size + gap;
            }
        }

        @Override
        protected void dispatchDraw(Canvas c) {
            super.dispatchDraw(c);
            // The resize grip, bottom right.
            float w = getWidth(), h = getHeight(), o = 5 * d;
            c.drawLine(w - o - 10 * d, h - o, w - o, h - o - 10 * d, grip);
            c.drawLine(w - o - 5 * d, h - o, w - o, h - o - 5 * d, grip);
        }

        // Touch: drag to move, the corner to resize, two fingers to scale, a tap on the cover to open the app.

        private boolean inCorner(MotionEvent e) {
            return e.getX() > getWidth() - 32 * d && e.getY() > getHeight() - 32 * d;
        }

        private void begin(MotionEvent e) {
            downX = e.getRawX();
            downY = e.getRawY();
            x0 = lp.x;
            y0 = lp.y;
            w0 = lp.width;
            h0 = lp.height;
            moved = false;
            pinch = 1f;
            mode = inCorner(e) ? RESIZE : MOVE;
            onArt = art.getVisibility() == VISIBLE
                    && e.getX() >= art.getLeft() && e.getX() <= art.getRight()
                    && e.getY() >= art.getTop() && e.getY() <= art.getBottom();
        }

        @Override
        public boolean onInterceptTouchEvent(MotionEvent e) {
            switch (e.getActionMasked()) {
                case MotionEvent.ACTION_DOWN:
                    begin(e);
                    return mode == RESIZE;
                case MotionEvent.ACTION_POINTER_DOWN:
                    return true;
                case MotionEvent.ACTION_MOVE:
                    return Math.hypot(e.getRawX() - downX, e.getRawY() - downY) > slop;
                default:
                    return false;
            }
        }

        @Override
        public boolean onTouchEvent(MotionEvent e) {
            scaler.onTouchEvent(e);
            switch (e.getActionMasked()) {
                case MotionEvent.ACTION_DOWN:
                    begin(e);
                    return true;
                case MotionEvent.ACTION_POINTER_DOWN:
                    mode = PINCH;
                    moved = true;
                    w0 = lp.width;
                    h0 = lp.height;
                    pinch = 1f;
                    return true;
                case MotionEvent.ACTION_MOVE: {
                    float dx = e.getRawX() - downX, dy = e.getRawY() - downY;
                    if (!moved && Math.hypot(dx, dy) > slop) {
                        moved = true;
                    }
                    if (!moved) {
                        return true;
                    }
                    if (mode == MOVE) {
                        lp.x = x0 + Math.round(dx);
                        lp.y = y0 + Math.round(dy);
                        clamp();
                        update();
                    } else if (mode == RESIZE) {
                        resizeTo(w0 + Math.round(dx), h0 + Math.round(dy));
                    }
                    return true;
                }
                case MotionEvent.ACTION_UP:
                    // A tap on the cover opens the app; one anywhere else is ignored, so a
                    // stray touch doesn't.
                    if (!moved && mode == MOVE && onArt) {
                        openApp();
                    } else {
                        save();
                    }
                    mode = NONE;
                    return true;
                case MotionEvent.ACTION_CANCEL:
                    mode = NONE;
                    return true;
                default:
                    return true;
            }
        }

        private void resizeTo(int w, int h) {
            lp.width = w;
            lp.height = h;
            clamp();
            update();
        }

        private void update() {
            if (view == this) {
                try {
                    wm.updateViewLayout(this, lp);
                } catch (Exception e) {
                    android.util.Log.w("ytm-rs", "couldn't move the floating player", e);
                }
            }
        }
    }
}
