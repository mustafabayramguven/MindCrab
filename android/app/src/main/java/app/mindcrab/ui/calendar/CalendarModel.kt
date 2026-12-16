package app.mindcrab.ui.calendar

import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.CalendarViewMonth
import androidx.compose.material.icons.outlined.ViewAgenda
import androidx.compose.material.icons.outlined.ViewColumn
import androidx.compose.material.icons.outlined.ViewDay
import androidx.compose.material.icons.outlined.ViewWeek
import androidx.compose.ui.graphics.vector.ImageVector
import app.mindcrab.core.TaskChange
import app.mindcrab.core.TaskItem
import app.mindcrab.ui.TR
import app.mindcrab.ui.dayMonth
import java.time.DayOfWeek
import java.time.LocalDate
import java.time.format.DateTimeFormatter
import java.time.temporal.TemporalAdjusters
import java.util.Locale

/** How many days "Ajanda" shows from the selected day on. */
const val AGENDA_DAYS = 30

/** Minutes in a day; times are kept as minutes after midnight. */
const val DAY_MINUTES = 24 * 60

enum class CalendarView(val label: String, val icon: ImageVector) {
    Day("Gün", Icons.Outlined.ViewDay),
    ThreeDay("3 gün", Icons.Outlined.ViewColumn),
    Week("Hafta", Icons.Outlined.ViewWeek),
    Month("Ay", Icons.Outlined.CalendarViewMonth),
    Agenda("Ajanda", Icons.Outlined.ViewAgenda),
}

/** Inclusive range of days. */
data class DateRange(val start: LocalDate, val end: LocalDate) {
    val days: List<LocalDate>
        get() = generateSequence(start) { it.plusDays(1) }.takeWhile { !it.isAfter(end) }.toList()

    operator fun contains(date: LocalDate): Boolean = !date.isBefore(start) && !date.isAfter(end)
}

/** The days a view shows around the selected day ([anchor]). Weeks start on Monday. */
fun CalendarView.range(anchor: LocalDate): DateRange = when (this) {
    CalendarView.Day -> DateRange(anchor, anchor)
    CalendarView.ThreeDay -> DateRange(anchor, anchor.plusDays(2))
    CalendarView.Week -> {
        val start = anchor.with(TemporalAdjusters.previousOrSame(DayOfWeek.MONDAY))
        DateRange(start, start.plusDays(6))
    }
    CalendarView.Month -> {
        val start = anchor.withDayOfMonth(1).with(TemporalAdjusters.previousOrSame(DayOfWeek.MONDAY))
        DateRange(start, start.plusDays(41))
    }
    CalendarView.Agenda -> DateRange(anchor, anchor.plusDays(AGENDA_DAYS - 1L))
}

/** The selected day after moving [steps] periods forward (negative: back). */
fun CalendarView.shift(anchor: LocalDate, steps: Int): LocalDate = when (this) {
    CalendarView.Day -> anchor.plusDays(steps.toLong())
    CalendarView.ThreeDay -> anchor.plusDays(3L * steps)
    CalendarView.Week -> anchor.plusWeeks(steps.toLong())
    CalendarView.Month -> anchor.plusMonths(steps.toLong())
    CalendarView.Agenda -> anchor.plusDays(AGENDA_DAYS.toLong() * steps)
}

private val WEEKDAYS_SHORT = listOf("Pzt", "Sal", "Çar", "Per", "Cum", "Cmt", "Paz")

/** Monday-first short weekday names. */
val weekdayInitials: List<String> get() = WEEKDAYS_SHORT

/** "Pzt" */
fun weekdayShort(date: LocalDate): String = WEEKDAYS_SHORT[date.dayOfWeek.value - 1]

private val monthYearFmt = DateTimeFormatter.ofPattern("MMMM yyyy", TR)
private val shortMonthFmt = DateTimeFormatter.ofPattern("MMM", TR)

/** Toolbar title: "Aralık 2026", "16 Aralık", "14–20 Ara", "29 Ara – 4 Oca 2027". */
fun calendarTitle(view: CalendarView, anchor: LocalDate, today: LocalDate): String {
    if (view == CalendarView.Month) {
        return anchor.format(monthYearFmt).replaceFirstChar { it.titlecase(TR) }
    }
    val range = view.range(anchor)
    val otherYear = range.start.year != today.year || range.end.year != today.year
    val year = if (otherYear) " ${range.end.year}" else ""
    if (view == CalendarView.Day) return dayMonth(anchor) + year
    val s = range.start
    val e = range.end
    val startMonth = s.format(shortMonthFmt)
    val endMonth = e.format(shortMonthFmt)
    return if (s.month == e.month && s.year == e.year) {
        "${s.dayOfMonth}–${e.dayOfMonth} $endMonth$year"
    } else {
        "${s.dayOfMonth} $startMonth – ${e.dayOfMonth} $endMonth$year"
    }
}

/** "09:00" or "9.00" to minutes after midnight; null when it isn't a time. */
fun parseMinutes(hhmm: String?): Int? {
    if (hhmm.isNullOrBlank()) return null
    val parts = hhmm.trim().split(':', '.')
    if (parts.size < 2) return null
    val h = parts[0].trim().toIntOrNull() ?: return null
    val m = parts[1].trim().take(2).toIntOrNull() ?: return null
    if (h !in 0..24 || m !in 0..59) return null
    return (h * 60 + m).coerceAtMost(DAY_MINUTES)
}

