package app.mindcrab.widget

import android.content.Context
import androidx.compose.runtime.Composable
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.glance.GlanceId
import androidx.glance.GlanceModifier
import androidx.glance.GlanceTheme
import androidx.glance.action.Action
import androidx.glance.action.actionParametersOf
import androidx.glance.action.actionStartActivity
import androidx.glance.action.clickable
import androidx.glance.appwidget.CheckBox
import androidx.glance.appwidget.GlanceAppWidget
import androidx.glance.appwidget.GlanceAppWidgetReceiver
import androidx.glance.appwidget.SizeMode
import androidx.glance.appwidget.action.actionRunCallback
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
import app.mindcrab.core.TaskItem
import app.mindcrab.ui.MainActivity

/** "Bugün yapılacaklar": overdue and today's tasks, each ticked with one tap. */
class TodayWidget : GlanceAppWidget() {

    override val sizeMode: SizeMode = SizeMode.Exact

    override suspend fun provideGlance(context: Context, id: GlanceId) {
        val initial = WidgetSnapshot.load(context)
        provideContent {
            MindCrabGlanceTheme {
                TodayContent(rememberWidgetSnapshot(initial))
            }
        }
    }
}

class TodayWidgetReceiver : GlanceAppWidgetReceiver() {
    override val glanceAppWidget: GlanceAppWidget = TodayWidget()
}

private data class TodayRowData(val task: TaskItem, val overdue: Boolean)

/** Overdue first, then today's open tasks, then today's done ones (struck through). */
private fun rows(snapshot: WidgetSnapshot): List<TodayRowData> =
    snapshot.overdue.filter { !it.done }.map { TodayRowData(it, overdue = true) } +
        snapshot.today.filter { !it.done }.map { TodayRowData(it, overdue = false) } +
        snapshot.today.filter { it.done }.map { TodayRowData(it, overdue = false) }

@Composable
private fun TodayContent(snapshot: WidgetSnapshot) {
    val openApp = actionStartActivity<MainActivity>()
    WidgetSurface(onClick = openApp) {
        when (snapshot.kind) {
            WidgetSnapshot.Kind.NotConfigured ->
                WidgetMessage("MindCrab'e bağlanmak için dokun", openApp)
            WidgetSnapshot.Kind.Error ->
                WidgetMessage("Görevler okunamadı, açmak için dokun", openApp)
            WidgetSnapshot.Kind.Ready -> {
                val list = rows(snapshot)
                val open = list.count { !it.task.done }
                TodayHeader(open, openApp)
                Spacer(GlanceModifier.height(6.dp))
                if (list.isEmpty()) {
                    WidgetMessage("Bugün için görev yok 🎉", openApp)
                } else {
                    LazyColumn(modifier = GlanceModifier.fillMaxSize()) {
                        items(list) { row ->
                            TodayRow(row, openApp)
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun TodayHeader(open: Int, onClick: Action) {
    val colors = GlanceTheme.colors
    Row(
        modifier = GlanceModifier.fillMaxWidth().clickable(onClick),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            text = "Bugün yapılacaklar",
            modifier = GlanceModifier.defaultWeight(),
            maxLines = 1,
            style = TextStyle(
                color = colors.onSurface,
                fontSize = 16.sp,
                fontWeight = FontWeight.Medium,
            ),
        )
        Box(
            modifier = GlanceModifier
                .cornerRadius(12.dp)
                .background(if (open > 0) colors.primaryContainer else colors.surfaceVariant)
                .padding(horizontal = 10.dp, vertical = 3.dp),
            contentAlignment = Alignment.Center,
        ) {
            Text(
                text = if (open > 0) "$open açık" else "Tamam",
                maxLines = 1,
                style = TextStyle(
                    color = if (open > 0) colors.onPrimaryContainer else colors.onSurfaceVariant,
                    fontSize = 12.sp,
                    fontWeight = FontWeight.Medium,
                ),
            )
        }
    }
}

@Composable
private fun TodayRow(row: TodayRowData, openApp: Action) {
    val colors = GlanceTheme.colors
    val task = row.task
    val toggle = actionRunCallback<ToggleTaskAction>(
        actionParametersOf(
            ToggleTaskAction.PathKey to task.path,
            ToggleTaskAction.LineKey to task.line.toInt(),
            ToggleTaskAction.RawKey to task.raw,
        ),
    )
    Row(
        modifier = GlanceModifier.fillMaxWidth().padding(vertical = 1.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        CheckBox(
            checked = task.done,
            onCheckedChange = toggle,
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
                    fontSize = 14.sp,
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
                        fontSize = 11.sp,
                        fontWeight = if (row.overdue) FontWeight.Medium else FontWeight.Normal,
                    ),
                )
            }
        }
    }
}
