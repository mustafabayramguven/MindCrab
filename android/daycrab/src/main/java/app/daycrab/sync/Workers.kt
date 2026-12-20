package app.daycrab.sync

import android.content.Context
import android.util.Log
import androidx.work.CoroutineWorker
import androidx.work.WorkerParameters
import app.daycrab.Core
import app.daycrab.widget.WidgetUpdater
import app.mindcrab.core.CoreException
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

private const val TAG = "DayCrabSync"
private const val MAX_RETRIES = 4

/** Sends queued changes, downloads what changed, redraws the widgets. */
class SyncWorker(appContext: Context, params: WorkerParameters) : CoroutineWorker(appContext, params) {
    override suspend fun doWork(): Result {
        val context = applicationContext
        return try {
            val core = withContext(Dispatchers.IO) { Core.get(context) }
            if (!withContext(Dispatchers.IO) { core.status().configured }) return Result.success()
            withContext(Dispatchers.IO) { core.sync() }
            WidgetUpdater.updateAll(context)
            Core.notifyChanged()
            Result.success()
        } catch (e: CancellationException) {
            throw e
        } catch (e: CoreException.Network) {
            Log.i(TAG, "sync: offline (attempt $runAttemptCount)")
            if (runAttemptCount < MAX_RETRIES) Result.retry() else Result.success()
        } catch (e: Exception) {
            Log.w(TAG, "sync failed", e)
            Result.failure()
        }
    }
}

/** Sends only the queue (no download). */
class FlushWorker(appContext: Context, params: WorkerParameters) : CoroutineWorker(appContext, params) {
    override suspend fun doWork(): Result {
        val context = applicationContext
        return try {
            val core = withContext(Dispatchers.IO) { Core.get(context) }
            val status = withContext(Dispatchers.IO) { core.status() }
            if (!status.configured || status.pending == 0u) return Result.success()
            withContext(Dispatchers.IO) { core.flushPending() }
            Result.success()
        } catch (e: CancellationException) {
            throw e
        } catch (e: CoreException.Network) {
            if (runAttemptCount < MAX_RETRIES) Result.retry() else Result.success()
        } catch (e: Exception) {
            Log.w(TAG, "flush failed", e)
            Result.failure()
        }
    }
}

/** Just after midnight: today rolls over in the widgets (no network). */
class MidnightWorker(appContext: Context, params: WorkerParameters) : CoroutineWorker(appContext, params) {
    override suspend fun doWork(): Result {
        WidgetUpdater.updateAll(applicationContext)
        Core.notifyChanged()
        SyncScheduler.scheduleMidnight(applicationContext, replace = true)
        return Result.success()
    }
}
