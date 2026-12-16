package app.mindcrab.widget

import android.content.Context
import android.util.Log
import androidx.glance.GlanceId
import androidx.glance.action.ActionParameters
import androidx.glance.appwidget.action.ActionCallback
import app.mindcrab.Core
import app.mindcrab.sync.SyncScheduler
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/**
 * Ticks or unticks a task (or a subtask) from a MindCrab widget. The core applies it on
 * the device at once and sends it if the server can be reached; otherwise it is queued
 * and sent once a network is back.
 */
class ToggleTaskAction : ActionCallback {

    override suspend fun onAction(context: Context, glanceId: GlanceId, parameters: ActionParameters) {
        val path = parameters[PathKey] ?: return
        val line = parameters[LineKey] ?: return
        val raw = parameters[RawKey] ?: return
        val app = context.applicationContext

        val sent = withContext(Dispatchers.IO) {
            try {
                Core.get(app).toggleTask(path, line.toUInt(), raw, Core.today())
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                Log.w("MindCrabWidget", "toggle failed", e)
                true // nothing queued
            }
        }
        if (!sent) SyncScheduler.flushWhenOnline(app)

        WidgetUpdater.updateAll(app)
        Core.notifyChanged()
    }

    companion object {
        val PathKey = ActionParameters.Key<String>("path")
        val LineKey = ActionParameters.Key<Int>("line")
        val RawKey = ActionParameters.Key<String>("raw")
    }
}
