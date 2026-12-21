package app.daycrab.ui

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import app.mindcrab.core.DayCount
import java.time.LocalDate

/** This week against the last, the last 7 days, 8 weeks, tags and habits. */
@Composable
fun StatsScreen(vm: MainViewModel, padding: PaddingValues) {
    LaunchedEffect(Unit) { vm.loadStats() }
    val s = vm.stats
    val c = vm.chain
    Column(
        Modifier.fillMaxSize().verticalScroll(rememberScrollState())
            .padding(top = padding.calculateTopPadding() + 8.dp, bottom = padding.calculateBottomPadding() + 24.dp),
    ) {
        Text(
            "İstatistik",
            style = MaterialTheme.typography.headlineSmall,
            fontWeight = FontWeight.Bold,
            modifier = Modifier.padding(horizontal = 16.dp, vertical = 8.dp),
        )
        if (s == null) {
            Text("Yükleniyor…", modifier = Modifier.padding(16.dp))
            return@Column
        }
        Row(Modifier.fillMaxWidth().padding(horizontal = 12.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            val diff = s.doneWeek.toInt() - s.donePrevWeek.toInt()
            Stat("7 günde", "${s.doneWeek}", if (diff >= 0) "önceki 7 günden +$diff" else "önceki 7 günden $diff", Modifier.weight(1f))
            Stat("Tamamlama", "%${s.rate}", "son 7 gün", Modifier.weight(1f))
            Stat("Zincir", "${c?.streak ?: 0u}", "en iyi ${c?.best ?: 0u}", Modifier.weight(1f))
        }

        Panel("Son 7 gün") { DayBars(s.days) }
        Panel("Son 8 hafta") { WeekBars(s.weeks.map { it.toInt() }) }

        if (s.tags.isNotEmpty()) {
            Panel("Etiketler") {
                val max = s.tags.maxOf { it.done + it.open }.toInt().coerceAtLeast(1)
                s.tags.take(8).forEach { t ->
                    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.padding(vertical = 3.dp)) {
                        Text("#${t.tag}", modifier = Modifier.width(96.dp), color = tagColor(t.tag), style = MaterialTheme.typography.labelLarge)
                        LinearProgressIndicator(
                            progress = { (t.done + t.open).toFloat() / max },
                            color = tagColor(t.tag),
                            modifier = Modifier.weight(1f).height(8.dp),
                        )
                        Text("${t.done}/${t.done + t.open}", modifier = Modifier.width(56.dp), textAlign = TextAlign.End, style = MaterialTheme.typography.labelMedium)
                    }
                }
            }
        }

        Panel("Alışkanlıklar") {
            Text("Son 7 günde alışkanlık hedeflerinin %${s.habitRate} tuttu.", style = MaterialTheme.typography.bodyMedium)
            Spacer(Modifier.height(6.dp))
            LinearProgressIndicator(
                progress = { s.habitRate.toFloat() / 100f },
                color = HabitGreen,
                modifier = Modifier.fillMaxWidth().height(8.dp),
            )
        }
    }
}

@Composable
private fun Stat(label: String, value: String, note: String, modifier: Modifier) {
    Card(modifier, shape = RoundedCornerShape(16.dp), colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow)) {
        Column(Modifier.padding(12.dp)) {
            Text(label, style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
            Text(value, style = MaterialTheme.typography.headlineMedium, fontWeight = FontWeight.Bold)
            Text(note, style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}

@Composable
private fun Panel(title: String, content: @Composable () -> Unit) {
    Card(
        Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 6.dp),
        shape = RoundedCornerShape(16.dp),
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow),
    ) {
        Column(Modifier.padding(14.dp)) {
            Text(title, style = MaterialTheme.typography.titleSmall, fontWeight = FontWeight.SemiBold)
            Spacer(Modifier.height(8.dp))
            content()
        }
    }
}

private val DAY_LETTERS = listOf("Pt", "Sa", "Ça", "Pe", "Cu", "Ct", "Pz")

@Composable
private fun DayBars(days: List<DayCount>) {
    val grow = remember { Animatable(0f) }
    LaunchedEffect(days) {
        grow.snapTo(0f)
        grow.animateTo(1f, tween(700))
    }
    val max = (days.maxOfOrNull { it.total.toInt() } ?: 0).coerceAtLeast(1)
    val track = MaterialTheme.colorScheme.surfaceVariant
    val fill = MaterialTheme.colorScheme.primary
    Canvas(Modifier.fillMaxWidth().height(120.dp)) {
        val n = days.size.coerceAtLeast(1)
        val slot = size.width / n
        val w = slot * 0.55f
        days.forEachIndexed { i, d ->
            val x = i * slot + (slot - w) / 2
            val th = size.height * d.total.toFloat() / max
            val dh = size.height * d.done.toFloat() / max * grow.value
            drawRoundRect(track, Offset(x, size.height - th), Size(w, th), CornerRadius(8f))
            drawRoundRect(if (d.active) fill else fill.copy(alpha = 0.5f), Offset(x, size.height - dh), Size(w, dh), CornerRadius(8f))
        }
    }
    Row(Modifier.fillMaxWidth()) {
        days.forEach { d ->
            val wd = try { DAY_LETTERS[LocalDate.parse(d.date).dayOfWeek.value - 1] } catch (e: Exception) { "" }
            Column(Modifier.weight(1f), horizontalAlignment = Alignment.CenterHorizontally) {
                Text(wd, style = MaterialTheme.typography.labelSmall)
                Text("${d.done}/${d.total}", style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
    }
}

@Composable
private fun WeekBars(weeks: List<Int>) {
    val grow = remember { Animatable(0f) }
    LaunchedEffect(weeks) {
        grow.snapTo(0f)
        grow.animateTo(1f, tween(700))
    }
    val max = (weeks.maxOrNull() ?: 0).coerceAtLeast(1)
    val fill = ChainFire
    Canvas(Modifier.fillMaxWidth().height(90.dp)) {
        val n = weeks.size.coerceAtLeast(1)
        val slot = size.width / n
        val w = slot * 0.6f
        weeks.forEachIndexed { i, v ->
            val h = size.height * v / max * grow.value
            val last = i == weeks.size - 1
            drawRoundRect(if (last) fill else fill.copy(alpha = 0.45f), Offset(i * slot + (slot - w) / 2, size.height - h), Size(w, h), CornerRadius(8f))
        }
    }
    Text(
        "Her çubuk bir hafta, en sağdaki bu hafta: ${weeks.lastOrNull() ?: 0} görev.",
        style = MaterialTheme.typography.labelSmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
}

@Suppress("unused")
private val unusedColor = Color.Unspecified
