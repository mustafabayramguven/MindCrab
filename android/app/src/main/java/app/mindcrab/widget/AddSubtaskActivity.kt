package app.mindcrab.widget

import android.app.DatePickerDialog
import android.app.TimePickerDialog
import android.os.Bundle
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.outlined.Event
import androidx.compose.material.icons.outlined.Schedule
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.lifecycleScope
import app.mindcrab.Core
import app.mindcrab.core.CoreException
import app.mindcrab.core.TaskDraft
import app.mindcrab.core.TaskRef
import app.mindcrab.sync.SyncScheduler
import app.mindcrab.ui.theme.MindCrabTheme
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.time.LocalDate
import java.time.LocalTime
import java.util.Locale

/**
 * "Alt görev ekle", opened by the "+" of the big-task widget: a small card over the home
 * screen (translucent theme) with the subtask's text and an optional date and time.
 */
class AddSubtaskActivity : ComponentActivity() {

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        val path = intent?.getStringExtra(EXTRA_PATH)
        val line = intent?.getIntExtra(EXTRA_LINE, 0) ?: 0
        val parentText = intent?.getStringExtra(EXTRA_TEXT)
        if (path.isNullOrBlank() || parentText.isNullOrEmpty() || line <= 0) {
            finish()
            return
        }

        setContent {
            MindCrabTheme {
                var saving by remember { mutableStateOf(false) }
                AddSubtaskCard(
                    parentText = parentText,
                    saving = saving,
                    onCancel = { if (!saving) finish() },
                    onSave = { text, date, time ->
                        if (!saving) {
                            saving = true
                            save(path, line, parentText, text, date, time)
                        }
                    },
                )
            }
        }
    }

    private fun save(path: String, line: Int, parentText: String, text: String, date: LocalDate?, time: LocalTime?) {
        val app = applicationContext
        val draft = TaskDraft(
            text = text,
            date = date?.toString(),
            start = time?.let { formatTime(it) },
            end = null,
            priority = 0,
        )
        lifecycleScope.launch {
            val message = try {
                val result = withContext(Dispatchers.IO) {
                    val core = Core.get(app)
                    // The parent may have moved since the widget was drawn: find it by its text.
                    val atLine = core.taskAt(path, line.toUInt())
                    val parent = if (atLine != null && atLine.text == parentText) {
                        atLine
                    } else {
                        core.findTask(path, parentText, line.toUInt())
                    }
                    parent?.let { core.addSubtask(TaskRef(it.path, it.line, it.raw), draft) }
                }
                if (result == null) {
                    "Görev bulunamadı, widget'a dokunarak yeniden seç"
                } else {
                    if (!result.sent) SyncScheduler.flushWhenOnline(app)
                    Core.notifyChanged()
                    WidgetUpdater.updateAll(app)
                    if (result.sent) "Alt görev eklendi" else "Eklendi, bağlantı gelince gönderilecek"
                }
            } catch (e: CancellationException) {
                throw e
            } catch (e: CoreException.NotConfigured) {
                "Önce uygulamada sunucuya bağlan"
            } catch (e: CoreException.Conflict) {
                "Not başka yerde değişti, yeniden dene"
            } catch (e: CoreException.NotFound) {
                "Görev bulunamadı, widget'a dokunarak yeniden seç"
            } catch (e: Exception) {
                "Alt görev eklenemedi"
            }
            Toast.makeText(app, message, Toast.LENGTH_SHORT).show()
            finish()
        }
    }

    companion object {
        const val EXTRA_PATH = "app.mindcrab.extra.TASK_PATH"
        const val EXTRA_LINE = "app.mindcrab.extra.TASK_LINE"
        const val EXTRA_TEXT = "app.mindcrab.extra.TASK_TEXT"
    }
}

private fun formatTime(time: LocalTime): String = String.format(Locale.ROOT, "%02d:%02d", time.hour, time.minute)

