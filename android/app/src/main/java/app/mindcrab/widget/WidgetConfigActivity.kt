package app.mindcrab.widget

import android.appwidget.AppWidgetManager
import android.content.Intent
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Close
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.lifecycleScope
import app.mindcrab.Core
import app.mindcrab.core.TaskItem
import app.mindcrab.ui.theme.MindCrabTheme
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * Options of one placed widget: opened by the launcher when the widget is placed
 * (optional on Android 12+), from the widget's long-press menu ("reconfigurable"), or by
 * a tap on the big-task widget when it has no task or lost it.
 */
class WidgetConfigActivity : ComponentActivity() {

    private var appWidgetId = AppWidgetManager.INVALID_APPWIDGET_ID

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        // Backing out of the first configuration removes the widget again.
        setResult(RESULT_CANCELED)

        appWidgetId = intent?.getIntExtra(AppWidgetManager.EXTRA_APPWIDGET_ID, AppWidgetManager.INVALID_APPWIDGET_ID)
            ?: AppWidgetManager.INVALID_APPWIDGET_ID
        val kind = WidgetKind.of(this, appWidgetId)
        if (kind == null) {
            finish()
            return
        }
        val initial = WidgetConfig.load(this, appWidgetId, kind)

        setContent {
            MindCrabTheme {
                var saving by remember { mutableStateOf(false) }
                WidgetConfigScreen(
                    kind = kind,
                    initial = initial,
                    saving = saving,
                    onCancel = { if (!saving) finish() },
                    onSave = { options ->
                        if (!saving) {
                            saving = true
                            save(options)
                        }
                    },
                )
            }
        }
    }

    private fun save(options: WidgetOptions) {
        val app = applicationContext
        val id = appWidgetId
        lifecycleScope.launch {
            withContext(Dispatchers.IO) { WidgetConfig.save(app, id, options) }
            setResult(RESULT_OK, Intent().putExtra(AppWidgetManager.EXTRA_APPWIDGET_ID, id))
            // Redraw with the new options (also the first draw of a widget just placed).
            WidgetUpdater.updateAll(app)
            finish()
        }
    }
}

private sealed interface ProjectsState {
    data object Loading : ProjectsState
    data object NotConfigured : ProjectsState
    data object Failed : ProjectsState
    data class Ready(val tasks: List<TaskItem>) : ProjectsState
}

