package app.daycrab.e2e

import android.app.Activity
import android.appwidget.AppWidgetHost
import android.appwidget.AppWidgetManager
import android.content.ComponentName
import android.graphics.Color
import android.os.Build
import android.os.Bundle
import android.util.Log
import android.util.SizeF
import android.util.TypedValue
import android.view.ViewGroup
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import app.daycrab.Core
import app.daycrab.Prefs
import app.daycrab.io
import app.daycrab.widget.BigTaskWidgetReceiver
import app.daycrab.widget.WidgetUpdater
import kotlinx.coroutines.runBlocking
import app.daycrab.widget.ChainWidgetReceiver
import app.daycrab.widget.HabitsWidgetReceiver
import app.daycrab.widget.QuickAddWidgetReceiver
import app.daycrab.widget.TodayWidgetReceiver

/**
 * Test-only: hosts DayCrab's own widgets so the emulator check can screenshot and tap
 * them like a launcher would. Needs `cmd appwidget grantbind --package app.daycrab`.
 * Extra "only" picks one widget (today, big, chain, habits, quick); default all but big.
 */
class WidgetHostActivity : Activity() {
    private lateinit var host: AppWidgetHost

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        host = AppWidgetHost(this, HOST_ID)
        val mgr = AppWidgetManager.getInstance(this)
        val column = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(Color.rgb(40, 44, 52))
            setPadding(dp(12), dp(36), dp(12), dp(12))
        }
        val all = listOf(
            "today" to Triple(TodayWidgetReceiver::class.java, 320, 300),
            "today-small" to Triple(TodayWidgetReceiver::class.java, 150, 150),
            "chain" to Triple(ChainWidgetReceiver::class.java, 170, 170),
            "habits" to Triple(HabitsWidgetReceiver::class.java, 320, 280),
            "quick" to Triple(QuickAddWidgetReceiver::class.java, 80, 80),
            "big" to Triple(BigTaskWidgetReceiver::class.java, 320, 360),
        )
        val only = intent.getStringExtra("only")
        val picked = if (only != null) all.filter { it.first == only } else all.filter { it.first != "big" }
        val bigId = intent.getIntExtra("bigId", -1)
        for ((name, spec) in picked) {
            val (cls, w, h) = spec
            val provider = ComponentName(this, cls)
            val id = if (name == "big" && bigId > 0) bigId else host.allocateAppWidgetId()
            if (!(name == "big" && bigId > 0) && !mgr.bindAppWidgetIdIfAllowed(id, provider)) {
                Log.e("DayCrabE2E", "bind refused for $name")
                continue
            }
            Log.i("DayCrabE2E", "widget $name id=$id")
            if (name == "big" && Prefs.bigTask(this, id) == null) {
                // A launcher would open the picker; the test picks the first big task.
                val pick = intent.getStringExtra("pick")
                val cands = runBlocking { io(emptyList()) { Core.get(this@WidgetHostActivity).projects(false) } }
                Log.i("DayCrabE2E", "big task candidates: ${cands.map { it.text }}")
                val first = cands.firstOrNull { pick == null || it.text.contains(pick) || it.path.contains(pick) } ?: cands.firstOrNull()
                if (first != null) Prefs.setBigTask(this, id, first.path, first.line, first.text)
                runBlocking { WidgetUpdater.updateAll(this@WidgetHostActivity) }
            }
            val info = mgr.getAppWidgetInfo(id)
            val view = host.createView(this, id, info)
            val sizes = Bundle().apply {
                putInt(AppWidgetManager.OPTION_APPWIDGET_MIN_WIDTH, w)
                putInt(AppWidgetManager.OPTION_APPWIDGET_MAX_WIDTH, w)
                putInt(AppWidgetManager.OPTION_APPWIDGET_MIN_HEIGHT, h)
                putInt(AppWidgetManager.OPTION_APPWIDGET_MAX_HEIGHT, h)
            }
            if (Build.VERSION.SDK_INT >= 31) {
                view.updateAppWidgetSize(sizes, listOf(SizeF(w.toFloat(), h.toFloat())))
            } else {
                @Suppress("DEPRECATION")
                view.updateAppWidgetSize(sizes, w, h, w, h)
            }
            column.addView(TextView(this).apply {
                text = name
                setTextColor(Color.LTGRAY)
                setTextSize(TypedValue.COMPLEX_UNIT_SP, 11f)
            })
            column.addView(view, LinearLayout.LayoutParams(dp(w), dp(h)).apply { bottomMargin = dp(10) })
        }
        setContentView(ScrollView(this).apply {
            addView(column, ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        })
    }

    override fun onStart() {
        super.onStart()
        host.startListening()
    }

    override fun onStop() {
        super.onStop()
        host.stopListening()
    }

    private fun dp(v: Int) = TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_DIP, v.toFloat(), resources.displayMetrics).toInt()

    companion object { const val HOST_ID = 4242 }
}
