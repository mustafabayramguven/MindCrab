package app.mindcrab.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.KeyboardArrowLeft
import androidx.compose.material.icons.automirrored.filled.KeyboardArrowRight
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.ArrowDropDown
import androidx.compose.material.icons.filled.Check
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.FloatingActionButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.viewModelScope
import app.mindcrab.Core
import app.mindcrab.core.EditResult
import app.mindcrab.core.MindCrab
import app.mindcrab.core.TaskDraft
import app.mindcrab.core.TaskItem
import app.mindcrab.core.TaskRef
import app.mindcrab.ui.calendar.AgendaView
import app.mindcrab.ui.calendar.CalendarActions
import app.mindcrab.ui.calendar.CalendarView
import app.mindcrab.ui.calendar.DatePickDialog
import app.mindcrab.ui.calendar.EditOutcome
import app.mindcrab.ui.calendar.EditorRequest
import app.mindcrab.ui.calendar.MonthView
import app.mindcrab.ui.calendar.TaskEditorDialog
import app.mindcrab.ui.calendar.TaskForm
import app.mindcrab.ui.calendar.TaskSheet
import app.mindcrab.ui.calendar.TimeGridView
import app.mindcrab.ui.calendar.calendarTitle
import app.mindcrab.ui.calendar.changeFor
import app.mindcrab.ui.calendar.dayKey
import app.mindcrab.ui.calendar.formatMinutes
import app.mindcrab.ui.calendar.message
import app.mindcrab.ui.calendar.range
import app.mindcrab.ui.calendar.shift
import kotlinx.coroutines.launch
import java.time.LocalDate
import kotlin.math.abs

/**
 * "Takvim": day / 3-day / week time grid, month grid and a 30-day agenda, with
 * creating, editing, ticking and deleting tasks (and their subtasks).
 */
@Composable
fun CalendarTab(vm: MainViewModel, onOpenNote: (String) -> Unit) {
    val context = LocalContext.current.applicationContext
    val actions = remember(vm) { CalendarActions(context, vm.viewModelScope) }
    val snackbar = remember { SnackbarHostState() }
    val uiScope = rememberCoroutineScope()

    fun say(message: String) {
        uiScope.launch {
            snackbar.currentSnackbarData?.dismiss()
            snackbar.showSnackbar(message)
        }
    }

    var viewName by rememberSaveable { mutableStateOf(CalendarView.ThreeDay.name) }
    val view = CalendarView.entries.firstOrNull { it.name == viewName } ?: CalendarView.ThreeDay
    var anchorIso by rememberSaveable { mutableStateOf(LocalDate.now().toString()) }
    val today = LocalDate.now()
    val anchor = parseDate(anchorIso) ?: today

    fun goTo(date: LocalDate) {
        anchorIso = date.toString()
    }

    fun showView(v: CalendarView) {
        viewName = v.name
    }

    val range = view.range(anchor)
    val from = range.start.toString()
    val to = range.end.toString()
    // One cache key for every range: the last result stays on screen while the next
    // range loads (views only draw the tasks of the days they show).
    val load by rememberCoreLoad("calendar", from, to) { it.agenda(from, to, true) }

    var sheetTask by remember { mutableStateOf<TaskItem?>(null) }
    var editor by remember { mutableStateOf<EditorRequest?>(null) }
    var editorSaving by remember { mutableStateOf(false) }
    var editorError by remember { mutableStateOf<String?>(null) }
    var pickJump by remember { mutableStateOf(false) }

    fun openEditor(request: EditorRequest) {
        editorError = null
        editorSaving = false
        editor = request
    }

    fun save(request: EditorRequest, form: TaskForm) {
        val todayIso = Core.today()
        val task = request.task
        val block: (MindCrab) -> EditResult
        if (task == null) {
            val start = form.start?.let { formatMinutes(it) }
            val draft = TaskDraft(
                text = form.text,
                date = form.date.toString(),
                start = start,
                end = if (start != null) form.end?.let { formatMinutes(it) } else null,
                priority = form.priority,
            )
            block = { it.addTask(draft, todayIso) }
        } else {
            val change = changeFor(task, form)
            if (change == null) {
                editor = null
                return
            }
            val ref = TaskRef(path = task.path, line = task.line, raw = task.raw)
            block = { it.updateTask(ref, change, todayIso) }
        }
        editorSaving = true
        editorError = null
        actions.run(block) { outcome ->
            editorSaving = false
            when (outcome) {
                is EditOutcome.Done -> {
                    editor = null
                    if (form.date !in range) goTo(form.date)
                    outcome.message()?.let { say(it) }
                }
                EditOutcome.Conflict -> {
                    editor = null
                    outcome.message()?.let { say(it) }
                }
                is EditOutcome.Failed -> {
                    editorError = outcome.message
                }
            }
        }
    }

    Box(Modifier.fillMaxSize()) {
        Column(Modifier.fillMaxSize()) {
            CalendarToolbar(
                title = calendarTitle(view, anchor, today),
                view = view,
                onTitleClick = { pickJump = true },
                onPrev = { goTo(view.shift(anchor, -1)) },
                onNext = { goTo(view.shift(anchor, 1)) },
                onToday = { goTo(today) },
                onView = { showView(it) },
            )
            Box(
                Modifier
                    .weight(1f)
                    .fillMaxWidth()
                    .pointerInput(view, anchorIso) {
                        // Horizontal swipe: previous / next period.
                        val threshold = 72.dp.toPx()
                        var total = 0f
                        detectHorizontalDragGestures(
                            onDragStart = { total = 0f },
                            onDragCancel = { total = 0f },
                            onDragEnd = {
                                if (abs(total) > threshold) {
                                    goTo(view.shift(anchor, if (total > 0) -1 else 1))
                                }
                                total = 0f
                            },
                        ) { change, dragAmount ->
                            change.consume()
                            total += dragAmount
                        }
                    },
            ) {
                when (val s = load) {
                    Load.Loading -> LoadingBox()
                    is Load.Failed -> ErrorState(s.message)
                    is Load.Ready -> {
                        val tasks = s.value
                        val byDate = remember(tasks) { tasks.groupBy { it.dayKey() } }
                        val isDone: (TaskItem) -> Boolean = { vm.isDone(it) }
                        val openTask: (TaskItem) -> Unit = { sheetTask = it }
                        when (view) {
                            CalendarView.Day, CalendarView.ThreeDay, CalendarView.Week -> TimeGridView(
                                days = range.days,
                                today = today,
                                tasksByDate = byDate,
                                isDone = isDone,
                                onTaskClick = openTask,
                                onSlotClick = { date, hour -> openEditor(EditorRequest(task = null, date = date, startHour = hour)) },
                                onDayClick = { date ->
                                    goTo(date)
                                    showView(CalendarView.Day)
                                },
                                modifier = Modifier.fillMaxSize(),
                            )
                            CalendarView.Month -> MonthView(
                                anchor = anchor,
                                days = range.days,
                                today = today,
                                tasksByDate = byDate,
                                isDone = isDone,
                                onDayClick = { date ->
                                    goTo(date)
                                    showView(CalendarView.Day)
                                },
                                onTaskClick = openTask,
                                modifier = Modifier.fillMaxSize(),
                            )
                            CalendarView.Agenda -> AgendaView(
                                range = range,
                                today = today,
                                tasksByDate = byDate,
                                isDone = isDone,
                                onToggle = { vm.toggle(it) },
                                onTaskClick = openTask,
                                modifier = Modifier.fillMaxSize(),
                            )
                        }
                    }
                }
            }
        }

        FloatingActionButton(
            onClick = { openEditor(EditorRequest(task = null, date = anchor)) },
            modifier = Modifier
                .align(Alignment.BottomEnd)
                .padding(16.dp),
        ) {
            Icon(Icons.Filled.Add, contentDescription = "Yeni görev")
        }
        SnackbarHost(
            hostState = snackbar,
            modifier = Modifier
                .align(Alignment.BottomCenter)
                .padding(bottom = 80.dp),
        )
    }

    sheetTask?.let { target ->
        key(target.path, target.line) {
            TaskSheet(
                target = target,
                actions = actions,
                isDone = { vm.isDone(it) },
                onToggle = { vm.toggle(it) },
                onMessage = { say(it) },
                onDismiss = { sheetTask = null },
                onEdit = { task ->
                    sheetTask = null
                    openEditor(EditorRequest(task = task, date = parseDate(task.date) ?: anchor))
                },
                onOpenNote = onOpenNote,
            )
        }
    }

    editor?.let { request ->
        TaskEditorDialog(
            request = request,
            saving = editorSaving,
            error = editorError,
            onDismiss = { editor = null },
            onSave = { form -> save(request, form) },
        )
    }

    if (pickJump) {
        DatePickDialog(
            initial = anchor,
            onDismiss = { pickJump = false },
            onPick = {
                goTo(it)
                pickJump = false
            },
        )
    }
}

