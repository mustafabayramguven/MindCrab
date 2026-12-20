package app.daycrab.e2e

import android.app.Activity
import android.os.Bundle
import android.util.Log
import app.daycrab.Core
import app.daycrab.widget.WidgetUpdater
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * Test-only: `am start -n app.daycrab/.e2e.E2eSetupActivity --es url … --es token …`
 * connects to the CI server without typing. Logs "E2E setup ok" or the error.
 */
class E2eSetupActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val url = intent.getStringExtra("url")
        val token = intent.getStringExtra("token")
        val core = Core.get(this)
        Core.work.launch {
            try {
                withContext(Dispatchers.IO) {
                    if (url != null && token != null) core.configure(url, token)
                    core.sync()
                }
                Core.notifyChanged()
                WidgetUpdater.updateAll(applicationContext)
                Log.i("DayCrabE2E", "E2E setup ok")
            } catch (e: Exception) {
                Log.e("DayCrabE2E", "E2E setup failed: $e")
            }
            finish()
        }
    }
}
