package app.daycrab.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Event
import androidx.compose.material.icons.filled.Flag
import androidx.compose.material.icons.filled.Repeat
import androidx.compose.material.icons.filled.Schedule
import androidx.compose.material.icons.filled.Tag
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.InputChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp
import app.mindcrab.core.ChipKind

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun QuickAddSheet(vm: MainViewModel, date: String?, onClose: () -> Unit, startAt: String? = null, endAt: String? = null) {
    val state = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    ModalBottomSheet(onDismissRequest = onClose, sheetState = state) {
        QuickAddContent(vm, date, onDone = onClose, startAt = startAt, endAt = endAt)
    }
}

/** The quick add form: one line that understands "yarın 9'da #okul", chips for what it
 *  understood (tap one to keep those words as text), optional subtasks. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun QuickAddContent(vm: MainViewModel, date: String?, onDone: () -> Unit, startAt: String? = null, endAt: String? = null) {
    var text by remember { mutableStateOf("") }
    val ignore = remember { mutableStateListOf<String>() }
    val subs = remember { mutableStateListOf<String>() }
    var subText by remember { mutableStateOf("") }
    var showSubs by remember { mutableStateOf(false) }
    var priority by remember { mutableStateOf<Int?>(null) }
    val focus = remember { FocusRequester() }
    val parsed = remember(text, ignore.toList()) { if (text.isBlank()) null else vm.parse(text, ignore.toList()) }

    LaunchedEffect(Unit) { runCatching { focus.requestFocus() } }

    fun submit() {
        // `text` is cleared below at once, while `parsed` waits for the next frame: this
        // stops a quick double press from adding the task twice.
        if (text.isBlank()) return
        val raw = parsed ?: return
        if (raw.text.isBlank()) return
        val p = if (raw.start == null && startAt != null) raw.copy(start = startAt, end = endAt) else raw
        val pending = subText.trim()
        val all = if (pending.isNotEmpty()) subs + pending else subs.toList()
        vm.addQuick(p, all, date, priority)
        text = ""
        ignore.clear()
        subs.clear()
        subText = ""
        priority = null
        onDone()
    }

    Column(Modifier.fillMaxWidth().padding(horizontal = 16.dp).padding(bottom = 16.dp).imePadding()) {
        Text("Yeni görev", style = MaterialTheme.typography.titleLarge)
        Spacer(Modifier.height(8.dp))
        OutlinedTextField(
            value = text,
            onValueChange = { text = it },
            modifier = Modifier.fillMaxWidth().focusRequester(focus),
            placeholder = { Text("ör. yarın 9'da matematik ödevi #okul") },
            keyboardOptions = KeyboardOptions(
                capitalization = KeyboardCapitalization.Sentences,
                imeAction = ImeAction.Done,
            ),
            keyboardActions = KeyboardActions(onDone = { submit() }),
            singleLine = true,
        )
        Spacer(Modifier.height(8.dp))

        val chips = parsed?.chips.orEmpty()
        if (chips.isNotEmpty() || ignore.isNotEmpty()) {
            FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                chips.forEach { c ->
                    InputChip(
                        selected = true,
                        onClick = { ignore.add(c.token) },
                        label = { Text(c.label) },
                        leadingIcon = { Icon(chipIcon(c.kind), null, Modifier.size(16.dp)) },
                        trailingIcon = { Icon(Icons.Filled.Close, "Metin olarak bırak", Modifier.size(16.dp)) },
                    )
                }
                if (ignore.isNotEmpty()) {
                    TextButton(onClick = { ignore.clear() }) { Text("Geri al") }
                }
            }
        }
        if (date != null && parsed?.date == null) {
            val at = if (startAt != null && parsed?.start == null) " · $startAt" + (endAt?.let { "–$it" } ?: "") else ""
            Text("Gün: ${shortDate(date)}$at", style = MaterialTheme.typography.labelMedium)
        }

        Text("Öncelik", style = MaterialTheme.typography.labelLarge, modifier = Modifier.padding(top = 8.dp))
        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            listOf(0, 1, 2, 3).forEach { p ->
                val sel = (priority ?: parsed?.priority ?: 0) == p
                FilterChip(
                    selected = sel,
                    onClick = { priority = p },
                    label = { Text(priorityLabel(p)) },
                    leadingIcon = if (priorityColor(p) != null) {
                        { Icon(Icons.Filled.Flag, null, tint = priorityColor(p)!!, modifier = Modifier.size(16.dp)) }
                    } else null,
                )
            }
        }

        TextButton(onClick = { showSubs = !showSubs }) {
            Text(if (subs.isEmpty()) "Alt görevlere böl" else "Alt görevler (${subs.size})")
        }
        if (showSubs) {
            subs.forEachIndexed { i, s ->
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text("• $s", modifier = Modifier.weight(1f).padding(start = 8.dp))
                    IconButton(onClick = { subs.removeAt(i) }) { Icon(Icons.Filled.Close, "Kaldır") }
                }
            }
            OutlinedTextField(
                value = subText,
                onValueChange = { subText = it },
                modifier = Modifier.fillMaxWidth(),
                placeholder = { Text("Alt görev yaz, Enter ile ekle") },
                singleLine = true,
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Next),
                keyboardActions = KeyboardActions(onNext = {
                    if (subText.isNotBlank()) {
                        subs.add(subText.trim())
                        subText = ""
                    }
                }),
            )
        }

        Spacer(Modifier.height(8.dp))
        Button(
            onClick = { submit() },
            enabled = parsed?.text?.isNotBlank() == true,
            modifier = Modifier.fillMaxWidth(),
        ) { Text("Ekle") }
    }
}

fun chipIcon(kind: ChipKind) = when (kind) {
    ChipKind.DATE -> Icons.Filled.Event
    ChipKind.TIME -> Icons.Filled.Schedule
    ChipKind.REPEAT -> Icons.Filled.Repeat
    ChipKind.PRIORITY -> Icons.Filled.Flag
    ChipKind.TAG -> Icons.Filled.Tag
}
