package app.mindcrab.sync

import android.content.Context
import android.util.Log
import androidx.work.CoroutineWorker
import androidx.work.WorkerParameters
import app.mindcrab.Core
import app.mindcrab.core.CoreException
import app.mindcrab.widget.WidgetUpdater
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/**
 * One full sync: sends queued changes, then brings the device copy up to date, then
 * redraws the widgets. Used by the daily 12:00 run and by "sync now".
 */
class SyncWorker(
    appContext: Context,
    params: WorkerParameters,
) : CoroutineWorker(appContext, params) {

    override suspend fun doWork(): Result {
        val context = applicationContext
        return try {
            val core = withContext(Dispatchers.IO) { Core.get(context) }
            val configured = withContext(Dispatchers.IO) { core.status().configured }
            if (!configured) return Result.success()

            withContext(Dispatchers.IO) { core.sync() }
            WidgetUpdater.updateAll(context)
            Core.notifyChanged()
            Result.success()
        } catch (e: CancellationException) {
            throw e
        } catch (e: CoreException.Network) {
            // A few spaced-out retries (WorkManager backoff), then give up until the next
            // run: never keep the radio busy.
            Log.i(TAG, "sync: network unavailable (attempt $runAttemptCount): ${e.msg}")
            if (runAttemptCount < MAX_RETRIES) Result.retry() else Result.success()
        } catch (e: CoreException) {
            Log.w(TAG, "sync failed", e)
            Result.failure()
        } catch (e: Exception) {
            Log.w(TAG, "sync failed", e)
            Result.failure()
        }
    }

    private companion object {
        const val TAG = "MindCrabSync"
        const val MAX_RETRIES = 3
    }
}
