package app.daycrab.ui

import android.os.Build
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.dynamicDarkColorScheme
import androidx.compose.material3.dynamicLightColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext

val CrabOrange = Color(0xFFE8542F)
val ChainFire = Color(0xFFFF8A3D)
val HabitGreen = Color(0xFF2E9E5B)

private val Light = lightColorScheme(
    primary = Color(0xFFB4410F),
    onPrimary = Color.White,
    primaryContainer = Color(0xFFFFDBCE),
    onPrimaryContainer = Color(0xFF380D00),
    secondary = Color(0xFF77574A),
    tertiary = Color(0xFF2E7D5B),
    tertiaryContainer = Color(0xFFB4F1CF),
    background = Color(0xFFFFF8F6),
    surface = Color(0xFFFFF8F6),
)

private val Dark = darkColorScheme(
    primary = Color(0xFFFFB599),
    onPrimary = Color(0xFF5B1B00),
    primaryContainer = Color(0xFF7F2B00),
    onPrimaryContainer = Color(0xFFFFDBCE),
    secondary = Color(0xFFE7BEAE),
    tertiary = Color(0xFF8BD8B0),
    tertiaryContainer = Color(0xFF0F5137),
    background = Color(0xFF1A110E),
    surface = Color(0xFF1A110E),
)

@Composable
fun DayCrabTheme(content: @Composable () -> Unit) {
    val dark = isSystemInDarkTheme()
    val context = LocalContext.current
    val scheme = when {
        Build.VERSION.SDK_INT >= Build.VERSION_CODES.S ->
            if (dark) dynamicDarkColorScheme(context) else dynamicLightColorScheme(context)
        dark -> Dark
        else -> Light
    }
    MaterialTheme(colorScheme = scheme, content = content)
}

/** 3 🔺 red, 2 ⏫ orange, 1 🔼 yellow, 0 none, below 0 blue-grey. */
fun priorityColor(p: Int): Color? = when {
    p >= 3 -> Color(0xFFE53935)
    p == 2 -> Color(0xFFFB8C00)
    p == 1 -> Color(0xFFFDD835)
    p < 0 -> Color(0xFF78909C)
    else -> null
}

fun priorityLabel(p: Int): String = when {
    p >= 3 -> "En yüksek"
    p == 2 -> "Yüksek"
    p == 1 -> "Orta"
    p < 0 -> "Düşük"
    else -> "Yok"
}

/** A steady color for a tag, so #okul always looks the same. */
fun tagColor(tag: String): Color {
    val palette = listOf(
        Color(0xFF5C6BC0), Color(0xFF26A69A), Color(0xFFAB47BC), Color(0xFF42A5F5),
        Color(0xFF66BB6A), Color(0xFFEC407A), Color(0xFF8D6E63), Color(0xFFFFA726),
    )
    val h = tag.lowercase().fold(7) { acc, c -> acc * 31 + c.code }
    return palette[Math.floorMod(h, palette.size)]
}
