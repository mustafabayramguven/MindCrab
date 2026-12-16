package app.mindcrab.widget

import android.content.Context
import app.mindcrab.Core
import app.mindcrab.core.MindCrab
import app.mindcrab.core.TaskItem
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.time.LocalDate

/** One line of the agenda or today widget. */
internal sealed interface ListEntry {
    /** A day title in the multi-day agenda ("Yarın", "Cuma, 18 Aralık"). */
    data class DayHeader(val date: LocalDate, val label: String) : ListEntry

    data class Row(
        val task: TaskItem,
        /** 0 for a list item, 1+ for a subtask shown under its parent. */
        val indent: Int,
        val overdue: Boolean,
    ) : ListEntry
}

/** What the agenda and today widgets show, read from the device copy only. */
internal data class TaskListSnapshot(
    val kind: Kind,
    override val day: LocalDate,
    val options: WidgetOptions,
    val entries: List<ListEntry> = emptyList(),
    /** Top-level tasks in the range, done ones included. */
    val total: Int = 0,
    val done: Int = 0,
    /** Open top-level tasks shown (today widget badge). */
    val open: Int = 0,
    /** Open tasks dated before today. */
    val overdueCount: Int = 0,
    override val version: Long = 0,
    override val tick: Long = 0,
) : WidgetData {
    enum class Kind { Ready, NotConfigured, Error }

    companion object {
        private class Parts(
            val entries: List<ListEntry>,
            val total: Int,
            val done: Int,
            val open: Int,
            val overdueCount: Int,
        )

        /** "Günlük ajanda": today, the next 3 days or the next 7 days, by day then time. */
        suspend fun loadAgenda(context: Context, appWidgetId: Int): TaskListSnapshot =
            load(context, appWidgetId, WidgetKind.Agenda) { core, date, options ->
                val dayView = core.day(date.toString())
                val extraDays = when (options.range) {
                    WidgetRange.ThreeDays -> 2L
                    WidgetRange.Week -> 6L
                    else -> 0L
                }
                val all: List<TaskItem>
                val days: List<Pair<LocalDate, List<TaskItem>>>
                if (extraDays == 0L) {
                    all = dayView.today
                    days = listOf(date to all)
                } else {
                    all = core.agenda(date.toString(), date.plusDays(extraDays).toString(), true)
                    val byDate = all.groupBy { it.date }
                    days = (0L..extraDays).map { offset ->
                        val d = date.plusDays(offset)
                        d to byDate[d.toString()].orEmpty()
                    }
                }
                val entries = ArrayList<ListEntry>()
                for ((d, tasks) in days) {
                    val visible = tasks.filter { options.showDone || !it.done }
                    if (visible.isEmpty()) continue
                    if (extraDays > 0L) entries += ListEntry.DayHeader(d, turkishDayLabel(d, date))
                    entries += withSubtasks(core, visible, options, overdue = false)
                }
                Parts(
                    entries = entries,
                    total = all.size,
                    done = all.count { it.done },
                    open = all.count { !it.done },
                    overdueCount = dayView.overdue.count { !it.done },
                )
            }

        /** "Bugün yapılacaklar": overdue (optional), today's open tasks, then today's done ones. */
        suspend fun loadToday(context: Context, appWidgetId: Int): TaskListSnapshot =
            load(context, appWidgetId, WidgetKind.Today) { core, date, options ->
                val dayView = core.day(date.toString())
                val overdueOpen = dayView.overdue.filter { !it.done }
                val overdue = if (options.range == WidgetRange.TodayOverdue) overdueOpen else emptyList()
                val openToday = dayView.today.filter { !it.done }
                val doneToday = if (options.showDone) dayView.today.filter { it.done } else emptyList()
                val entries = withSubtasks(core, overdue, options, overdue = true) +
                    withSubtasks(core, openToday + doneToday, options, overdue = false)
                Parts(
                    entries = entries,
                    total = dayView.today.size,
                    done = dayView.today.count { it.done },
                    open = overdue.size + openToday.size,
                    overdueCount = overdueOpen.size,
                )
            }

        private suspend fun load(
            context: Context,
            appWidgetId: Int,
            kind: WidgetKind,
            read: (MindCrab, LocalDate, WidgetOptions) -> Parts,
        ): TaskListSnapshot {
            val version = Core.dataVersion.value
            val tick = WidgetUpdater.tick.value
            val date = LocalDate.now()
            return withContext(Dispatchers.IO) {
                val options = WidgetConfig.load(context, appWidgetId, kind)
                try {
                    val core = Core.get(context)
                    if (!core.status().configured) {
                        TaskListSnapshot(Kind.NotConfigured, date, options, version = version, tick = tick)
                    } else {
                        val parts = read(core, date, options)
                        TaskListSnapshot(
                            kind = Kind.Ready,
                            day = date,
                            options = options,
                            entries = parts.entries,
                            total = parts.total,
                            done = parts.done,
                            open = parts.open,
                            overdueCount = parts.overdueCount,
                            version = version,
                            tick = tick,
                        )
                    }
                } catch (e: CancellationException) {
                    throw e
                } catch (e: Exception) {
                    TaskListSnapshot(Kind.Error, date, options, version = version, tick = tick)
                }
            }
        }

        private data class TaskKey(val path: String, val line: UInt)

        private fun keyOf(task: TaskItem) = TaskKey(task.path, task.line)

        /**
         * [tasks] as rows; with "alt görevleri göster" each task with subtasks is followed by
         * them (all depths, file order, indented). A subtask that has its own date in the same
         * group is shown once, under its parent.
         */
        private fun withSubtasks(
            core: MindCrab,
            tasks: List<TaskItem>,
            options: WidgetOptions,
            overdue: Boolean,
        ): List<ListEntry.Row> {
            if (!options.showSubtasks) return tasks.map { ListEntry.Row(it, 0, overdue) }
            val children = HashMap<TaskKey, List<TaskItem>>()
            for (task in tasks) {
                if (task.subtasksTotal > 0u) {
                    children[keyOf(task)] = orFallback(emptyList()) { core.subtasks(task.path, task.line) }
                }
            }
            val underParent = HashSet<TaskKey>()
            for (list in children.values) for (child in list) underParent += keyOf(child)

            val rows = ArrayList<ListEntry.Row>()
            for (task in tasks) {
                val key = keyOf(task)
                if (key in underParent) continue
                rows += ListEntry.Row(task, 0, overdue)
                val subs = children[key] ?: continue
                for (child in subs) {
                    if (!options.showDone && child.done) continue
                    val indent = (child.depth.toInt() - task.depth.toInt()).coerceIn(1, 4)
                    rows += ListEntry.Row(child, indent, overdue = false)
                }
            }
            return rows
        }
    }
}
