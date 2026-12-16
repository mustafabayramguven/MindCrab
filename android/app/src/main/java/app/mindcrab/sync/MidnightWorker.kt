package app.mindcrab.sync

import android.content.Context
import androidx.work.CoroutineWorker
import androidx.work.WorkerParameters
import app.mindcrab.widget.WidgetUpdater

/**
 * Just after local midnight: redraws the widgets from the device copy so "today" rolls
 * over (no network), then queues itself for the next midnight.
 */
class MidnightWorker(
    appContext: Context,
    params: WorkerParameters,
) : CoroutineWorker(appContext, params) {

    override suspend fun doWork(): Result {
        val context = applicationContext
        WidgetUpdater.updateAll(context)
        // Last step on purpose: REPLACE cancels this (finished) run while it queues the next.
        SyncScheduler.scheduleMidnight(context, replace = true)
        return Result.success()
    }
}
