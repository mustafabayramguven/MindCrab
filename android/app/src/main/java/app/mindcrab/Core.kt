package app.mindcrab

import android.content.Context
import app.mindcrab.core.MindCrab
import app.mindcrab.shared.KeystoreBox
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import java.time.LocalDate

/**
 * The one Rust core object for the whole process (app, widgets, workers, share).
 * Every core call does disk or network work: call it from Dispatchers.IO.
 */
object Core {
    @Volatile private var instance: MindCrab? = null

    fun get(context: Context): MindCrab =
        instance ?: synchronized(this) {
            instance ?: MindCrab(context.applicationContext.filesDir.resolve("mindcrab").absolutePath)
                .also {
                    it.setTokenBox(KeystoreBox)
                    instance = it
                }
        }

    /** Local date as `YYYY-MM-DD`, the format every core date uses. */
    fun today(): String = LocalDate.now().toString()

    private val _version = MutableStateFlow(0L)

    /** Bumped after a sync, a ticked task or a capture; screens reload when it changes. */
    val dataVersion: StateFlow<Long> = _version

    fun notifyChanged() {
        _version.value = _version.value + 1
    }
}
