package app.daycrab.widget

import android.content.Context
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.glance.GlanceId
import androidx.glance.GlanceModifier
import androidx.glance.GlanceTheme
import androidx.glance.Image
import androidx.glance.ImageProvider
import androidx.glance.LocalContext
import androidx.glance.LocalSize
import androidx.glance.action.clickable
import androidx.glance.appwidget.GlanceAppWidget
import androidx.glance.appwidget.GlanceAppWidgetReceiver
import androidx.glance.appwidget.SizeMode
import androidx.glance.appwidget.appWidgetBackground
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
import androidx.glance.text.TextStyle
import androidx.glance.unit.ColorProvider
import app.daycrab.Core
import app.daycrab.R
import app.daycrab.ui.crabImage
import app.daycrab.ui.weekAligned
import app.mindcrab.core.ChainView
import app.mindcrab.core.HabitKind
import app.mindcrab.core.HabitView

// ---------------- Chain ----------------

internal data class ChainData(val configured: Boolean, val chain: ChainView?)

internal fun loadChain(context: Context): Stamped<ChainData> {
    val core = Core.get(context)
    if (!safely(false) { core.status().configured }) return stamp(ChainData(false, null))
    return stamp(ChainData(true, safely(null) { core.chain(Core.today()) }))
}

/** The crab and the chain: days in a row, freezes left this month, the last 7 days. */
class ChainWidget : GlanceAppWidget() {
    override val sizeMode: SizeMode = SizeMode.Responsive(setOf(DpSize(110.dp, 110.dp), DpSize(200.dp, 110.dp)))

    override suspend fun provideGlance(context: Context, id: GlanceId) {
        val app = context.applicationContext
        val initial = loadChain(app)
        provideContent {
            DayCrabGlanceTheme {
                val d = rememberStamped(initial) { loadChain(app) }
                ChainContent(d)
            }
        }
    }
}

class ChainWidgetReceiver : GlanceAppWidgetReceiver() {
    override val glanceAppWidget: GlanceAppWidget = ChainWidget()
}

@Composable
private fun ChainContent(d: ChainData) {
    val context = LocalContext.current
    val colors = GlanceTheme.colors
    val open = openAppAction(context, "stats")
    val c = d.chain
    if (!d.configured || c == null) {
        WidgetCard(open) { Message(if (!d.configured) "DayCrab'ı bağlamak için dokun" else "Zincir okunamadı", open) }
        return
    }
    val wide = LocalSize.current.width >= 190.dp
    WidgetCard(open) {
        Row(GlanceModifier.fillMaxWidth().defaultWeight(), verticalAlignment = Alignment.CenterVertically) {
            Image(ImageProvider(crabImage(c.mood)), "Yengeç", modifier = GlanceModifier.size(if (wide) 64.dp else 44.dp))
            Spacer(GlanceModifier.width(6.dp))
            Column(GlanceModifier.defaultWeight()) {
                Text(
                    "${c.streak}",
                    style = TextStyle(
                        color = if (c.todayActive) ColorProvider(Fire) else colors.onSurface,
                        fontSize = if (wide) 34.sp else 28.sp,
                        fontWeight = FontWeight.Bold,
                    ),
                )
                Text(
                    if (c.todayActive) "gün 🔥" else "gün · bugün bekliyor",
                    maxLines = 1,
                    style = TextStyle(color = colors.onSurfaceVariant, fontSize = 11.sp),
                )
            }
        }
        val m = c.milestone
        if (m != null && c.todayActive) {
            Text("🎉 $m. gün!", style = TextStyle(color = ColorProvider(Fire), fontSize = 12.sp, fontWeight = FontWeight.Bold))
        } else if (wide) {
            c.nextMilestone?.let { n ->
                Text("$n. güne ${n - c.streak} gün", style = TextStyle(color = colors.onSurfaceVariant, fontSize = 11.sp))
            }
        }
        Row(GlanceModifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            c.days.takeLast(7).forEach { day ->
                Box(
                    GlanceModifier.size(10.dp).cornerRadius(5.dp)
                        .background(if (day.active) ColorProvider(Fire) else colors.surfaceVariant),
                ) {}
                Spacer(GlanceModifier.width(3.dp))
            }
            Spacer(GlanceModifier.defaultWeight())
            repeat((c.freezesLeft + c.freezesUsed).toInt()) { i ->
                Text(
                    "❄",
                    style = TextStyle(
                        color = if (i < c.freezesLeft.toInt()) ColorProvider(Ice) else colors.surfaceVariant,
                        fontSize = 12.sp,
                    ),
                )
            }
        }
    }
}

// ---------------- Habits ----------------

internal data class HabitsData(val configured: Boolean, val habits: List<HabitView>)

internal fun loadHabits(context: Context): Stamped<HabitsData> {
    val core = Core.get(context)
    if (!safely(false) { core.status().configured }) return stamp(HabitsData(false, emptyList()))
    return stamp(HabitsData(true, safely(emptyList()) { core.habits(Core.today()) }))
}

/** Habits with their own buttons: ✓, +1 (water 5/8) or "kaçırdım"; a heat map when tall. */
class HabitsWidget : GlanceAppWidget() {
    override val sizeMode: SizeMode = SizeMode.Responsive(setOf(DpSize(180.dp, 110.dp), DpSize(250.dp, 250.dp)))

    override suspend fun provideGlance(context: Context, id: GlanceId) {
        val app = context.applicationContext
        val initial = loadHabits(app)
        provideContent {
            DayCrabGlanceTheme {
                val d = rememberStamped(initial) { loadHabits(app) }
                HabitsContent(d)
            }
        }
    }
}

