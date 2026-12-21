package app.daycrab

import android.content.Context
import java.time.LocalTime

/** Small settings kept on the device. */
object Prefs {
    private const val FILE = "daycrab"

    private fun sp(c: Context) = c.applicationContext.getSharedPreferences(FILE, Context.MODE_PRIVATE)

    fun morningOn(c: Context) = sp(c).getBoolean("morning_on", true)
    fun eveningOn(c: Context) = sp(c).getBoolean("evening_on", true)
    fun morningTime(c: Context): LocalTime = parse(sp(c).getString("morning_at", null), LocalTime.of(8, 0))
    fun eveningTime(c: Context): LocalTime = parse(sp(c).getString("evening_at", null), LocalTime.of(21, 30))

    fun setMorning(c: Context, on: Boolean, at: LocalTime) =
        sp(c).edit().putBoolean("morning_on", on).putString("morning_at", at.toString()).apply()

    fun setEvening(c: Context, on: Boolean, at: LocalTime) =
        sp(c).edit().putBoolean("evening_on", on).putString("evening_at", at.toString()).apply()

    /** The milestone already celebrated on [day], so it shows once. */
    fun celebrated(c: Context, day: String, milestone: UInt): Boolean =
        sp(c).getString("celebrated", "") == "$day:$milestone"

    fun markCelebrated(c: Context, day: String, milestone: UInt) =
        sp(c).edit().putString("celebrated", "$day:$milestone").apply()

    /** Big tasks folded in the Today widget. */
    fun folded(c: Context): Set<String> = sp(c).getStringSet("folded", emptySet()) ?: emptySet()

    fun toggleFolded(c: Context, key: String) {
        val now = folded(c).toMutableSet()
        if (!now.add(key)) now.remove(key)
        sp(c).edit().putStringSet("folded", now).apply()
    }

    /** The big task each Big task widget shows: "path\nline\ntext". */
    fun bigTask(c: Context, widgetId: Int): Triple<String, UInt, String>? {
        val v = sp(c).getString("big_$widgetId", null) ?: return null
        val p = v.split('\n', limit = 3)
        if (p.size < 3) return null
        return Triple(p[0], p[1].toUIntOrNull() ?: return null, p[2])
    }

    fun setBigTask(c: Context, widgetId: Int, path: String, line: UInt, text: String) =
        sp(c).edit().putString("big_$widgetId", "$path\n$line\n$text").apply()

    fun dropWidget(c: Context, widgetId: Int) = sp(c).edit().remove("big_$widgetId").apply()

    private fun parse(s: String?, fallback: LocalTime): LocalTime =
        try { if (s == null) fallback else LocalTime.parse(s) } catch (e: Exception) { fallback }
}
