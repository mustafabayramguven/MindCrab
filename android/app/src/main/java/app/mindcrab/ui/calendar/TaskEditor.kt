package app.mindcrab.ui.calendar

import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.Event
import androidx.compose.material.icons.outlined.Flag
import androidx.compose.material.icons.outlined.Schedule
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DatePicker
import androidx.compose.material3.DatePickerDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TimePicker
import androidx.compose.material3.rememberDatePickerState
import androidx.compose.material3.rememberTimePickerState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import app.mindcrab.ui.longDate
import app.mindcrab.ui.parseDate
import kotlinx.coroutines.delay
import java.time.Instant
import java.time.LocalDate
import java.time.LocalTime
import java.time.ZoneOffset

private const val LAST_MINUTE = DAY_MINUTES - 1

/** A start for a new timed task: the next full hour today, else 09:00. */
private fun defaultStart(date: LocalDate): Int {
    if (date == LocalDate.now()) {
        val next = LocalTime.now().hour + 1
        if (next <= 23) return next * 60
    }
    return 9 * 60
}

private fun plusHour(start: Int): Int = (start + 60).coerceAtMost(LAST_MINUTE)

/**
 * Create or edit a task: text, day, all-day or a start/end time, priority.
 * [onSave] gets a validated form; [saving] disables the buttons, [error] comes from
 * the core.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun TaskEditorDialog(
    request: EditorRequest,
    saving: Boolean,
    error: String?,
    onDismiss: () -> Unit,
    onSave: (TaskForm) -> Unit,
) {
    val task = request.task
    val initialStart: Int? = if (task != null) parseMinutes(task.time) else request.startHour?.let { it * 60 }
    val initialEnd: Int? = if (task != null) {
        parseMinutes(task.end)?.takeIf { initialStart != null && it > initialStart }
    } else {
        initialStart?.let { plusHour(it) }
    }

    var text by remember(request) { mutableStateOf(task?.text.orEmpty()) }
    var date by remember(request) { mutableStateOf(task?.let { parseDate(it.date) } ?: request.date) }
    var allDay by remember(request) { mutableStateOf(initialStart == null) }
    var start by remember(request) { mutableStateOf(initialStart) }
    var end by remember(request) { mutableStateOf(initialEnd) }
    var priority by remember(request) { mutableStateOf(task?.priority ?: 0) }
    var localError by remember(request) { mutableStateOf<String?>(null) }

    var pickDate by remember { mutableStateOf(false) }
    var pickStart by remember { mutableStateOf(false) }
    var pickEnd by remember { mutableStateOf(false) }

    val focus = remember { FocusRequester() }
    if (task == null) {
        LaunchedEffect(request) {
            delay(150)
            runCatching { focus.requestFocus() }
        }
    }

    fun changeAllDay(value: Boolean) {
        allDay = value
        if (!value && start == null) {
            val s = defaultStart(date)
            start = s
            end = plusHour(s)
        }
        localError = null
    }

    fun submit() {
        val t = text.trim()
        val s = start
        val e = end
        localError = when {
            t.isEmpty() -> "Görev metni boş olamaz."
            !allDay && s == null -> "Başlangıç saatini seç."
            !allDay && s != null && e != null && e <= s -> "Bitiş saati başlangıçtan sonra olmalı."
            else -> null
        }
        if (localError != null) return
        onSave(
            TaskForm(
                text = t,
                date = date,
                allDay = allDay,
                start = if (allDay) null else s,
                end = if (allDay) null else e,
                priority = priority,
            ),
        )
    }

    AlertDialog(
        onDismissRequest = { if (!saving) onDismiss() },
        title = { Text(if (task == null) "Yeni görev" else "Görevi düzenle") },
        text = {
            Column(
                modifier = Modifier.verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                OutlinedTextField(
                    value = text,
                    onValueChange = {
                        text = it
                        localError = null
                    },
                    label = { Text("Görev") },
                    maxLines = 4,
                    keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences),
                    modifier = Modifier
                        .fillMaxWidth()
                        .focusRequester(focus),
                )
                Spacer(Modifier.height(4.dp))
                EditorRow(
                    icon = { Icon(Icons.Outlined.Event, contentDescription = null) },
                    label = "Tarih",
                    value = longDate(date) + if (date.year != LocalDate.now().year) " ${date.year}" else "",
                    onClick = { pickDate = true },
                )
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .clip(RoundedCornerShape(12.dp))
                        .clickable { changeAllDay(!allDay) }
                        .padding(start = 4.dp, top = 4.dp, bottom = 4.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Icon(Icons.Outlined.Schedule, contentDescription = null)
                    Spacer(Modifier.width(16.dp))
                    Text("Tüm gün", style = MaterialTheme.typography.bodyLarge, modifier = Modifier.weight(1f))
                    Switch(checked = allDay, onCheckedChange = { changeAllDay(it) })
                }
                if (!allDay) {
                    EditorRow(
                        icon = { Spacer(Modifier.size(24.dp)) },
                        label = "Başlangıç",
                        value = start?.let { formatMinutes(it) } ?: "Seç",
                        onClick = { pickStart = true },
                    )
                    EditorRow(
                        icon = { Spacer(Modifier.size(24.dp)) },
                        label = "Bitiş",
                        value = end?.let { formatMinutes(it) } ?: "Yok",
                        onClick = { pickEnd = true },
                        trailing = if (end != null) {
                            {
                                IconButton(onClick = {
                                    end = null
                                    localError = null
                                }) {
                                    Icon(Icons.Outlined.Close, contentDescription = "Bitişi kaldır")
                                }
                            }
                        } else {
                            null
                        },
                    )
                }
                Spacer(Modifier.height(4.dp))
                Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.padding(start = 4.dp)) {
                    Icon(Icons.Outlined.Flag, contentDescription = null)
                    Spacer(Modifier.width(16.dp))
                    Text("Öncelik", style = MaterialTheme.typography.bodyLarge)
                }
                val initialPriority = task?.priority ?: 0
                val choices = if (PRIORITY_CHOICES.any { it.first == initialPriority }) {
                    PRIORITY_CHOICES
                } else {
                    PRIORITY_CHOICES + (initialPriority to priorityLabel(initialPriority))
                }
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .horizontalScroll(rememberScrollState()),
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    choices.forEach { (value, label) ->
                        FilterChip(
                            selected = priority == value,
                            onClick = { priority = value },
                            label = { Text(label) },
                        )
                    }
                }
                val shownError = localError ?: error
                if (shownError != null) {
                    Spacer(Modifier.height(4.dp))
                    Text(
                        text = shownError,
                        color = MaterialTheme.colorScheme.error,
                        style = MaterialTheme.typography.bodyMedium,
                    )
                }
            }
        },
        confirmButton = {
            TextButton(onClick = { submit() }, enabled = !saving) {
                Text(if (saving) "Kaydediliyor…" else "Kaydet")
            }
        },
        dismissButton = {
            TextButton(onClick = onDismiss, enabled = !saving) { Text("Vazgeç") }
        },
    )

    if (pickDate) {
        DatePickDialog(
            initial = date,
            onDismiss = { pickDate = false },
            onPick = {
                date = it
                pickDate = false
            },
        )
    }
    if (pickStart) {
        TimePickDialog(
            title = "Başlangıç saati",
            initialMinutes = start ?: defaultStart(date),
            onDismiss = { pickStart = false },
            onPick = { picked ->
                val oldStart = start
                val oldEnd = end
                start = picked
                // Keep the length when the start moves, like other calendars do.
                if (oldEnd != null) {
                    val length = if (oldStart != null && oldEnd > oldStart) oldEnd - oldStart else 60
                    end = (picked + length).coerceAtMost(LAST_MINUTE)
                }
                localError = null
                pickStart = false
            },
        )
    }
    if (pickEnd) {
        TimePickDialog(
            title = "Bitiş saati",
            initialMinutes = end ?: start?.let { plusHour(it) } ?: defaultStart(date),
            onDismiss = { pickEnd = false },
            onPick = {
                end = it
                localError = null
                pickEnd = false
            },
        )
    }
}

@Composable
private fun EditorRow(
    icon: @Composable () -> Unit,
    label: String,
    value: String,
    onClick: () -> Unit,
    trailing: (@Composable () -> Unit)? = null,
) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(12.dp))
            .clickable(onClick = onClick)
            .padding(start = 4.dp, top = 10.dp, bottom = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        icon()
        Spacer(Modifier.width(16.dp))
        Text(
            text = label,
            style = MaterialTheme.typography.bodyLarge,
            modifier = Modifier.weight(1f),
        )
        Text(
            text = value,
            style = MaterialTheme.typography.bodyLarge,
            color = MaterialTheme.colorScheme.primary,
        )
        if (trailing != null) trailing() else Spacer(Modifier.width(12.dp))
    }
}

/** Material date picker for a local date (the picker works in UTC milliseconds). */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun DatePickDialog(initial: LocalDate, onDismiss: () -> Unit, onPick: (LocalDate) -> Unit) {
    val state = rememberDatePickerState(
        initialSelectedDateMillis = initial.atStartOfDay(ZoneOffset.UTC).toInstant().toEpochMilli(),
    )
    DatePickerDialog(
        onDismissRequest = onDismiss,
        confirmButton = {
            TextButton(onClick = {
                val millis = state.selectedDateMillis
                if (millis != null) {
                    onPick(Instant.ofEpochMilli(millis).atZone(ZoneOffset.UTC).toLocalDate())
                } else {
                    onDismiss()
                }
            }) { Text("Tamam") }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) { Text("Vazgeç") }
        },
    ) {
        DatePicker(state = state)
    }
}

