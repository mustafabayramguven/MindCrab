package app.daycrab.widget

import android.appwidget.AppWidgetManager
import android.content.Context
import android.graphics.Bitmap
import android.graphics.Paint
import android.graphics.RectF
import android.os.Build
import android.util.Log
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toArgb
import androidx.glance.GlanceId
import androidx.glance.GlanceTheme
import androidx.glance.appwidget.GlanceAppWidget
import androidx.glance.appwidget.GlanceAppWidgetManager
import androidx.glance.appwidget.updateAll
import androidx.glance.material3.ColorProviders
import app.daycrab.Core
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import java.time.LocalDate

/** Redraws every DayCrab widget from the device copy. Never touches the network. */
object WidgetUpdater {
    private val _tick = MutableStateFlow(0L)
    internal val tick: StateFlow<Long> = _tick

    /** Rows ticked a moment ago: drawn green for a short flash before they settle. */
    private val _flash = MutableStateFlow<Set<String>>(emptySet())
    internal val flash: StateFlow<Set<String>> = _flash

    fun flashOn(key: String) {
        _flash.value = _flash.value + key
    }

    fun flashOff(key: String) {
        _flash.value = _flash.value - key
    }

    suspend fun updateAll(context: Context) {
        val app = context.applicationContext
        _tick.value = _tick.value + 1
        update(app, TodayWidget())
        update(app, BigTaskWidget())
        update(app, ChainWidget())
        update(app, HabitsWidget())
        update(app, QuickAddWidget())
    }

    private suspend fun update(context: Context, widget: GlanceAppWidget) {
        try {
            widget.updateAll(context)
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            Log.w("DayCrabWidget", "update failed: ${widget.javaClass.simpleName}", e)
        }
    }
}

/** What a widget read, with the versions it was read at (so it reads again on change). */
internal data class Stamped<T>(val value: T, val version: Long, val tick: Long, val day: LocalDate)

internal fun <T> stamp(value: T) = Stamped(value, Core.dataVersion.value, WidgetUpdater.tick.value, LocalDate.now())

/**
 * The data read in provideGlance, read again whenever the app, a sync or another widget
 * changes something. A running Glance session does not call provideGlance again, so
 * without this a widget can show old ticks (one of the old app's random bugs).
 */
@Composable
internal fun <T> rememberStamped(initial: Stamped<T>, load: suspend () -> Stamped<T>): T {
    val version by Core.dataVersion.collectAsState()
    val tick by WidgetUpdater.tick.collectAsState()
    val data by produceState(initial, version, tick) {
        if (value.version != version || value.tick != tick || value.day != LocalDate.now()) value = load()
    }
    return data.value
}

internal fun appWidgetIdOf(context: Context, id: GlanceId): Int =
    try {
        GlanceAppWidgetManager(context).getAppWidgetId(id)
    } catch (e: Exception) {
        AppWidgetManager.INVALID_APPWIDGET_ID
    }

internal inline fun <T> safely(fallback: T, block: () -> T): T =
    try {
        block()
    } catch (e: CancellationException) {
        throw e
    } catch (e: Exception) {
        Log.w("DayCrabWidget", "read failed", e)
        fallback
    }

private val Colors = ColorProviders(
    light = lightColorScheme(
        primary = Color(0xFFB4410F), onPrimary = Color.White,
        primaryContainer = Color(0xFFFFDBCE), onPrimaryContainer = Color(0xFF380D00),
        secondaryContainer = Color(0xFFFFDBCE), onSecondaryContainer = Color(0xFF2C160D),
        tertiary = Color(0xFF2E7D5B), tertiaryContainer = Color(0xFFB4F1CF), onTertiaryContainer = Color(0xFF002114),
        background = Color(0xFFFFF8F6), onBackground = Color(0xFF231917),
        surface = Color(0xFFFFF8F6), onSurface = Color(0xFF231917),
        surfaceVariant = Color(0xFFF5DED6), onSurfaceVariant = Color(0xFF53433E),
        outline = Color(0xFF85736D), error = Color(0xFFBA1A1A),
    ),
    dark = darkColorScheme(
        primary = Color(0xFFFFB599), onPrimary = Color(0xFF5B1B00),
        primaryContainer = Color(0xFF7F2B00), onPrimaryContainer = Color(0xFFFFDBCE),
        secondaryContainer = Color(0xFF5D4034), onSecondaryContainer = Color(0xFFFFDBCE),
        tertiary = Color(0xFF8BD8B0), tertiaryContainer = Color(0xFF0F5137), onTertiaryContainer = Color(0xFFB4F1CF),
        background = Color(0xFF1A110E), onBackground = Color(0xFFF1DFD9),
        surface = Color(0xFF1A110E), onSurface = Color(0xFFF1DFD9),
        surfaceVariant = Color(0xFF53433E), onSurfaceVariant = Color(0xFFD8C2BA),
        outline = Color(0xFFA08D86), error = Color(0xFFFFB4AB),
    ),
)

