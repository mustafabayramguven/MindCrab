package app.daycrab.widget

import android.content.Context
import android.content.Intent
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.glance.ColorFilter
import androidx.glance.GlanceId
import androidx.glance.GlanceModifier
import androidx.glance.GlanceTheme
import androidx.glance.Image
import androidx.glance.ImageProvider
import androidx.glance.LocalContext
import androidx.glance.LocalSize
import androidx.glance.action.Action
import androidx.glance.action.clickable
import androidx.glance.appwidget.GlanceAppWidget
import androidx.glance.appwidget.GlanceAppWidgetReceiver
import androidx.glance.appwidget.SizeMode
import androidx.glance.appwidget.action.actionStartActivity
import androidx.glance.appwidget.appWidgetBackground
import androidx.glance.appwidget.cornerRadius
import androidx.glance.appwidget.lazy.LazyColumn
import androidx.glance.appwidget.lazy.items
import androidx.glance.appwidget.provideContent
import androidx.glance.background
import androidx.glance.layout.Alignment
import androidx.glance.layout.Box
import androidx.glance.layout.Column
import androidx.glance.layout.ColumnScope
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
import androidx.glance.text.TextDecoration
import androidx.glance.text.TextStyle
import androidx.glance.unit.ColorProvider
import app.daycrab.rowKey
import app.daycrab.Core
import app.daycrab.Prefs
import app.daycrab.R
import app.daycrab.key
import app.daycrab.ui.MainActivity
import app.daycrab.ui.QuickAddActivity
import app.daycrab.ui.crabImage
import app.mindcrab.core.ChainView
import app.mindcrab.core.SmartList
import app.mindcrab.core.TaskItem

internal data class TodayData(
    val configured: Boolean,
    val items: List<TaskItem>,
    val subs: Map<String, List<TaskItem>>,
    val chain: ChainView?,
    val overdue: Int,
    val folded: Set<String>,
)

internal fun loadToday(context: Context): Stamped<TodayData> {
    val core = Core.get(context)
    val today = Core.today()
    val configured = safely(false) { core.status().configured }
    if (!configured) return stamp(TodayData(false, emptyList(), emptyMap(), null, 0, emptySet()))
    val items = safely(emptyList()) { core.smartList(SmartList.TODAY, today, null) }
    val subs = safely(emptyMap()) {
        items.filter { it.subtasksTotal > 0u }.associate { it.key() to core.subtasks(it.path, it.line) }
    }
    return stamp(
        TodayData(
            configured = true,
            items = items,
            subs = subs,
            chain = safely(null) { core.chain(today) },
            overdue = safely(0) { core.smartList(SmartList.OVERDUE, today, null).size },
            folded = Prefs.folded(context),
        ),
    )
}

/**
 * "Bugün": the crab, the chain, a progress ring and today's tasks. Every row is one big
 * tap target; big tasks show their subtasks (each tickable) and fold with the arrow.
 */
class TodayWidget : GlanceAppWidget() {
    override val sizeMode: SizeMode = SizeMode.Responsive(setOf(SMALL, WIDE, TALL))

    override suspend fun provideGlance(context: Context, id: GlanceId) {
        val app = context.applicationContext
        val initial = loadToday(app)
        provideContent {
            DayCrabGlanceTheme {
                val data = rememberStamped(initial) { loadToday(app) }
                TodayContent(data)
            }
        }
    }

    companion object {
        val SMALL = DpSize(110.dp, 110.dp)
        val WIDE = DpSize(250.dp, 110.dp)
        val TALL = DpSize(250.dp, 260.dp)
    }
}

class TodayWidgetReceiver : GlanceAppWidgetReceiver() {
    override val glanceAppWidget: GlanceAppWidget = TodayWidget()
}

internal fun openAppAction(context: Context, screen: String): Action =
    actionStartActivity(
        Intent(context, MainActivity::class.java)
            .putExtra(MainActivity.EXTRA_SCREEN, screen)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP),
    )

internal fun quickAddAction(context: Context): Action =
    actionStartActivity(
        Intent(context, QuickAddActivity::class.java)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK),
    )

@Composable
internal fun WidgetCard(onClick: Action?, content: @Composable ColumnScope.() -> Unit) {
    val m = GlanceModifier.fillMaxSize().appWidgetBackground().cornerRadius(22.dp)
        .background(GlanceTheme.colors.background).padding(10.dp)
    Column(modifier = if (onClick != null) m.clickable(onClick) else m, content = content)
}

