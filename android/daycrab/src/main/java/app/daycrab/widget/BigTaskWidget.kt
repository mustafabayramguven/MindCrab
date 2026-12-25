package app.daycrab.widget

import android.appwidget.AppWidgetManager
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.glance.GlanceId
import androidx.glance.GlanceModifier
import androidx.glance.GlanceTheme
import androidx.glance.LocalContext
import androidx.glance.action.Action
import androidx.glance.action.clickable
import androidx.glance.appwidget.GlanceAppWidget
import androidx.glance.appwidget.GlanceAppWidgetReceiver
import androidx.glance.appwidget.LinearProgressIndicator
import androidx.glance.appwidget.SizeMode
import androidx.glance.appwidget.action.actionStartActivity
import androidx.glance.appwidget.cornerRadius
import androidx.glance.appwidget.lazy.LazyColumn as GlanceLazyColumn
import androidx.glance.appwidget.lazy.items as glanceItems
import androidx.glance.appwidget.provideContent
import androidx.glance.background
import androidx.glance.layout.Alignment
import androidx.glance.layout.Box
import androidx.glance.layout.Column as GColumn
import androidx.glance.layout.Row
import androidx.glance.layout.Spacer
import androidx.glance.layout.fillMaxWidth as gFillMaxWidth
import androidx.glance.layout.height
import androidx.glance.layout.padding as gPadding
import androidx.glance.layout.size
import androidx.glance.layout.width
import androidx.glance.text.FontWeight
import androidx.glance.text.Text as GText
import androidx.glance.text.TextStyle
import androidx.glance.unit.ColorProvider
import app.daycrab.rowKey
import app.daycrab.Core
import app.daycrab.Prefs
import app.daycrab.io
import app.daycrab.key
import app.daycrab.ui.DayCrabTheme
import app.daycrab.ui.QuickAddActivity
import app.daycrab.ui.shortDate
import app.mindcrab.core.TaskItem
import kotlinx.coroutines.launch

internal data class BigData(val configured: Boolean, val picked: Boolean, val task: TaskItem?, val subs: List<TaskItem>)

internal fun loadBig(context: Context, widgetId: Int): Stamped<BigData> {
    val core = Core.get(context)
    if (!safely(false) { core.status().configured }) return stamp(BigData(false, false, null, emptyList()))
    val pick = Prefs.bigTask(context, widgetId) ?: return stamp(BigData(true, false, null, emptyList()))
    val t = safely(null) { core.findTask(pick.first, pick.third, pick.second) }
    if (t != null && t.line != pick.second) Prefs.setBigTask(context, widgetId, t.path, t.line, t.text)
    val subs = if (t == null) emptyList() else safely(emptyList()) { core.subtasks(t.path, t.line) }
    return stamp(BigData(true, true, t, subs))
}

/** One big task and all of its subtasks, each ticked with one tap, with a progress bar. */
class BigTaskWidget : GlanceAppWidget() {
    override val sizeMode: SizeMode = SizeMode.Responsive(setOf(DpSize(180.dp, 110.dp), DpSize(250.dp, 250.dp)))

    override suspend fun provideGlance(context: Context, id: GlanceId) {
        val app = context.applicationContext
        val wid = appWidgetIdOf(app, id)
        val initial = loadBig(app, wid)
        provideContent {
            DayCrabGlanceTheme {
                val d = rememberStamped(initial) { loadBig(app, wid) }
                BigContent(d, wid)
            }
        }
    }
}

class BigTaskWidgetReceiver : GlanceAppWidgetReceiver() {
    override val glanceAppWidget: GlanceAppWidget = BigTaskWidget()

    override fun onDeleted(context: Context, appWidgetIds: IntArray) {
        super.onDeleted(context, appWidgetIds)
        appWidgetIds.forEach { Prefs.dropWidget(context, it) }
    }
}

private fun configAction(context: Context, wid: Int): Action = actionStartActivity(
    Intent(context, BigTaskConfigActivity::class.java)
        .putExtra(AppWidgetManager.EXTRA_APPWIDGET_ID, wid)
        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
)

private fun addSubAction(context: Context, t: TaskItem): Action = actionStartActivity(
    Intent(context, QuickAddActivity::class.java)
        .putExtra(QuickAddActivity.EXTRA_PARENT_PATH, t.path)
        .putExtra(QuickAddActivity.EXTRA_PARENT_LINE, t.line.toInt())
        .putExtra(QuickAddActivity.EXTRA_PARENT_TEXT, t.text)
        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK),
)

