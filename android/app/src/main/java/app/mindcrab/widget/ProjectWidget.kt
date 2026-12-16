package app.mindcrab.widget

import android.appwidget.AppWidgetManager
import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.compose.runtime.Composable
import androidx.compose.ui.unit.dp
import androidx.glance.GlanceId
import androidx.glance.GlanceModifier
import androidx.glance.GlanceTheme
import androidx.glance.LocalContext
import androidx.glance.action.Action
import androidx.glance.action.ActionParameters
import androidx.glance.action.actionParametersOf
import androidx.glance.action.actionStartActivity
import androidx.glance.action.clickable
import androidx.glance.appwidget.GlanceAppWidget
import androidx.glance.appwidget.GlanceAppWidgetReceiver
import androidx.glance.appwidget.LinearProgressIndicator
import androidx.glance.appwidget.SizeMode
import androidx.glance.appwidget.cornerRadius
import androidx.glance.appwidget.lazy.LazyColumn
import androidx.glance.appwidget.lazy.items
import androidx.glance.appwidget.provideContent
import androidx.glance.background
import androidx.glance.layout.Alignment
import androidx.glance.layout.Box
import androidx.glance.layout.Column
import androidx.glance.layout.Row
import androidx.glance.layout.Spacer
import androidx.glance.layout.fillMaxSize
import androidx.glance.layout.fillMaxWidth
import androidx.glance.layout.height
import androidx.glance.layout.padding
import androidx.glance.layout.size
import androidx.glance.layout.width
import androidx.glance.text.FontWeight
import androidx.glance.text.Text
import androidx.glance.text.TextAlign
import androidx.glance.text.TextDecoration
import androidx.glance.text.TextStyle
import app.mindcrab.Core
import app.mindcrab.core.TaskItem
import app.mindcrab.ui.MainActivity
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.time.LocalDate
import androidx.glance.appwidget.action.actionStartActivity as actionStartActivityIntent

/**
 * "Büyük görev": one task with subtasks, its progress and its subtasks, each ticked with one
 * tap; "+" adds a subtask. The task is chosen in [WidgetConfigActivity].
 */
class ProjectWidget : GlanceAppWidget() {

    override val sizeMode: SizeMode = SizeMode.Exact

    override suspend fun provideGlance(context: Context, id: GlanceId) {
        val app = context.applicationContext
        val appWidgetId = appWidgetIdOf(app, id)
        val initial = ProjectSnapshot.load(app, appWidgetId)
        provideContent {
            MindCrabGlanceTheme {
                val snapshot = rememberWidgetData(initial) { ProjectSnapshot.load(app, appWidgetId) }
                ProjectContent(snapshot, appWidgetId)
            }
        }
    }
}

class ProjectWidgetReceiver : GlanceAppWidgetReceiver() {
    override val glanceAppWidget: GlanceAppWidget = ProjectWidget()

    override fun onDeleted(context: Context, appWidgetIds: IntArray) {
        super.onDeleted(context, appWidgetIds)
        WidgetConfig.delete(context, appWidgetIds)
    }
}

/** What the big-task widget shows, read from the device copy only. */
internal data class ProjectSnapshot(
    val kind: Kind,
    override val day: LocalDate,
    val options: WidgetOptions,
    val task: TaskItem? = null,
    /** All subtasks (any depth, file order), filtered by "tamamlananları göster". */
    val subtasks: List<TaskItem> = emptyList(),
    override val version: Long = 0,
    override val tick: Long = 0,
) : WidgetData {
    enum class Kind { Ready, NotChosen, Missing, NotConfigured, Error }

    companion object {
        suspend fun load(context: Context, appWidgetId: Int): ProjectSnapshot {
            val version = Core.dataVersion.value
            val tick = WidgetUpdater.tick.value
            val date = LocalDate.now()
            return withContext(Dispatchers.IO) {
                val options = WidgetConfig.load(context, appWidgetId, WidgetKind.Project)
                fun result(kind: Kind, task: TaskItem? = null, subtasks: List<TaskItem> = emptyList()) =
                    ProjectSnapshot(kind, date, options, task, subtasks, version, tick)

                val path = options.projectPath
                val text = options.projectText
                if (!options.hasProject || path == null || text == null) return@withContext result(Kind.NotChosen)
                try {
                    val core = Core.get(context)
                    if (!core.status().configured) return@withContext result(Kind.NotConfigured)
                    val line = options.projectLine.toUInt()
                    // The stored line, unless edits above it moved the task: then find it by text.
                    val atLine = core.taskAt(path, line)
                    val task = if (atLine != null && atLine.text == text) atLine else core.findTask(path, text, line)
                    if (task == null) return@withContext result(Kind.Missing)
                    if (task.line != line) WidgetConfig.updateProjectLine(context, appWidgetId, task.line.toInt())
                    val subtasks = core.subtasks(task.path, task.line)
                        .filter { options.showDone || !it.done }
                    result(Kind.Ready, task, subtasks)
                } catch (e: CancellationException) {
                    throw e
                } catch (e: Exception) {
                    result(Kind.Error)
                }
            }
        }
    }
}

/** Opens the small "alt görev ekle" dialog for the widget's task. */
private fun addSubtaskIntent(context: Context, appWidgetId: Int, task: TaskItem): Intent =
    Intent(context, AddSubtaskActivity::class.java)
        .setData(Uri.parse("mindcrab-widget://add-subtask/$appWidgetId"))
        .putExtra(AppWidgetManager.EXTRA_APPWIDGET_ID, appWidgetId)
        .putExtra(AddSubtaskActivity.EXTRA_PATH, task.path)
        .putExtra(AddSubtaskActivity.EXTRA_LINE, task.line.toInt())
        .putExtra(AddSubtaskActivity.EXTRA_TEXT, task.text)