@Composable
private fun CalendarToolbar(
    title: String,
    view: CalendarView,
    onTitleClick: () -> Unit,
    onPrev: () -> Unit,
    onNext: () -> Unit,
    onToday: () -> Unit,
    onView: (CalendarView) -> Unit,
) {
    var menuOpen by remember { mutableStateOf(false) }
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(horizontal = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        IconButton(onClick = onPrev) {
            Icon(Icons.AutoMirrored.Filled.KeyboardArrowLeft, contentDescription = "Önceki")
        }
        IconButton(onClick = onNext) {
            Icon(Icons.AutoMirrored.Filled.KeyboardArrowRight, contentDescription = "Sonraki")
        }
        Text(
            text = title,
            style = MaterialTheme.typography.titleMedium,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier
                .weight(1f)
                .clip(RoundedCornerShape(8.dp))
                .clickable(onClick = onTitleClick)
                .padding(horizontal = 6.dp, vertical = 8.dp),
        )
        TextButton(onClick = onToday, contentPadding = PaddingValues(horizontal = 10.dp)) {
            Text("Bugün")
        }
        Box {
            TextButton(
                onClick = { menuOpen = true },
                contentPadding = PaddingValues(start = 10.dp, end = 4.dp),
            ) {
                Text(view.label, maxLines = 1)
                Icon(Icons.Filled.ArrowDropDown, contentDescription = "Görünüm")
            }
            DropdownMenu(expanded = menuOpen, onDismissRequest = { menuOpen = false }) {
                CalendarView.entries.forEach { v ->
                    DropdownMenuItem(
                        text = { Text(v.label) },
                        onClick = {
                            menuOpen = false
                            onView(v)
                        },
                        leadingIcon = { Icon(v.icon, contentDescription = null) },
                        trailingIcon = if (v == view) {
                            { Icon(Icons.Filled.Check, contentDescription = null) }
                        } else {
                            null
                        },
                    )
                }
            }
        }
    }
}
