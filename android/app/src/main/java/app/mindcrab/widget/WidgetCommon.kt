package app.mindcrab.widget

import android.content.Context
import android.os.Build
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.glance.GlanceModifier
import androidx.glance.GlanceTheme
import androidx.glance.LocalContext
import androidx.glance.action.Action
import androidx.glance.action.clickable
import androidx.glance.appwidget.appWidgetBackground
import androidx.glance.appwidget.cornerRadius
import androidx.glance.background
import androidx.glance.layout.Alignment
import androidx.glance.layout.Box
import androidx.glance.layout.Column
import androidx.glance.layout.ColumnScope
import androidx.glance.layout.fillMaxSize
import androidx.glance.layout.padding
import androidx.glance.material3.ColorProviders
import androidx.glance.text.FontWeight
import androidx.glance.text.Text
import androidx.glance.text.TextAlign
import androidx.glance.text.TextStyle
import app.mindcrab.Core
import app.mindcrab.core.TaskItem
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.time.LocalDate
import java.time.format.DateTimeFormatter
import java.util.Locale

/** What a widget shows, read from the device copy only. */
internal data class WidgetSnapshot(
    val kind: Kind,
    val date: LocalDate,
    val overdue: List<TaskItem> = emptyList(),
    val today: List<TaskItem> = emptyList(),
    /** [Core.dataVersion] and [WidgetUpdater.tick] when this was read. */
    val version: Long = 0,
    val tick: Long = 0,
) {
    enum class Kind { Ready, NotConfigured, Error }

    companion object {
        suspend fun load(context: Context): WidgetSnapshot {
            val version = Core.dataVersion.value
            val tick = WidgetUpdater.tick.value
            val date = LocalDate.now()
            return withContext(Dispatchers.IO) {
                try {
                    val core = Core.get(context)
                    if (!core.status().configured) {
                        WidgetSnapshot(Kind.NotConfigured, date, version = version, tick = tick)
                    } else {
                        // Same format as Core.today(): YYYY-MM-DD, local time.
                        val day = core.day(date.toString())
                        WidgetSnapshot(Kind.Ready, date, day.overdue, day.today, version, tick)
                    }
                } catch (e: CancellationException) {
                    throw e
                } catch (e: Exception) {
                    WidgetSnapshot(Kind.Error, date, version = version, tick = tick)
                }
            }
        }
    }
}

/**
 * The snapshot read in provideGlance first, then read again whenever the data changes
 * (a sync, a tick, a share) or [WidgetUpdater.updateAll] runs while the session is alive.
 */
@Composable
internal fun rememberWidgetSnapshot(initial: WidgetSnapshot): WidgetSnapshot {
    val context = LocalContext.current
    val version by Core.dataVersion.collectAsState()
    val tick by WidgetUpdater.tick.collectAsState()
    val snapshot by produceState(initial, version, tick) {
        if (value.version != version || value.tick != tick || value.date != LocalDate.now()) {
            value = WidgetSnapshot.load(context)
        }
    }
    return snapshot
}

private val TurkishLocale: Locale = Locale.forLanguageTag("tr-TR")
private val LongDate: DateTimeFormatter = DateTimeFormatter.ofPattern("EEEE, d MMMM", TurkishLocale)
private val ShortDate: DateTimeFormatter = DateTimeFormatter.ofPattern("d MMM", TurkishLocale)

/** "Çarşamba, 16 Aralık". */
internal fun turkishLongDate(date: LocalDate): String =
    LongDate.format(date).replaceFirstChar { if (it.isLowerCase()) it.titlecase(TurkishLocale) else it.toString() }

/** "14 Ara", or the raw text when it is not a date. */
internal fun turkishShortDate(date: String?): String? {
    if (date.isNullOrBlank()) return null
    return try {
        ShortDate.format(LocalDate.parse(date))
    } catch (e: Exception) {
        date
    }
}

/** Brand colors (MindCrab orange) for Android 8–11, where there are no dynamic colors. */
private val FallbackColors = ColorProviders(
    light = lightColorScheme(
        primary = Color(0xFFA33A00),
        onPrimary = Color(0xFFFFFFFF),
        primaryContainer = Color(0xFFFFDBCE),
        onPrimaryContainer = Color(0xFF380D00),
        secondary = Color(0xFF77574A),
        onSecondary = Color(0xFFFFFFFF),
        secondaryContainer = Color(0xFFFFDBCE),
        onSecondaryContainer = Color(0xFF2C160C),
        error = Color(0xFFBA1A1A),
        onError = Color(0xFFFFFFFF),
        background = Color(0xFFFFF8F6),
        onBackground = Color(0xFF231915),
        surface = Color(0xFFFFF8F6),
        onSurface = Color(0xFF231915),
        surfaceVariant = Color(0xFFF5DED6),
        onSurfaceVariant = Color(0xFF53433E),
        outline = Color(0xFF85736D),
    ),
    dark = darkColorScheme(
        primary = Color(0xFFFFB599),
        onPrimary = Color(0xFF5B1B00),
        primaryContainer = Color(0xFF7F2B00),
        onPrimaryContainer = Color(0xFFFFDBCE),
        secondary = Color(0xFFE7BEAE),
        onSecondary = Color(0xFF442A1F),
        secondaryContainer = Color(0xFF5D4034),
        onSecondaryContainer = Color(0xFFFFDBCE),
        error = Color(0xFFFFB4AB),
        onError = Color(0xFF690005),
        background = Color(0xFF1A110E),
        onBackground = Color(0xFFF1DFD9),
        surface = Color(0xFF1A110E),
        onSurface = Color(0xFFF1DFD9),
        surfaceVariant = Color(0xFF53433E),
        onSurfaceVariant = Color(0xFFD8C2BA),
        outline = Color(0xFFA08D86),
    ),
)

/** Material You colors from the wallpaper on Android 12+, MindCrab orange before that. */
@Composable
internal fun MindCrabGlanceTheme(content: @Composable () -> Unit) {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
        GlanceTheme(content = content)
    } else {
        GlanceTheme(colors = FallbackColors, content = content)
    }
}

/** The rounded widget background every MindCrab widget sits on. */
@Composable
internal fun WidgetSurface(
    onClick: Action,
    content: @Composable ColumnScope.() -> Unit,
) {
    Column(
        modifier = GlanceModifier
            .fillMaxSize()
            .appWidgetBackground()
            .background(GlanceTheme.colors.widgetBackground)
            .cornerRadius(20.dp)
            .padding(horizontal = 14.dp, vertical = 12.dp)
            .clickable(onClick),
        content = content,
    )
}

/** A centered message filling the widget; tapping it runs [onClick]. */
@Composable
internal fun WidgetMessage(text: String, onClick: Action) {
    Box(
        modifier = GlanceModifier.fillMaxSize().clickable(onClick),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text = text,
            style = TextStyle(
                color = GlanceTheme.colors.onSurfaceVariant,
                fontSize = 14.sp,
                fontWeight = FontWeight.Medium,
                textAlign = TextAlign.Center,
            ),
        )
    }
}
