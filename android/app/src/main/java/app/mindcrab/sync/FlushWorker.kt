package app.mindcrab.sync

import android.content.Context
import android.util.Log
import androidx.work.CoroutineWorker
import androidx.work.WorkerParameters
import app.mindcrab.Core
import app.mindcrab.core.CoreException
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/**
 * Sends only the queued changes (no download), once a network is back. Enqueued by
 * [SyncScheduler.flushWhenOnline] when a tick or a shared note could not reach the server.
 */
class FlushWorker(
    appContext: Context,
    params: WorkerParameters,
) : CoroutineWorker(appContext, params) {

    override suspend fun doWork(): Result {
        val context = applicationContext
        return try {
            val core = withContext(Dispatchers.IO) { Core.get(context) }
            val status = withContext(Dispatchers.IO) { core.status() }
            if (!status.configured || status.pending == 0u) return Result.success()

            withContext(Dispatchers.IO) { core.flushPending() }
            Core.notifyChanged()
            Result.success()
        } catch (e: CancellationException) {
            throw e
        } catch (e: CoreException.Network) {
            Log.i(TAG, "flush: network unavailable (attempt $runAttemptCount): ${e.msg}")
            // Whatever is still queued goes out with the next daily or manual sync.
            if (runAttemptCount < MAX_RETRIES) Result.retry() else Result.success()
        } catch (e: Exception) {
            Log.w(TAG, "flush failed", e)
            Result.failure()
        }
    }

    private companion object {
        const val TAG = "MindCrabSync"
        const val MAX_RETRIES = 3
    }
}
