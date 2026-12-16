package app.mindcrab.ui.calendar

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Add
import androidx.compose.material.icons.outlined.Description
import androidx.compose.material.icons.outlined.Event
import androidx.compose.material.icons.outlined.Flag
import androidx.compose.material.icons.outlined.Schedule
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Checkbox
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.dp
import app.mindcrab.core.TaskDraft
import app.mindcrab.core.TaskItem
import app.mindcrab.core.TaskRef
import app.mindcrab.ui.Load
import app.mindcrab.ui.longDate
import app.mindcrab.ui.parseDate
import app.mindcrab.ui.rememberCoreLoad
import app.mindcrab.ui.shortDate
import java.time.LocalDate

private data class SheetData(val task: TaskItem?, val subtasks: List<TaskItem>)

private fun TaskItem.ref() = TaskRef(path = path, line = line, raw = raw)

/**
 * Details of one task: done box, day, time, priority, note, subtasks (tick and add),
 * and Düzenle / Sil / Notu aç. Reloads the task after every change, because its line
 * and raw text change with each edit.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun TaskSheet(
    target: TaskItem,
    actions: CalendarActions,
    isDone: (TaskItem) -> Boolean,
    onToggle: (TaskItem) -> Unit,
    onMessage: (String) -> Unit,
    onDismiss: () -> Unit,
    onEdit: (TaskItem) -> Unit,
    onOpenNote: (String) -> Unit,
) {
    val load by rememberCoreLoad("calendar-task:${target.path}:${target.line}") { core ->
        val found = core.taskAt(target.path, target.line)?.takeIf { it.text == target.text }
            ?: core.findTask(target.path, target.text, target.line)
        SheetData(found, if (found != null) core.subtasks(found.path, found.line) else emptyList())
    }
    val ready = load as? Load.Ready<SheetData>
    val task: TaskItem? = if (ready != null) ready.value.task else target
    val subtasks: List<TaskItem> = ready?.value?.subtasks.orEmpty()

    var newSubtask by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    var confirmDelete by remember { mutableStateOf(false) }

    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)

    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = sheetState) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .padding(start = 24.dp, end = 24.dp, bottom = 24.dp),
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            if (task == null) {
                Text(
                    text = "Bu görev artık yok; silinmiş ya da değiştirilmiş olabilir.",
                    style = MaterialTheme.typography.bodyLarge,
                )
                TextButton(onClick = onDismiss) { Text("Kapat") }
                return@Column
            }
            val done = isDone(task)

            // Title with the done box.
            Row(verticalAlignment = Alignment.CenterVertically) {
                Checkbox(checked = done, onCheckedChange = { onToggle(task) })
                Spacer(Modifier.width(4.dp))
                Text(
                    text = task.text.ifBlank { "(boş görev)" },
                    style = MaterialTheme.typography.titleLarge,
                    color = if (done) MaterialTheme.colorScheme.onSurfaceVariant else MaterialTheme.colorScheme.onSurface,
                    textDecoration = if (done) TextDecoration.LineThrough else null,
                )
            }
            Spacer(Modifier.height(4.dp))

            val date = parseDate(task.date)
            if (date != null) {
                val year = if (date.year != LocalDate.now().year) " ${date.year}" else ""
                InfoRow(Icons.Outlined.Event, longDate(date) + year)
            }
            InfoRow(Icons.Outlined.Schedule, timeRange(task) ?: "Tüm gün")
            if (task.priority != 0) {
                InfoRow(Icons.Outlined.Flag, priorityLabel(task.priority) + " öncelik", tint = priorityColor(task.priority))
            }
            if (task.noteTitle.isNotBlank()) {
                InfoRow(
                    icon = Icons.Outlined.Description,
                    text = task.noteTitle,
                    onClick = {
                        onDismiss()
                        onOpenNote(task.path)
                    },
                )
            }

            Spacer(Modifier.height(8.dp))
            HorizontalDivider()
            Spacer(Modifier.height(8.dp))

            // Subtasks: progress counts direct children, the list shows every depth.
            val children = subtasks.filter { it.parentLine == task.line }
            val total = if (ready != null) children.size else task.subtasksTotal.toInt()
            val doneCount = if (ready != null) children.count { isDone(it) } else task.subtasksDone.toInt()
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(
                    text = "Alt görevler",
                    style = MaterialTheme.typography.titleSmall,
                    color = MaterialTheme.colorScheme.primary,
                    modifier = Modifier.weight(1f),
                )
                if (total > 0) {
                    Text(
                        text = "$doneCount/$total",
                        style = MaterialTheme.typography.labelLarge,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
            if (total > 0) {
                LinearProgressIndicator(
                    progress = { doneCount.toFloat() / total },
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(vertical = 4.dp)
                        .height(6.dp),
                    strokeCap = StrokeCap.Round,
                )
            }
            subtasks.forEach { sub ->
                key(sub.path, sub.line) {
                    SubtaskRow(
                        sub = sub,
                        parent = task,
                        done = isDone(sub),
                        onToggle = { onToggle(sub) },
                    )
                }
            }

            fun addSubtask() {
                val text = newSubtask.trim()
                if (text.isEmpty() || busy) return
                busy = true
                error = null
                val parent = task.ref()
                actions.run(
                    block = { it.addSubtask(parent, TaskDraft(text = text, date = null, start = null, end = null, priority = 0)) },
                ) { outcome ->
                    busy = false
                    when (outcome) {
                        is EditOutcome.Done -> {
                            newSubtask = ""
                            outcome.message()?.let(onMessage)
                        }
                        EditOutcome.Conflict -> {
                            error = outcome.message()
                        }
                        is EditOutcome.Failed -> {
                            error = outcome.message
                        }
                    }
                }
            }

            OutlinedTextField(
                value = newSubtask,
                onValueChange = { newSubtask = it },
                label = { Text("Alt görev ekle") },
                singleLine = true,
                enabled = !busy,
                keyboardOptions = KeyboardOptions(
                    capitalization = KeyboardCapitalization.Sentences,
                    imeAction = ImeAction.Done,
                ),
                keyboardActions = KeyboardActions(onDone = { addSubtask() }),
                trailingIcon = {
                    IconButton(onClick = { addSubtask() }, enabled = newSubtask.isNotBlank() && !busy) {
                        Icon(Icons.Outlined.Add, contentDescription = "Ekle")
                    }
                },
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(top = 4.dp),
            )

            val shownError = error
            if (shownError != null) {
                Text(
                    text = shownError,
                    color = MaterialTheme.colorScheme.error,
                    style = MaterialTheme.typography.bodyMedium,
                )
            }

            Spacer(Modifier.height(12.dp))
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                OutlinedButton(onClick = { onEdit(task) }, enabled = !busy) { Text("Düzenle") }
                OutlinedButton(
                    onClick = {
                        onDismiss()
                        onOpenNote(task.path)
                    },
                ) { Text("Notu aç") }
                Spacer(Modifier.weight(1f))
                TextButton(
                    onClick = { confirmDelete = true },
                    enabled = !busy,
                    colors = ButtonDefaults.textButtonColors(contentColor = MaterialTheme.colorScheme.error),
                ) { Text("Sil") }
            }
        }
    }

    if (confirmDelete && task != null) {
        val subCount = maxOf(subtasks.size, task.subtasksTotal.toInt())
        val hasSubtasks = subCount > 0
        fun delete(withSubtasks: Boolean) {
            busy = true
            error = null
            val ref = task.ref()
            actions.run(block = { it.deleteTask(ref, withSubtasks) }) { outcome ->
                busy = false
                confirmDelete = false
                when (outcome) {
                    is EditOutcome.Done, EditOutcome.Conflict -> {
                        outcome.message()?.let(onMessage)
                        onDismiss()
                    }
                    is EditOutcome.Failed -> {
                        error = outcome.message
                    }
                }
            }
        }
        AlertDialog(
            onDismissRequest = { if (!busy) confirmDelete = false },
            title = { Text("Görev silinsin mi?") },
            text = {
                Text(
                    if (hasSubtasks) {
                        "“${task.text}” görevinin $subCount alt görevi var. Alt görevler de silinsin mi?"
                    } else {
                        "“${task.text}” notundan kaldırılacak."
                    },
                )
            },
            confirmButton = {
                TextButton(
                    onClick = { delete(withSubtasks = hasSubtasks) },
                    enabled = !busy,
                    colors = ButtonDefaults.textButtonColors(contentColor = MaterialTheme.colorScheme.error),
                ) { Text(if (hasSubtasks) "Alt görevlerle sil" else "Sil") }
            },
            dismissButton = {
                TextButton(onClick = { confirmDelete = false }, enabled = !busy) { Text("Vazgeç") }
                if (hasSubtasks) {
                    TextButton(onClick = { delete(withSubtasks = false) }, enabled = !busy) {
                        Text("Yalnız görevi sil")
                    }
                }
            },
        )
    }
}

@Composable
private fun InfoRow(
    icon: ImageVector,
    text: String,
    tint: Color = MaterialTheme.colorScheme.onSurfaceVariant,
    onClick: (() -> Unit)? = null,
) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(12.dp))
            .then(if (onClick != null) Modifier.clickable(onClick = onClick) else Modifier)
            .padding(horizontal = 12.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(icon, contentDescription = null, tint = tint, modifier = Modifier.size(20.dp))
        Spacer(Modifier.width(16.dp))
        Text(
            text = text,
            style = MaterialTheme.typography.bodyLarge,
            color = if (onClick != null) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurface,
        )
    }
}

@Composable
private fun SubtaskRow(sub: TaskItem, parent: TaskItem, done: Boolean, onToggle: () -> Unit) {
    val indent = (sub.depth.toInt() - parent.depth.toInt() - 1).coerceIn(0, 6)
    val ownDate = sub.date?.take(10)?.takeIf { it != parent.date?.take(10) }
    val details = listOfNotNull(
        shortDate(ownDate),
        timeRange(sub),
    ).joinToString(" · ")
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(start = (indent * 20).dp)
            .clip(RoundedCornerShape(12.dp))
            .clickable(onClick = onToggle),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Checkbox(checked = done, onCheckedChange = { onToggle() })
        Column(Modifier.weight(1f)) {
            Text(
                text = sub.text.ifBlank { "(boş görev)" },
                style = MaterialTheme.typography.bodyMedium,
                fontWeight = if (sub.subtasksTotal > 0u) FontWeight.Medium else FontWeight.Normal,
                color = if (done) MaterialTheme.colorScheme.onSurfaceVariant else MaterialTheme.colorScheme.onSurface,
                textDecoration = if (done) TextDecoration.LineThrough else null,
            )
            if (details.isNotEmpty()) {
                Text(
                    text = details,
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
    }
}
