package app.daycrab.ui

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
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
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.AddTask
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.ExpandLess
import androidx.compose.material.icons.filled.ExpandMore
import androidx.compose.material.icons.filled.Repeat
import androidx.compose.material.icons.filled.Schedule
import androidx.compose.material.icons.filled.Sync
import androidx.compose.material3.AssistChip
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.daycrab.rowKey
import app.daycrab.key
import app.mindcrab.core.SmartList
import app.mindcrab.core.TaskItem

val listNames = listOf(
    SmartList.TODAY to "Bugün",
    SmartList.TOMORROW to "Yarın",
    SmartList.WEEK to "Bu hafta",
    SmartList.OVERDUE to "Gecikenler",
    SmartList.UPCOMING to "Sonra",
    SmartList.SOMEDAY to "Tarihsiz",
)

@OptIn(ExperimentalFoundationApi::class)
@Composable
fun TodayScreen(vm: MainViewModel, onEdit: (TaskItem) -> Unit, padding: PaddingValues) {
    val open = vm.items.filter { !it.done }
    val done = vm.items.filter { it.done }
    var showDone by rememberSaveable { mutableStateOf(false) }

    LazyColumn(
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(
            top = padding.calculateTopPadding() + 8.dp,
            bottom = padding.calculateBottomPadding() + 96.dp,
        ),
    ) {
        item(key = "header") { Header(vm) }

        if (vm.list == SmartList.TODAY && vm.overdueCount > 0) {
            item(key = "carry") {
                Card(
                    colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.secondaryContainer),
                    modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 6.dp).animateItem(),
                ) {
                    Row(Modifier.padding(start = 16.dp, end = 8.dp, top = 6.dp, bottom = 6.dp), verticalAlignment = Alignment.CenterVertically) {
                        Text(
                            "Geçmişten ${vm.overdueCount} görev kaldı",
                            style = MaterialTheme.typography.bodyMedium,
                            modifier = Modifier.weight(1f),
                        )
                        TextButton(onClick = { vm.carryOver() }) { Text("Bugüne taşı") }
                    }
                }
            }
        }

        item(key = "lists") {
            LazyRow(
                contentPadding = PaddingValues(horizontal = 16.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                items(listNames, key = { it.first.name }) { (l, name) ->
                    FilterChip(selected = vm.list == l, onClick = { vm.pickList(l) }, label = { Text(name) })
                }
            }
        }
        if (vm.tags.isNotEmpty()) {
            item(key = "tags") {
                LazyRow(
                    contentPadding = PaddingValues(horizontal = 16.dp),
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    items(vm.tags.filter { it.open > 0u || it.tag == vm.tag }, key = { it.tag }) { t ->
                        FilterChip(
                            selected = vm.tag == t.tag,
                            onClick = { vm.pickTag(t.tag) },
                            label = { Text("#${t.tag} ${t.open}") },
                        )
                    }
                }
            }
        }

        if (vm.items.isEmpty()) {
            item(key = "empty") { Empty(vm.list) }
        }

        items(open, key = { it.rowKey() }) { t ->
            Column(Modifier.animateItem()) {
                TaskBlock(vm, t, onEdit)
            }
        }

        if (done.isNotEmpty()) {
            item(key = "done-head") {
                TextButton(
                    onClick = { showDone = !showDone },
                    modifier = Modifier.padding(horizontal = 8.dp).animateItem(),
                ) {
                    Text("Tamamlananlar (${done.size})")
                    Icon(if (showDone) Icons.Filled.ExpandLess else Icons.Filled.ExpandMore, null)
                }
            }
            if (showDone) {
                items(done, key = { it.rowKey() }) { t ->
                    Column(Modifier.animateItem()) { TaskBlock(vm, t, onEdit) }
                }
            }
        }
    }
}

