package app.mindcrab.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import app.mindcrab.core.TaskItem
import java.time.LocalDate

/** "Takvim": the next 7 days, open tasks grouped by day. */
@Composable
fun CalendarTab(vm: MainViewModel, onOpenNote: (String) -> Unit) {
    val today = LocalDate.now()
    val from = today.toString()
    val to = today.plusDays(6).toString()
    val load by rememberCoreLoad("agenda", from) { it.agenda(from, to, false) }
    when (val s = load) {
        Load.Loading -> LoadingBox()
        is Load.Failed -> ErrorState(s.message)
        is Load.Ready -> {
            val byDay = s.value.groupBy { it.date?.take(10) ?: from }
            val days = (0L..6L).map { today.plusDays(it) }
            LazyColumn(
                state = rememberLazyListState(),
                modifier = Modifier.fillMaxSize(),
                contentPadding = PaddingValues(start = 16.dp, end = 16.dp, top = 8.dp, bottom = 24.dp),
                verticalArrangement = Arrangement.spacedBy(20.dp),
            ) {
                items(days, key = { it.toString() }) { date ->
                    DaySection(
                        date = date,
                        today = today,
                        tasks = byDay[date.toString()].orEmpty(),
                        vm = vm,
                        onOpenNote = onOpenNote,
                    )
                }
            }
        }
    }
}

@Composable
private fun DaySection(
    date: LocalDate,
    today: LocalDate,
    tasks: List<TaskItem>,
    vm: MainViewModel,
    onOpenNote: (String) -> Unit,
) {
    val isToday = date == today
    val title = dayTitle(date, today)
    val subtitle = if (title == weekdayName(date)) dayMonth(date) else longDate(date)
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Surface(
                shape = CircleShape,
                color = if (isToday) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.surfaceContainerHigh,
                contentColor = if (isToday) MaterialTheme.colorScheme.onPrimary else MaterialTheme.colorScheme.onSurface,
                modifier = Modifier.size(44.dp),
            ) {
                Box(contentAlignment = Alignment.Center) {
                    Text(
                        text = date.dayOfMonth.toString(),
                        style = MaterialTheme.typography.titleMedium,
                        fontWeight = FontWeight.SemiBold,
                    )
                }
            }
            Spacer(Modifier.width(12.dp))
            Column(Modifier.weight(1f)) {
                Text(
                    text = title,
                    style = MaterialTheme.typography.titleMedium,
                    color = if (isToday) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurface,
                )
                Text(
                    text = subtitle,
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            if (tasks.isNotEmpty()) {
                Text(
                    text = "${tasks.size} görev",
                    style = MaterialTheme.typography.labelMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
        if (tasks.isEmpty()) {
            Text(
                text = "Planlı görev yok",
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.padding(start = 56.dp),
            )
        } else {
            TaskGroupCard(tasks, vm, onOpenNote)
        }
    }
}
