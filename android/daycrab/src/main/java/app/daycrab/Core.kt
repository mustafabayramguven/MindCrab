package app.daycrab

import android.content.Context
import android.util.Log
import app.mindcrab.core.MindCrab
import app.mindcrab.core.TaskItem
import app.mindcrab.core.TaskRef
import app.mindcrab.shared.KeystoreBox
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.withContext
import java.time.LocalDate

/**
 * The one Rust core object for the whole process (app, widgets, workers). Every core
 * call touches the disk: call it through [io]. DayCrab keeps its own copy of the vault,
 * apart from the MindCrab app.
 */
object Core {
    @Volatile private var instance: MindCrab? = null

    fun get(context: Context): MindCrab =
        instance ?: synchronized(this) {
            instance ?: MindCrab(context.applicationContext.filesDir.resolve("daycrab").absolutePath)
                .also {
                    it.setTokenBox(KeystoreBox)
                    it.setSendNow(false)
                    instance = it
                }
        }

    /** Local date as `YYYY-MM-DD`, the format every core date uses. */
    fun today(): String = LocalDate.now().toString()

    /** Lives as long as the process, so a save started on a screen that closes (the quick
     *  add window over the home screen) still finishes and refreshes the widgets. */
    val work = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)

    private val _version = MutableStateFlow(0L)

    /** Bumped after every change; screens and widgets read again when it changes. */
    val dataVersion: StateFlow<Long> = _version

    fun notifyChanged() {
        _version.value = _version.value + 1
    }
}

/** Runs a core call on the IO dispatcher; failures other than cancellation become [fallback]. */
suspend fun <T> io(fallback: T, block: () -> T): T = withContext(Dispatchers.IO) {
    try {
        block()
    } catch (e: CancellationException) {
        throw e
    } catch (e: Exception) {
        Log.w("DayCrab", "core call failed", e)
        fallback
    }
}

fun TaskItem.ref(): TaskRef = TaskRef(path = path, line = line, raw = raw)

/** One row on screen: unique per line, for list keys and widget item ids. */
fun TaskItem.rowKey(): String = "$path#$line"

/** A key that stays the same while a task's line moves (the widget flash, folding). */
fun TaskItem.key(): String = "$path#$text#${parentLine ?: 0u}"
