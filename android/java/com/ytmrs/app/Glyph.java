package com.ytmrs.app;

import android.graphics.Canvas;
import android.graphics.ColorFilter;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.PixelFormat;
import android.graphics.Rect;
import android.graphics.drawable.Drawable;

/** The floating player's icons, drawn to fit their bounds: no image files needed. */
final class Glyph extends Drawable {
    static final int PLAY = 0, PAUSE = 1, NEXT = 2, PREV = 3, HEART = 4, HEART_FILLED = 5, CLOSE = 6, EXPAND = 7, SHUFFLE = 8, REPEAT = 9, REPEAT_ONE = 10;

    private final Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private int kind;
    /** A filled disc behind the glyph (the play button's), or 0. */
    private int disc;
    private int color;
    /** The colour when on (shuffle, repeat) or filled (the heart). */
    private int on = 0xFF1ED760;
    /** On (shuffle, repeat): green, with a dot under it. */
    private boolean active;

    Glyph(int kind, int color, int disc) {
        this.kind = kind;
        this.disc = disc;
        this.color = color;
        paint.setColor(color);
        paint.setStrokeCap(Paint.Cap.ROUND);
        paint.setStrokeJoin(Paint.Join.ROUND);
    }

    void setKind(int k) {
        if (k != kind) {
            kind = k;
            invalidateSelf();
        }
    }

    void setActive(boolean a) {
        if (a != active) {
            active = a;
            paint.setColor(a ? on : color);
            invalidateSelf();
        }
    }

    /** The glyph's colour, and its disc's (0: none). */
    void setColors(int glyph, int discColor) {
        if (glyph != color || discColor != disc) {
            color = glyph;
            disc = discColor;
            paint.setColor(active ? on : color);
            invalidateSelf();
        }
    }

    void setOnColor(int c) {
        if (c != on) {
            on = c;
            if (active) {
                paint.setColor(on);
            }
            invalidateSelf();
        }
    }

