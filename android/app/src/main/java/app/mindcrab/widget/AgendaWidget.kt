package app.mindcrab.widget

import android.content.Context
import androidx.compose.runtime.Composable
import androidx.compose.ui.unit.dp
import androidx.glance.GlanceId
import androidx.glance.GlanceModifier
import androidx.glance.GlanceTheme
import androidx.glance.LocalSize
import androidx.glance.action.Action
import androidx.glance.action.actionStartActivity
import androidx.glance.action.clickable
import androidx.glance.appwidget.GlanceAppWidget
import androidx.glance.appwidget.GlanceAppWidgetReceiver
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
import androidx.glance.layout.width
import androidx.glance.text.FontWeight
import androidx.glance.text.Text
import androidx.glance.text.TextDecoration
import androidx.glance.text.TextStyle
import app.mindcrab.core.TaskItem
import app.mindcrab.ui.MainActivity

/**
 * "Günlük ajanda": today (or the next 3 / 7 days) as a timeline, read from the device copy.
 * Options per widget: see [WidgetConfigActivity].
 */
class AgendaWidget : GlanceAppWidget() {

    override val sizeMode: SizeMode = SizeMode.Exact

    override suspend fun provideGlance(context: Context, id: GlanceId) {
        val app = context.applicationContext
        val appWidgetId = appWidgetIdOf(app, id)
        val initial = TaskListSnapshot.loadAgenda(app, appWidgetId)
        provideContent {
            MindCrabGlanceTheme {
                val snapshot = rememberWidgetData(initial) { TaskListSnapshot.loadAgenda(app, appWidgetId) }
                AgendaContent(snapshot, appWidgetId)
            }
        }
    }
}

class AgendaWidgetReceiver : GlanceAppWidgetReceiver() {
    override val glanceAppWidget: GlanceAppWidget = AgendaWidget()

    override fun onDeleted(context: Context, appWidgetIds: IntArray) {
        super.onDeleted(context, appWidgetIds)
        WidgetConfig.delete(context, appWidgetIds)
    }
}

