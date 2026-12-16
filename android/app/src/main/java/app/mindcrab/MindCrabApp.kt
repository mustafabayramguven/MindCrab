package app.mindcrab

import android.app.Application
import app.mindcrab.sync.SyncScheduler

class MindCrabApp : Application() {
    override fun onCreate() {
        super.onCreate()
        // Keeps the once-a-day 12:00 sync in place (KEEP: no duplicate work).
        SyncScheduler.scheduleDaily(this)
    }
}
