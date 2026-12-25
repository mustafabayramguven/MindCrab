package app.daycrab.ui

import android.app.Application
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import app.daycrab.Core
import app.daycrab.Prefs
import app.daycrab.io
import app.daycrab.ref
import app.daycrab.sync.SyncScheduler
import app.daycrab.widget.WidgetUpdater
import app.mindcrab.core.ChainView
import app.mindcrab.core.CoreException
import app.mindcrab.core.HabitDraft
import app.mindcrab.core.HabitOp
import app.mindcrab.core.HabitView
import app.mindcrab.core.QuickParse
import app.mindcrab.core.SmartList
import app.mindcrab.core.TagCount
import app.mindcrab.core.TaskChange
import app.mindcrab.core.TaskDraft
import app.mindcrab.core.TaskItem
import app.mindcrab.core.WeekStats
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.receiveAsFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.time.LocalDate

enum class Screen { Today, Calendar, Habits, Stats, Settings }

enum class SetupPhase { Idle, Connecting, Downloading }

class MainViewModel(app: Application) : AndroidViewModel(app) {
    private val ctx = app.applicationContext
    private val core = Core.get(ctx)

    /** Changes run in the process-wide scope so they finish even if this screen closes. */
    private val work = Core.work

    var configured by mutableStateOf(core.status().configured)
        private set
    var setupPhase by mutableStateOf(SetupPhase.Idle)
        private set
    var setupError by mutableStateOf<String?>(null)
        private set
    var serverUrl by mutableStateOf(core.status().serverUrl)
        private set

    var screen by mutableStateOf(Screen.Today)
    var today by mutableStateOf(Core.today())
        private set

    // Today screen
    var list by mutableStateOf(SmartList.TODAY)
        private set
    var tag by mutableStateOf<String?>(null)
        private set
    var items by mutableStateOf<List<TaskItem>>(emptyList())
        private set
    var subtasks by mutableStateOf<Map<String, List<TaskItem>>>(emptyMap())
        private set
    var overdueCount by mutableStateOf(0)
        private set
    var tags by mutableStateOf<List<TagCount>>(emptyList())
        private set
    var chain by mutableStateOf<ChainView?>(null)
        private set
    var expanded by mutableStateOf<Set<String>>(emptySet())
        private set

    // Calendar screen
    var calDay by mutableStateOf(LocalDate.now())
    var calItems by mutableStateOf<List<TaskItem>>(emptyList())
        private set
    var monthItems by mutableStateOf<List<TaskItem>>(emptyList())
        private set

    // Habits and stats
    var habits by mutableStateOf<List<HabitView>>(emptyList())
        private set
    var stats by mutableStateOf<WeekStats?>(null)
        private set

    var syncing by mutableStateOf(false)
        private set
    var pending by mutableStateOf(0u)
        private set

    /** A milestone to celebrate now (7, 30, 100, 365), shown once per day. */
    var celebrate by mutableStateOf<UInt?>(null)
        private set

    private val _messages = Channel<String>(Channel.BUFFERED)
    val messages = _messages.receiveAsFlow()

    init {
        if (configured) refresh()
        viewModelScope.launch {
            Core.dataVersion.collect { if (configured) refresh() }
        }
    }

    // ---------- setup ----------

    fun connect(url: String, token: String) {
        if (setupPhase != SetupPhase.Idle) return
        val u = url.trim().trimEnd('/').let { if (it.isNotEmpty() && "://" !in it) "https://$it" else it }
        val t = token.trim()
        if (u.isEmpty() || t.isEmpty()) {
            setupError = "Sunucu adresi ve token gerekli."
            return
        }
        setupError = null
        work.launch {
            setupPhase = SetupPhase.Connecting
            try {
                withContext(Dispatchers.IO) { core.configure(u, t) }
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
                withContext(Dispatchers.IO) { core.sync() }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                _messages.trySend("İlk senkron bitmedi: " + e.userMessage())
            }
            serverUrl = u
            configured = true
            setupPhase = SetupPhase.Idle
            changed()
        }
    }

