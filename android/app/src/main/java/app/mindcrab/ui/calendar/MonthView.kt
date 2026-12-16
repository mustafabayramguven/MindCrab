package app.mindcrab.ui.calendar

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.key
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import app.mindcrab.core.TaskItem
import java.time.LocalDate

/** 6-week month grid, Monday first. Tapping a day opens it in the day view. */
@Composable
fun MonthView(
    anchor: LocalDate,
    days: List<LocalDate>,
    today: LocalDate,
    tasksByDate: Map<String, List<TaskItem>>,
    isDone: (TaskItem) -> Boolean,
    onDayClick: (LocalDate) -> Unit,
    onTaskClick: (TaskItem) -> Unit,
    modifier: Modifier = Modifier,
) {
    Column(modifier) {
        Row(
            Modifier
                .fillMaxWidth()
                .padding(vertical = 6.dp),
        ) {
            weekdayInitials.forEach { name ->
                Text(
                    text = name,
                    modifier = Modifier.weight(1f),
                    textAlign = TextAlign.Center,
                    style = MaterialTheme.typography.labelMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
        BoxWithConstraints(
            Modifier
                .weight(1f)
                .fillMaxWidth(),
        ) {
            val cellHeight = maxHeight / 6
            // Room under the day number; one chip with its gap is about 20 dp.
            val slots = ((cellHeight - 30.dp) / 20.dp).toInt().coerceIn(1, 4)
            Column(Modifier.fillMaxSize()) {
                days.chunked(7).forEach { week ->
                    Row(
                        Modifier
                            .weight(1f)
                            .fillMaxWidth(),
                    ) {
                        week.forEach { date ->
                            key(date.toString()) {
                                MonthCell(
                                    date = date,
                                    inMonth = date.month == anchor.month && date.year == anchor.year,
                                    isToday = date == today,
                                    tasks = tasksByDate[date.toString()].orEmpty(),
                                    slots = slots,
                                    isDone = isDone,
                                    onClick = { onDayClick(date) },
                                    onTaskClick = onTaskClick,
                                    modifier = Modifier
                                        .weight(1f)
                                        .fillMaxHeight(),
                                )
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun MonthCell(
    date: LocalDate,
    inMonth: Boolean,
    isToday: Boolean,
    tasks: List<TaskItem>,
    slots: Int,
    isDone: (TaskItem) -> Boolean,
    onClick: () -> Unit,
    onTaskClick: (TaskItem) -> Unit,
    modifier: Modifier = Modifier,
) {
    val lineColor = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.7f)
    val todayTint = MaterialTheme.colorScheme.primary.copy(alpha = 0.05f)
    Column(
        modifier = modifier
            .drawBehind {
                if (isToday) drawRect(todayTint)
                val stroke = 1.dp.toPx()
                drawLine(lineColor, Offset(0f, 0f), Offset(size.width, 0f), strokeWidth = stroke)
                drawLine(lineColor, Offset(0f, 0f), Offset(0f, size.height), strokeWidth = stroke)
            }
            .clickable(onClick = onClick)
            .padding(horizontal = 2.dp, vertical = 2.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        DateCircle(day = date.dayOfMonth, isToday = isToday, dim = !inMonth, small = true)
        val overflow = tasks.size > slots
        val shown = if (overflow) tasks.take(slots - 1) else tasks
        shown.forEach { task ->
            key(task.path, task.line) {
                TaskChip(task = task, done = isDone(task), onClick = { onTaskClick(task) })
            }
        }
        if (overflow) {
            Text(
                text = "+${tasks.size - shown.size}",
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                maxLines = 1,
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(start = 4.dp),
            )
        }
    }
}