@Composable
internal fun Message(text: String, onClick: Action) {
    Box(GlanceModifier.fillMaxSize().clickable(onClick), contentAlignment = Alignment.Center) {
        Text(text, style = TextStyle(color = GlanceTheme.colors.onSurfaceVariant, fontSize = 13.sp))
    }
}

@Composable
private fun TodayContent(d: TodayData) {
    val context = LocalContext.current
    val size = LocalSize.current
    val openApp = openAppAction(context, "today")
    if (!d.configured) {
        WidgetCard(openApp) { Message("DayCrab'ı bağlamak için dokun", openApp) }
        return
    }
    val flash by WidgetUpdater.flash.collectAsState()
    val open = d.items.filter { !it.done }
    val doneCount = d.items.count { it.done }
    val small = size.width < 200.dp || size.height < 100.dp

    WidgetCard(null) {
        Header(d, doneCount, d.items.size, compact = small, openApp = openApp)
        if (small) {
            Spacer(GlanceModifier.height(4.dp))
            val next = open.firstOrNull()
            Text(
                next?.let { (it.time?.let { t -> "$t " } ?: "") + it.title.ifBlank { it.text } }
                    ?: if (d.items.isEmpty()) "Bugün boş" else "Hepsi bitti 🎉",
                maxLines = 2,
                modifier = GlanceModifier.clickable(if (next != null) doneAction(next) else openApp),
                style = TextStyle(color = GlanceTheme.colors.onSurface, fontSize = 13.sp),
            )
            return@WidgetCard
        }
        Spacer(GlanceModifier.height(6.dp))
        if (d.items.isEmpty()) {
            Message(if (d.overdue > 0) "Bugün boş · ${d.overdue} geciken var" else "Bugün boş. + ile ekle", openApp)
            return@WidgetCard
        }
        val rows = buildRows(d, open, size.height >= 200.dp)
        LazyColumn(GlanceModifier.fillMaxSize()) {
            items(rows, itemId = { itemId(it.id) }) { r ->
                when (r) {
                    is WRow.Task -> TaskRow(r.t, r.depth, flash.contains(r.t.key()), r.foldKey, r.folded)
                    is WRow.More -> Text(
                        r.text,
                        modifier = GlanceModifier.padding(start = 8.dp, top = 4.dp).clickable(openApp),
                        style = TextStyle(color = GlanceTheme.colors.onSurfaceVariant, fontSize = 12.sp),
                    )
                }
            }
        }
    }
}

internal sealed class WRow(val id: String) {
    class Task(val t: TaskItem, val depth: Int, val foldKey: String?, val folded: Boolean) : WRow("t:" + t.rowKey())
    class More(val text: String) : WRow("more:$text")
}

private fun buildRows(d: TodayData, open: List<TaskItem>, tall: Boolean): List<WRow> {
    val out = ArrayList<WRow>()
    open.forEach { t ->
        val subs = d.subs[t.key()].orEmpty()
        val folded = t.key() in d.folded
        out.add(WRow.Task(t, 0, if (subs.isNotEmpty()) t.key() else null, folded))
        if (subs.isNotEmpty() && !folded) {
            subs.forEach { s -> out.add(WRow.Task(s, s.depth.toInt().coerceIn(1, 3), null, false)) }
        }
    }
    val done = d.items.filter { it.done }
    if (tall) done.forEach { out.add(WRow.Task(it, 0, null, false)) }
    else if (done.isNotEmpty()) out.add(WRow.More("✓ ${done.size} bitti"))
    if (d.overdue > 0) out.add(WRow.More("${d.overdue} geciken görev · uygulamada taşı"))
    // A subtask with its own date can also be in the list itself: show it once.
    return out.distinctBy { it.id }
}