    fun signOut() {
        work.launch {
            io(Unit) { core.signOut() }
            configured = false
            items = emptyList()
            habits = emptyList()
            WidgetUpdater.updateAll(ctx)
        }
    }

    // ---------- reading ----------

    fun refresh() {
        work.launch {
            val now = Core.today()
            if (now != today) today = now
            val l = list
            val tg = tag
            val loaded = io(emptyList()) { core.smartList(l, now, tg) }
            val subs = io(emptyMap()) {
                loaded.filter { it.subtasksTotal > 0u }
                    .associate { it.path + "#" + it.line to core.subtasks(it.path, it.line) }
            }
            items = loaded
            subtasks = subs
            overdueCount = io(0) { core.smartList(SmartList.OVERDUE, now, null).size }
            tags = io(emptyList()) { core.tags() }
            val c = io<ChainView?>(null) { core.chain(now) }
            chain = c
            val m = c?.milestone
            if (c != null && m != null && c.todayActive && !Prefs.celebrated(ctx, now, m)) celebrate = m
            habits = io(emptyList()) { core.habits(now) }
            loadCalendar()
            if (screen == Screen.Stats) stats = io(null) { core.weekStats(now) }
            pending = io(0u) { core.status().pending }
        }
    }

    fun loadStats() {
        work.launch { stats = io(null) { core.weekStats(Core.today()) } }
    }

    fun loadCalendar() {
        work.launch {
            val d = calDay
            val first = d.withDayOfMonth(1)
            val from = first.minusDays(7).toString()
            val to = first.plusMonths(1).plusDays(7).toString()
            val month = io(emptyList()) { core.agenda(from, to, true) }
            monthItems = month
            calItems = month.filter { it.date == d.toString() }
        }
    }

    fun pickDay(d: LocalDate) {
        calDay = d
        loadCalendar()
    }

    fun pickList(l: SmartList) {
        list = l
        refresh()
    }

    fun pickTag(t: String?) {
        tag = if (t == tag) null else t
        refresh()
    }

    fun toggleExpanded(key: String) {
        expanded = if (key in expanded) expanded - key else expanded + key
    }

    fun syncNow() {
        if (syncing) return
        work.launch {
            syncing = true
            try {
                val r = withContext(Dispatchers.IO) { core.sync() }
                if (r.downloaded > 0u || r.sent > 0u) {
                    _messages.trySend("Senkron tamam: ${r.downloaded} indi, ${r.sent} gitti")
                }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                _messages.trySend("Senkron olmadı: " + e.userMessage())
            } finally {
                syncing = false
                changed()
            }
        }
    }

    // ---------- tasks ----------

    fun setDone(task: TaskItem, done: Boolean) {
        work.launch {
            val r = attempt(null) { core.setDone(task.ref(), task.text, done, Core.today()) } ?: return@launch
            if (done && r.nextDate != null) _messages.trySend("Tekrar: sonraki ${shortDate(r.nextDate!!)}")
            changed()
        }
    }

    fun parse(text: String, ignore: List<String>): QuickParse? =
        try { core.parseQuick(text, Core.today(), ignore) } catch (e: Exception) { null }

    /** Adds what the quick add sheet built. [date] overrides the parsed date when the
     *  calendar opened the sheet on a day. */
    fun addQuick(p: QuickParse, subtasks: List<String>, fallbackDate: String?, priority: Int?) {
        work.launch {
            val text = p.text.trim()
            if (text.isEmpty()) return@launch
            val draft = TaskDraft(
                text = text,
                date = p.date ?: fallbackDate ?: Core.today(),
                start = p.start,
                end = p.end,
                priority = priority ?: p.priority,
                recur = p.recur,
            )
            val ok = attempt(null) {
                if (subtasks.isEmpty()) core.addTask(draft, Core.today())
                else core.addTaskTree(draft, subtasks, Core.today())
            }
            if (ok != null) changed()
        }
    }

