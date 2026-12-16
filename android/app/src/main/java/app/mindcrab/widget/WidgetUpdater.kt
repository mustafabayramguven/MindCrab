package app.mindcrab.widget

import android.content.Context
import android.util.Log
import androidx.glance.appwidget.GlanceAppWidget
import androidx.glance.appwidget.updateAll
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow

/** Redraws every placed MindCrab widget from the device copy. Never touches the network. */
object WidgetUpdater {
    private val _tick = MutableStateFlow(0L)

    /**
     * Bumped on every [updateAll]; widget sessions that are still running reload their
     * data when it changes (a running Glance session does not call provideGlance again).
     */
    internal val tick: StateFlow<Long> = _tick

    suspend fun updateAll(context: Context) {
        val app = context.applicationContext
        _tick.value = _tick.value + 1
        update(app, AgendaWidget())
        update(app, TodayWidget())
        update(app, ProjectWidget())
    }

    private suspend fun update(context: Context, widget: GlanceAppWidget) {
        try {
            widget.updateAll(context)
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            Log.w("MindCrabWidget", "widget update failed: ${widget.javaClass.simpleName}", e)
        }
    }
}