/** Minutes after midnight to "HH:MM". */
fun formatMinutes(minutes: Int): String {
    val m = minutes.coerceIn(0, DAY_MINUTES - 1)
    return String.format(Locale.ROOT, "%02d:%02d", m / 60, m % 60)
}

/** "09:00 – 10:30", "09:00" or null for an all-day task. */
fun timeRange(task: TaskItem): String? {
    val start = parseMinutes(task.time) ?: return null
    val end = parseMinutes(task.end)
    return if (end != null && end > start) "${formatMinutes(start)} – ${formatMinutes(end)}" else formatMinutes(start)
}

/** The day a task belongs to as `YYYY-MM-DD`. */
fun TaskItem.dayKey(): String = date?.take(10).orEmpty()

fun TaskItem.isTimed(): Boolean = parseMinutes(time) != null

/** Choices in the editor; -2 is only offered when a task already has it. */
val PRIORITY_CHOICES: List<Pair<Int, String>> = listOf(
    0 to "Yok",
    -1 to "Düşük",
    1 to "Orta",
    2 to "Yüksek",
    3 to "En yüksek",
)

fun priorityLabel(priority: Int): String = when {
    priority >= 3 -> "En yüksek"
    priority == 2 -> "Yüksek"
    priority == 1 -> "Orta"
    priority == -1 -> "Düşük"
    priority <= -2 -> "En düşük"
    else -> "Yok"
}

/** A timed task placed in a day column: [col] of [cols] side-by-side columns. */
data class PlacedTask(
    val task: TaskItem,
    val startMin: Int,
    val endMin: Int,
    val col: Int,
    val cols: Int,
)

/**
 * Places a day's timed tasks: a task without an end is 30 minutes long; tasks that
 * overlap (directly or through others) share the width side by side.
 */
fun layoutDay(tasks: List<TaskItem>): List<PlacedTask> {
    data class Ev(val task: TaskItem, val start: Int, val end: Int, val visualEnd: Int)

    val events = tasks.mapNotNull { t ->
        val start = (parseMinutes(t.time) ?: return@mapNotNull null).coerceIn(0, DAY_MINUTES - 15)
        var end = parseMinutes(t.end) ?: (start + 30)
        if (end <= start) end = start + 30
        end = end.coerceAtMost(DAY_MINUTES)
        // Very short tasks are drawn taller than they are; overlap goes by what is drawn.
        Ev(t, start, end, maxOf(end, start + 22))
    }.sortedWith(compareBy<Ev>({ it.start }, { -it.end }))

    val out = ArrayList<PlacedTask>(events.size)
    val cluster = ArrayList<Pair<Ev, Int>>()
    val colEnds = ArrayList<Int>()
    var clusterEnd = -1

    fun flush() {
        val n = colEnds.size.coerceAtLeast(1)
        cluster.forEach { (ev, col) -> out += PlacedTask(ev.task, ev.start, ev.end, col, n) }
        cluster.clear()
        colEnds.clear()
        clusterEnd = -1
    }

    for (ev in events) {
        if (cluster.isNotEmpty() && ev.start >= clusterEnd) flush()
        var col = colEnds.indexOfFirst { it <= ev.start }
        if (col < 0) {
            col = colEnds.size
            colEnds += ev.visualEnd
        } else {
            colEnds[col] = ev.visualEnd
        }
        cluster += ev to col
        clusterEnd = maxOf(clusterEnd, ev.visualEnd)
    }
    flush()
    return out
}

/** What the create/edit dialog asks for. Times in minutes after midnight. */
data class TaskForm(
    val text: String,
    val date: LocalDate,
    val allDay: Boolean,
    val start: Int?,
    val end: Int?,
    val priority: Int,
)

/** What opens the editor: an existing task, or a new one on [date] (at [startHour]). */
data class EditorRequest(
    val task: TaskItem?,
    val date: LocalDate,
    val startHour: Int? = null,
)

/** Only the fields the user changed; "" removes a time. Null when nothing changed. */
fun changeFor(task: TaskItem, form: TaskForm): TaskChange? {
    val oldStart = parseMinutes(task.time)
    val oldEnd = parseMinutes(task.end)
    val newStart = if (form.allDay) null else form.start
    val newEnd = if (form.allDay || newStart == null) null else form.end

    fun timeField(old: Int?, new: Int?): String? = when {
        old == new -> null
        new == null -> ""
        else -> formatMinutes(new)
    }

    val text = form.text.trim().takeIf { it.isNotEmpty() && it != task.text }
    val date = form.date.toString().takeIf { it != task.dayKey() }
    val start = timeField(oldStart, newStart)
    var end = timeField(oldEnd, newEnd)
    // A new start keeps the old end only if the user kept it; write it again so the
    // core rewrites the whole range in one go.
    if (start != null && start.isNotEmpty() && end == null && newEnd != null) end = formatMinutes(newEnd)
    val priority = form.priority.takeIf { it != task.priority }

    if (text == null && date == null && start == null && end == null && priority == null) return null
    return TaskChange(
        text = text,
        date = date,
        start = start,
        end = end,
        priority = priority,
        done = null,
    )
}
