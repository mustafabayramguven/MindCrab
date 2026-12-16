package app.mindcrab.widget

import android.appwidget.AppWidgetManager
import android.content.Context
import android.content.Intent
import android.content.SharedPreferences
import android.net.Uri

/** Which MindCrab widget an appWidgetId belongs to. */
internal enum class WidgetKind {
    Agenda,
    Today,
    Project;

    companion object {
        /** Looks the widget up by its provider; null when the id is not a placed MindCrab widget. */
        fun of(context: Context, appWidgetId: Int): WidgetKind? {
            if (appWidgetId == AppWidgetManager.INVALID_APPWIDGET_ID) return null
            val info = AppWidgetManager.getInstance(context).getAppWidgetInfo(appWidgetId) ?: return null
            return when (info.provider?.className) {
                AgendaWidgetReceiver::class.java.name -> Agenda
                TodayWidgetReceiver::class.java.name -> Today
                ProjectWidgetReceiver::class.java.name -> Project
                else -> null
            }
        }
    }
}

/** What a list widget shows. */
internal enum class WidgetRange(val label: String, val description: String) {
    Today("Bugün", "Yalnızca bugünün görevleri"),
    ThreeDays("3 gün", "Bugün, yarın ve sonraki gün"),
    Week("Hafta", "Bugünden itibaren 7 gün"),
    TodayOverdue("Bugün + gecikmiş", "Önce gecikmiş açık görevler, sonra bugün"),
}

/** Options of one placed widget, kept per appWidgetId. */
internal data class WidgetOptions(
    val range: WidgetRange,
    val showDone: Boolean,
    val showSubtasks: Boolean,
    val compact: Boolean,
    val translucent: Boolean,
    /** Big-task widget: the chosen task (path + line + text, the line is refreshed when it moves). */
    val projectPath: String? = null,
    val projectLine: Int = 0,
    val projectText: String? = null,
) {
    val hasProject: Boolean get() = !projectPath.isNullOrBlank() && !projectText.isNullOrEmpty() && projectLine > 0
}

/**
 * Per-widget options in a small SharedPreferences file, keyed by appWidgetId. Read by the
 * widgets on every render (cheap, no core call) and written by [WidgetConfigActivity].
 */
internal object WidgetConfig {
    private const val PREFS = "mindcrab_widgets"

    private const val RANGE = "range"
    private const val SHOW_DONE = "show_done"
    private const val SHOW_SUBTASKS = "show_subtasks"
    private const val COMPACT = "compact"
    private const val TRANSLUCENT = "translucent"
    private const val PROJECT_PATH = "project_path"
    private const val PROJECT_LINE = "project_line"
    private const val PROJECT_TEXT = "project_text"
    private val ALL_KEYS = listOf(
        RANGE, SHOW_DONE, SHOW_SUBTASKS, COMPACT, TRANSLUCENT, PROJECT_PATH, PROJECT_LINE, PROJECT_TEXT,
    )

    private fun prefs(context: Context): SharedPreferences =
        context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    private fun key(appWidgetId: Int, name: String) = "w$appWidgetId.$name"

    fun ranges(kind: WidgetKind): List<WidgetRange> = when (kind) {
        WidgetKind.Agenda -> listOf(WidgetRange.Today, WidgetRange.ThreeDays, WidgetRange.Week)
        WidgetKind.Today -> listOf(WidgetRange.Today, WidgetRange.TodayOverdue)
        WidgetKind.Project -> emptyList()
    }

    /** What a widget shows before it is configured: the same as before options existed. */
    fun defaults(kind: WidgetKind): WidgetOptions = when (kind) {
        WidgetKind.Agenda -> WidgetOptions(
            range = WidgetRange.Today,
            showDone = true,
            showSubtasks = true,
            compact = false,
            translucent = false,
        )
        WidgetKind.Today -> WidgetOptions(
            range = WidgetRange.TodayOverdue,
            showDone = true,
            showSubtasks = true,
            compact = false,
            translucent = false,
        )
        WidgetKind.Project -> WidgetOptions(
            range = WidgetRange.Today,
            showDone = true,
            showSubtasks = true,
            compact = false,
            translucent = false,
        )
    }

    fun load(context: Context, appWidgetId: Int, kind: WidgetKind): WidgetOptions {
        val d = defaults(kind)
        if (appWidgetId == AppWidgetManager.INVALID_APPWIDGET_ID) return d
        val p = prefs(context)
        val storedRange = p.getString(key(appWidgetId, RANGE), null)
            ?.let { name -> WidgetRange.entries.firstOrNull { it.name == name } }
        val range = storedRange?.takeIf { it in ranges(kind) } ?: d.range
        return WidgetOptions(
            range = range,
            showDone = p.getBoolean(key(appWidgetId, SHOW_DONE), d.showDone),
            showSubtasks = p.getBoolean(key(appWidgetId, SHOW_SUBTASKS), d.showSubtasks),
            compact = p.getBoolean(key(appWidgetId, COMPACT), d.compact),
            translucent = p.getBoolean(key(appWidgetId, TRANSLUCENT), d.translucent),
            projectPath = p.getString(key(appWidgetId, PROJECT_PATH), null),
            projectLine = p.getInt(key(appWidgetId, PROJECT_LINE), 0),
            projectText = p.getString(key(appWidgetId, PROJECT_TEXT), null),
        )
    }

    /** Saves synchronously (call off the main thread). */
    fun save(context: Context, appWidgetId: Int, options: WidgetOptions) {
        val editor = prefs(context).edit()
        editor.putString(key(appWidgetId, RANGE), options.range.name)
        editor.putBoolean(key(appWidgetId, SHOW_DONE), options.showDone)
        editor.putBoolean(key(appWidgetId, SHOW_SUBTASKS), options.showSubtasks)
        editor.putBoolean(key(appWidgetId, COMPACT), options.compact)
        editor.putBoolean(key(appWidgetId, TRANSLUCENT), options.translucent)
        val path = options.projectPath
        val text = options.projectText
        if (path != null && text != null) {
            editor.putString(key(appWidgetId, PROJECT_PATH), path)
            editor.putInt(key(appWidgetId, PROJECT_LINE), options.projectLine)
            editor.putString(key(appWidgetId, PROJECT_TEXT), text)
        } else {
            editor.remove(key(appWidgetId, PROJECT_PATH))
            editor.remove(key(appWidgetId, PROJECT_LINE))
            editor.remove(key(appWidgetId, PROJECT_TEXT))
        }
        editor.commit()
    }

    /** The big task moved to another line in its note: remember where it is now. */
    fun updateProjectLine(context: Context, appWidgetId: Int, line: Int) {
        prefs(context).edit().putInt(key(appWidgetId, PROJECT_LINE), line).apply()
    }

    /** The widgets were removed from the home screen: forget their options. */
    fun delete(context: Context, appWidgetIds: IntArray) {
        val editor = prefs(context).edit()
        for (id in appWidgetIds) {
            for (name in ALL_KEYS) editor.remove(key(id, name))
        }
        editor.apply()
    }

    /**
     * Opens [WidgetConfigActivity] for one widget (from a tap on the widget). The data URI
     * keeps the pending intents of different widgets apart.
     */
    fun configureIntent(context: Context, appWidgetId: Int): Intent =
        Intent(context, WidgetConfigActivity::class.java)
            .setData(Uri.parse("mindcrab-widget://configure/$appWidgetId"))
            .putExtra(AppWidgetManager.EXTRA_APPWIDGET_ID, appWidgetId)
}
