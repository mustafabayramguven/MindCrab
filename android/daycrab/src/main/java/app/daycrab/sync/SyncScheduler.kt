package app.daycrab.sync

import android.content.Context
import android.os.Build
import androidx.work.BackoffPolicy
import androidx.work.Constraints
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.ExistingWorkPolicy
import androidx.work.NetworkType
import kotlinx.coroutines.withContext
import kotlinx.coroutines.launch
import kotlinx.coroutines.delay
import kotlinx.coroutines.Job
import kotlinx.coroutines.Dispatchers
import app.daycrab.Core
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.OutOfQuotaPolicy
import androidx.work.PeriodicWorkRequestBuilder
import androidx.work.WorkManager
import java.time.Duration
import java.time.ZonedDateTime
import java.util.concurrent.TimeUnit

/**
 * Background work. Taps never wait on the network: they change the device copy and
 * [flushSoon] sends the queue when a network is there.
 */
object SyncScheduler {
    const val PERIODIC_SYNC_WORK = "daycrab-sync"
    const val SYNC_NOW_WORK = "daycrab-sync-now"
    const val FLUSH_WORK = "daycrab-flush"
    const val MIDNIGHT_WORK = "daycrab-midnight"

    private fun online(): Constraints =
        Constraints.Builder().setRequiredNetworkType(NetworkType.CONNECTED).build()

    /** A sync every 4 hours when online, and the widget redraw after midnight. */
    fun scheduleDaily(context: Context) {
        val app = context.applicationContext
        val request = PeriodicWorkRequestBuilder<SyncWorker>(4, TimeUnit.HOURS)
            .setConstraints(online())
            .setBackoffCriteria(BackoffPolicy.EXPONENTIAL, 15, TimeUnit.MINUTES)
            .build()
        WorkManager.getInstance(app)
            .enqueueUniquePeriodicWork(PERIODIC_SYNC_WORK, ExistingPeriodicWorkPolicy.KEEP, request)
        scheduleMidnight(app, replace = false)
    }

    fun syncNow(context: Context) {
        val builder = OneTimeWorkRequestBuilder<SyncWorker>()
            .setConstraints(online())
            .setBackoffCriteria(BackoffPolicy.EXPONENTIAL, 30, TimeUnit.SECONDS)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            builder.setExpedited(OutOfQuotaPolicy.RUN_AS_NON_EXPEDITED_WORK_REQUEST)
        }
        WorkManager.getInstance(context.applicationContext)
            .enqueueUniqueWork(SYNC_NOW_WORK, ExistingWorkPolicy.KEEP, builder.build())
    }

    private var quickFlush: Job? = null

    /**
     * Sends queued changes a few seconds after the last tap. While the app's process lives,
     * a coroutine sends them right away (WorkManager can hold delayed work for minutes);
     * the WorkManager request stays as the fallback for when the process dies or is offline.
     */
    fun flushSoon(context: Context) {
        val app = context.applicationContext
        quickFlush?.cancel()
        quickFlush = Core.work.launch {
            delay(3_000)
            val sent = withContext(Dispatchers.IO) {
                runCatching { Core.get(app).flushPending() }.getOrNull()
            }
            if (sent != null && sent > 0u) Core.notifyChanged()
        }
        val request = OneTimeWorkRequestBuilder<FlushWorker>()
            .setConstraints(online())
            .setInitialDelay(3, TimeUnit.SECONDS)
            .setBackoffCriteria(BackoffPolicy.EXPONENTIAL, 1, TimeUnit.MINUTES)
            .build()
        WorkManager.getInstance(context.applicationContext)
            .enqueueUniqueWork(FLUSH_WORK, ExistingWorkPolicy.REPLACE, request)
    }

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
}
