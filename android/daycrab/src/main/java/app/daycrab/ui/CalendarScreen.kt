package app.daycrab.ui

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.gestures.detectDragGesturesAfterLongPress
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.KeyboardArrowLeft
import androidx.compose.material.icons.automirrored.filled.KeyboardArrowRight
import androidx.compose.material.icons.filled.Edit
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInParent
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.zIndex
import app.daycrab.rowKey
import app.daycrab.Core
import app.daycrab.key
import app.mindcrab.core.TaskItem
import java.time.DayOfWeek
import java.time.LocalDate
import java.time.LocalTime
import kotlin.math.abs
import kotlin.math.roundToInt

private val MONTHS = listOf(
    "Ocak", "Şubat", "Mart", "Nisan", "Mayıs", "Haziran",
    "Temmuz", "Ağustos", "Eylül", "Ekim", "Kasım", "Aralık",
)
private val WEEKDAYS = listOf("Pzt", "Sal", "Çar", "Per", "Cum", "Cmt", "Paz")
private val HOUR = 64.dp
private const val SNAP = 15

fun minutes(t: String?): Int? {
    if (t == null) return null
    val p = t.split(':')
    if (p.size != 2) return null
    val h = p[0].toIntOrNull() ?: return null
    val m = p[1].toIntOrNull() ?: return null
    return h * 60 + m
}

fun hhmm(min: Int): String {
    val m = min.coerceIn(0, 24 * 60 - 1)
    return "%02d:%02d".format(m / 60, m % 60)
}

