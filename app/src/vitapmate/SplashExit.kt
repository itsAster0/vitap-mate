package vitapmate

import android.animation.Animator
import android.animation.AnimatorListenerAdapter
import android.animation.ValueAnimator
import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.Path
import android.graphics.Rect
import android.graphics.RectF
import android.graphics.drawable.Drawable
import android.view.View
import android.view.ViewGroup
import android.view.ViewTreeObserver
import android.view.animation.LinearInterpolator
import android.view.animation.PathInterpolator
import android.window.SplashScreenView
import androidx.annotation.RequiresApi
import androidx.compose.ui.graphics.toArgb
import kotlin.math.exp
import kotlin.math.hypot
import kotlin.math.ln
import kotlin.math.roundToInt
import vitapmate.features.settings.AppIcon

private const val OPEN_MS = 260L

/** Of [OPEN_MS]: the mascot's head and face fade within the first ~94 ms, leaving a clear window. */
private const val FACE_FADE = 0.36f

/** The launcher mascot's tilt (ic_launcher_foreground.xml); the window straightens as it opens. */
private const val TILT = -5f

/** The mascot's 108-unit viewport and its head, as drawn in ic_launcher_foreground.xml. */
private const val VIEWPORT = 108f
private const val HEAD_RADIUS = 14.5f
private val HEAD = RectF(29f, 33.5f, 79f, 74.5f)

/** Half the head's height: the largest circle inside it, whatever its rotation. */
private val HEAD_INNER = HEAD.height() / 2

/**
 * The system lays an animated splash icon's 108-unit viewport over 1.5 times the icon view, which
 * is the disc (SplashscreenIconDrawableFactory's AdaptiveForegroundDrawable), as a launcher does
 * for an adaptive icon's 72-unit safe zone.
 */
private const val FOREGROUND_PER_ICON = 1.5f

/** Standard ease in log space: opens smoothly through the disc ring and clears ~85% of the screen by ~140 ms. */
private val Grow = PathInterpolator(0.4f, 0f, 0.2f, 1f)

/**
 * The splash's exit (API 31+): the mascot's head grows from its place on the splash into a window
 * onto the app, which stays still underneath. The overlay draws the splash's own background and
 * the system's icon disc around the head, and the launcher mascot inside it, at the icon view's
 * exact place and scale, so nothing moves when it takes over from the splash.
 */
