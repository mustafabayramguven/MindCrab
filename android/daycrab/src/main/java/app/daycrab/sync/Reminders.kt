package app.daycrab.sync

import android.Manifest
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import androidx.work.CoroutineWorker
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.PeriodicWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import androidx.work.workDataOf
import app.daycrab.Core
import app.daycrab.Prefs
import app.daycrab.R
import app.daycrab.io
import app.daycrab.ui.MainActivity
import app.mindcrab.core.SmartList
import java.time.Duration
import java.time.LocalDate
import java.time.LocalTime
import java.time.ZonedDateTime
import java.util.concurrent.TimeUnit

/** Morning plan and evening summary notifications, each once a day. */
object Reminders {
    const val CHANNEL = "daycrab-day"
    private const val MORNING = "daycrab-morning"
    private const val EVENING = "daycrab-evening"
    const val KIND = "kind"
    const val EXTRA_SCREEN = "screen"

    fun createChannel(context: Context) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return
        val ch = NotificationChannel(CHANNEL, "Sabah planı ve akşam özeti", NotificationManager.IMPORTANCE_DEFAULT)
        ch.description = "Güne başlarken plan, gün biterken özet"
        context.getSystemService(NotificationManager::class.java).createNotificationChannel(ch)
    }

    /** [replace] after the times change in the settings. */
    fun schedule(context: Context, replace: Boolean) {
        val wm = WorkManager.getInstance(context.applicationContext)
        val policy = if (replace) ExistingPeriodicWorkPolicy.UPDATE else ExistingPeriodicWorkPolicy.KEEP
        if (Prefs.morningOn(context)) {
            wm.enqueueUniquePeriodicWork(MORNING, policy, request("morning", Prefs.morningTime(context)))
        } else {
            wm.cancelUniqueWork(MORNING)
        }
        if (Prefs.eveningOn(context)) {
            wm.enqueueUniquePeriodicWork(EVENING, policy, request("evening", Prefs.eveningTime(context)))
        } else {
            wm.cancelUniqueWork(EVENING)
        }
    }

    private fun request(kind: String, at: LocalTime) =
        PeriodicWorkRequestBuilder<ReminderWorker>(24, TimeUnit.HOURS)
            .setInitialDelay(untilNext(at), TimeUnit.MILLISECONDS)
            .setInputData(workDataOf(KIND to kind))
            .build()

    private fun untilNext(at: LocalTime): Long {
        val now = ZonedDateTime.now()
        var next = now.toLocalDate().atTime(at).atZone(now.zone)
        if (!next.isAfter(now)) next = next.plusDays(1)
        return Duration.between(now, next).toMillis().coerceAtLeast(0L)
    }

    fun canNotify(context: Context): Boolean =
        Build.VERSION.SDK_INT < 33 ||
            ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) ==
            PackageManager.PERMISSION_GRANTED
}

class ReminderWorker(appContext: Context, params: WorkerParameters) : CoroutineWorker(appContext, params) {
    override suspend fun doWork(): Result {
        val context = applicationContext
        if (!Reminders.canNotify(context)) return Result.success()
        val core = Core.get(context)
        if (!io(false) { core.status().configured }) return Result.success()
        val today = Core.today()
        val kind = inputData.getString(Reminders.KIND) ?: "morning"
        // A run that WorkManager held back past the time is no use any more.
        val now = LocalTime.now()
        val at = if (kind == "morning") Prefs.morningTime(context) else Prefs.eveningTime(context)
        if (Duration.between(at, now).abs().toHours() >= 3) return Result.success()

        val list = io(emptyList()) { core.smartList(SmartList.TODAY, today, null) }
        val overdue = io(emptyList()) { core.smartList(SmartList.OVERDUE, today, null) }
        val chain = io(null) { core.chain(today) }
        val habits = io(emptyList()) { core.habits(today) }
        val open = list.filter { !it.done }
        val title: String
        val text: String
        if (kind == "morning") {
            title = if (open.isEmpty()) "Bugün boş, istersen bir şey ekle" else "Bugün ${open.size} görev seni bekliyor"
            val first = open.firstOrNull { it.time != null }
            text = buildList {
                first?.let { add("İlk: ${it.time} ${it.title}") }
                if (overdue.isNotEmpty()) add("${overdue.size} görev dünden kaldı")
                val h = habits.count { !it.todayDone }
                if (h > 0) add("$h alışkanlık")
                chain?.let { if (it.streak > 0u) add("Zincir ${it.streak} gün") }
            }.joinToString(" · ").ifEmpty { "Planına bakmak için dokun" }
        } else {
            val done = list.count { it.done }
            title = when {
                list.isEmpty() -> "Gün bitiyor"
                done == list.size -> "Bugün hepsini bitirdin 🎉"
                else -> "Bugün $done/${list.size} görev bitti"
            }
            val tomorrow = io(emptyList()) {
                core.smartList(SmartList.TOMORROW, LocalDate.now().toString(), null)
            }
            text = buildList {
                chain?.let {
                    if (it.todayActive) add("Zincir ${it.streak} gün 🔥")
                    else if (it.streak > 0u) add("Zinciri korumak için bir görev yeter")
                }
                if (open.isNotEmpty()) add("${open.size} açık görev yarına taşınabilir")
                if (tomorrow.isNotEmpty()) add("Yarın ${tomorrow.size} görev")
            }.joinToString(" · ").ifEmpty { "Özete bakmak için dokun" }
        }
        val intent = Intent(context, MainActivity::class.java)
            .putExtra(Reminders.EXTRA_SCREEN, if (kind == "morning") "today" else "stats")
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP)
        val pi = PendingIntent.getActivity(
            context, if (kind == "morning") 1 else 2, intent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val n = NotificationCompat.Builder(context, Reminders.CHANNEL)
            .setSmallIcon(R.drawable.ic_notify)
            .setContentTitle(title)
            .setContentText(text)
            .setStyle(NotificationCompat.BigTextStyle().bigText(text))
            .setContentIntent(pi)
            .setAutoCancel(true)
            .build()
        try {
            NotificationManagerCompat.from(context).notify(if (kind == "morning") 1 else 2, n)
        } catch (e: SecurityException) {
            // Permission taken back meanwhile.
        }
        return Result.success()
    }
}