/** The chosen big task, as stored per widget. */
private data class ProjectChoice(val path: String, val line: Int, val text: String)

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun WidgetConfigScreen(
    kind: WidgetKind,
    initial: WidgetOptions,
    saving: Boolean,
    onCancel: () -> Unit,
    onSave: (WidgetOptions) -> Unit,
) {
    var range by rememberSaveable { mutableStateOf(initial.range) }
    var showDone by rememberSaveable { mutableStateOf(initial.showDone) }
    var showSubtasks by rememberSaveable { mutableStateOf(initial.showSubtasks) }
    var compact by rememberSaveable { mutableStateOf(initial.compact) }
    var translucent by rememberSaveable { mutableStateOf(initial.translucent) }
    var choicePath by rememberSaveable { mutableStateOf(initial.projectPath.takeIf { initial.hasProject }) }
    var choiceLine by rememberSaveable { mutableStateOf(initial.projectLine) }
    var choiceText by rememberSaveable { mutableStateOf(initial.projectText.takeIf { initial.hasProject }) }

    val choice: ProjectChoice? = run {
        val path = choicePath
        val text = choiceText
        if (path != null && text != null) ProjectChoice(path, choiceLine, text) else null
    }

    val title = when (kind) {
        WidgetKind.Agenda -> "Günlük ajanda"
        WidgetKind.Today -> "Bugün yapılacaklar"
        WidgetKind.Project -> "Büyük görev"
    }
    val canSave = !saving && (kind != WidgetKind.Project || choice != null)

    Scaffold(
        topBar = {
            TopAppBar(
                title = {
                    Column {
                        Text(title, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        Text(
                            text = "Widget ayarları",
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                },
                navigationIcon = {
                    IconButton(onClick = onCancel, enabled = !saving) {
                        Icon(Icons.Filled.Close, contentDescription = "Kapat")
                    }
                },
            )
        },
        bottomBar = {
            Surface(tonalElevation = 3.dp) {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .navigationBarsPadding()
                        .padding(horizontal = 16.dp, vertical = 12.dp),
                    horizontalArrangement = Arrangement.End,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    TextButton(onClick = onCancel, enabled = !saving) { Text("İptal") }
                    Spacer(Modifier.width(8.dp))
                    Button(
                        enabled = canSave,
                        onClick = {
                            onSave(
                                initial.copy(
                                    range = range,
                                    showDone = showDone,
                                    showSubtasks = showSubtasks,
                                    compact = compact,
                                    translucent = translucent,
                                    projectPath = choice?.path,
                                    projectLine = choice?.line ?: 0,
                                    projectText = choice?.text,
                                ),
                            )
                        },
                    ) {
                        if (saving) {
                            CircularProgressIndicator(
                                modifier = Modifier.size(18.dp),
                                strokeWidth = 2.dp,
                                color = LocalContentColor.current,
                            )
                            Spacer(Modifier.width(8.dp))
                        }
                        Text("Kaydet")
                    }
                }
            }
        },
    ) { padding ->
        LazyColumn(
            modifier = Modifier.fillMaxSize(),
            contentPadding = PaddingValues(
                top = padding.calculateTopPadding(),
                bottom = padding.calculateBottomPadding() + 8.dp,
            ),
        ) {
            if (kind == WidgetKind.Project) {
                projectPicker(
                    choice = choice,
                    onChoose = { task ->
                        choicePath = task.path
                        choiceLine = task.line.toInt()
                        choiceText = task.text
                    },
                )
            } else {
                item { SectionTitle("Gösterilecek aralık") }
                items(WidgetConfig.ranges(kind)) { option ->
                    RadioRow(
                        label = option.label,
                        description = option.description,
                        selected = range == option,
                        onClick = { range = option },
                    )
                }
                item { SectionDivider() }
            }

            item { SectionTitle("Görevler") }
            item {
                SwitchRow(
                    label = if (kind == WidgetKind.Project) "Tamamlanan alt görevleri göster" else "Tamamlananları göster",
                    description = "Üstü çizili olarak listede kalır",
                    checked = showDone,
                    onChange = { showDone = it },
                )
            }
            if (kind != WidgetKind.Project) {
                item {
                    SwitchRow(
                        label = "Alt görevleri göster",
                        description = "Üst görevin altında girintili; kapalıyken yalnızca 2/5 sayacı görünür",
                        checked = showSubtasks,
                        onChange = { showSubtasks = it },
                    )
                }
            }
            item { SectionDivider() }

            item { SectionTitle("Görünüm") }
            item {
                SwitchRow(
                    label = "Küçük yazı",
                    description = "Daha fazla görev sığar",
                    checked = compact,
                    onChange = { compact = it },
                )
            }
            item {
                RadioRow(
                    label = "Opak arka plan",
                    description = null,
                    selected = !translucent,
                    onClick = { translucent = false },
                )
            }
            item {
                RadioRow(
                    label = "Yarı saydam arka plan",
                    description = "Duvar kağıdı arkadan görünür",
                    selected = translucent,
                    onClick = { translucent = true },
                )
            }
        }
    }
}

/** The big-task list: open tasks that have subtasks, read from the device copy. */
private fun LazyListScope.projectPicker(choice: ProjectChoice?, onChoose: (TaskItem) -> Unit) {
    item { SectionTitle("Büyük görev seç") }
    item {
        val context = LocalContext.current
        val state by produceState<ProjectsState>(ProjectsState.Loading) {
            val app = context.applicationContext
            value = withContext(Dispatchers.IO) {
                try {
                    val core = Core.get(app)
                    if (!core.status().configured) {
                        ProjectsState.NotConfigured
                    } else {
                        ProjectsState.Ready(core.projects(false))
                    }
                } catch (e: CancellationException) {
                    throw e
                } catch (e: Exception) {
                    ProjectsState.Failed
                }
            }
        }
        ProjectList(state, choice, onChoose)
    }
    item { SectionDivider() }
}

@Composable
private fun ProjectList(state: ProjectsState, choice: ProjectChoice?, onChoose: (TaskItem) -> Unit) {
    when (state) {
        ProjectsState.Loading -> Box(
            modifier = Modifier.fillMaxWidth().padding(24.dp),
            contentAlignment = Alignment.Center,
        ) {
            CircularProgressIndicator()
        }
        ProjectsState.NotConfigured -> InfoText("Önce uygulamada MindCrab sunucusuna bağlan.")
        ProjectsState.Failed -> InfoText("Görevler okunamadı. Uygulamayı açıp yeniden dene.")
        is ProjectsState.Ready -> {
            val tasks = state.tasks
            val chosenListed = choice != null && tasks.any { it.path == choice.path && it.text == choice.text }
            Column {
                if (choice != null && !chosenListed) {
                    // The stored task is done or no longer found: keep it until another is picked.
                    ListItem(
                        headlineContent = { Text(choice.text, maxLines = 2, overflow = TextOverflow.Ellipsis) },
                        supportingContent = { Text("Şu anki seçim (listede yok)") },
                        leadingContent = { RadioButton(selected = true, onClick = null) },
                    )
                }
                if (tasks.isEmpty()) {
                    InfoText(
                        "Alt görevi olan açık görev yok. Uygulamada bir göreve alt görev " +
                            "ekleyince burada görünür.",
                    )
                }
                for (task in tasks) {
                    val selected = choice != null && task.path == choice.path && task.text == choice.text
                    ProjectRow(task, selected, onClick = { onChoose(task) })
                }
            }
        }
    }
}

@Composable
private fun ProjectRow(task: TaskItem, selected: Boolean, onClick: () -> Unit) {
    val meta = listOfNotNull(
        task.noteTitle.takeIf { it.isNotBlank() },
        turkishShortDate(task.date),
    ).joinToString("  ·  ")
    ListItem(
        modifier = Modifier.selectable(selected = selected, role = Role.RadioButton, onClick = onClick),
        headlineContent = { Text(task.text, maxLines = 2, overflow = TextOverflow.Ellipsis) },
        supportingContent = if (meta.isNotEmpty()) {
            { Text(meta, maxLines = 1, overflow = TextOverflow.Ellipsis) }
        } else {
            null
        },
        leadingContent = { RadioButton(selected = selected, onClick = null) },
        trailingContent = {
            Text(
                text = "${task.subtasksDone}/${task.subtasksTotal}",
                style = MaterialTheme.typography.labelLarge,
                fontWeight = FontWeight.Medium,
                color = if (task.subtasksDone >= task.subtasksTotal) {
                    MaterialTheme.colorScheme.primary
                } else {
                    MaterialTheme.colorScheme.onSurfaceVariant
                },
            )
        },
        colors = if (selected) {
            ListItemDefaults.colors(containerColor = MaterialTheme.colorScheme.secondaryContainer)
        } else {
            ListItemDefaults.colors()
        },
    )
}

@Composable
private fun SectionTitle(text: String) {
    Text(
        text = text,
        modifier = Modifier.padding(start = 16.dp, end = 16.dp, top = 16.dp, bottom = 4.dp),
        style = MaterialTheme.typography.titleSmall,
        color = MaterialTheme.colorScheme.primary,
    )
}

@Composable
private fun SectionDivider() {
    HorizontalDivider(modifier = Modifier.padding(top = 8.dp))
}

@Composable
private fun InfoText(text: String) {
    Text(
        text = text,
        modifier = Modifier.padding(horizontal = 16.dp, vertical = 12.dp),
        style = MaterialTheme.typography.bodyMedium,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
}

@Composable
private fun RadioRow(label: String, description: String?, selected: Boolean, onClick: () -> Unit) {
    ListItem(
        modifier = Modifier.selectable(selected = selected, role = Role.RadioButton, onClick = onClick),
        headlineContent = { Text(label) },
        supportingContent = if (description != null) {
            { Text(description) }
        } else {
            null
        },
        leadingContent = { RadioButton(selected = selected, onClick = null) },
    )
}

@Composable
private fun SwitchRow(label: String, description: String?, checked: Boolean, onChange: (Boolean) -> Unit) {
    ListItem(
        modifier = Modifier.toggleable(value = checked, role = Role.Switch, onValueChange = onChange),
        headlineContent = { Text(label) },
        supportingContent = if (description != null) {
            { Text(description) }
        } else {
            null
        },
        trailingContent = { Switch(checked = checked, onCheckedChange = null) },
    )
}
