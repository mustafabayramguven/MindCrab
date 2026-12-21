package app.daycrab.ui

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.scale
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.rotate
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.mindcrab.core.CrabMood
import kotlin.random.Random

private data class Bit(val x: Float, val speed: Float, val drift: Float, val spin: Float, val color: Color, val w: Float)

private fun milestoneText(days: UInt): String = when (days.toInt()) {
    7 -> "Bir hafta boyunca zinciri kırmadın!"
    30 -> "Tam bir ay! Bu artık alışkanlık."
    100 -> "100 gün. Gerçekten efsane."
    365 -> "Bir yıl! Yengeç seninle gurur duyuyor."
    else -> "$days gün zincir!"
}

/** Full screen confetti for 7, 30, 100 and 365 days; tap anywhere to close. */
@Composable
fun Celebration(days: UInt, onClose: () -> Unit) {
    val bits = remember {
        val colors = listOf(CrabOrange, ChainFire, HabitGreen, Color(0xFF42A5F5), Color(0xFFFDD835), Color(0xFFEC407A))
        List(90) {
            Bit(
                x = Random.nextFloat(),
                speed = 0.35f + Random.nextFloat() * 0.65f,
                drift = (Random.nextFloat() - 0.5f) * 0.25f,
                spin = Random.nextFloat() * 720f,
                color = colors[it % colors.size],
                w = 8f + Random.nextFloat() * 10f,
            )
        }
    }
    val t by rememberInfiniteTransition(label = "confetti").animateFloat(
        0f, 1f, infiniteRepeatable(tween(3200, easing = LinearEasing), RepeatMode.Restart), label = "t",
    )
    val pop = remember { Animatable(0.3f) }
    LaunchedEffect(Unit) { pop.animateTo(1f, spring(dampingRatio = 0.45f, stiffness = Spring.StiffnessLow)) }

    Box(
        Modifier.fillMaxSize().background(Color.Black.copy(alpha = 0.72f))
            .clickable(interactionSource = remember { MutableInteractionSource() }, indication = null, onClick = onClose),
        contentAlignment = Alignment.Center,
    ) {
        Canvas(Modifier.fillMaxSize()) {
            bits.forEachIndexed { i, b ->
                val phase = (t * b.speed + i * 0.013f) % 1f
                val x = (b.x + b.drift * phase) * size.width
                val y = phase * (size.height + 40f) - 20f
                rotate(b.spin * phase, Offset(x, y)) {
                    drawRect(b.color, Offset(x, y), Size(b.w, b.w * 0.45f))
                }
            }
        }
        Column(
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.Center,
            modifier = Modifier.padding(32.dp).scale(pop.value),
        ) {
            CrabFace(CrabMood.PROUD, 140.dp)
            Spacer(Modifier.height(12.dp))
            Text("$days", color = Color.White, fontSize = 72.sp, fontWeight = FontWeight.Black)
            Text("GÜN", color = ChainFire, fontWeight = FontWeight.Bold, style = MaterialTheme.typography.titleMedium)
            Spacer(Modifier.height(12.dp))
            Text(milestoneText(days), color = Color.White, textAlign = TextAlign.Center, style = MaterialTheme.typography.titleLarge)
            Spacer(Modifier.height(24.dp))
            Button(onClick = onClose) { Text("Devam") }
        }
    }
}