/** 24-hour time picker in a dialog (Material 3 1.3 has no TimePickerDialog). */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun TimePickDialog(
    title: String,
    initialMinutes: Int,
    onDismiss: () -> Unit,
    onPick: (Int) -> Unit,
) {
    val minutes = initialMinutes.coerceIn(0, LAST_MINUTE)
    val state = rememberTimePickerState(
        initialHour = minutes / 60,
        initialMinute = minutes % 60,
        is24Hour = true,
    )
    Dialog(
        onDismissRequest = onDismiss,
        properties = DialogProperties(usePlatformDefaultWidth = false),
    ) {
        Surface(
            shape = MaterialTheme.shapes.extraLarge,
            color = MaterialTheme.colorScheme.surfaceContainerHigh,
            tonalElevation = 6.dp,
            modifier = Modifier.padding(horizontal = 24.dp),
        ) {
            Column(
                modifier = Modifier.padding(24.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Text(
                    text = title,
                    style = MaterialTheme.typography.labelLarge,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier
                        .align(Alignment.Start)
                        .padding(bottom = 16.dp),
                )
                TimePicker(state = state)
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.End,
                ) {
                    TextButton(onClick = onDismiss) { Text("Vazgeç") }
                    TextButton(onClick = { onPick(state.hour * 60 + state.minute) }) { Text("Tamam") }
                }
            }
        }
    }
}