    @Override
    public void draw(Canvas c) {
        Rect b = getBounds();
        float s = Math.min(b.width(), b.height());
        float cx = b.exactCenterX(), cy = b.exactCenterY();
        if (disc != 0) {
            int color = paint.getColor();
            paint.setStyle(Paint.Style.FILL);
            paint.setColor(disc);
            c.drawCircle(cx, cy, s / 2f, paint);
            paint.setColor(color);
            s *= 0.62f;
        } else {
            s *= 0.78f;
        }
        float h = s / 2f;
        Path p = new Path();
        paint.setStyle(Paint.Style.FILL);
        switch (kind) {
            case PLAY:
                p.moveTo(cx - h * 0.55f, cy - h * 0.8f);
                p.lineTo(cx + h * 0.8f, cy);
                p.lineTo(cx - h * 0.55f, cy + h * 0.8f);
                p.close();
                c.drawPath(p, paint);
                break;
            case PAUSE: {
                float w = h * 0.36f;
                c.drawRoundRect(cx - h * 0.62f, cy - h * 0.75f, cx - h * 0.62f + w, cy + h * 0.75f, w / 3f, w / 3f, paint);
                c.drawRoundRect(cx + h * 0.62f - w, cy - h * 0.75f, cx + h * 0.62f, cy + h * 0.75f, w / 3f, w / 3f, paint);
                break;
            }
            case NEXT:
            case PREV: {
                float d = kind == NEXT ? 1f : -1f;
                p.moveTo(cx - d * h * 0.7f, cy - h * 0.7f);
                p.lineTo(cx + d * h * 0.45f, cy);
                p.lineTo(cx - d * h * 0.7f, cy + h * 0.7f);
                p.close();
                c.drawPath(p, paint);
                float x = cx + d * h * 0.6f, w = h * 0.22f;
                c.drawRoundRect(Math.min(x, x + d * w), cy - h * 0.7f, Math.max(x, x + d * w), cy + h * 0.7f, w / 3f, w / 3f, paint);
                break;
            }
            case HEART:
            case HEART_FILLED: {
                float t = cy - h * 0.45f;
                p.moveTo(cx, cy + h * 0.8f);
                p.cubicTo(cx - h * 1.15f, cy + h * 0.05f, cx - h * 0.95f, t - h * 0.55f, cx, t + h * 0.05f);
                p.cubicTo(cx + h * 0.95f, t - h * 0.55f, cx + h * 1.15f, cy + h * 0.05f, cx, cy + h * 0.8f);
                p.close();
                if (kind == HEART) {
                    paint.setStyle(Paint.Style.STROKE);
                    paint.setStrokeWidth(Math.max(1.5f, s * 0.09f));
                }
                c.drawPath(p, paint);
                break;
            }
            case CLOSE:
                paint.setStyle(Paint.Style.STROKE);
                paint.setStrokeWidth(Math.max(1.5f, s * 0.11f));
                c.drawLine(cx - h * 0.6f, cy - h * 0.6f, cx + h * 0.6f, cy + h * 0.6f, paint);
                c.drawLine(cx + h * 0.6f, cy - h * 0.6f, cx - h * 0.6f, cy + h * 0.6f, paint);
                break;
            case EXPAND:
                paint.setStyle(Paint.Style.STROKE);
                paint.setStrokeWidth(Math.max(1.5f, s * 0.1f));
                // Two corners pointing out: back to the full app.
                c.drawLine(cx + h * 0.15f, cy - h * 0.75f, cx + h * 0.75f, cy - h * 0.75f, paint);
                c.drawLine(cx + h * 0.75f, cy - h * 0.75f, cx + h * 0.75f, cy - h * 0.15f, paint);
                c.drawLine(cx - h * 0.15f, cy + h * 0.75f, cx - h * 0.75f, cy + h * 0.75f, paint);
                c.drawLine(cx - h * 0.75f, cy + h * 0.75f, cx - h * 0.75f, cy + h * 0.15f, paint);
                break;
            case SHUFFLE: {
                paint.setStyle(Paint.Style.STROKE);
                paint.setStrokeWidth(Math.max(1.5f, s * 0.09f));
                float l = cx - h * 0.8f, r = cx + h * 0.6f, t = cy - h * 0.5f, btm = cy + h * 0.5f;
                p.moveTo(l, t);
                p.cubicTo(cx, t, cx - h * 0.1f, btm, r, btm);
                p.moveTo(l, btm);
                p.cubicTo(cx, btm, cx - h * 0.1f, t, r, t);
                c.drawPath(p, paint);
                arrow(c, r, t, h);
                arrow(c, r, btm, h);
                break;
            }
            case REPEAT:
            case REPEAT_ONE: {
                paint.setStyle(Paint.Style.STROKE);
                paint.setStrokeWidth(Math.max(1.5f, s * 0.09f));
                c.drawRoundRect(cx - h * 0.75f, cy - h * 0.5f, cx + h * 0.75f, cy + h * 0.5f, h * 0.35f, h * 0.35f, paint);
                arrow(c, cx + h * 0.05f, cy - h * 0.5f, h);
                if (kind == REPEAT_ONE) {
                    paint.setStyle(Paint.Style.FILL);
                    paint.setTextSize(h * 0.7f);
                    paint.setTextAlign(Paint.Align.CENTER);
                    paint.setFakeBoldText(true);
                    c.drawText("1", cx, cy + h * 0.25f, paint);
                }
                break;
            }
            default:
                break;
        }
        // Shuffle and repeat on: a dot under them too (the heart is just coloured).
        if (active && (kind == SHUFFLE || kind == REPEAT || kind == REPEAT_ONE)) {
            paint.setStyle(Paint.Style.FILL);
            c.drawCircle(cx, cy + s * 0.62f, Math.max(1.5f, s * 0.06f), paint);
        }
    }

    /** A small arrowhead pointing right, its tip at (x, y). */
    private void arrow(Canvas c, float x, float y, float h) {
        Paint.Style was = paint.getStyle();
        paint.setStyle(Paint.Style.FILL);
        Path a = new Path();
        a.moveTo(x + h * 0.25f, y);
        a.lineTo(x - h * 0.05f, y - h * 0.22f);
        a.lineTo(x - h * 0.05f, y + h * 0.22f);
        a.close();
        c.drawPath(a, paint);
        paint.setStyle(was);
    }

    @Override public void setAlpha(int alpha) { paint.setAlpha(alpha); }
    @Override public void setColorFilter(ColorFilter cf) { paint.setColorFilter(cf); }
    @Override public int getOpacity() { return PixelFormat.TRANSLUCENT; }
}
