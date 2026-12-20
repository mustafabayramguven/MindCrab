package app.daycrab.widget

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import app.daycrab.Core
import app.daycrab.sync.SyncScheduler
import kotlinx.coroutines.launch

/** The date, time or time zone changed: "today" on every widget has to move with it. */
class DayChangeReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val pending = goAsync()
        val app = context.applicationContext
        Core.work.launch {
            try {
                Core.notifyChanged()
                WidgetUpdater.updateAll(app)
                SyncScheduler.scheduleMidnight(app, replace = true)
            } finally {
                pending.finish()
            }
        }
    }
}