@Composable
private fun Header(d: TodayData, done: Int, total: Int, compact: Boolean, openApp: Action) {
    val context = LocalContext.current
    val colors = GlanceTheme.colors
    val c = d.chain
    Row(GlanceModifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        if (c != null) {
            Image(
                ImageProvider(crabImage(c.mood)), "Yengeç",
                modifier = GlanceModifier.size(if (compact) 30.dp else 36.dp).clickable(openApp),
            )
            Spacer(GlanceModifier.width(6.dp))
        }
        Column(GlanceModifier.defaultWeight().clickable(openApp)) {
            Text("Bugün", maxLines = 1, style = TextStyle(color = colors.onSurface, fontSize = 16.sp, fontWeight = FontWeight.Bold))
            if (c != null) {
                Text(
                    if (c.streak > 0u) "🔥 ${c.streak} gün" else "Zinciri başlat",
                    maxLines = 1,
                    style = TextStyle(
                        color = if (c.todayActive) ColorProvider(Fire) else colors.onSurfaceVariant,
                        fontSize = 12.sp,
                        fontWeight = FontWeight.Medium,
                    ),
                )
            }
        }
        val ring = if (compact) 40 else 44
        Box(GlanceModifier.size(ring.dp).clickable(openApp), contentAlignment = Alignment.Center) {
            Image(
                ImageProvider(
                    ringBitmap(
                        context, if (total == 0) 0f else done.toFloat() / total, ring,
                        if (total > 0 && done == total) Green else Color(0xFFE8542F), Color(0x33888888),
                    ),
                ),
                null,
                modifier = GlanceModifier.size(ring.dp),
            )
            Text("$done/$total", style = TextStyle(color = colors.onSurface, fontSize = 11.sp, fontWeight = FontWeight.Bold))
        }
        if (!compact) {
            Spacer(GlanceModifier.width(6.dp))
            Box(
                GlanceModifier.size(36.dp).cornerRadius(18.dp).background(colors.primary).clickable(quickAddAction(context)),
                contentAlignment = Alignment.Center,
            ) {
                Text("+", style = TextStyle(color = colors.onPrimary, fontSize = 22.sp, fontWeight = FontWeight.Bold))
            }
        }
    }
}

/** A task row; the whole row is the tap target. A ticked row flashes green first. */
@Composable
internal fun TaskRow(t: TaskItem, depth: Int, flashing: Boolean, foldKey: String?, folded: Boolean) {
    val colors = GlanceTheme.colors
    val done = t.done || flashing
    val accent = priorityColor(t.priority)?.let { ColorProvider(it) } ?: colors.primary
    val bg = when {
        flashing -> ColorProvider(Green.copy(alpha = 0.22f))
        depth == 0 -> colors.surfaceVariant
        else -> ColorProvider(Color.Transparent)
    }
    Column(GlanceModifier.fillMaxWidth().padding(top = if (depth == 0) 3.dp else 0.dp)) {
        Row(
            GlanceModifier.fillMaxWidth().cornerRadius(14.dp).background(bg)
                .padding(start = (8 + 18 * depth).dp, end = 6.dp, top = if (depth == 0) 9.dp else 6.dp, bottom = if (depth == 0) 9.dp else 6.dp)
                .clickable(doneAction(t)),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Image(
                ImageProvider(if (done) R.drawable.check_on else R.drawable.check_off),
                if (done) "Bitti" else "Bitir",
                colorFilter = ColorFilter.tint(if (done) ColorProvider(Green) else accent),
                modifier = GlanceModifier.size(if (depth == 0) 22.dp else 18.dp),
            )
            Spacer(GlanceModifier.width(8.dp))
            Column(GlanceModifier.defaultWeight()) {
                Text(
                    t.title.ifBlank { t.text },
                    maxLines = 2,
                    style = TextStyle(
                        color = if (done) colors.onSurfaceVariant else colors.onSurface,
                        fontSize = if (depth == 0) 14.sp else 13.sp,
                        textDecoration = if (done) TextDecoration.LineThrough else TextDecoration.None,
                    ),
                )
                val meta = listOfNotNull(
                    t.time?.let { tm -> t.end?.let { "$tm–$it" } ?: tm },
                    if (t.recur != null) "🔁" else null,
                    t.tags.firstOrNull()?.let { "#$it" },
                ).joinToString("  ")
                if (depth == 0 && meta.isNotEmpty()) {
                    Text(meta, maxLines = 1, style = TextStyle(color = colors.onSurfaceVariant, fontSize = 11.sp))
                }
            }
            if (foldKey != null) {
                Box(
                    GlanceModifier.padding(horizontal = 8.dp, vertical = 4.dp).cornerRadius(10.dp)
                        .background(colors.background).clickable(foldAction(foldKey)),
                    contentAlignment = Alignment.Center,
                ) {
                    Text(
                        "${t.subtasksDone}/${t.subtasksTotal} " + if (folded) "▸" else "▾",
                        style = TextStyle(color = colors.onSurfaceVariant, fontSize = 12.sp, fontWeight = FontWeight.Medium),
                    )
                }
            }
        }
    }
}
