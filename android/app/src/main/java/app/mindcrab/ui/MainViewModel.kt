package app.mindcrab.ui

import android.app.Application
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import app.mindcrab.Core
import app.mindcrab.core.CoreStatus
import app.mindcrab.core.MindCrab
import app.mindcrab.core.SyncReport
import app.mindcrab.core.TaskItem
import app.mindcrab.widget.WidgetUpdater
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.receiveAsFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

enum class SetupPhase { Idle, Connecting, Downloading }

/** App-wide UI state: setup, sync, navigation and optimistic task ticks. */
class MainViewModel(app: Application) : AndroidViewModel(app) {

    private val core: MindCrab get() = Core.get(getApplication<Application>())

    /** null until the first status() answer. */
    var configured by mutableStateOf<Boolean?>(null)
        private set
    var status by mutableStateOf<CoreStatus?>(null)
        private set
    var syncing by mutableStateOf(false)
        private set

    var setupPhase by mutableStateOf(SetupPhase.Idle)
        private set
    var setupError by mutableStateOf<String?>(null)
        private set
    var serverVersion by mutableStateOf<String?>(null)
        private set

    // Navigation
    var tab by mutableStateOf(MainTab.Today)
    var folder by mutableStateOf("")
    var noteStack by mutableStateOf<List<String>>(emptyList())
        private set

    private val _messages = Channel<String>(Channel.BUFFERED)

    /** One-off texts for the snackbar. */
    val messages: Flow<String> = _messages.receiveAsFlow()

    /** "path:line" → (raw line when ticked, shown state) until the list reloads. */
    private val overrides = mutableStateMapOf<String, Pair<String, Boolean>>()
    private val busyTasks = mutableSetOf<String>()

    init {
        viewModelScope.launch { refreshStatus() }
    }

    suspend fun refreshStatus() {
        try {
            val s = withContext(Dispatchers.IO) { core.status() }
            status = s
            configured = s.configured
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            if (configured == null) {
                configured = false
                setupError = e.userMessage()
            }
        }
    }

    // ---- Setup ----------------------------------------------------------------

    fun connect(serverUrl: String, token: String) {
        if (setupPhase != SetupPhase.Idle) return
        val url = normalizeUrl(serverUrl)
        val tok = token.trim()
        if (url.isEmpty() || tok.isEmpty()) {
            setupError = "Sunucu adresi ve token gerekli."
            return
        }
        setupError = null
        viewModelScope.launch {
            setupPhase = SetupPhase.Connecting
            try {
                val info = withContext(Dispatchers.IO) { core.configure(url, tok) }
                serverVersion = info.version
            } catch (e: CancellationException) {
                setupPhase = SetupPhase.Idle
                throw e
            } catch (e: Exception) {
                setupError = e.userMessage()
                setupPhase = SetupPhase.Idle
                return@launch
            }

            setupPhase = SetupPhase.Downloading
            try {
                val report = withContext(Dispatchers.IO) { core.sync() }
                _messages.trySend("${report.total} not cihaza indirildi")
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                _messages.trySend("İlk senkron tamamlanamadı: " + e.userMessage())
            }
            afterDataChange()
            refreshStatus()
            configured = true
            setupPhase = SetupPhase.Idle
        }
    }

    private fun normalizeUrl(input: String): String {
        val s = input.trim().trimEnd('/')
        if (s.isEmpty()) return s
        return if (s.contains("://")) s else "https://$s"
    }

    // ---- Sync / sign out ------------------------------------------------------

    fun sync() {
        if (syncing) return
        syncing = true
        viewModelScope.launch {
            try {
                val report = withContext(Dispatchers.IO) { core.sync() }
                _messages.trySend(report.summary())
                afterDataChange()
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                _messages.trySend(e.userMessage())
            } finally {
                syncing = false
            }
            refreshStatus()
        }
    }

    fun signOut() {
        viewModelScope.launch {
            try {
                withContext(Dispatchers.IO) { core.signOut() }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                _messages.trySend(e.userMessage())
                return@launch
            }
            LoadCache.clear()
            overrides.clear()
            noteStack = emptyList()
            folder = ""
            tab = MainTab.Today
            serverVersion = null
            setupError = null
            afterDataChange()
            refreshStatus()
            configured = false
        }
    }

    /** Screens reload, widgets redraw. */
    private suspend fun afterDataChange() {
        Core.notifyChanged()
        try {
            WidgetUpdater.updateAll(getApplication<Application>())
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            // A widget that can't redraw must not break the app.
        }
    }

    // ---- Notes ----------------------------------------------------------------

    fun openNote(path: String) {
        noteStack = noteStack + path
    }

    /** From a widget or another app: show this note on top of the main screen. */
    fun openNoteFromOutside(path: String) {
        noteStack = listOf(path)
    }

    fun popNote() {
        if (noteStack.isNotEmpty()) noteStack = noteStack.dropLast(1)
    }

    // ---- Tasks ----------------------------------------------------------------

    private fun TaskItem.key() = "$path:$line"

    /** Done state to show: the tick the user just made wins until the list reloads. */
    fun isDone(task: TaskItem): Boolean {
        val o = overrides[task.key()]
        return if (o != null && o.first == task.raw) o.second else task.done
    }

    fun toggle(task: TaskItem) {
        val key = task.key()
        if (!busyTasks.add(key)) return
        val shown = isDone(task)
        overrides[key] = task.raw to !shown
        viewModelScope.launch {
            try {
                val sent = withContext(Dispatchers.IO) {
                    core.toggleTask(task.path, task.line, task.raw, Core.today())
                }
                if (!sent) _messages.trySend("Kaydedildi; bağlantı olunca sunucuya gönderilecek")
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                overrides.remove(key)
                _messages.trySend(e.userMessage())
            } finally {
                busyTasks.remove(key)
            }
            afterDataChange()
        }
    }
}

private fun SyncReport.summary(): String {
    val parts = buildList {
        if (downloaded > 0u) add("$downloaded not güncellendi")
        if (removed > 0u) add("$removed not silindi")
        if (sent > 0u) add("$sent değişiklik gönderildi")
    }
    return if (parts.isEmpty()) "Değişiklik yok" else parts.joinToString(", ")
}