@Composable
private fun BigContent(d: BigData, wid: Int) {
    val context = LocalContext.current
    val colors = GlanceTheme.colors
    val flash by WidgetUpdater.flash.collectAsState()
    val openApp = openAppAction(context, "today")
    val t = d.task
    when {
        !d.configured -> WidgetCard(openApp) { Message("DayCrab'ı bağlamak için dokun", openApp) }
        !d.picked -> WidgetCard(configAction(context, wid)) { Message("Büyük görev seçmek için dokun", configAction(context, wid)) }
        t == null -> WidgetCard(configAction(context, wid)) { Message("Görev bulunamadı, başka seçmek için dokun", configAction(context, wid)) }
        else -> WidgetCard(null) {
            val total = t.subtasksTotal.toInt()
            val done = t.subtasksDone.toInt()
            Row(GlanceModifier.gFillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                GColumn(GlanceModifier.defaultWeight().clickable(configAction(context, wid))) {
                    GText(
                        t.title.ifBlank { t.text }, maxLines = 2,
                        style = TextStyle(color = colors.onSurface, fontSize = 15.sp, fontWeight = FontWeight.Bold),
                    )
                    GText(
                        "$done/$total alt görev" + (t.date?.let { " · ${shortDate(it)}" } ?: ""),
                        maxLines = 1,
                        style = TextStyle(color = colors.onSurfaceVariant, fontSize = 12.sp),
                    )
                }
                Spacer(GlanceModifier.width(6.dp))
                Box(
                    GlanceModifier.size(34.dp).cornerRadius(17.dp).background(colors.primary).clickable(addSubAction(context, t)),
                    contentAlignment = Alignment.Center,
                ) { GText("+", style = TextStyle(color = colors.onPrimary, fontSize = 20.sp, fontWeight = FontWeight.Bold)) }
            }
            Spacer(GlanceModifier.height(6.dp))
            LinearProgressIndicator(
                progress = if (total == 0) 0f else done.toFloat() / total,
                modifier = GlanceModifier.gFillMaxWidth().height(6.dp),
                color = ColorProvider(if (total > 0 && done == total) Green else Fire),
                backgroundColor = colors.surfaceVariant,
            )
            Spacer(GlanceModifier.height(4.dp))
            if (d.subs.isEmpty()) {
                Message("Alt görev yok, + ile ekle", addSubAction(context, t))
            } else {
                GlanceLazyColumn {
                    glanceItems(d.subs, itemId = { itemId(it.rowKey()) }) { s ->
                        val depth = (s.depth.toInt() - t.depth.toInt()).coerceIn(1, 3) - 1
                        TaskRow(s, depth, flash.contains(s.key()), null, false)
                    }
                    if (t.subtasksDone == t.subtasksTotal && t.subtasksTotal > 0u && !t.done) {
                        item {
                            GText(
                                "Hepsi bitti 🎉 Ana görevi kapatmak için dokun",
                                modifier = GlanceModifier.gPadding(8.dp).clickable(doneAction(t)),
                                style = TextStyle(color = ColorProvider(Green), fontSize = 13.sp, fontWeight = FontWeight.Medium),
                            )
                        }
                    }
                }
            }
        }
    }
}

/** Picks the big task a Big task widget shows; opened by the launcher when it is placed. */
class BigTaskConfigActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val wid = intent?.getIntExtra(AppWidgetManager.EXTRA_APPWIDGET_ID, AppWidgetManager.INVALID_APPWIDGET_ID)
            ?: AppWidgetManager.INVALID_APPWIDGET_ID
        setResult(RESULT_CANCELED, Intent().putExtra(AppWidgetManager.EXTRA_APPWIDGET_ID, wid))
        // Any app can open this screen: only for one of our own big-task widgets.
        val ours = AppWidgetManager.getInstance(this).getAppWidgetInfo(wid)?.provider ==
            ComponentName(this, BigTaskWidgetReceiver::class.java)
        if (!ours) {
            finish()
            return
        }
        setContent { DayCrabTheme { Picker(wid) } }
    }

    @Composable
    private fun Picker(wid: Int) {
        var list by remember { mutableStateOf<List<TaskItem>?>(null) }
        val scope = rememberCoroutineScope()
        LaunchedEffect(Unit) { list = io(emptyList()) { Core.get(this@BigTaskConfigActivity).projects(false) } }
        Surface(Modifier.fillMaxSize()) {
            Column(Modifier.fillMaxSize().padding(top = 32.dp)) {
                Text("Hangi büyük görev?", style = MaterialTheme.typography.headlineSmall, modifier = Modifier.padding(16.dp))
                val l = list
                when {
                    l == null -> Text("Yükleniyor…", Modifier.padding(16.dp))
                    l.isEmpty() -> Text(
                        "Alt görevi olan açık görev yok. Uygulamada bir göreve alt görev ekle, sonra tekrar dene.",
                        Modifier.padding(16.dp),
                    )
                    else -> LazyColumn(contentPadding = PaddingValues(bottom = 24.dp)) {
                        items(l, key = { it.rowKey() }) { t ->
                            Column(
                                Modifier.fillMaxWidth().clickable {
                                    Prefs.setBigTask(this@BigTaskConfigActivity, wid, t.path, t.line, t.text)
                                    scope.launch {
                                        WidgetUpdater.updateAll(this@BigTaskConfigActivity)
                                        setResult(RESULT_OK, Intent().putExtra(AppWidgetManager.EXTRA_APPWIDGET_ID, wid))
                                        finish()
                                    }
                                }.padding(horizontal = 16.dp, vertical = 12.dp),
                            ) {
                                Text(t.title.ifBlank { t.text }, style = MaterialTheme.typography.titleMedium)
                                Text(
                                    "${t.subtasksDone}/${t.subtasksTotal} alt görev · ${t.noteTitle}",
                                    style = MaterialTheme.typography.bodySmall,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                )
                            }
                            HorizontalDivider()
                        }
                    }
                }
            }
        }
    }
}