@RequiresApi(31)
internal fun openSplash(splash: SplashScreenView) {
    val icon = splash.iconView
    if (!ValueAnimator.areAnimatorsEnabled() || icon == null || icon.width == 0) return splash.remove()
    val at = IntArray(2).also(icon::getLocationInWindow)
    val origin = IntArray(2).also(splash::getLocationInWindow)
    val left = at[0] - origin[0]
    val top = at[1] - origin[1]
    val iconRect = Rect(left, top, left + icon.width, top + icon.height)
    val disc = icon.background
    // The head's colour follows the app icon picked (AppIcon), read off the disc the system drew.
    val lightHead = disc?.let { d -> AppIcon.entries.firstOrNull { it.background.toArgb() == d.centerColor(iconRect) }?.lightHead } ?: false
    val face = splash.context.getDrawable(if (lightHead) R.drawable.ic_launcher_foreground_light else R.drawable.ic_launcher_foreground)?.mutate()
        ?: return splash.remove()
    val window = HeadWindow(splash.context, splash.background, disc, face, iconRect, splash.width, splash.height)
    // The overlay draws them from here on; the icon stays attached until remove() so its disc
    // bitmap isn't recycled under the overlay.
    splash.background = null
    icon.visibility = View.INVISIBLE
    splash.addView(window, ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
    val animator = ValueAnimator.ofFloat(0f, 1f).apply {
        duration = OPEN_MS
        // Linear time: the zoom and the fade ease on their own in HeadWindow.
        interpolator = LinearInterpolator()
        addUpdateListener { window.progress = it.animatedValue as Float }
        // Also after a cancel: the splash never outlives its exit.
        addListener(object : AnimatorListenerAdapter() {
            override fun onAnimationEnd(animation: Animator) = splash.remove()
        })
    }
    // Start the clock once the first frame (including Compose's first layout/draw) has landed, so
    // cold-start frame work doesn't burn through the animation before anything moves.
    var started = false
    window.viewTreeObserver.addOnDrawListener(object : ViewTreeObserver.OnDrawListener {
        override fun onDraw() {
            if (started) return
            started = true
            val listener = this
            window.post {
                if (window.viewTreeObserver.isAlive) window.viewTreeObserver.removeOnDrawListener(listener)
                animator.start()
            }
        }
    })
}

/** The colour at the middle of this drawable laid over [rect]. */
private fun Drawable.centerColor(rect: Rect): Int {
    val pixel = Bitmap.createBitmap(1, 1, Bitmap.Config.ARGB_8888)
    val canvas = Canvas(pixel)
    canvas.translate(-rect.exactCenterX(), -rect.exactCenterY())
    bounds = rect
    draw(canvas)
    return pixel.getPixel(0, 0).also { pixel.recycle() }
}

@SuppressLint("ViewConstructor")
private class HeadWindow(
    context: Context,
    private val background: Drawable?,
    private val disc: Drawable?,
    face: Drawable,
    private val iconRect: Rect,
    width: Int,
    height: Int,
) : View(context) {
    private val cx = iconRect.exactCenterX()
    private val cy = iconRect.exactCenterY()

    /** Screen pixels per viewport unit at the start, the icon's own scale. */
    private val unit = iconRect.width() * FOREGROUND_PER_ICON / VIEWPORT

    /** How far the head grows: until its inner circle reaches the splash's farthest corner. */
    private val logMaxScale = ln(maxOf(hypot(cx, cy), hypot(width - cx, cy), hypot(cx, height - cy), hypot(width - cx, height - cy)) / (HEAD_INNER * unit))

    private val matrix = Matrix()
    private val head = Path()
    private val hole = RectF()

    /**
     * The mascot drawn once at the icon's own size, as the system drew it; scaled up from there while
     * it fades, where re-rendering the vector at every larger size would cost a bitmap per frame.
     */
    private val faceBitmap = Bitmap.createBitmap((VIEWPORT * unit).roundToInt(), (VIEWPORT * unit).roundToInt(), Bitmap.Config.ARGB_8888).also {
        face.setBounds(0, 0, it.width, it.height)
        face.draw(Canvas(it))
    }
    private val facePaint = Paint(Paint.FILTER_BITMAP_FLAG)

    var progress = 0f
        set(value) {
            field = value
            invalidate()
        }

    init {
        importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
        disc?.bounds = iconRect
    }

    override fun onDraw(canvas: Canvas) {
        val grown = Grow.getInterpolation(progress)
        val scale = unit * exp(logMaxScale * grown)
        val tilt = TILT * (1 - grown)
        // The hole sits a pixel inside the head, so the head's soft edge falls on the splash, not the app.
        val inset = 1f / scale
        hole.set(HEAD.left + inset, HEAD.top + inset, HEAD.right - inset, HEAD.bottom - inset)
        head.rewind()
        head.addRoundRect(hole, HEAD_RADIUS - inset, HEAD_RADIUS - inset, Path.Direction.CW)
        matrix.setTranslate(-VIEWPORT / 2, -VIEWPORT / 2)
        matrix.postScale(scale, scale)
        matrix.postRotate(tilt)
        matrix.postTranslate(cx, cy)
        head.transform(matrix)
        canvas.save()
        canvas.clipOutPath(head)
        background?.setBounds(0, 0, width, height)
        background?.draw(canvas)
        disc?.draw(canvas)
        canvas.restore()
        val faceAlpha = 1 - progress / FACE_FADE
        if (faceAlpha <= 0f) return
        // The bitmap carries the launcher's tilt; the canvas turns it the rest of the way.
        facePaint.alpha = (faceAlpha * 255).roundToInt()
        matrix.setTranslate(-faceBitmap.width / 2f, -faceBitmap.height / 2f)
        matrix.postScale(scale / unit, scale / unit)
        matrix.postRotate(tilt - TILT)
        matrix.postTranslate(cx, cy)
        canvas.drawBitmap(faceBitmap, matrix, facePaint)
    }
}
