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
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.Flag
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import app.daycrab.Core
import app.mindcrab.core.TaskChange
import app.mindcrab.core.TaskItem
import java.time.LocalDate

private val TIME = Regex("^([01]?\\d|2[0-3]):[0-5]\\d$")

private fun normTime(s: String): String? {
    val t = s.trim().replace('.', ':')
    if (t.isEmpty()) return ""
    val full = if (t.length <= 2 && t.all { it.isDigit() }) "$t:00" else t
    if (!TIME.matches(full)) return null
    return full.padStart(5, '0')
}

@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
fun EditSheet(vm: MainViewModel, task: TaskItem, onClose: () -> Unit) {
    val state = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    var text by remember(task) { mutableStateOf(task.text) }
    var date by remember(task) { mutableStateOf(task.date) }
    var start by remember(task) { mutableStateOf(task.time ?: "") }
    var end by remember(task) { mutableStateOf(task.end ?: "") }
    var prio by remember(task) { mutableStateOf(task.priority) }
    var askDelete by remember { mutableStateOf(false) }
    val today = LocalDate.parse(Core.today())
    val s = normTime(start)
    val e = normTime(end)
    val timesOk = s != null && e != null && !(s.isEmpty() && e.isNotEmpty())

    ModalBottomSheet(onDismissRequest = onClose, sheetState = state) {
        Column(Modifier.fillMaxWidth().padding(horizontal = 16.dp).padding(bottom = 16.dp).imePadding()) {
            Text("Görevi düzenle", style = MaterialTheme.typography.titleLarge)
            Spacer(Modifier.height(8.dp))
            OutlinedTextField(value = text, onValueChange = { text = it }, modifier = Modifier.fillMaxWidth())

            Text("Gün", style = MaterialTheme.typography.labelLarge, modifier = Modifier.padding(top = 12.dp))
            FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                val options = listOf(
                    "Bugün" to today.toString(),
                    "Yarın" to today.plusDays(1).toString(),
                    "Hafta sonu" to today.plusDays(((6 - today.dayOfWeek.value + 7) % 7).toLong().coerceAtLeast(1)).toString(),
                    "Gelecek hafta" to today.plusDays(7).toString(),
                )
                options.forEach { (label, d) ->
                    FilterChip(selected = date == d, onClick = { date = d }, label = { Text(label) })
                }
                val other = date
                if (other != null && options.none { it.second == other }) {
                    FilterChip(selected = true, onClick = {}, label = { Text(shortDate(other)) })
                }
            }

            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.padding(top = 8.dp)) {
                OutlinedTextField(
                    value = start, onValueChange = { start = it }, label = { Text("Başlangıç") },
                    placeholder = { Text("09:00") }, singleLine = true, isError = s == null,
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                    modifier = Modifier.weight(1f),
                )
                OutlinedTextField(
                    value = end, onValueChange = { end = it }, label = { Text("Bitiş") },
                    placeholder = { Text("10:00") }, singleLine = true, isError = e == null,
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                    modifier = Modifier.weight(1f),
                )
            }

            Text("Öncelik", style = MaterialTheme.typography.labelLarge, modifier = Modifier.padding(top = 12.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                listOf(0, 1, 2, 3).forEach { p ->
                    FilterChip(
                        selected = prio == p,
                        onClick = { prio = p },
                        label = { Text(priorityLabel(p)) },
                        leadingIcon = if (priorityColor(p) != null) {
                            { Icon(Icons.Filled.Flag, null, tint = priorityColor(p)!!, modifier = Modifier.size(16.dp)) }
                        } else null,
                    )
                }
            }

            Spacer(Modifier.height(16.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedButton(onClick = { askDelete = true }) {
                    Icon(Icons.Filled.Delete, null, Modifier.size(18.dp))
                    Text(" Sil")
                }
                Spacer(Modifier.weight(1f))
                TextButton(onClick = onClose) { Text("Vazgeç") }
                Button(
                    enabled = text.isNotBlank() && timesOk,
                    onClick = {
                        vm.edit(
                            task,
                            TaskChange(
                                text = text.trim().takeIf { it != task.text },
                                date = date.takeIf { it != task.date },
                                start = s.takeIf { it != (task.time ?: "") },
                                end = e.takeIf { it != (task.end ?: "") || s != (task.time ?: "") },
                                priority = prio.takeIf { it != task.priority },
                                done = null,
                            ),
                        )
                        onClose()
                    },
                ) { Text("Kaydet") }
            }
        }
    }

    if (askDelete) {
        AlertDialog(
            onDismissRequest = { askDelete = false },
            title = { Text("Görev silinsin mi?") },
            text = {
                Text(
                    if (task.subtasksTotal > 0u) "Alt görevleriyle birlikte not dosyasından silinir."
                    else "Not dosyasından silinir.",
                )
            },
            confirmButton = {
                TextButton(onClick = {
                    askDelete = false
                    vm.delete(task)
                    onClose()
                }) { Text("Sil") }
            },
            dismissButton = { TextButton(onClick = { askDelete = false }) { Text("Vazgeç") } },
        )
    }
}
