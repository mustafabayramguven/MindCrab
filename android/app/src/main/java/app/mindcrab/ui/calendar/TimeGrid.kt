package app.mindcrab.ui.calendar

import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.dp
import app.mindcrab.core.TaskItem
import java.time.LocalDate
import java.time.LocalTime
import java.util.Locale

private val HourHeight = 60.dp
private val GutterWidth = 48.dp
private val MinBlockHeight = 22.dp

/**
 * Day, 3-day and week views: weekday headers, an all-day strip for untimed tasks and a
 * vertically scrolling 24-hour grid with timed tasks as blocks.
 */
@Composable
fun TimeGridView(
    days: List<LocalDate>,
    today: LocalDate,
    tasksByDate: Map<String, List<TaskItem>>,
    isDone: (TaskItem) -> Boolean,
    onTaskClick: (TaskItem) -> Unit,
    onSlotClick: (LocalDate, Int) -> Unit,
    onDayClick: (LocalDate) -> Unit,
    modifier: Modifier = Modifier,
) {
    val now by rememberNow()
    val density = LocalDensity.current
    // Opens around the current hour; afterwards the position is kept (also across days).
    val initialScroll = with(density) { (HourHeight * (now.hour - 1).coerceAtLeast(0)).roundToPx() }
    val gridScroll = rememberScrollState(initialScroll)

    Column(modifier) {
        // Weekday + date headers.
        Row(
            Modifier
                .fillMaxWidth()
                .padding(vertical = 4.dp),
        ) {
            Spacer(Modifier.width(GutterWidth))
            days.forEach { date ->
                DayHeader(
                    date = date,
                    isToday = date == today,
                    modifier = Modifier
                        .weight(1f)
                        .clickable(enabled = days.size > 1) { onDayClick(date) },
                )
            }
        }

        // All-day strip.
        val allDay = days.map { d -> tasksByDate[d.toString()].orEmpty().filter { !it.isTimed() } }
        if (allDay.any { it.isNotEmpty() }) {
            Row(
                Modifier
                    .fillMaxWidth()
                    .heightIn(max = 116.dp)
                    .verticalScroll(rememberScrollState())
                    .padding(bottom = 4.dp),
            ) {
                Box(
                    Modifier
                        .width(GutterWidth)
                        .padding(top = 2.dp, end = 6.dp),
                    contentAlignment = Alignment.TopEnd,
                ) {
                    Text(
                        text = "Tüm gün",
                        style = MaterialTheme.typography.labelSmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        maxLines = 2,
                    )
                }
                allDay.forEach { list ->
                    Column(
                        Modifier
                            .weight(1f)
                            .padding(horizontal = 1.dp),
                        verticalArrangement = Arrangement.spacedBy(2.dp),
                    ) {
                        list.forEach { task ->
                            key(task.path, task.line) {
                                TaskChip(task = task, done = isDone(task), onClick = { onTaskClick(task) })
                            }
                        }
                    }
                }
            }
        }
        HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)

        // The hour grid.
        Box(
            Modifier
                .weight(1f)
                .fillMaxWidth()
                .verticalScroll(gridScroll),
        ) {
            Row(
                Modifier
                    .fillMaxWidth()
                    .height(HourHeight * 24 + 8.dp)
                    .padding(top = 8.dp),
            ) {
                HourGutter(
                    Modifier
                        .width(GutterWidth)
                        .fillMaxHeight(),
                )
                days.forEach { date ->
                    DayColumn(
                        date = date,
                        isToday = date == today,
                        now = now,
                        tasks = tasksByDate[date.toString()].orEmpty(),
                        isDone = isDone,
                        onTaskClick = onTaskClick,
                        onSlotClick = onSlotClick,
                        modifier = Modifier
                            .weight(1f)
                            .fillMaxHeight(),
                    )
                }
            }
        }
    }
}

@Composable
private fun DayHeader(date: LocalDate, isToday: Boolean, modifier: Modifier = Modifier) {
    Column(modifier, horizontalAlignment = Alignment.CenterHorizontally) {
        Text(
            text = weekdayShort(date),
            style = MaterialTheme.typography.labelMedium,
            color = if (isToday) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant,
        )
        DateCircle(day = date.dayOfMonth, isToday = isToday)
    }
}

@Composable
private fun HourGutter(modifier: Modifier = Modifier) {
    Box(modifier) {
        for (h in 1..23) {
            Text(
                text = String.format(Locale.ROOT, "%02d:00", h),
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier
                    .align(Alignment.TopEnd)
                    .offset(y = HourHeight * h - 8.dp)
                    .padding(end = 6.dp),
            )
        }
    }
}

@Composable
private fun DayColumn(
    date: LocalDate,
    isToday: Boolean,
    now: LocalTime,
    tasks: List<TaskItem>,
    isDone: (TaskItem) -> Boolean,
    onTaskClick: (TaskItem) -> Unit,
    onSlotClick: (LocalDate, Int) -> Unit,
    modifier: Modifier = Modifier,
) {
    val lineColor = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.7f)
    val todayTint = MaterialTheme.colorScheme.primary.copy(alpha = 0.05f)
    val placed = remember(tasks) { layoutDay(tasks) }
    val currentOnSlot by rememberUpdatedState(onSlotClick)

    BoxWithConstraints(
        modifier
            .drawBehind {
                if (isToday) drawRect(todayTint)
                val hourPx = HourHeight.toPx()
                val stroke = 1.dp.toPx()
                for (h in 0..24) {
                    val y = h * hourPx
                    drawLine(lineColor, Offset(0f, y), Offset(size.width, y), strokeWidth = stroke)
                }
                drawLine(lineColor, Offset(0f, 0f), Offset(0f, size.height), strokeWidth = stroke)
            }
            .pointerInput(date) {
                detectTapGestures(
                    onTap = { pos ->
                        val hour = (pos.y / HourHeight.toPx()).toInt().coerceIn(0, 23)
                        currentOnSlot(date, hour)
                    },
                )
            },
    ) {
        val columnWidth = maxWidth
        placed.forEach { p ->
            val top = HourHeight * (p.startMin / 60f)
            val height = (HourHeight * ((p.endMin - p.startMin) / 60f)).coerceAtLeast(MinBlockHeight)
            val width = columnWidth / p.cols
            key(p.task.path, p.task.line) {
                TaskBlock(
                    task = p.task,
                    done = isDone(p.task),
                    onClick = { onTaskClick(p.task) },
                    tall = height >= 40.dp,
                    modifier = Modifier
                        .offset(x = width * p.col, y = top)
                        .width(width)
                        .height(height)
                        .padding(start = 1.dp, end = 2.dp, bottom = 1.dp),
                )
            }
        }
        if (isToday) {
            val y = HourHeight * ((now.hour * 60 + now.minute) / 60f)
            NowLine(
                Modifier
                    .offset(y = y - 5.dp)
                    .fillMaxWidth(),
            )
        }
    }
}

@Composable
private fun NowLine(modifier: Modifier = Modifier) {
    val color = MaterialTheme.colorScheme.error
    Box(
        modifier
            .height(10.dp)
            .drawBehind {
                val cy = size.height / 2
                drawLine(color, Offset(0f, cy), Offset(size.width, cy), strokeWidth = 2.dp.toPx())
                drawCircle(color, radius = 5.dp.toPx(), center = Offset(0f, cy))
            },
    )
}

