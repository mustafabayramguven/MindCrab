package app.mindcrab.widget

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import app.mindcrab.sync.SyncScheduler
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch

/** Time zone or clock changed: "today" may have moved, so redraw the widgets (no network). */
class DayChangeReceiver : BroadcastReceiver() {

    override fun onReceive(context: Context, intent: Intent) {
        val app = context.applicationContext
        val pending = goAsync()
        CoroutineScope(SupervisorJob() + Dispatchers.Default).launch {
            try {
                // The next midnight redraw moves with the new clock.
                SyncScheduler.scheduleMidnight(app, replace = true)
                WidgetUpdater.updateAll(app)
            } finally {
                pending.finish()
            }
        }
    }
}