class HabitsWidgetReceiver : GlanceAppWidgetReceiver() {
    override val glanceAppWidget: GlanceAppWidget = HabitsWidget()
}

@Composable
private fun HabitsContent(d: HabitsData) {
    val context = LocalContext.current
    val colors = GlanceTheme.colors
    val open = openAppAction(context, "habits")
    val flash by WidgetUpdater.flash.collectAsState()
    if (!d.configured) {
        WidgetCard(open) { Message("DayCrab'ı bağlamak için dokun", open) }
        return
    }
    val tall = LocalSize.current.height >= 220.dp
    WidgetCard(null) {
        Row(GlanceModifier.fillMaxWidth().clickable(open), verticalAlignment = Alignment.CenterVertically) {
            Text(
                "Alışkanlıklar", modifier = GlanceModifier.defaultWeight(),
                style = TextStyle(color = colors.onSurface, fontSize = 15.sp, fontWeight = FontWeight.Bold),
            )
            val doneN = d.habits.count { it.todayDone }
            Text("$doneN/${d.habits.size}", style = TextStyle(color = colors.onSurfaceVariant, fontSize = 12.sp))
        }
        Spacer(GlanceModifier.height(4.dp))
        if (d.habits.isEmpty()) {
            Message("Alışkanlık ekle (uygulamada)", open)
            return@WidgetCard
        }
        LazyColumn {
            items(d.habits, itemId = { itemId("h:" + it.id) }) { h ->
                HabitRow(h, flash.contains("habit:${h.id}"), tall)
            }
        }
    }
}

@Composable
private fun HabitRow(h: HabitView, flashing: Boolean, tall: Boolean) {
    val context = LocalContext.current
    val colors = GlanceTheme.colors
    val accent = when (h.kind) {
        HabitKind.BAD -> Color(0xFF8E24AA)
        HabitKind.COUNT -> Color(0xFF1E88E5)
        HabitKind.CHECK -> Green
    }
    Column(GlanceModifier.fillMaxWidth().padding(vertical = 2.dp)) {
        Row(
            GlanceModifier.fillMaxWidth().cornerRadius(14.dp)
                .background(if (flashing) ColorProvider(accent.copy(alpha = 0.25f)) else colors.surfaceVariant)
                .padding(horizontal = 10.dp, vertical = 7.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Column(GlanceModifier.defaultWeight()) {
                Text(h.name, maxLines = 1, style = TextStyle(color = colors.onSurface, fontSize = 14.sp, fontWeight = FontWeight.Medium))
                val sub = when (h.kind) {
                    HabitKind.COUNT -> "${h.todayValue}/${h.target}"
                    HabitKind.BAD -> if (h.todayValue > 0u) "bugün kaçtı" else "temiz"
                    HabitKind.CHECK -> if (h.todayDone) "yapıldı" else "bekliyor"
                } + (if (h.streak > 0u) "  🔥${h.streak}" else "") +
                    (if (h.perWeek > 0u) "  ${h.weekDone}/${h.perWeek} hafta" else "")
                Text(sub, maxLines = 1, style = TextStyle(color = colors.onSurfaceVariant, fontSize = 11.sp))
            }
            if (tall) {
                val levels = weekAligned(h.history).takeLast(28)
                Image(
                    ImageProvider(heatBitmap(context, levels, 5, accent, Color(0x33888888))),
                    null,
                    modifier = GlanceModifier.padding(end = 6.dp),
                )
            }
            val (label, op) = when (h.kind) {
                HabitKind.COUNT -> "+1" to "plus"
                HabitKind.CHECK -> (if (h.todayDone) "✓" else "○") to (if (h.todayDone) "undo" else "done")
                HabitKind.BAD -> (if (h.todayValue > 0u) "↺" else "✗") to (if (h.todayValue > 0u) "unslip" else "slip")
            }
            val filled = h.kind == HabitKind.COUNT || h.todayDone
            Box(
                GlanceModifier.size(40.dp).cornerRadius(20.dp)
                    .background(if (filled) ColorProvider(accent) else colors.background)
                    .clickable(habitAction(h.id, op)),
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    label,
                    style = TextStyle(
                        color = if (filled) ColorProvider(Color.White) else ColorProvider(accent),
                        fontSize = 16.sp,
                        fontWeight = FontWeight.Bold,
                        textAlign = TextAlign.Center,
                    ),
                )
            }
        }
    }
}

// ---------------- Quick add ----------------

/** 1×1: the crab with a plus; one tap opens the quick add card over the home screen. */
class QuickAddWidget : GlanceAppWidget() {
    override val sizeMode: SizeMode = SizeMode.Single

    override suspend fun provideGlance(context: Context, id: GlanceId) {
        val app = context.applicationContext
        provideContent {
            DayCrabGlanceTheme {
                val colors = GlanceTheme.colors
                Box(
                    GlanceModifier.fillMaxSize().appWidgetBackground().cornerRadius(26.dp)
                        .background(colors.primaryContainer).clickable(quickAddAction(app)),
                    contentAlignment = Alignment.Center,
                ) {
                    Column(horizontalAlignment = Alignment.CenterHorizontally) {
                        Image(ImageProvider(R.drawable.crab_happy), "Görev ekle", modifier = GlanceModifier.size(40.dp))
                        Text("+ Görev", style = TextStyle(color = colors.onPrimaryContainer, fontSize = 12.sp, fontWeight = FontWeight.Bold))
                    }
                }
            }
        }
    }
}

class QuickAddWidgetReceiver : GlanceAppWidgetReceiver() {
    override val glanceAppWidget: GlanceAppWidget = QuickAddWidget()
}
