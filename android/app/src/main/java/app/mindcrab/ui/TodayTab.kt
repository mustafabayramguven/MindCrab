package app.mindcrab.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.TaskAlt
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.unit.dp
import app.mindcrab.Core
import app.mindcrab.core.DayView
import java.time.LocalDate

/** "Bugün": overdue tasks, then today's tasks with checkboxes. */
@Composable
fun TodayTab(vm: MainViewModel, onOpenNote: (String) -> Unit) {
    val today = Core.today()
    val load by rememberCoreLoad("day", today) { it.day(today) }
    when (val s = load) {
        Load.Loading -> LoadingBox()
        is Load.Failed -> ErrorState(s.message)
        is Load.Ready -> TodayContent(s.value, vm, onOpenNote)
    }
}

@Composable
private fun TodayContent(day: DayView, vm: MainViewModel, onOpenNote: (String) -> Unit) {
    val doneCount = day.today.count { vm.isDone(it) }
    LazyColumn(
        state = rememberLazyListState(),
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(start = 16.dp, end = 16.dp, top = 8.dp, bottom = 24.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        item(key = "summary") {
            DaySummaryCard(
                date = parseDate(day.date) ?: LocalDate.now(),
                done = doneCount,
                total = day.today.size,
                overdue = day.overdue.size,
            )
        }
        if (day.overdue.isNotEmpty()) {
            item(key = "overdue-header") {
                SectionHeader(
                    title = "Gecikmiş",
                    count = day.overdue.size,
                    color = MaterialTheme.colorScheme.error,
                )
            }
            item(key = "overdue") {
                TaskGroupCard(day.overdue, vm, onOpenNote, showDate = true)
            }
        }
        item(key = "today-header") {
            SectionHeader(title = "Bugün", count = day.today.size.takeIf { it > 0 })
        }
        if (day.today.isEmpty()) {
            item(key = "today-empty") {
                EmptyState(
                    icon = Icons.Outlined.TaskAlt,
                    title = "Bugün için görev yok",
                    body = "Notlarındaki görevlere tarih ya da saat ekleyince burada görünür.",
                )
            }
        } else {
            item(key = "today") {
                TaskGroupCard(day.today, vm, onOpenNote)
            }
        }
    }
}

@Composable
private fun DaySummaryCard(date: LocalDate, done: Int, total: Int, overdue: Int) {
    val summary = buildString {
        if (total == 0) append("Planlı görev yok") else append("$done / $total tamamlandı")
        if (overdue > 0) append(" · $overdue gecikmiş")
    }
    Card(
        modifier = Modifier.fillMaxWidth(),
        shape = RoundedCornerShape(28.dp),
        colors = CardDefaults.cardColors(
            containerColor = MaterialTheme.colorScheme.primaryContainer,
            contentColor = MaterialTheme.colorScheme.onPrimaryContainer,
        ),
    ) {
        Column(Modifier.padding(20.dp)) {
            Text(longDate(date), style = MaterialTheme.typography.titleLarge)
            Spacer(Modifier.height(4.dp))
            Text(summary, style = MaterialTheme.typography.bodyMedium)
            if (total > 0) {
                Spacer(Modifier.height(16.dp))
                LinearProgressIndicator(
                    progress = { done.toFloat() / total },
                    modifier = Modifier
                        .fillMaxWidth()
                        .height(6.dp),
                    color = MaterialTheme.colorScheme.primary,
                    trackColor = MaterialTheme.colorScheme.primary.copy(alpha = 0.2f),
                    strokeCap = StrokeCap.Round,
                )
            }
        }
    }
}
