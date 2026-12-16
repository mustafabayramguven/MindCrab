package app.mindcrab.ui.calendar

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.EventAvailable
import androidx.compose.material3.Checkbox
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.mindcrab.core.TaskItem
import app.mindcrab.ui.EmptyState
import app.mindcrab.ui.dayTitle
import app.mindcrab.ui.longDate
import java.time.LocalDate

/** "Ajanda": the days of [range] that have tasks, each with its tasks by time. */
@Composable
fun AgendaView(
    range: DateRange,
    today: LocalDate,
    tasksByDate: Map<String, List<TaskItem>>,
    isDone: (TaskItem) -> Boolean,
    onToggle: (TaskItem) -> Unit,
    onTaskClick: (TaskItem) -> Unit,
    modifier: Modifier = Modifier,
) {
    val days = range.days.filter { tasksByDate[it.toString()].orEmpty().isNotEmpty() }
    if (days.isEmpty()) {
        EmptyState(
            icon = Icons.Outlined.EventAvailable,
            title = "Bu aralıkta görev yok",
            body = "Yeni görev eklemek için + düğmesine dokun.",
            modifier = modifier,
        )
        return
    }
    LazyColumn(
        state = rememberLazyListState(),
        modifier = modifier.fillMaxSize(),
        contentPadding = PaddingValues(start = 12.dp, end = 12.dp, top = 8.dp, bottom = 96.dp),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        days.forEach { date ->
            val tasks = tasksByDate[date.toString()].orEmpty()
            item(key = "day-$date") {
                AgendaDateHeader(date = date, today = today)
            }
            items(tasks, key = { "${it.path}:${it.line}" }) { task ->
                AgendaRow(
                    task = task,
                    done = isDone(task),
                    onToggle = { onToggle(task) },
                    onClick = { onTaskClick(task) },
                )
            }
        }
    }
}

@Composable
private fun AgendaDateHeader(date: LocalDate, today: LocalDate) {
    val isToday = date == today
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(top = 12.dp, bottom = 2.dp, start = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        DateCircle(day = date.dayOfMonth, isToday = isToday)
        Spacer(Modifier.width(10.dp))
        Column {
            Text(
                text = dayTitle(date, today),
                style = MaterialTheme.typography.titleSmall,
                color = if (isToday) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurface,
            )
            Text(
                text = longDate(date) + if (date.year != today.year) " ${date.year}" else "",
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}

@Composable
private fun AgendaRow(task: TaskItem, done: Boolean, onToggle: () -> Unit, onClick: () -> Unit) {
    val start = parseMinutes(task.time)
    val end = parseMinutes(task.end)?.takeIf { start != null && it > start }
    Surface(
        shape = RoundedCornerShape(16.dp),
        color = MaterialTheme.colorScheme.surfaceContainerLow,
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(16.dp))
            .clickable(onClick = onClick),
    ) {
        Row(
            modifier = Modifier.padding(start = 12.dp, end = 4.dp, top = 4.dp, bottom = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Column(Modifier.width(52.dp)) {
                if (start == null) {
                    Text(
                        text = "Tüm gün",
                        style = MaterialTheme.typography.labelMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                } else {
                    Text(
                        text = formatMinutes(start),
                        style = MaterialTheme.typography.labelLarge,
                        fontWeight = FontWeight.SemiBold,
                    )
                    if (end != null) {
                        Text(
                            text = formatMinutes(end),
                            style = MaterialTheme.typography.labelMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
            }
            Box(
                Modifier
                    .size(8.dp)
                    .clip(CircleShape)
                    .background(priorityColor(task.priority)),
            )
            Checkbox(checked = done, onCheckedChange = { onToggle() })
            Column(Modifier.weight(1f).padding(end = 8.dp)) {
                Text(
                    text = task.text.ifBlank { "(boş görev)" },
                    style = MaterialTheme.typography.bodyLarge,
                    color = if (done) MaterialTheme.colorScheme.onSurfaceVariant else MaterialTheme.colorScheme.onSurface,
                    textDecoration = if (done) TextDecoration.LineThrough else null,
                    maxLines = 3,
                    overflow = TextOverflow.Ellipsis,
                )
                val details = listOfNotNull(
                    task.noteTitle.takeIf { it.isNotBlank() },
                    if (task.subtasksTotal > 0u) "${task.subtasksDone}/${task.subtasksTotal} alt görev" else null,
                    if (task.priority != 0) priorityLabel(task.priority) + " öncelik" else null,
                ).joinToString(" · ")
                if (details.isNotEmpty()) {
                    Text(
                        text = details,
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        }
    }
}
