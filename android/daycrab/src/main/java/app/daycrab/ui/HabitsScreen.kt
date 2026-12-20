package app.daycrab.ui

import androidx.compose.animation.animateContentSize
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Block
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.Remove
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.FilledIconButton
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import app.mindcrab.core.HabitDraft
import app.mindcrab.core.HabitKind
import app.mindcrab.core.HabitOp
import app.mindcrab.core.HabitView

/** Habits: tick, count (+1) or log a slip; score that doesn't drop to zero; 12-week map. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun HabitsScreen(vm: MainViewModel, padding: PaddingValues, onAdd: () -> Unit, onEdit: (HabitView) -> Unit) {
    LazyColumn(
        Modifier.fillMaxSize(),
        contentPadding = PaddingValues(
            top = padding.calculateTopPadding() + 8.dp,
            bottom = padding.calculateBottomPadding() + 96.dp,
        ),
    ) {
        item(key = "head") {
            Text(
                "Alışkanlıklar",
                style = MaterialTheme.typography.headlineSmall,
                fontWeight = FontWeight.Bold,
                modifier = Modifier.padding(horizontal = 16.dp, vertical = 8.dp),
            )
        }
        if (vm.habits.isEmpty()) {
            item(key = "empty") {
                Column(Modifier.fillMaxWidth().padding(24.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                    Text("Henüz alışkanlık yok.", color = MaterialTheme.colorScheme.onSurfaceVariant)
                    Text(
                        "Su içmek (günde 8), spor (haftada 3), şeker yok gibi bir şey ekle.",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    TextButton(onClick = onAdd) { Text("Alışkanlık ekle") }
                }
            }
        }
        items(vm.habits, key = { it.id }) { h ->
            HabitCard(vm, h, Modifier.animateItem(), onLong = { onEdit(h) })
        }
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun HabitCard(vm: MainViewModel, h: HabitView, modifier: Modifier, onLong: () -> Unit) {
    val accent = when (h.kind) {
        HabitKind.BAD -> Color(0xFF8E24AA)
        HabitKind.COUNT -> Color(0xFF1E88E5)
        HabitKind.CHECK -> HabitGreen
    }
    val frac by animateFloatAsState(
        when (h.kind) {
            HabitKind.COUNT -> if (h.target == 0u) 0f else (h.todayValue.toFloat() / h.target.toFloat()).coerceAtMost(1f)
            else -> if (h.todayDone) 1f else 0f
        },
        tween(400), label = "today",
    )
    Card(
        modifier = modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 5.dp).animateContentSize()
            .combinedClickable(onClick = {}, onLongClick = onLong),
        shape = RoundedCornerShape(18.dp),
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow),
    ) {
        Column(Modifier.padding(14.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Column(Modifier.weight(1f)) {
                    Text(h.name, style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold)
                    Text(
                        subtitle(h),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                when (h.kind) {
                    HabitKind.COUNT -> {
                        FilledTonalIconButton(onClick = { vm.logHabit(h, HabitOp.Minus) }, enabled = h.todayValue > 0u) {
                            Icon(Icons.Filled.Remove, "Bir azalt")
                        }
                        Text(
                            "${h.todayValue}/${h.target}",
                            style = MaterialTheme.typography.titleMedium,
                            fontWeight = FontWeight.Bold,
                            modifier = Modifier.padding(horizontal = 6.dp),
                        )
                        FilledIconButton(
                            onClick = { vm.logHabit(h, HabitOp.Plus) },
                            colors = IconButtonDefaults.filledIconButtonColors(containerColor = accent),
                        ) { Icon(Icons.Filled.Add, "Bir artır", tint = Color.White) }
                    }
                    HabitKind.CHECK -> FilledIconButton(
                        onClick = { vm.logHabit(h, if (h.todayDone) HabitOp.Undo else HabitOp.Done) },
                        colors = IconButtonDefaults.filledIconButtonColors(
                            containerColor = if (h.todayDone) accent else MaterialTheme.colorScheme.surfaceVariant,
                        ),
                        modifier = Modifier.size(48.dp),
                    ) {
                        Icon(Icons.Filled.Check, if (h.todayDone) "Geri al" else "Yaptım", tint = if (h.todayDone) Color.White else accent)
                    }
                    HabitKind.BAD -> TextButton(
                        onClick = { vm.logHabit(h, if (h.todayValue > 0u) HabitOp.Unslip else HabitOp.Slip) },
                    ) {
                        Icon(Icons.Filled.Block, null, Modifier.size(18.dp))
                        Text(if (h.todayValue > 0u) " Kaydı sil" else " Bugün kaçırdım")
                    }
                }
            }
            Spacer(Modifier.height(8.dp))
            Box(Modifier.fillMaxWidth().height(6.dp).clip(RoundedCornerShape(3.dp)).background(MaterialTheme.colorScheme.surfaceVariant)) {
                Box(Modifier.fillMaxWidth(frac).height(6.dp).background(accent))
            }
            Spacer(Modifier.height(10.dp))
            Row(verticalAlignment = Alignment.CenterVertically) {
                ScoreBadge(h.score.toInt(), accent)
                Spacer(Modifier.width(12.dp))
                Column(Modifier.weight(1f)) {
                    Text("🔥 ${h.streak} ${if (h.perWeek > 0u) "hafta" else "gün"} · en iyi ${h.bestStreak}", style = MaterialTheme.typography.labelLarge)
                    if (h.perWeek > 0u) {
                        Text("Bu hafta ${h.weekDone}/${h.perWeek}", style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                    if (h.freezesUsed > 0u) {
                        Text("Bu ay ${h.freezesUsed} dondurma kullanıldı", style = MaterialTheme.typography.labelSmall, color = Color(0xFF0288D1))
                    }
                }
                HeatMap(weekAligned(h.history), accent, cell = 9.dp, gap = 2.dp)
            }
        }
    }
}

private fun subtitle(h: HabitView): String = when (h.kind) {
    HabitKind.BAD -> "Kötü alışkanlık · kaçırmadığın günler sayılır"
    HabitKind.COUNT -> if (h.perWeek > 0u) "Günde ${h.target} · haftada ${h.perWeek} gün" else "Günde ${h.target}"
    HabitKind.CHECK -> if (h.perWeek > 0u) "Haftada ${h.perWeek} gün" else "Her gün"
}

@Composable
private fun ScoreBadge(score: Int, color: Color) {
    Box(
        Modifier.size(46.dp).clip(CircleShape).background(color.copy(alpha = 0.14f)),
        contentAlignment = Alignment.Center,
    ) {
        Column(horizontalAlignment = Alignment.CenterHorizontally) {
            Text("$score", fontWeight = FontWeight.Bold, color = color)
            Text("puan", style = MaterialTheme.typography.labelSmall, color = color)
        }
    }
}

/** Add or edit a habit; [h] null adds. */
@Composable
fun HabitDialog(vm: MainViewModel, h: HabitView?, onClose: () -> Unit) {
    var name by remember { mutableStateOf(h?.name ?: "") }
    var kind by remember { mutableStateOf(h?.kind ?: HabitKind.CHECK) }
    var target by remember { mutableStateOf((h?.target ?: 8u).toString()) }
    var weekly by remember { mutableStateOf((h?.perWeek ?: 0u) > 0u) }
    var perWeek by remember { mutableStateOf((h?.perWeek?.takeIf { it > 0u } ?: 3u).toString()) }
    var askArchive by remember { mutableStateOf(false) }
    val t = target.toUIntOrNull()
    val pw = perWeek.toUIntOrNull()
    val ok = name.isNotBlank() && (kind != HabitKind.COUNT || (t != null && t in 1u..999u)) &&
        (!weekly || (pw != null && pw in 1u..7u))

    AlertDialog(
        onDismissRequest = onClose,
        title = { Text(if (h == null) "Yeni alışkanlık" else "Alışkanlığı düzenle") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedTextField(value = name, onValueChange = { name = it }, label = { Text("Ad") }, singleLine = true)
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    FilterChip(kind == HabitKind.CHECK, { kind = HabitKind.CHECK }, { Text("Yap/yapma") })
                    FilterChip(kind == HabitKind.COUNT, { kind = HabitKind.COUNT }, { Text("Sayılı") })
                    FilterChip(kind == HabitKind.BAD, { kind = HabitKind.BAD }, { Text("Bırak") })
                }
                if (kind == HabitKind.COUNT) {
                    OutlinedTextField(
                        value = target, onValueChange = { target = it.filter(Char::isDigit) },
                        label = { Text("Günlük hedef") }, singleLine = true,
                        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                    )
                }
                if (kind != HabitKind.BAD) {
                    Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        FilterChip(!weekly, { weekly = false }, { Text("Her gün") })
                        FilterChip(weekly, { weekly = true }, { Text("Haftada…") })
                    }
                    if (weekly) {
                        OutlinedTextField(
                            value = perWeek, onValueChange = { perWeek = it.filter(Char::isDigit) },
                            label = { Text("Haftada kaç gün (1-7)") }, singleLine = true,
                            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                        )
                    }
                }
                if (h != null) TextButton(onClick = { askArchive = true }) { Text("Arşive kaldır") }
            }
        },
        confirmButton = {
            TextButton(enabled = ok, onClick = {
                vm.saveHabit(
                    h?.id,
                    HabitDraft(
                        name = name.trim(),
                        kind = kind,
                        target = if (kind == HabitKind.COUNT) (t ?: 1u) else 1u,
                        perWeek = if (weekly && kind != HabitKind.BAD) (pw ?: 0u) else 0u,
                    ),
                )
                onClose()
            }) { Text("Kaydet") }
        },
        dismissButton = { TextButton(onClick = onClose) { Text("Vazgeç") } },
    )

    if (askArchive && h != null) {
        AlertDialog(
            onDismissRequest = { askArchive = false },
            title = { Text("${h.name} arşive kaldırılsın mı?") },
            text = { Text("Geçmiş kayıtlar notta kalır, listeden çıkar.") },
            confirmButton = {
                TextButton(onClick = {
                    vm.archiveHabit(h)
                    askArchive = false
                    onClose()
                }) { Text("Kaldır") }
            },
            dismissButton = { TextButton(onClick = { askArchive = false }) { Text("Vazgeç") } },
        )
    }
}
