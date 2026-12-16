package app.mindcrab.ui.calendar

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.State
import androidx.compose.runtime.produceState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.mindcrab.core.TaskItem
import kotlinx.coroutines.delay
import java.time.LocalTime

/** Accent for a priority: a thin stripe or dot, so it stays subtle. */
@Composable
fun priorityColor(priority: Int): Color {
    val scheme = MaterialTheme.colorScheme
    return when {
        priority >= 3 -> scheme.error
        priority == 2 -> scheme.primary
        priority == 1 -> scheme.tertiary
        priority < 0 -> scheme.outline
        else -> scheme.primary.copy(alpha = 0.35f)
    }
}

private data class BlockColors(val container: Color, val content: Color)

@Composable
private fun blockColors(task: TaskItem, done: Boolean): BlockColors {
    val scheme = MaterialTheme.colorScheme
    return when {
        done -> BlockColors(scheme.surfaceContainerHighest, scheme.onSurfaceVariant)
        task.parentLine != null -> BlockColors(scheme.secondaryContainer, scheme.onSecondaryContainer)
        else -> BlockColors(scheme.primaryContainer, scheme.onPrimaryContainer)
    }
}

/** A timed task in the day grid. Its size and position come from [modifier]. */
@Composable
fun TaskBlock(
    task: TaskItem,
    done: Boolean,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    tall: Boolean = true,
) {
    val colors = blockColors(task, done)
    Row(
        modifier = modifier
            .alpha(if (done) 0.7f else 1f)
            .clip(RoundedCornerShape(6.dp))
            .background(colors.container)
            .clickable(onClick = onClick),
    ) {
        Box(
            Modifier
                .width(3.dp)
                .fillMaxHeight()
                .background(priorityColor(task.priority)),
        )
        Column(Modifier.padding(horizontal = 4.dp, vertical = 2.dp)) {
            Text(
                text = task.text.ifBlank { "(boş görev)" },
                style = MaterialTheme.typography.labelMedium,
                fontWeight = FontWeight.SemiBold,
                color = colors.content,
                textDecoration = if (done) TextDecoration.LineThrough else null,
                maxLines = if (tall) 2 else 1,
                overflow = TextOverflow.Ellipsis,
            )
            if (tall) {
                val extra = listOfNotNull(
                    timeRange(task),
                    if (task.subtasksTotal > 0u) "${task.subtasksDone}/${task.subtasksTotal}" else null,
                ).joinToString(" · ")
                if (extra.isNotEmpty()) {
                    Text(
                        text = extra,
                        style = MaterialTheme.typography.labelSmall,
                        color = colors.content.copy(alpha = 0.8f),
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        }
    }
}

/** One-line task chip for the all-day strip and the month grid. */
@Composable
fun TaskChip(
    task: TaskItem,
    done: Boolean,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    showTime: Boolean = false,
) {
    val colors = blockColors(task, done)
    val time = if (showTime) parseMinutes(task.time)?.let { formatMinutes(it) } else null
    Row(
        modifier = modifier
            .fillMaxWidth()
            .alpha(if (done) 0.7f else 1f)
            .clip(RoundedCornerShape(4.dp))
            .background(colors.container)
            .clickable(onClick = onClick)
            .padding(horizontal = 3.dp, vertical = 1.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(
            Modifier
                .size(6.dp)
                .clip(CircleShape)
                .background(priorityColor(task.priority)),
        )
        Spacer(Modifier.width(3.dp))
        Text(
            text = (if (time != null) "$time " else "") + task.text.ifBlank { "(boş görev)" },
            style = MaterialTheme.typography.labelSmall,
            color = colors.content,
            textDecoration = if (done) TextDecoration.LineThrough else null,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

/** The day number in a circle; filled when it is today. */
@Composable
fun DateCircle(
    day: Int,
    isToday: Boolean,
    modifier: Modifier = Modifier,
    dim: Boolean = false,
    small: Boolean = false,
) {
    val scheme = MaterialTheme.colorScheme
    Box(
        modifier = modifier
            .size(if (small) 24.dp else 32.dp)
            .clip(CircleShape)
            .background(if (isToday) scheme.primary else Color.Transparent),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text = day.toString(),
            style = if (small) MaterialTheme.typography.labelMedium else MaterialTheme.typography.titleMedium,
            fontWeight = if (isToday) FontWeight.SemiBold else FontWeight.Normal,
            color = when {
                isToday -> scheme.onPrimary
                dim -> scheme.onSurfaceVariant.copy(alpha = 0.5f)
                else -> scheme.onSurface
            },
        )
    }
}

/** The local time, updated at every full minute. */
@Composable
fun rememberNow(): State<LocalTime> = produceState(initialValue = LocalTime.now()) {
    while (true) {
        val now = LocalTime.now()
        value = now
        delay(((60 - now.second) * 1000L).coerceAtLeast(1000L))
    }
}
