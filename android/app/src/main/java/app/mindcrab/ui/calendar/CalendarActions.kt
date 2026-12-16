package app.mindcrab.ui.calendar

import android.content.Context
import app.mindcrab.Core
import app.mindcrab.core.CoreException
import app.mindcrab.core.EditResult
import app.mindcrab.core.MindCrab
import app.mindcrab.ui.userMessage
import app.mindcrab.widget.WidgetUpdater
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** How a task edit ended. */
sealed interface EditOutcome {
    /** Saved; [sent] is false when it waits for the next sync. */
    data class Done(val sent: Boolean) : EditOutcome

    /** The task changed meanwhile (its line moved or was rewritten); the view reloads. */
    data object Conflict : EditOutcome

    data class Failed(val message: String) : EditOutcome
}

/**
 * Runs task edits against the core on Dispatchers.IO, then takes the same "data
 * changed" path as the rest of the app: screens reload, widgets redraw.
 *
 * [scope] should outlive the calendar screen (the view model's), so an edit that
 * started still finishes and refreshes the widgets when the user leaves the tab.
 */
class CalendarActions(private val context: Context, private val scope: CoroutineScope) {

    fun run(block: (MindCrab) -> EditResult, onResult: (EditOutcome) -> Unit) {
        scope.launch {
            val outcome: EditOutcome = try {
                val result = withContext(Dispatchers.IO) { block(Core.get(context)) }
                EditOutcome.Done(result.sent)
            } catch (e: CancellationException) {
                throw e
            } catch (e: CoreException.Conflict) {
                EditOutcome.Conflict
            } catch (e: Exception) {
                EditOutcome.Failed(e.userMessage())
            }
            Core.notifyChanged()
            onResult(outcome)
            try {
                WidgetUpdater.updateAll(context)
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                // A widget that can't redraw must not break the app.
            }
        }
    }
}

/** Snackbar text for an outcome, or null when there is nothing to say. */
fun EditOutcome.message(): String? = when (val o = this) {
    is EditOutcome.Done -> if (o.sent) null else "Kaydedildi; bağlantı olunca sunucuya gönderilecek"
    EditOutcome.Conflict -> "Görev bu arada değişmiş; takvim yenilendi. Tekrar dene."
    is EditOutcome.Failed -> o.message
}