@Composable
private fun Header(vm: MainViewModel) {
    val c = vm.chain
    val todays = vm.items
    Row(
        Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (c != null) CrabFace(c.mood, 56.dp)
        Spacer(Modifier.width(12.dp))
        Column(Modifier.weight(1f)) {
            Text(
                listNames.firstOrNull { it.first == vm.list }?.second ?: "Bugün",
                style = MaterialTheme.typography.headlineSmall,
                fontWeight = FontWeight.Bold,
            )
            if (c != null) {
                val flame by animateColorAsState(
                    if (c.todayActive) ChainFire else MaterialTheme.colorScheme.onSurfaceVariant,
                    tween(400), label = "flame",
                )
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(
                        if (c.streak > 0u) "🔥 ${c.streak} gün zincir" else "Zinciri bugün başlat",
                        color = flame,
                        style = MaterialTheme.typography.bodyMedium,
                        fontWeight = FontWeight.SemiBold,
                    )
                    Spacer(Modifier.width(8.dp))
                    FreezeDots(left = c.freezesLeft.toInt(), used = c.freezesUsed.toInt())
                }
                val next = c.nextMilestone
                if (next != null && c.streak > 0u) {
                    Text(
                        "${next - c.streak} gün sonra ${next}. gün rozeti",
                        style = MaterialTheme.typography.labelSmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
        }
        IconButton(onClick = { vm.syncNow() }, enabled = !vm.syncing) {
            Icon(Icons.Filled.Sync, "Senkron", modifier = Modifier.alpha(if (vm.syncing) 0.4f else 1f))
        }
        ProgressRing(todays.count { it.done }, todays.size, 52.dp)
    }
}

@Composable
fun FreezeDots(left: Int, used: Int) {
    Row(horizontalArrangement = Arrangement.spacedBy(3.dp)) {
        repeat(left + used) { i ->
            val on = i < left
            Box(
                Modifier.size(8.dp).clip(CircleShape)
                    .background(if (on) Color(0xFF4FC3F7) else MaterialTheme.colorScheme.surfaceVariant),
            )
        }
    }
}

@Composable
private fun Empty(list: SmartList) {
    Column(Modifier.fillMaxWidth().padding(32.dp), horizontalAlignment = Alignment.CenterHorizontally) {
        Text(
            when (list) {
                SmartList.TODAY -> "Bugün boş. Aşağıdaki + ile ekle."
                SmartList.OVERDUE -> "Geciken görev yok."
                else -> "Burada görev yok."
            },
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}

/** A task with its subtasks; the whole row ticks, the arrow folds, a long press edits. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun TaskBlock(vm: MainViewModel, t: TaskItem, onEdit: (TaskItem) -> Unit) {
    val id = t.path + "#" + t.line
    val subs = vm.subtasks[id].orEmpty()
    val hasSubs = t.subtasksTotal > 0u
    val open = id in vm.expanded
    Card(
        modifier = Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 4.dp),
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow),
        shape = RoundedCornerShape(16.dp),
    ) {
        TaskLine(
            t = t,
            depth = 0,
            onTick = { vm.setDone(t, !t.done) },
            onLong = { onEdit(t) },
            trailing = {
                if (hasSubs) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(
                            "${t.subtasksDone}/${t.subtasksTotal}",
                            style = MaterialTheme.typography.labelMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        IconButton(onClick = { vm.toggleExpanded(id) }) {
                            Icon(if (open) Icons.Filled.ExpandLess else Icons.Filled.ExpandMore, "Alt görevler")
                        }
                    }
                } else {
                    IconButton(onClick = { vm.toggleExpanded(id) }) {
                        Icon(Icons.Filled.AddTask, "Alt görev ekle", tint = MaterialTheme.colorScheme.outline)
                    }
                }
            },
        )
        if (hasSubs) {
            val frac by animateFloatAsState(
                if (t.subtasksTotal == 0u) 0f else t.subtasksDone.toFloat() / t.subtasksTotal.toFloat(),
                tween(500), label = "subs",
            )
            Box(Modifier.fillMaxWidth().padding(horizontal = 16.dp).height(3.dp).clip(RoundedCornerShape(2.dp)).background(MaterialTheme.colorScheme.surfaceVariant)) {
                Box(Modifier.fillMaxWidth(frac).height(3.dp).background(HabitGreen))
            }
        }
        AnimatedVisibility(open, enter = expandVertically() + fadeIn(), exit = shrinkVertically() + fadeOut()) {
            Column(Modifier.padding(bottom = 6.dp)) {
                subs.forEach { s ->
                    TaskLine(
                        t = s,
                        depth = s.depth.toInt().coerceAtLeast(1),
                        onTick = { vm.setDone(s, !s.done) },
                        onLong = { onEdit(s) },
                        trailing = {},
                    )
                }
                AddSubtaskField { vm.addSubtask(t, it) }
            }
        }
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
fun TaskLine(
    t: TaskItem,
    depth: Int,
    onTick: () -> Unit,
    onLong: (() -> Unit)?,
    trailing: @Composable () -> Unit,
) {
    val color = priorityColor(t.priority) ?: MaterialTheme.colorScheme.primary
    val fade by animateFloatAsState(if (t.done) 0.5f else 1f, tween(250), label = "fade")
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .heightIn(min = 52.dp)
            .combinedClickable(onClick = onTick, onLongClick = onLong)
            .padding(start = 12.dp + 22.dp * depth, end = 4.dp, top = 6.dp, bottom = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        CheckCircle(t.done, color, if (depth == 0) 26.dp else 22.dp)
        Spacer(Modifier.width(12.dp))
        Column(Modifier.weight(1f).alpha(fade)) {
            Text(
                t.title.ifBlank { t.text },
                style = if (depth == 0) MaterialTheme.typography.bodyLarge else MaterialTheme.typography.bodyMedium,
                textDecoration = if (t.done) TextDecoration.LineThrough else null,
                maxLines = 3,
                overflow = TextOverflow.Ellipsis,
            )
            val meta = t.time != null || t.recur != null || t.tags.isNotEmpty()
            if (meta && depth == 0) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    t.time?.let { tm ->
                        Icon(Icons.Filled.Schedule, null, Modifier.size(14.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
                        Text(
                            if (t.end != null) "$tm–${t.end}" else tm,
                            style = MaterialTheme.typography.labelMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                    if (t.recur != null) {
                        Icon(Icons.Filled.Repeat, null, Modifier.size(14.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                    t.tags.take(3).forEach { TagPill(it) }
                }
            }
        }
        trailing()
    }
}

@Composable
private fun AddSubtaskField(onAdd: (String) -> Unit) {
    var text by remember { mutableStateOf("") }
    Row(Modifier.fillMaxWidth().padding(start = 46.dp, end = 12.dp), verticalAlignment = Alignment.CenterVertically) {
        OutlinedTextField(
            value = text,
            onValueChange = { text = it },
            placeholder = { Text("Alt görev ekle") },
            singleLine = true,
            modifier = Modifier.weight(1f),
            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
            keyboardActions = KeyboardActions(onDone = {
                onAdd(text)
                text = ""
            }),
        )
        IconButton(onClick = {
            onAdd(text)
            text = ""
        }, enabled = text.isNotBlank()) { Icon(Icons.Filled.Add, "Ekle") }
    }
}

@Composable
fun SmallBadge(text: String, color: Color) {
    Surface(color = color.copy(alpha = 0.15f), shape = RoundedCornerShape(50)) {
        Text(text, color = color, style = MaterialTheme.typography.labelSmall, modifier = Modifier.padding(horizontal = 8.dp, vertical = 2.dp))
    }
}

@Suppress("unused")
@Composable
private fun Chip(text: String, onClick: () -> Unit) = AssistChip(onClick = onClick, label = { Text(text) })
