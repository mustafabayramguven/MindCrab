package app.mindcrab.widget

import android.appwidget.AppWidgetManager
import android.content.Context
import android.os.Build
import android.util.Log
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.dynamicDarkColorScheme
import androidx.compose.material3.dynamicLightColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.glance.GlanceId
import androidx.glance.GlanceModifier
import androidx.glance.GlanceTheme
import androidx.glance.LocalContext
import androidx.glance.action.Action
import androidx.glance.action.actionParametersOf
import androidx.glance.action.clickable
import androidx.glance.appwidget.CheckBox
import androidx.glance.appwidget.GlanceAppWidgetManager
import androidx.glance.appwidget.action.actionRunCallback
import androidx.glance.appwidget.action.actionStartActivity
import androidx.glance.appwidget.appWidgetBackground
import androidx.glance.appwidget.cornerRadius
import androidx.glance.background
import androidx.glance.color.ColorProvider as DayNightColorProvider
import androidx.glance.layout.Alignment
import androidx.glance.layout.Box
import androidx.glance.layout.Column
import androidx.glance.layout.ColumnScope
import androidx.glance.layout.Row
import androidx.glance.layout.Spacer
import androidx.glance.layout.fillMaxSize
import androidx.glance.layout.fillMaxWidth
import androidx.glance.layout.padding
import androidx.glance.layout.width
import androidx.glance.material3.ColorProviders
import androidx.glance.text.FontWeight
import androidx.glance.text.Text
import androidx.glance.text.TextAlign
import androidx.glance.text.TextDecoration
import androidx.glance.text.TextStyle
import androidx.glance.unit.ColorProvider
import app.mindcrab.Core
import app.mindcrab.core.TaskItem
import kotlinx.coroutines.CancellationException
import java.time.LocalDate
import java.time.format.DateTimeFormatter
import java.util.Locale

/** Data a widget session shows, with the change counters it was read at. */
internal interface WidgetData {
    /** [Core.dataVersion] when this was read. */
    val version: Long

    /** [WidgetUpdater.tick] when this was read. */
    val tick: Long

    /** The local day this was read on; a new day means reading again. */
    val day: LocalDate
}

/**
 * The data read in provideGlance first, then read again (with [load]) whenever the data
 * changes (a sync, a tick, a share, saved widget options) or [WidgetUpdater.updateAll] runs
 * while the session is alive. A running Glance session does not call provideGlance again.
 */
@Composable
internal fun <T : WidgetData> rememberWidgetData(initial: T, load: suspend () -> T): T {
    val version by Core.dataVersion.collectAsState()
    val tick by WidgetUpdater.tick.collectAsState()
    val data by produceState(initial, version, tick) {
        if (value.version != version || value.tick != tick || value.day != LocalDate.now()) {
            value = load()
        }
    }
    return data
}

/** Font sizes for normal and compact ("küçük yazı") widgets. */
internal data class WidgetTextSizes(
    val header: TextUnit,
    val body: TextUnit,
    val meta: TextUnit,
    val small: TextUnit,
) {
    companion object {
        val Normal = WidgetTextSizes(header = 16.sp, body = 14.sp, meta = 12.sp, small = 11.sp)
        val Compact = WidgetTextSizes(header = 14.sp, body = 12.sp, meta = 11.sp, small = 10.sp)

        fun of(options: WidgetOptions): WidgetTextSizes = if (options.compact) Compact else Normal
    }
}

/** Tick or untick one task (top-level or subtask) with one tap. */
internal fun toggleTaskAction(task: TaskItem): Action =
    actionRunCallback<ToggleTaskAction>(
        actionParametersOf(
            ToggleTaskAction.PathKey to task.path,
            ToggleTaskAction.LineKey to task.line.toInt(),
            ToggleTaskAction.RawKey to task.raw,
        ),
    )

/** The platform id of a placed widget, or INVALID_APPWIDGET_ID (e.g. in a preview). */
internal fun appWidgetIdOf(context: Context, id: GlanceId): Int =
    try {
        GlanceAppWidgetManager(context).getAppWidgetId(id)
    } catch (e: Exception) {
        AppWidgetManager.INVALID_APPWIDGET_ID
    }

/** "2/5" for a task with subtasks, null otherwise. */
internal fun subtaskCount(task: TaskItem): String? =
    if (task.subtasksTotal > 0u) "${task.subtasksDone}/${task.subtasksTotal}" else null

/** Runs [block], rethrowing cancellation and turning any other failure into [fallback]. */
internal inline fun <T> orFallback(fallback: T, block: () -> T): T =
    try {
        block()
    } catch (e: CancellationException) {
        throw e
    } catch (e: Exception) {
        Log.w("MindCrabWidget", "core call failed", e)
        fallback
    }

