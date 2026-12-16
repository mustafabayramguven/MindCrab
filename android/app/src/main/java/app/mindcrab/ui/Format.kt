package app.mindcrab.ui

import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.util.Locale

internal val TR: Locale = Locale.forLanguageTag("tr-TR")

private val weekdayFmt = DateTimeFormatter.ofPattern("EEEE", TR)
private val dayMonthFmt = DateTimeFormatter.ofPattern("d MMMM", TR)
private val shortFmt = DateTimeFormatter.ofPattern("d MMM", TR)
private val shortYearFmt = DateTimeFormatter.ofPattern("d MMM yyyy", TR)
private val timeFmt = DateTimeFormatter.ofPattern("HH:mm", TR)

private fun String.capitalizedTr(): String = replaceFirstChar { it.titlecase(TR) }

/** `YYYY-MM-DD` (or a longer ISO string) to a date; null when it isn't one. */
fun parseDate(iso: String?): LocalDate? =
    iso?.takeIf { it.length >= 10 }?.let { runCatching { LocalDate.parse(it.take(10)) }.getOrNull() }

/** "Salı" */
fun weekdayName(date: LocalDate): String = date.format(weekdayFmt).capitalizedTr()

/** "Bugün", "Yarın" or the weekday name. */
fun dayTitle(date: LocalDate, today: LocalDate): String = when (date) {
    today -> "Bugün"
    today.plusDays(1) -> "Yarın"
    today.minusDays(1) -> "Dün"
    else -> weekdayName(date)
}

/** "16 Aralık" */
fun dayMonth(date: LocalDate): String = date.format(dayMonthFmt)

/** "16 Aralık Salı" */
fun longDate(date: LocalDate): String = "${dayMonth(date)} ${weekdayName(date)}"

/** "14 Ara", or null when [iso] is no date. */
fun shortDate(iso: String?): String? = parseDate(iso)?.format(shortFmt)

/** "Son senkron: bugün 12:00" from epoch seconds. */
fun formatLastSync(epochSeconds: Long?): String {
    if (epochSeconds == null || epochSeconds <= 0L) return "Son senkron: henüz yok"
    return "Son senkron: " + relativeDateTime(Instant.ofEpochSecond(epochSeconds))
}

/** A note's modification time (the server sends milliseconds; seconds also work). */
fun formatModified(mtime: Long): String {
    if (mtime <= 0L) return ""
    val instant = if (mtime > 100_000_000_000L) Instant.ofEpochMilli(mtime) else Instant.ofEpochSecond(mtime)
    return relativeDateTime(instant)
}

private fun relativeDateTime(instant: Instant): String {
    val dt = instant.atZone(ZoneId.systemDefault())
    val date = dt.toLocalDate()
    val today = LocalDate.now()
    val time = dt.format(timeFmt)
    return when {
        date == today -> "bugün $time"
        date == today.minusDays(1) -> "dün $time"
        date.year == today.year -> "${date.format(shortFmt)} $time"
        else -> date.format(shortYearFmt)
    }
}
