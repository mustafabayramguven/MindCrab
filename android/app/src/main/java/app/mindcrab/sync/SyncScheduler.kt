package app.mindcrab.sync

import android.content.Context
import android.os.Build
import androidx.work.BackoffPolicy
import androidx.work.Constraints
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.ExistingWorkPolicy
import androidx.work.NetworkType
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.OutOfQuotaPolicy
import androidx.work.PeriodicWorkRequestBuilder
import androidx.work.WorkManager
import java.time.Duration
import java.time.LocalTime
import java.time.ZonedDateTime
import java.util.concurrent.TimeUnit

/**
 * All background work of the app. Nothing here polls:
 *  - one sync a day at about 12:00 local time (needs a network),
 *  - a manual sync when the user asks for one,
 *  - a flush of queued changes once a network is back, only when something is queued,
 *  - a no-network redraw of the widgets just after midnight so "today" rolls over.
 */
object SyncScheduler {
    /** Unique name of the once-a-day sync. */
    const val DAILY_SYNC_WORK = "mindcrab-daily-sync"

    /** Unique name of a manual sync; the UI can observe it with getWorkInfosForUniqueWorkFlow. */
    const val SYNC_NOW_WORK = "mindcrab-sync-now"

    /** Unique name of the "send queued changes when online" work. */
    const val FLUSH_WORK = "mindcrab-flush"

    /** Unique name of the midnight widget redraw. */
    const val MIDNIGHT_WORK = "mindcrab-midnight"

    /** Tag on every sync run (daily and manual). */
    const val TAG_SYNC = "mindcrab-sync"

    private val SYNC_TIME: LocalTime = LocalTime.NOON

    /**
     * Bump when the daily request changes (period, constraints, time): the next start
     * then replaces the queued request with UPDATE, otherwise KEEP leaves it alone.
     */
    private const val DAILY_SCHEDULE_VERSION = 1
    private const val PREFS = "mindcrab_sync"
    private const val KEY_DAILY_VERSION = "daily_schedule_version"

    private fun networkConstraints(): Constraints =
        Constraints.Builder()
            .setRequiredNetworkType(NetworkType.CONNECTED)
            .build()

    /** Keeps the 12:00 daily sync and the midnight widget redraw in place. Safe to call on every start. */
    fun scheduleDaily(context: Context) {
        val app = context.applicationContext
        val prefs = app.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        val needsUpdate = prefs.getInt(KEY_DAILY_VERSION, 0) != DAILY_SCHEDULE_VERSION

        val request = PeriodicWorkRequestBuilder<SyncWorker>(24, TimeUnit.HOURS)
            .setInitialDelay(millisUntilNext(SYNC_TIME), TimeUnit.MILLISECONDS)
            .setConstraints(networkConstraints())
            .setBackoffCriteria(BackoffPolicy.EXPONENTIAL, 15, TimeUnit.MINUTES)
            .addTag(TAG_SYNC)
            .build()

        WorkManager.getInstance(app).enqueueUniquePeriodicWork(
            DAILY_SYNC_WORK,
            if (needsUpdate) ExistingPeriodicWorkPolicy.UPDATE else ExistingPeriodicWorkPolicy.KEEP,
            request,
        )
        if (needsUpdate) prefs.edit().putInt(KEY_DAILY_VERSION, DAILY_SCHEDULE_VERSION).apply()

        scheduleMidnight(app, replace = false)
    }

    /** A sync right now (expedited on Android 12+), or as soon as a network is there. */
    fun syncNow(context: Context) {
        val builder = OneTimeWorkRequestBuilder<SyncWorker>()
            .setConstraints(networkConstraints())
            .setBackoffCriteria(BackoffPolicy.EXPONENTIAL, 30, TimeUnit.SECONDS)
            .addTag(TAG_SYNC)
        // Before Android 12 an expedited worker runs as a foreground service and needs a
        // notification; a plain one-time request starts just as fast there when online.
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            builder.setExpedited(OutOfQuotaPolicy.RUN_AS_NON_EXPEDITED_WORK_REQUEST)
        }
        WorkManager.getInstance(context.applicationContext)
            .enqueueUniqueWork(SYNC_NOW_WORK, ExistingWorkPolicy.KEEP, builder.build())
    }

    /**
     * Sends queued changes (a task ticked or a note shared while offline) once a network
     * is there. Waits for the network instead of polling; call it only when something
     * was queued.
     */
    fun flushWhenOnline(context: Context) {
        val request = OneTimeWorkRequestBuilder<FlushWorker>()
            .setConstraints(networkConstraints())
            .setBackoffCriteria(BackoffPolicy.EXPONENTIAL, 2, TimeUnit.MINUTES)
            .build()
        WorkManager.getInstance(context.applicationContext)
            .enqueueUniqueWork(FLUSH_WORK, ExistingWorkPolicy.KEEP, request)
    }

    /**
     * Redraws the widgets one minute after the next local midnight (no network).
     * [replace] = true moves an already queued run, e.g. after a time zone change.
     */
    fun scheduleMidnight(context: Context, replace: Boolean) {
        val now = ZonedDateTime.now()
        val next = now.toLocalDate().plusDays(1).atStartOfDay(now.zone).plusMinutes(1)
        val delay = Duration.between(now, next).toMillis().coerceAtLeast(0L)
        val request = OneTimeWorkRequestBuilder<MidnightWorker>()
            .setInitialDelay(delay, TimeUnit.MILLISECONDS)
            .build()
        WorkManager.getInstance(context.applicationContext).enqueueUniqueWork(
            MIDNIGHT_WORK,
            if (replace) ExistingWorkPolicy.REPLACE else ExistingWorkPolicy.KEEP,
            request,
        )
    }

    /** Milliseconds until the next [time] in the device's time zone (today if still ahead, else tomorrow). */
    private fun millisUntilNext(time: LocalTime): Long {
        val now = ZonedDateTime.now()
        var next = now.toLocalDate().atTime(time).atZone(now.zone)
        if (!next.isAfter(now)) next = now.toLocalDate().plusDays(1).atTime(time).atZone(now.zone)
        return Duration.between(now, next).toMillis().coerceAtLeast(0L)
    }
}