/** Day/week/month calendar with an hour column. Long press a block and drag it to move it
 *  (sideways for the day before or after), drag its lower edge to change its length, tap an
 *  empty hour to add a task there. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun CalendarScreen(
    vm: MainViewModel,
    onEdit: (TaskItem) -> Unit,
    onAddAt: (date: String, start: String?, end: String?) -> Unit,
    padding: PaddingValues,
) {
    var month by rememberSaveable { mutableStateOf(false) }
    val day = vm.calDay
    val scroll = rememberScrollState()
    val density = LocalDensity.current
    val hourPx = with(density) { HOUR.toPx() }
    var timelineTop by remember { mutableFloatStateOf(0f) }
    var timelineRootY by remember { mutableFloatStateOf(0f) }

    LaunchedEffect(day, timelineTop) {
        if (timelineTop > 0f) {
            // Today opens an hour before now; at night (before 6) and on other days it opens at 7.
            val h = LocalTime.now().hour
            val nowH = if (day == LocalDate.now() && h >= 6) h - 1 else 7
            scroll.animateScrollTo((timelineTop + nowH * hourPx).roundToInt())
        }
    }

    Column(Modifier.fillMaxSize().padding(top = padding.calculateTopPadding())) {
        Row(Modifier.fillMaxWidth().padding(horizontal = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            IconButton(onClick = { vm.pickDay(if (month) day.minusMonths(1) else day.minusWeeks(1)) }) {
                Icon(Icons.AutoMirrored.Filled.KeyboardArrowLeft, "Önceki")
            }
            Text(
                "${MONTHS[day.monthValue - 1]} ${day.year}",
                style = MaterialTheme.typography.titleLarge,
                fontWeight = FontWeight.Bold,
                modifier = Modifier.weight(1f).clickable { vm.pickDay(LocalDate.now()) },
            )
            FilterChip(selected = !month, onClick = { month = false }, label = { Text("Hafta") })
            Spacer(Modifier.width(6.dp))
            FilterChip(selected = month, onClick = { month = true }, label = { Text("Ay") })
            IconButton(onClick = { vm.pickDay(if (month) day.plusMonths(1) else day.plusWeeks(1)) }) {
                Icon(Icons.AutoMirrored.Filled.KeyboardArrowRight, "Sonraki")
            }
        }

        val counts = vm.monthItems.groupBy { it.date }
        if (month) MonthGrid(day, counts) { vm.pickDay(it) } else WeekStrip(day, counts) { vm.pickDay(it) }
        HorizontalDivider()

        val timed = vm.calItems.filter { it.time != null }
        val untimed = vm.calItems.filter { it.time == null && it.parentLine == null }

        Column(Modifier.fillMaxSize().verticalScroll(scroll).padding(bottom = padding.calculateBottomPadding() + 80.dp)) {
            if (untimed.isNotEmpty()) {
                Text(
                    "Gün boyu · basılı tutup saate sürükle",
                    style = MaterialTheme.typography.labelMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(start = 16.dp, top = 8.dp),
                )
                untimed.forEach { t ->
                    key(t.rowKey()) {
                        UntimedRow(
                            t = t,
                            onTick = { vm.setDone(t, !t.done) },
                            onEdit = { onEdit(t) },
                            onDrop = { rootCenterY ->
                                val y = rootCenterY - timelineRootY
                                if (y >= 0f) {
                                    val start = ((y / hourPx * 60).roundToInt() / SNAP) * SNAP
                                    vm.move(t, day.toString(), hhmm(start), hhmm(start + 60))
                                }
                            },
                        )
                    }
                }
            }

            BoxWithConstraints(
                Modifier
                    .fillMaxWidth()
                    .height(HOUR * 24)
                    .onGloballyPositioned {
                        timelineTop = it.positionInParent().y
                        timelineRootY = it.boundsInRoot().top
                    },
            ) {
                val labelW = 52.dp
                val areaW = maxWidth - labelW - 8.dp
                // hour lines and labels; a tap on an empty hour adds a task there
                Column(
                    Modifier.fillMaxSize().pointerInput(day) {
                        detectTapGestures { pos ->
                            val h = (pos.y / hourPx).toInt().coerceIn(0, 23)
                            onAddAt(day.toString(), hhmm(h * 60), hhmm(h * 60 + 60))
                        }
                    },
                ) {
                    repeat(24) { h ->
                        Row(Modifier.height(HOUR).fillMaxWidth()) {
                            Text(
                                "%02d:00".format(h),
                                style = MaterialTheme.typography.labelSmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                modifier = Modifier.width(labelW).padding(start = 8.dp),
                            )
                            HorizontalDivider(Modifier.padding(top = 6.dp), color = MaterialTheme.colorScheme.outlineVariant)
                        }
                    }
                }

                if (day == LocalDate.now()) {
                    val now = LocalTime.now()
                    val y = HOUR * ((now.hour * 60 + now.minute) / 60f)
                    Box(
                        Modifier.offset(x = labelW, y = y).width(areaW).height(2.dp)
                            .background(MaterialTheme.colorScheme.error),
                    )
                }

                val lanes = layoutLanes(timed)
                val laneCount = (lanes.values.maxOrNull() ?: 0) + 1
                timed.forEach { t ->
                    key(t.rowKey()) {
                        TimedBlock(
                            t = t,
                            hourPx = hourPx,
                            left = labelW + (areaW / laneCount) * (lanes[t.rowKey()] ?: 0),
                            width = areaW / laneCount,
                            dayWidthPx = with(density) { areaW.toPx() },
                            onTick = { vm.setDone(t, !t.done) },
                            onEdit = { onEdit(t) },
                            onMove = { start, dur, shift ->
                                val d = day.plusDays(shift.toLong()).toString()
                                vm.move(t, d, hhmm(start), hhmm(start + dur))
                            },
                            onResize = { end -> vm.move(t, day.toString(), t.time, hhmm(end)) },
                        )
                    }
                }
            }
        }
    }
}

/** Side-by-side lanes for blocks that overlap. */
private fun layoutLanes(items: List<TaskItem>): Map<String, Int> {
    val ends = mutableListOf<Int>()
    val out = HashMap<String, Int>()
    items.sortedBy { minutes(it.time) ?: 0 }.forEach { t ->
        val s = minutes(t.time) ?: 0
        val e = minutes(t.end) ?: (s + 60)
        var lane = ends.indexOfFirst { it <= s }
        if (lane < 0) {
            ends.add(e)
            lane = ends.size - 1
        } else {
            ends[lane] = e
        }
        out[t.rowKey()] = lane
    }
    return out
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun TimedBlock(
    t: TaskItem,
    hourPx: Float,
    left: androidx.compose.ui.unit.Dp,
    width: androidx.compose.ui.unit.Dp,
    dayWidthPx: Float,
    onTick: () -> Unit,
    onEdit: () -> Unit,
    onMove: (start: Int, dur: Int, dayShift: Int) -> Unit,
    onResize: (end: Int) -> Unit,
) {
    val start = minutes(t.time) ?: 0
    val end = (minutes(t.end) ?: (start + 60)).coerceAtLeast(start + SNAP)
    val dur = end - start
    val pxMin = hourPx / 60f
    var dx by remember { mutableFloatStateOf(0f) }
    var dy by remember { mutableFloatStateOf(0f) }
    var grow by remember { mutableFloatStateOf(0f) }
    var dragging by remember { mutableStateOf(false) }
    val color = priorityColor(t.priority) ?: t.tags.firstOrNull()?.let { tagColor(it) } ?: MaterialTheme.colorScheme.primary
    val density = LocalDensity.current

    val shownStart = if (dragging) snap(start + dy / pxMin) else start
    val shownEnd = if (grow != 0f) snap(end + grow / pxMin).coerceAtLeast(start + SNAP) else shownStart + dur
    val heightDp = with(density) { ((shownEnd - shownStart) * pxMin).toDp() }

    Surface(
        color = color.copy(alpha = if (t.done) 0.18f else 0.28f),
        shape = RoundedCornerShape(10.dp),
        modifier = Modifier
            .zIndex(if (dragging || grow != 0f) 2f else 1f)
            .offset { IntOffset((with(density) { left.toPx() } + dx).roundToInt(), (start * pxMin + dy).roundToInt()) }
            .width(width - 2.dp)
            .height(heightDp)
            .then(if (dragging) Modifier.shadow(8.dp, RoundedCornerShape(10.dp)) else Modifier)
            .border(1.dp, color.copy(alpha = 0.7f), RoundedCornerShape(10.dp))
            .pointerInput(t.raw, start, end) {
                detectDragGesturesAfterLongPress(
                    onDragStart = { dragging = true },
                    onDragEnd = {
                        val s = snap(start + dy / pxMin).coerceIn(0, 24 * 60 - dur)
                        val shift = when {
                            dx > dayWidthPx * 0.4f -> 1
                            dx < -dayWidthPx * 0.4f -> -1
                            else -> 0
                        }
                        dragging = false
                        dx = 0f
                        dy = 0f
                        if (s != start || shift != 0) onMove(s, dur, shift)
                    },
                    onDragCancel = {
                        dragging = false
                        dx = 0f
                        dy = 0f
                    },
                ) { change, amount ->
                    change.consume()
                    dx += amount.x
                    dy += amount.y
                }
            }
            .combinedClickable(onClick = onEdit, onDoubleClick = onTick),
    ) {
        Box(Modifier.fillMaxSize()) {
            Row(Modifier.padding(6.dp), verticalAlignment = Alignment.Top) {
                Box(Modifier.size(18.dp).clickable(onClick = onTick)) { CheckCircle(t.done, color, 18.dp) }
                Spacer(Modifier.width(6.dp))
                Column {
                    Text(
                        t.title.ifBlank { t.text },
                        style = MaterialTheme.typography.labelLarge,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                        textDecoration = if (t.done) TextDecoration.LineThrough else null,
                    )
                    Text(
                        "${hhmm(shownStart)}–${hhmm(shownEnd)}" + if (dragging && abs(dx) > dayWidthPx * 0.4f) (if (dx > 0) " → yarın" else " → dün") else "",
                        style = MaterialTheme.typography.labelSmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
            // lower edge: drag to change the length
            Box(
                Modifier
                    .align(Alignment.BottomCenter)
                    .fillMaxWidth()
                    .height(14.dp)
                    .pointerInput(t.raw, start, end) {
                        detectVerticalDragGestures(
                            onDragEnd = {
                                val e = snap(end + grow / pxMin).coerceIn(start + SNAP, 24 * 60 - 1)
                                grow = 0f
                                if (e != end) onResize(e)
                            },
                            onDragCancel = { grow = 0f },
                        ) { change, amount ->
                            change.consume()
                            grow += amount
                        }
                    },
                contentAlignment = Alignment.Center,
            ) {
                Box(Modifier.width(28.dp).height(4.dp).clip(RoundedCornerShape(2.dp)).background(color.copy(alpha = 0.8f)))
            }
        }
    }
}

private fun snap(min: Float): Int = ((min / SNAP).roundToInt() * SNAP)

@Composable
private fun UntimedRow(t: TaskItem, onTick: () -> Unit, onEdit: () -> Unit, onDrop: (Float) -> Unit) {
    var dy by remember { mutableFloatStateOf(0f) }
    var top by remember { mutableFloatStateOf(0f) }
    var h by remember { mutableFloatStateOf(0f) }
    var dragging by remember { mutableStateOf(false) }
    Box(
        Modifier
            .zIndex(if (dragging) 3f else 0f)
            .offset { IntOffset(0, dy.roundToInt()) }
            .onGloballyPositioned {
                if (!dragging) {
                    top = it.boundsInRoot().top
                    h = it.size.height.toFloat()
                }
            }
            .then(if (dragging) Modifier.shadow(8.dp, RoundedCornerShape(12.dp)) else Modifier)
            .pointerInput(t.raw) {
                detectDragGesturesAfterLongPress(
                    onDragStart = { dragging = true },
                    onDragEnd = {
                        val center = top + dy + h / 2
                        dragging = false
                        dy = 0f
                        onDrop(center)
                    },
                    onDragCancel = {
                        dragging = false
                        dy = 0f
                    },
                ) { change, amount ->
                    change.consume()
                    dy += amount.y
                }
            },
    ) {
        Surface(color = if (dragging) MaterialTheme.colorScheme.secondaryContainer else Color.Transparent) {
            TaskLine(t = t, depth = 0, onTick = onTick, onLong = null, trailing = {
                androidx.compose.material3.IconButton(onClick = onEdit) {
                    Icon(androidx.compose.material.icons.Icons.Filled.Edit, "Düzenle", tint = MaterialTheme.colorScheme.outline)
                }
            })
        }
    }
}

@Composable
private fun WeekStrip(day: LocalDate, counts: Map<String?, List<TaskItem>>, onPick: (LocalDate) -> Unit) {
    val monday = day.with(DayOfWeek.MONDAY)
    Row(Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 4.dp)) {
        repeat(7) { i ->
            val d = monday.plusDays(i.toLong())
            DayCell(d, day, counts[d.toString()].orEmpty(), Modifier.weight(1f), showName = true) { onPick(d) }
        }
    }
}

@Composable
private fun MonthGrid(day: LocalDate, counts: Map<String?, List<TaskItem>>, onPick: (LocalDate) -> Unit) {
    val first = day.withDayOfMonth(1)
    val start = first.with(DayOfWeek.MONDAY)
    val weeks = ((first.lengthOfMonth() + first.dayOfWeek.value - 1) + 6) / 7
    Column(Modifier.padding(horizontal = 8.dp)) {
        Row {
            WEEKDAYS.forEach {
                Text(
                    it, style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.weight(1f).padding(vertical = 2.dp),
                    textAlign = androidx.compose.ui.text.style.TextAlign.Center,
                )
            }
        }
        repeat(weeks) { w ->
            Row {
                repeat(7) { i ->
                    val d = start.plusDays((w * 7 + i).toLong())
                    DayCell(
                        d, day, counts[d.toString()].orEmpty(),
                        Modifier.weight(1f).aspectRatio(1f),
                        showName = false,
                        faded = d.monthValue != day.monthValue,
                    ) { onPick(d) }
                }
            }
        }
    }
}

@Composable
private fun DayCell(
    d: LocalDate,
    selected: LocalDate,
    items: List<TaskItem>,
    modifier: Modifier,
    showName: Boolean,
    faded: Boolean = false,
    onClick: () -> Unit,
) {
    val isSel = d == selected
    val isToday = d.toString() == Core.today()
    val open = items.count { !it.done }
    val done = items.count { it.done }
    val bg = if (isSel) MaterialTheme.colorScheme.primary else Color.Transparent
    val fg = when {
        isSel -> MaterialTheme.colorScheme.onPrimary
        faded -> MaterialTheme.colorScheme.outline
        else -> MaterialTheme.colorScheme.onSurface
    }
    Column(
        modifier.padding(2.dp).clip(RoundedCornerShape(12.dp)).background(bg).clickable(onClick = onClick).padding(vertical = 4.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.Center,
    ) {
        if (showName) Text(WEEKDAYS[d.dayOfWeek.value - 1], style = MaterialTheme.typography.labelSmall, color = fg)
        Box(
            Modifier.size(28.dp).then(if (isToday && !isSel) Modifier.border(1.5.dp, MaterialTheme.colorScheme.primary, CircleShape) else Modifier),
            contentAlignment = Alignment.Center,
        ) {
            Text("${d.dayOfMonth}", style = MaterialTheme.typography.bodyMedium, fontWeight = if (isToday) FontWeight.Bold else null, color = fg)
        }
        Row(horizontalArrangement = Arrangement.spacedBy(2.dp), modifier = Modifier.height(6.dp)) {
            repeat(minOf(open, 3)) { Box(Modifier.size(5.dp).clip(CircleShape).background(if (isSel) fg else CrabOrange)) }
            if (open == 0 && done > 0) Box(Modifier.size(5.dp).clip(CircleShape).background(if (isSel) fg else HabitGreen))
        }
    }
}
