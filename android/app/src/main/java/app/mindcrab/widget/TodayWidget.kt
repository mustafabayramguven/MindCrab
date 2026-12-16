package app.mindcrab.widget

import android.content.Context
import androidx.compose.runtime.Composable
import androidx.compose.ui.unit.dp
import androidx.glance.GlanceId
import androidx.glance.GlanceModifier
import androidx.glance.GlanceTheme
import androidx.glance.action.Action
import androidx.glance.action.actionStartActivity
import androidx.glance.action.clickable
import androidx.glance.appwidget.CheckBox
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
import androidx.glance.text.FontWeight
import androidx.glance.text.Text
import androidx.glance.text.TextDecoration
import androidx.glance.text.TextStyle
import app.mindcrab.ui.MainActivity

/**
 * "Bugün yapılacaklar": overdue (optional) and today's tasks, each ticked with one tap,
 * subtasks too. Options per widget: see [WidgetConfigActivity].
 */
class TodayWidget : GlanceAppWidget() {

    override val sizeMode: SizeMode = SizeMode.Exact

    override suspend fun provideGlance(context: Context, id: GlanceId) {
        val app = context.applicationContext
        val appWidgetId = appWidgetIdOf(app, id)
        val initial = TaskListSnapshot.loadToday(app, appWidgetId)
        provideContent {
            MindCrabGlanceTheme {
                val snapshot = rememberWidgetData(initial) { TaskListSnapshot.loadToday(app, appWidgetId) }
                TodayContent(snapshot, appWidgetId)
            }
        }
    }
}

class TodayWidgetReceiver : GlanceAppWidgetReceiver() {
    override val glanceAppWidget: GlanceAppWidget = TodayWidget()

    override fun onDeleted(context: Context, appWidgetIds: IntArray) {
        super.onDeleted(context, appWidgetIds)
        WidgetConfig.delete(context, appWidgetIds)
    }
}

@Composable
private fun TodayContent(snapshot: TaskListSnapshot, appWidgetId: Int) {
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
                TodayHeader(snapshot, sizes, appWidgetId, openApp)
                Spacer(GlanceModifier.height(if (options.compact) 3.dp else 6.dp))
                if (snapshot.entries.isEmpty()) {
                    val empty = if (snapshot.total > 0) "Bugünün görevleri tamamlandı 🎉" else "Bugün için görev yok 🎉"
                    WidgetMessage(empty, openApp)
                } else {
                    LazyColumn(modifier = GlanceModifier.fillMaxSize()) {
                        items(snapshot.entries) { entry ->
                            when (entry) {
                                is ListEntry.DayHeader -> Unit
                                is ListEntry.Row ->
                                    if (entry.indent == 0) {
                                        TodayRow(entry, sizes, openApp)
                                    } else {
                                        SubtaskLine(
                                            task = entry.task,
                                            leading = (18 * entry.indent).dp,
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
private fun TodayHeader(snapshot: TaskListSnapshot, sizes: WidgetTextSizes, appWidgetId: Int, onClick: Action) {
    val colors = GlanceTheme.colors
    val open = snapshot.open
    Row(
        modifier = GlanceModifier.fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            text = "Bugün yapılacaklar",
            modifier = GlanceModifier.defaultWeight().clickable(onClick),
            maxLines = 1,
            style = TextStyle(
                color = colors.onSurface,
                fontSize = sizes.header,
                fontWeight = FontWeight.Medium,
            ),
        )
        Box(
            modifier = GlanceModifier
                .cornerRadius(12.dp)
                .background(if (open > 0) colors.primaryContainer else colors.surfaceVariant)
                .padding(horizontal = 10.dp, vertical = 3.dp)
                .clickable(onClick),
            contentAlignment = Alignment.Center,
        ) {
            Text(
                text = if (open > 0) "$open açık" else "Tamam",
                maxLines = 1,
                style = TextStyle(
                    color = if (open > 0) colors.onPrimaryContainer else colors.onSurfaceVariant,
                    fontSize = sizes.meta,
                    fontWeight = FontWeight.Medium,
                ),
            )
        }
        LegacySettingsButton(appWidgetId, sizes)
    }
}

@Composable
private fun TodayRow(row: ListEntry.Row, sizes: WidgetTextSizes, openApp: Action) {
    val colors = GlanceTheme.colors
    val task = row.task
    Row(
        modifier = GlanceModifier.fillMaxWidth().padding(vertical = 1.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        CheckBox(
            checked = task.done,
            onCheckedChange = toggleTaskAction(task),
        )
        Column(
            modifier = GlanceModifier
                .defaultWeight()
                .padding(start = 2.dp, top = 4.dp, bottom = 4.dp)
                .clickable(openApp),
        ) {
            Text(
                text = task.text,
                maxLines = 2,
                style = TextStyle(
                    color = if (task.done) colors.onSurfaceVariant else colors.onSurface,
                    fontSize = sizes.body,
                    textDecoration = if (task.done) TextDecoration.LineThrough else TextDecoration.None,
                ),
            )
            val meta = buildList {
                if (row.overdue) add("Gecikti" + (turkishShortDate(task.date)?.let { " · $it" } ?: ""))
                task.time?.let { add(it) }
            }.joinToString("  ·  ")
            if (meta.isNotEmpty()) {
                Text(
                    text = meta,
                    maxLines = 1,
                    style = TextStyle(
                        color = if (row.overdue) colors.error else colors.onSurfaceVariant,
                        fontSize = sizes.small,
                        fontWeight = if (row.overdue) FontWeight.Medium else FontWeight.Normal,
                    ),
                )
            }
        }
        SubtaskCountText(task, sizes)
    }
}
