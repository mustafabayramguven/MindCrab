package app.daycrab

import android.app.Application
import app.daycrab.sync.Reminders
import app.daycrab.sync.SyncScheduler

class DayCrabApp : Application() {
    override fun onCreate() {
        super.onCreate()
        SyncScheduler.scheduleDaily(this)
        Reminders.createChannel(this)
        Reminders.schedule(this, replace = false)
    }
}