private val TurkishLocale: Locale = Locale.forLanguageTag("tr-TR")
private val LongDate: DateTimeFormatter = DateTimeFormatter.ofPattern("EEEE, d MMMM", TurkishLocale)
private val ShortDate: DateTimeFormatter = DateTimeFormatter.ofPattern("d MMM", TurkishLocale)

/** "Çarşamba, 16 Aralık". */
internal fun turkishLongDate(date: LocalDate): String =
    LongDate.format(date).replaceFirstChar { if (it.isLowerCase()) it.titlecase(TurkishLocale) else it.toString() }

/** "Bugün", "Yarın", else "Cuma, 18 Aralık". */
internal fun turkishDayLabel(date: LocalDate, today: LocalDate): String = when (date) {
    today -> "Bugün"
    today.plusDays(1) -> "Yarın"
    else -> turkishLongDate(date)
}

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

/** Semi-transparent surface colors for the "yarı saydam" background, light and dark. */
@Composable
private fun translucentBackground(): ColorProvider {
    val context = LocalContext.current
    val light: Color
    val dark: Color
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
        light = dynamicLightColorScheme(context).surface
        dark = dynamicDarkColorScheme(context).surface
    } else {
        light = Color(0xFFFFF8F6)
        dark = Color(0xFF1A110E)
    }
    return DayNightColorProvider(day = light.copy(alpha = 0.72f), night = dark.copy(alpha = 0.72f))
}

/** The rounded widget background every MindCrab widget sits on. */
@Composable
internal fun WidgetSurface(
    onClick: Action,
    translucent: Boolean = false,
    compact: Boolean = false,
    content: @Composable ColumnScope.() -> Unit,
) {
    val background = if (translucent) translucentBackground() else GlanceTheme.colors.widgetBackground
    Column(
        modifier = GlanceModifier
            .fillMaxSize()
            .appWidgetBackground()
            .background(background)
            .cornerRadius(20.dp)
            .padding(horizontal = if (compact) 10.dp else 14.dp, vertical = if (compact) 8.dp else 12.dp)
            .clickable(onClick),
        content = content,
    )
}

/**
 * A small "⚙" that opens the widget's options. Android 12+ launchers reconfigure a widget
 * from its long-press menu; older ones have no such menu, so the widget shows this instead.
 */
@Composable
internal fun LegacySettingsButton(appWidgetId: Int, sizes: WidgetTextSizes) {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) return
    if (appWidgetId == AppWidgetManager.INVALID_APPWIDGET_ID) return
    val context = LocalContext.current
    Text(
        text = "⚙",
        modifier = GlanceModifier
            .padding(start = 8.dp)
            .clickable(actionStartActivity(WidgetConfig.configureIntent(context, appWidgetId))),
        maxLines = 1,
        style = TextStyle(color = GlanceTheme.colors.onSurfaceVariant, fontSize = sizes.header),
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

/** A small "2/5" next to a task that has subtasks. */
@Composable
internal fun SubtaskCountText(task: TaskItem, sizes: WidgetTextSizes) {
    val count = subtaskCount(task) ?: return
    val allDone = task.subtasksDone >= task.subtasksTotal
    Text(
        text = count,
        modifier = GlanceModifier.padding(start = 6.dp),
        maxLines = 1,
        style = TextStyle(
            color = if (allDone) GlanceTheme.colors.onSurfaceVariant else GlanceTheme.colors.primary,
            fontSize = sizes.small,
            fontWeight = FontWeight.Medium,
        ),
    )
}

/**
 * A subtask under its parent: indented by [leading], ticked with one tap; tapping the text
 * runs [onClick].
 */
@Composable
internal fun SubtaskLine(task: TaskItem, leading: Dp, sizes: WidgetTextSizes, onClick: Action) {
    val colors = GlanceTheme.colors
    Row(
        modifier = GlanceModifier.fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (leading > 0.dp) Spacer(GlanceModifier.width(leading))
        CheckBox(
            checked = task.done,
            onCheckedChange = toggleTaskAction(task),
        )
        Text(
            text = task.time?.let { "$it  ${task.text}" } ?: task.text,
            modifier = GlanceModifier
                .defaultWeight()
                .padding(start = 2.dp, top = 2.dp, bottom = 2.dp)
                .clickable(onClick),
            maxLines = 2,
            style = TextStyle(
                color = if (task.done) colors.onSurfaceVariant else colors.onSurface,
                fontSize = sizes.meta,
                textDecoration = if (task.done) TextDecoration.LineThrough else TextDecoration.None,
            ),
        )
        SubtaskCountText(task, sizes)
    }
}