@Composable
private fun AddSubtaskCard(
    parentText: String,
    saving: Boolean,
    onCancel: () -> Unit,
    onSave: (String, LocalDate?, LocalTime?) -> Unit,
) {
    val context = LocalContext.current
    var text by rememberSaveable { mutableStateOf("") }
    // Kept as strings so they survive rotation in the saved state.
    var dateText by rememberSaveable { mutableStateOf<String?>(null) }
    var timeText by rememberSaveable { mutableStateOf<String?>(null) }
    val date = dateText?.let { runCatching { LocalDate.parse(it) }.getOrNull() }
    val time = timeText?.let { runCatching { LocalTime.parse(it) }.getOrNull() }
    val focus = remember { FocusRequester() }
    LaunchedEffect(Unit) { runCatching { focus.requestFocus() } }

    val canSave = !saving && text.isNotBlank()
    val submit: () -> Unit = { if (canSave) onSave(text.trim(), date, time) }

    // Tapping the dimmed area outside the card cancels.
    Box(
        modifier = Modifier
            .fillMaxSize()
            .clickable(
                interactionSource = remember { MutableInteractionSource() },
                indication = null,
                onClick = onCancel,
            )
            .imePadding()
            .padding(24.dp),
        contentAlignment = Alignment.Center,
    ) {
        Surface(
            modifier = Modifier
                .widthIn(max = 480.dp)
                .fillMaxWidth()
                // Taps on the card itself do not cancel.
                .clickable(
                    interactionSource = remember { MutableInteractionSource() },
                    indication = null,
                    onClick = {},
                ),
            shape = RoundedCornerShape(28.dp),
            color = MaterialTheme.colorScheme.surface,
            tonalElevation = 6.dp,
            shadowElevation = 6.dp,
        ) {
            Column(modifier = Modifier.padding(24.dp)) {
                Text(
                    text = "Alt görev ekle",
                    style = MaterialTheme.typography.headlineSmall,
                    color = MaterialTheme.colorScheme.onSurface,
                )
                Spacer(Modifier.height(4.dp))
                Text(
                    text = parentText,
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
                Spacer(Modifier.height(16.dp))
                OutlinedTextField(
                    value = text,
                    onValueChange = { text = it },
                    label = { Text("Alt görev") },
                    singleLine = true,
                    enabled = !saving,
                    keyboardOptions = KeyboardOptions(
                        capitalization = KeyboardCapitalization.Sentences,
                        imeAction = ImeAction.Done,
                    ),
                    keyboardActions = KeyboardActions(onDone = { submit() }),
                    modifier = Modifier.fillMaxWidth().focusRequester(focus),
                )
                Spacer(Modifier.height(12.dp))
                Row(verticalAlignment = Alignment.CenterVertically) {
                    OutlinedButton(
                        enabled = !saving,
                        onClick = {
                            val initial = date ?: LocalDate.now()
                            DatePickerDialog(
                                context,
                                { _, year, month, day -> dateText = LocalDate.of(year, month + 1, day).toString() },
                                initial.year,
                                initial.monthValue - 1,
                                initial.dayOfMonth,
                            ).show()
                        },
                    ) {
                        Icon(Icons.Outlined.Event, contentDescription = null, modifier = Modifier.size(18.dp))
                        Spacer(Modifier.size(6.dp))
                        Text(date?.let { turkishShortDate(it.toString()) } ?: "Tarih")
                    }
                    if (date != null) {
                        IconButton(onClick = { dateText = null }, enabled = !saving) {
                            Icon(Icons.Filled.Close, contentDescription = "Tarihi kaldır")
                        }
                    } else {
                        Spacer(Modifier.size(8.dp))
                    }
                    OutlinedButton(
                        enabled = !saving,
                        onClick = {
                            val initial = time ?: LocalTime.now().withMinute(0).plusHours(1)
                            TimePickerDialog(
                                context,
                                { _, hour, minute -> timeText = formatTime(LocalTime.of(hour, minute)) },
                                initial.hour,
                                initial.minute,
                                true,
                            ).show()
                        },
                    ) {
                        Icon(Icons.Outlined.Schedule, contentDescription = null, modifier = Modifier.size(18.dp))
                        Spacer(Modifier.size(6.dp))
                        Text(time?.let { formatTime(it) } ?: "Saat")
                    }
                    if (time != null) {
                        IconButton(onClick = { timeText = null }, enabled = !saving) {
                            Icon(Icons.Filled.Close, contentDescription = "Saati kaldır")
                        }
                    }
                }
                Spacer(Modifier.height(20.dp))
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.End,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    TextButton(onClick = onCancel, enabled = !saving) { Text("İptal") }
                    Spacer(Modifier.size(8.dp))
                    Button(onClick = { submit() }, enabled = canSave) {
                        if (saving) {
                            CircularProgressIndicator(
                                modifier = Modifier.size(18.dp),
                                strokeWidth = 2.dp,
                                color = LocalContentColor.current,
                            )
                            Spacer(Modifier.size(8.dp))
                        }
                        Text("Ekle")
                    }
                }
            }
        }
    }
}