@Composable
internal fun DayCrabGlanceTheme(content: @Composable () -> Unit) {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) GlanceTheme(content = content)
    else GlanceTheme(colors = Colors, content = content)
}

internal val Green = Color(0xFF2E9E5B)
internal val Fire = Color(0xFFFF8A3D)
internal val Ice = Color(0xFF4FC3F7)

internal fun priorityColor(p: Int): Color? = when {
    p >= 3 -> Color(0xFFE53935)
    p == 2 -> Color(0xFFFB8C00)
    p == 1 -> Color(0xFFFDD835)
    else -> null
}

/** A progress ring drawn into a bitmap (Glance has no canvas). */
internal fun ringBitmap(context: Context, fraction: Float, sizeDp: Int, color: Color, track: Color): Bitmap {
    val d = context.resources.displayMetrics.density
    val px = (sizeDp * d).toInt().coerceAtLeast(8)
    val bmp = Bitmap.createBitmap(px, px, Bitmap.Config.ARGB_8888)
    val c = android.graphics.Canvas(bmp)
    val stroke = px * 0.13f
    val r = RectF(stroke / 2, stroke / 2, px - stroke / 2, px - stroke / 2)
    val p = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeWidth = stroke
        strokeCap = Paint.Cap.ROUND
    }
    p.color = track.toArgb()
    c.drawArc(r, 0f, 360f, false, p)
    p.color = color.toArgb()
    if (fraction > 0f) c.drawArc(r, -90f, 360f * fraction.coerceIn(0f, 1f), false, p)
    return bmp
}

/** A small heat map (columns are weeks, rows weekdays) drawn into a bitmap. */
internal fun heatBitmap(context: Context, levels: List<Float>, cellDp: Int, color: Color, empty: Color): Bitmap {
    val d = context.resources.displayMetrics.density
    val cell = cellDp * d
    val gap = cell * 0.25f
    val weeks = ((levels.size + 6) / 7).coerceAtLeast(1)
    val w = (weeks * (cell + gap)).toInt().coerceAtLeast(1)
    val h = (7 * (cell + gap)).toInt().coerceAtLeast(1)
    val bmp = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888)
    val c = android.graphics.Canvas(bmp)
    val p = Paint(Paint.ANTI_ALIAS_FLAG)
    levels.forEachIndexed { i, lv ->
        if (lv < 0f) return@forEachIndexed
        p.color = if (lv <= 0f) empty.toArgb() else color.copy(alpha = 0.25f + 0.75f * lv.coerceIn(0f, 1f)).toArgb()
        val x = (i / 7) * (cell + gap)
        val y = (i % 7) * (cell + gap)
        c.drawRoundRect(RectF(x, y, x + cell, y + cell), cell / 4, cell / 4, p)
    }
    return bmp
}

/** A row of day dots (filled when the day kept the chain) drawn into one bitmap. */
internal fun dotsBitmap(context: Context, days: List<Boolean>, dotDp: Int, on: Color, off: Color): Bitmap {
    val d = context.resources.displayMetrics.density
    val dot = dotDp * d
    val gap = 3 * d
    val n = days.size.coerceAtLeast(1)
    val bmp = Bitmap.createBitmap((n * dot + (n - 1) * gap).toInt().coerceAtLeast(1), dot.toInt().coerceAtLeast(1), Bitmap.Config.ARGB_8888)
    val c = android.graphics.Canvas(bmp)
    val p = Paint(Paint.ANTI_ALIAS_FLAG)
    days.forEachIndexed { i, active ->
        p.color = (if (active) on else off).toArgb()
        val x = i * (dot + gap)
        c.drawOval(RectF(x, 0f, x + dot, dot), p)
    }
    return bmp
}

/** A stable list id for Glance lazy lists, so rows don't jump or swap their taps. */
internal fun itemId(key: String): Long {
    var h = 1125899906842597L
    key.forEach { h = 31 * h + it.code }
    // Glance reserves the most negative ids for itself and refuses them.
    return h and Long.MAX_VALUE
}