@Composable
private fun ProjectContent(snapshot: ProjectSnapshot, appWidgetId: Int) {
    val context = LocalContext.current
    val openApp = actionStartActivity<MainActivity>()
    val options = snapshot.options
    val sizes = WidgetTextSizes.of(options)
    val configure: Action =
        if (appWidgetId != AppWidgetManager.INVALID_APPWIDGET_ID) {
            actionStartActivityIntent(WidgetConfig.configureIntent(context, appWidgetId))
        } else {
            openApp
        }
    val task = snapshot.task
    val surfaceClick = if (snapshot.kind == ProjectSnapshot.Kind.Ready) openApp else configure
    WidgetSurface(onClick = surfaceClick, translucent = options.translucent, compact = options.compact) {
        when {
            snapshot.kind == ProjectSnapshot.Kind.NotConfigured ->
                WidgetMessage("MindCrab'e bağlanmak için dokun", openApp)
            snapshot.kind == ProjectSnapshot.Kind.Error ->
                WidgetMessage("Görev okunamadı, açmak için dokun", openApp)
            snapshot.kind == ProjectSnapshot.Kind.NotChosen ->
                WidgetMessage("Büyük görev seçmek için dokun", configure)
            snapshot.kind == ProjectSnapshot.Kind.Missing ->
                WidgetMessage("Görev bulunamadı — dokunarak yeniden seç", configure)
            task == null ->
                WidgetMessage("Görev bulunamadı — dokunarak yeniden seç", configure)
            else -> {
                val openNote = actionStartActivity<MainActivity>(
                    actionParametersOf(NotePathKey to task.path),
                )
                val add = actionStartActivityIntent(addSubtaskIntent(context, appWidgetId, task))
                ProjectHeader(task, sizes, appWidgetId, openNote, add)
                Spacer(GlanceModifier.height(if (options.compact) 4.dp else 8.dp))
                ProjectProgress(task, sizes)
                Spacer(GlanceModifier.height(if (options.compact) 2.dp else 6.dp))
                if (snapshot.subtasks.isEmpty()) {
                    val empty = if (task.subtasksTotal > 0u) "Tüm alt görevler tamamlandı 🎉" else "Alt görev yok, + ile ekle"
                    WidgetMessage(empty, add)
                } else {
                    LazyColumn(modifier = GlanceModifier.fillMaxSize()) {
                        items(snapshot.subtasks) { sub ->
                            val indent = (sub.depth.toInt() - task.depth.toInt() - 1).coerceIn(0, 4)
                            SubtaskLine(
                                task = sub,
                                leading = (16 * indent).dp,
                                sizes = sizes,
                                onClick = openNote,
                            )
                        }
                    }
                }
            }
        }
    }
}

/** Extra that makes MainActivity open the task's note. */
private val NotePathKey = ActionParameters.Key<String>(MainActivity.EXTRA_NOTE_PATH)

@Composable
private fun ProjectHeader(task: TaskItem, sizes: WidgetTextSizes, appWidgetId: Int, openNote: Action, add: Action) {
    val colors = GlanceTheme.colors
    Row(
        modifier = GlanceModifier.fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(modifier = GlanceModifier.defaultWeight().clickable(openNote)) {
            Text(
                text = task.text,
                maxLines = 2,
                style = TextStyle(
                    color = if (task.done) colors.onSurfaceVariant else colors.onSurface,
                    fontSize = sizes.header,
                    fontWeight = FontWeight.Medium,
                    textDecoration = if (task.done) TextDecoration.LineThrough else TextDecoration.None,
                ),
            )
            val meta = listOfNotNull(
                task.noteTitle.takeIf { it.isNotBlank() },
                turkishShortDate(task.date)?.let { d -> task.time?.let { "$d $it" } ?: d },
            ).joinToString("  ·  ")
            if (meta.isNotEmpty()) {
                Text(
                    text = meta,
                    maxLines = 1,
                    style = TextStyle(color = colors.onSurfaceVariant, fontSize = sizes.small),
                )
            }
        }
        LegacySettingsButton(appWidgetId, sizes)
        Spacer(GlanceModifier.width(6.dp))
        Box(
            modifier = GlanceModifier
                .size(if (sizes == WidgetTextSizes.Compact) 28.dp else 34.dp)
                .cornerRadius(17.dp)
                .background(colors.primaryContainer)
                .clickable(add),
            contentAlignment = Alignment.Center,
        ) {
            Text(
                text = "+",
                maxLines = 1,
                style = TextStyle(
                    color = colors.onPrimaryContainer,
                    fontSize = sizes.header,
                    fontWeight = FontWeight.Bold,
                    textAlign = TextAlign.Center,
                ),
            )
        }
    }
}

@Composable
private fun ProjectProgress(task: TaskItem, sizes: WidgetTextSizes) {
    val colors = GlanceTheme.colors
    val total = task.subtasksTotal.toInt()
    val done = task.subtasksDone.toInt()
    val progress = if (total > 0) (done.toFloat() / total).coerceIn(0f, 1f) else 0f
    Row(
        modifier = GlanceModifier.fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        LinearProgressIndicator(
            progress = progress,
            modifier = GlanceModifier.defaultWeight().height(6.dp),
            color = colors.primary,
            backgroundColor = colors.surfaceVariant,
        )
        Text(
            text = "$done/$total",
            modifier = GlanceModifier.padding(start = 8.dp),
            maxLines = 1,
            style = TextStyle(
                color = if (total > 0 && done >= total) colors.primary else colors.onSurfaceVariant,
                fontSize = sizes.meta,
                fontWeight = FontWeight.Medium,
            ),
        )
    }
}