@Composable
private fun AgendaContent(snapshot: TaskListSnapshot, appWidgetId: Int) {
    val openApp = actionStartActivity<MainActivity>()
    val options = snapshot.options
    val sizes = WidgetTextSizes.of(options)
    WidgetSurface(onClick = openApp, translucent = options.translucent, compact = options.compact) {
        when (snapshot.kind) {
            TaskListSnapshot.Kind.NotConfigured ->
                WidgetMessage("MindCrab'e bağlanmak için dokun", openApp)
            TaskListSnapshot.Kind.Error ->
                WidgetMessage("Görevler okunamadı, açmak için dokun", openApp)
            TaskListSnapshot.Kind.Ready -> {
                AgendaHeader(snapshot, sizes, appWidgetId, openApp)
                Spacer(GlanceModifier.height(if (options.compact) 4.dp else 8.dp))
                if (snapshot.entries.isEmpty()) {
                    val empty = when (options.range) {
                        WidgetRange.ThreeDays -> "Önümüzdeki 3 günde görev yok"
                        WidgetRange.Week -> "Önümüzdeki 7 günde görev yok"
                        else -> "Bugün için görev yok"
                    }
                    WidgetMessage(empty, openApp)
                } else {
                    val wide = LocalSize.current.width >= 220.dp
                    LazyColumn(modifier = GlanceModifier.fillMaxSize()) {
                        items(snapshot.entries) { entry ->
                            when (entry) {
                                is ListEntry.DayHeader -> AgendaDayHeader(entry, sizes)
                                is ListEntry.Row ->
                                    if (entry.indent == 0) {
                                        AgendaRow(entry.task, showNote = wide, sizes = sizes, onClick = openApp)
                                    } else {
                                        // Under the text column: time (46) + marker (4) + gap (10).
                                        SubtaskLine(
                                            task = entry.task,
                                            leading = 52.dp + (14 * (entry.indent - 1)).dp,
                                            sizes = sizes,
                                            onClick = openApp,
                                        )
                                    }
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun AgendaHeader(snapshot: TaskListSnapshot, sizes: WidgetTextSizes, appWidgetId: Int, onClick: Action) {
    val total = snapshot.total
    val done = snapshot.done
    Row(
        modifier = GlanceModifier.fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(modifier = GlanceModifier.defaultWeight().clickable(onClick)) {
            Text(
                text = turkishLongDate(snapshot.day),
                maxLines = 1,
                style = TextStyle(
                    color = GlanceTheme.colors.onSurface,
                    fontSize = sizes.header,
                    fontWeight = FontWeight.Medium,
                ),
            )
            val progress = when {
                total == 0 -> "Plan boş"
                done == total -> "Hepsi tamamlandı"
                else -> "$done/$total tamamlandı"
            }
            val summary = when (snapshot.options.range) {
                WidgetRange.ThreeDays -> "3 gün · $progress"
                WidgetRange.Week -> "7 gün · $progress"
                else -> progress
            }
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(
                    text = summary,
                    maxLines = 1,
                    style = TextStyle(color = GlanceTheme.colors.onSurfaceVariant, fontSize = sizes.meta),
                )
                if (snapshot.overdueCount > 0) {
                    Text(
                        text = "  ·  ${snapshot.overdueCount} gecikmiş",
                        maxLines = 1,
                        style = TextStyle(
                            color = GlanceTheme.colors.error,
                            fontSize = sizes.meta,
                            fontWeight = FontWeight.Medium,
                        ),
                    )
                }
            }
        }
        LegacySettingsButton(appWidgetId, sizes)
    }
}

@Composable
private fun AgendaDayHeader(header: ListEntry.DayHeader, sizes: WidgetTextSizes) {
    Text(
        text = header.label,
        modifier = GlanceModifier.fillMaxWidth().padding(top = 6.dp, bottom = 2.dp),
        maxLines = 1,
        style = TextStyle(
            color = GlanceTheme.colors.primary,
            fontSize = sizes.meta,
            fontWeight = FontWeight.Bold,
        ),
    )
}

@Composable
private fun AgendaRow(task: TaskItem, showNote: Boolean, sizes: WidgetTextSizes, onClick: Action) {
    val colors = GlanceTheme.colors
    Row(
        modifier = GlanceModifier
            .fillMaxWidth()
            .padding(vertical = if (sizes == WidgetTextSizes.Compact) 2.dp else 4.dp)
            .clickable(onClick),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        // Time column: "09:30", or a dash for tasks without a time.
        Text(
            text = task.time ?: "—",
            modifier = GlanceModifier.width(46.dp),
            maxLines = 1,
            style = TextStyle(
                color = if (task.done) colors.onSurfaceVariant else colors.primary,
                fontSize = sizes.meta,
                fontWeight = FontWeight.Medium,
            ),
        )
        // Timeline marker.
        Box(
            modifier = GlanceModifier
                .width(4.dp)
                .height(if (sizes == WidgetTextSizes.Compact) 24.dp else 30.dp)
                .cornerRadius(2.dp)
                .background(if (task.done) colors.outline else colors.primary),
        ) {}
        Spacer(GlanceModifier.width(10.dp))
        Column(modifier = GlanceModifier.defaultWeight()) {
            Text(
                text = task.text,
                maxLines = 2,
                style = TextStyle(
                    color = if (task.done) colors.onSurfaceVariant else colors.onSurface,
                    fontSize = sizes.body,
                    textDecoration = if (task.done) TextDecoration.LineThrough else TextDecoration.None,
                ),
            )
            if (showNote && task.noteTitle.isNotBlank()) {
                Text(
                    text = task.noteTitle,
                    maxLines = 1,
                    style = TextStyle(color = colors.onSurfaceVariant, fontSize = sizes.small),
                )
            }
        }
        SubtaskCountText(task, sizes)
    }
}
