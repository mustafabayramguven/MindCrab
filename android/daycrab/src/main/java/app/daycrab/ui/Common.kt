package app.daycrab.ui

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Check
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.scale
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.foundation.layout.padding
import app.daycrab.R
import app.mindcrab.core.CrabMood

fun crabImage(mood: CrabMood): Int = when (mood) {
    CrabMood.SLEEPY -> R.drawable.crab_sleepy
    CrabMood.WAITING -> R.drawable.crab_waiting
    CrabMood.HAPPY -> R.drawable.crab_happy
    CrabMood.PROUD -> R.drawable.crab_proud
}

@Composable
fun CrabFace(mood: CrabMood, size: Dp, modifier: Modifier = Modifier) {
    val bounce by animateFloatAsState(
        targetValue = if (mood == CrabMood.HAPPY || mood == CrabMood.PROUD) 1f else 0.92f,
        animationSpec = spring(dampingRatio = Spring.DampingRatioMediumBouncy, stiffness = Spring.StiffnessLow),
        label = "crab",
    )
    Image(
        painter = painterResource(crabImage(mood)),
        contentDescription = null,
        modifier = modifier.size(size).scale(bounce),
    )
}

/** A round check that springs when ticked. Big touch target comes from the row. */
@Composable
fun CheckCircle(done: Boolean, color: Color, size: Dp = 26.dp) {
    val fill by animateColorAsState(if (done) color else Color.Transparent, tween(180), label = "fill")
    val pop by animateFloatAsState(
        targetValue = if (done) 1f else 0.85f,
        animationSpec = spring(dampingRatio = 0.4f, stiffness = Spring.StiffnessMedium),
        label = "pop",
    )
    Box(
        modifier = Modifier
            .size(size)
            .scale(pop)
            .clip(CircleShape)
            .background(fill)
            .border(2.dp, color, CircleShape),
        contentAlignment = Alignment.Center,
    ) {
        if (done) Icon(Icons.Filled.Check, null, tint = Color.White, modifier = Modifier.size(size * 0.7f))
    }
}

/** A progress ring that fills smoothly. */
@Composable
fun ProgressRing(done: Int, total: Int, size: Dp, stroke: Dp = 6.dp, color: Color = MaterialTheme.colorScheme.primary) {
    val target = if (total == 0) 0f else done.toFloat() / total
    val p by animateFloatAsState(target, tween(600), label = "ring")
    val track = MaterialTheme.colorScheme.surfaceVariant
    Box(contentAlignment = Alignment.Center, modifier = Modifier.size(size)) {
        Canvas(Modifier.size(size)) {
            val w = stroke.toPx()
            val inset = w / 2
            val arc = Size(this.size.width - w, this.size.height - w)
            drawArc(track, 0f, 360f, false, Offset(inset, inset), arc, style = Stroke(w))
            drawArc(color, -90f, 360f * p, false, Offset(inset, inset), arc, style = Stroke(w, cap = StrokeCap.Round))
        }
        Text(
            if (total == 0) "–" else "$done/$total",
            style = MaterialTheme.typography.labelLarge,
            fontWeight = FontWeight.Bold,
            fontSize = (size.value / 4.2f).sp,
        )
    }
}

@Composable
fun TagPill(tag: String, modifier: Modifier = Modifier) {
    val c = tagColor(tag)
    Surface(color = c.copy(alpha = 0.16f), shape = RoundedCornerShape(50), modifier = modifier) {
        Text(
            "#$tag",
            color = c,
            style = MaterialTheme.typography.labelSmall,
            modifier = Modifier.padding(horizontal = 6.dp, vertical = 1.dp),
        )
    }
}

/** A 7-column heat map, oldest week at the left; [levels] are 0..1, oldest first. */
@Composable
fun HeatMap(levels: List<Float>, color: Color, modifier: Modifier = Modifier, cell: Dp = 12.dp, gap: Dp = 3.dp) {
    val weeks = (levels.size + 6) / 7
    val empty = MaterialTheme.colorScheme.surfaceVariant
    Canvas(modifier.size(width = (cell + gap) * weeks, height = (cell + gap) * 7)) {
        val c = cell.toPx()
        val g = gap.toPx()
        levels.forEachIndexed { i, lv ->
            if (lv < 0f) return@forEachIndexed
            val col = i / 7
            val row = i % 7
            val tint = if (lv <= 0f) empty else color.copy(alpha = 0.25f + 0.75f * lv.coerceIn(0f, 1f))
            drawRoundRect(
                tint,
                topLeft = Offset(col * (c + g), row * (c + g)),
                size = Size(c, c),
                cornerRadius = androidx.compose.ui.geometry.CornerRadius(c / 4),
            )
        }
    }
}

/** Heat map levels with blank cells in front, so each row is one weekday (Monday on top). */
fun weekAligned(history: List<app.mindcrab.core.HabitDay>): List<Float> {
    val first = history.firstOrNull()?.date ?: return emptyList()
    val pad = try { java.time.LocalDate.parse(first).dayOfWeek.value - 1 } catch (e: Exception) { 0 }
    return List(pad) { -1f } + history.map { it.level }
}
