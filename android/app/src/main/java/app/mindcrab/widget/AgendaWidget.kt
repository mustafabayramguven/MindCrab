package app.mindcrab.widget

import android.content.Context
import androidx.compose.runtime.Composable
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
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

/** "Günlük ajanda": today's date and today's tasks as a timeline, read from the device copy. */
class AgendaWidget : GlanceAppWidget() {

    override val sizeMode: SizeMode = SizeMode.Exact

    override suspend fun provideGlance(context: Context, id: GlanceId) {
        val initial = WidgetSnapshot.load(context)
        provideContent {
            MindCrabGlanceTheme {
                AgendaContent(rememberWidgetSnapshot(initial))
            }
        }
    }
}

class AgendaWidgetReceiver : GlanceAppWidgetReceiver() {
    override val glanceAppWidget: GlanceAppWidget = AgendaWidget()
}

@Composable
private fun AgendaContent(snapshot: WidgetSnapshot) {
    val openApp = actionStartActivity<MainActivity>()
    WidgetSurface(onClick = openApp) {
        when (snapshot.kind) {
            WidgetSnapshot.Kind.NotConfigured ->
                WidgetMessage("MindCrab'e bağlanmak için dokun", openApp)
            WidgetSnapshot.Kind.Error ->
                WidgetMessage("Görevler okunamadı, açmak için dokun", openApp)
            WidgetSnapshot.Kind.Ready -> {
                AgendaHeader(snapshot, openApp)
                Spacer(GlanceModifier.height(8.dp))
                if (snapshot.today.isEmpty()) {
                    WidgetMessage("Bugün için görev yok", openApp)
                } else {
                    val wide = LocalSize.current.width >= 220.dp
                    LazyColumn(modifier = GlanceModifier.fillMaxSize()) {
                        items(snapshot.today) { task ->
                            AgendaRow(task, showNote = wide, onClick = openApp)
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun AgendaHeader(snapshot: WidgetSnapshot, onClick: Action) {
    val total = snapshot.today.size
    val done = snapshot.today.count { it.done }
    Column(modifier = GlanceModifier.fillMaxWidth().clickable(onClick)) {
        Text(
            text = turkishLongDate(snapshot.date),
            maxLines = 1,
            style = TextStyle(
                color = GlanceTheme.colors.onSurface,
                fontSize = 17.sp,
                fontWeight = FontWeight.Medium,
            ),
        )
        val summary = when {
            total == 0 -> "Plan boş"
            done == total -> "Hepsi tamamlandı"
            else -> "$done/$total tamamlandı"
        }
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(
                text = summary,
                maxLines = 1,
                style = TextStyle(color = GlanceTheme.colors.onSurfaceVariant, fontSize = 12.sp),
            )
            if (snapshot.overdue.isNotEmpty()) {
                Text(
                    text = "  ·  ${snapshot.overdue.size} gecikmiş",
                    maxLines = 1,
                    style = TextStyle(
                        color = GlanceTheme.colors.error,
                        fontSize = 12.sp,
                        fontWeight = FontWeight.Medium,
                    ),
                )
            }
        }
    }
}

@Composable
private fun AgendaRow(task: TaskItem, showNote: Boolean, onClick: Action) {
    val colors = GlanceTheme.colors
    Row(
        modifier = GlanceModifier
            .fillMaxWidth()
            .padding(vertical = 4.dp)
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
                fontSize = 13.sp,
                fontWeight = FontWeight.Medium,
            ),
        )
        // Timeline marker.
        Box(
            modifier = GlanceModifier
                .width(4.dp)
                .height(30.dp)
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
                    fontSize = 14.sp,
                    textDecoration = if (task.done) TextDecoration.LineThrough else TextDecoration.None,
                ),
            )
            if (showNote && task.noteTitle.isNotBlank()) {
                Text(
                    text = task.noteTitle,
                    maxLines = 1,
                    style = TextStyle(color = colors.onSurfaceVariant, fontSize = 11.sp),
                )
            }
        }
    }
}
