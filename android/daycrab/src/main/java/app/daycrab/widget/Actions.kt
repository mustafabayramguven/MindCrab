package app.daycrab.widget

import android.content.Context
import android.util.Log
import androidx.glance.GlanceId
import androidx.glance.action.ActionParameters
import androidx.glance.action.actionParametersOf
import androidx.glance.appwidget.action.ActionCallback
import androidx.glance.appwidget.action.actionRunCallback
import app.daycrab.Core
import app.daycrab.Prefs
import app.daycrab.key
import app.daycrab.sync.SyncScheduler
import app.mindcrab.core.HabitOp
import app.mindcrab.core.TaskItem
import app.mindcrab.core.TaskRef
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext

private val PathKey = ActionParameters.Key<String>("path")
private val LineKey = ActionParameters.Key<Int>("line")
private val RawKey = ActionParameters.Key<String>("raw")
private val TextKey = ActionParameters.Key<String>("text")
private val DoneKey = ActionParameters.Key<Boolean>("done")
private val RowKey = ActionParameters.Key<String>("row")
private val HabitKey = ActionParameters.Key<String>("habit")
private val OpKey = ActionParameters.Key<String>("op")

/** One tap anywhere on a row ticks it (a whole row, not a tiny checkbox). */
internal fun doneAction(t: TaskItem) = actionRunCallback<DoneAction>(
    actionParametersOf(
        PathKey to t.path,
        LineKey to t.line.toInt(),
        RawKey to t.raw,
        TextKey to t.text,
        DoneKey to !t.done,
        RowKey to t.key(),
    ),
)

internal fun foldAction(key: String) = actionRunCallback<FoldAction>(actionParametersOf(RowKey to key))

internal fun habitAction(id: String, op: String) =
    actionRunCallback<HabitAction>(actionParametersOf(HabitKey to id, OpKey to op))

/**
 * Ticks on the device only (no network wait, so the tap shows at once), finds the task
 * again if its line moved, flashes the row, then sends in the background.
 */
class DoneAction : ActionCallback {
    override suspend fun onAction(context: Context, glanceId: GlanceId, parameters: ActionParameters) {
        val app = context.applicationContext
        val ref = TaskRef(
            path = parameters[PathKey] ?: return,
            line = (parameters[LineKey] ?: return).toUInt(),
            raw = parameters[RawKey] ?: return,
        )
        val text = parameters[TextKey] ?: return
        val done = parameters[DoneKey] ?: true
        val row = parameters[RowKey] ?: ""
        if (done) WidgetUpdater.flashOn(row)
        val ok = withContext(Dispatchers.IO) {
            try {
                Core.get(app).setDone(ref, text, done, Core.today())
                true
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                Log.w("DayCrabWidget", "tick failed", e)
                false
            }
        }
        Core.notifyChanged()
        WidgetUpdater.updateAll(app)
        if (ok) SyncScheduler.flushSoon(app)
        if (done) {
            delay(900)
            WidgetUpdater.flashOff(row)
            WidgetUpdater.updateAll(app)
        }
    }
}

class FoldAction : ActionCallback {
    override suspend fun onAction(context: Context, glanceId: GlanceId, parameters: ActionParameters) {
        val key = parameters[RowKey] ?: return
        Prefs.toggleFolded(context, key)
        WidgetUpdater.updateAll(context.applicationContext)
    }
}

/** +1, ✓ or "kaçırdım" for a habit, straight from the widget. */
class HabitAction : ActionCallback {
    override suspend fun onAction(context: Context, glanceId: GlanceId, parameters: ActionParameters) {
        val app = context.applicationContext
        val id = parameters[HabitKey] ?: return
        val op = when (parameters[OpKey]) {
            "plus" -> HabitOp.Plus
            "minus" -> HabitOp.Minus
            "done" -> HabitOp.Done
            "undo" -> HabitOp.Undo
            "slip" -> HabitOp.Slip
            "unslip" -> HabitOp.Unslip
            else -> return
        }
        WidgetUpdater.flashOn("habit:$id")
        withContext(Dispatchers.IO) {
            try {
                Core.get(app).logHabit(id, Core.today(), op, Core.today())
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                Log.w("DayCrabWidget", "habit failed", e)
            }
        }
        Core.notifyChanged()
        WidgetUpdater.updateAll(app)
        SyncScheduler.flushSoon(app)
        delay(700)
        WidgetUpdater.flashOff("habit:$id")
        WidgetUpdater.updateAll(app)
    }
}