    fun addSubtask(parent: TaskItem, text: String) {
        if (text.isBlank()) return
        work.launch {
            val draft = TaskDraft(text = text.trim(), date = null, start = null, end = null, priority = 0)
            if (attempt(null) { core.addSubtask(parent.ref(), draft) } != null) {
                expanded = expanded + (parent.path + "#" + parent.line)
                changed()
            }
        }
    }

    fun edit(task: TaskItem, change: TaskChange) {
        work.launch {
            if (attempt(null) { core.updateTask(task.ref(), change, Core.today()) } != null) changed()
        }
    }

    /** Moves a task to [date], keeping or setting its time block. */
    fun move(task: TaskItem, date: String, start: String?, end: String?) {
        val s = start ?: ""
        val e = if (start == null) "" else (end ?: "")
        edit(task, TaskChange(text = null, date = date, start = s, end = e, priority = null, done = null))
    }

    fun delete(task: TaskItem) {
        work.launch {
            if (attempt(null) { core.deleteTask(task.ref(), true) } != null) {
                _messages.trySend("Silindi")
                changed()
            }
        }
    }

    fun carryOver() {
        work.launch {
            val n = attempt(0u) { core.carryOver(Core.today()) } ?: 0u
            if (n > 0u) _messages.trySend("$n görev bugüne taşındı")
            changed()
        }
    }

    // ---------- habits ----------

    fun logHabit(h: HabitView, op: HabitOp, date: String = Core.today()) {
        work.launch {
            if (attempt(null) { core.logHabit(h.id, date, op, Core.today()) } != null) changed()
        }
    }

    fun saveHabit(id: String?, draft: HabitDraft) {
        work.launch {
            val ok = attempt(null) {
                if (id == null) core.addHabit(draft, Core.today()) else core.editHabit(id, draft)
            }
            if (ok != null) changed()
        }
    }

    fun archiveHabit(h: HabitView) {
        work.launch {
            if (attempt(null) { core.archiveHabit(h.id) } != null) {
                _messages.trySend("${h.name} arşive kaldırıldı")
                changed()
            }
        }
    }

    fun celebrated() {
        val m = celebrate ?: return
        Prefs.markCelebrated(ctx, Core.today(), m)
        celebrate = null
    }

    fun message(s: String) {
        _messages.trySend(s)
    }

    // ---------- helpers ----------

    /** Runs a change; shows the error and returns [fallback]-or-null when it fails. */
    private suspend fun <T> attempt(fallback: T?, block: () -> T): T? = withContext(Dispatchers.IO) {
        try {
            block()
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            _messages.trySend(e.userMessage())
            fallback
        }
    }

    /** After every change: send in a moment, redraw widgets, read again. */
    private fun changed() {
        SyncScheduler.flushSoon(ctx)
        work.launch { WidgetUpdater.updateAll(ctx) }
        Core.notifyChanged()
    }
}

fun Exception.userMessage(): String = when (this) {
    is CoreException.NotConfigured -> "Önce sunucuyu bağla."
    is CoreException.Insecure -> "Sunucu adresi https:// ile başlamalı. Ayarlardan adresi düzeltip yeniden bağlan."
    is CoreException.Unauthorized -> "Token yanlış."
    is CoreException.Network -> "Bağlantı yok. Değişiklik cihazda, sonra gönderilecek."
    is CoreException.Server -> "Sunucu hatası ($status)."
    is CoreException.NotFound -> "Bulunamadı."
    is CoreException.Conflict -> "Bu arada değişmiş, yenileyip tekrar dene."
    is CoreException.Storage -> "Cihazda kaydedilemedi."
    else -> message ?: "Bir şey ters gitti."
}

private val months = listOf("Oca", "Şub", "Mar", "Nis", "May", "Haz", "Tem", "Ağu", "Eyl", "Eki", "Kas", "Ara")

fun shortDate(iso: String): String = try {
    val d = LocalDate.parse(iso)
    "${d.dayOfMonth} ${months[d.monthValue - 1]}"
} catch (e: Exception) {
    iso
}
