package app.daycrab.ui

import android.os.Bundle
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.viewModels
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.dp
import androidx.lifecycle.lifecycleScope
import app.daycrab.Core
import app.daycrab.R
import app.daycrab.io
import kotlinx.coroutines.launch

/**
 * The small window a widget's "+" opens over the home screen: the same quick add as the
 * app, or, from the big task widget, one line that adds a subtask to that task.
 */
class QuickAddActivity : ComponentActivity() {
    private val vm: MainViewModel by viewModels()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val parentPath = intent.getStringExtra(EXTRA_PARENT_PATH)
        val parentLine = intent.getIntExtra(EXTRA_PARENT_LINE, -1)
        val parentText = intent.getStringExtra(EXTRA_PARENT_TEXT)

        lifecycleScope.launch {
            vm.messages.collect { Toast.makeText(this@QuickAddActivity, it, Toast.LENGTH_SHORT).show() }
        }

        setContent {
            DayCrabTheme {
                Box(
                    Modifier
                        .fillMaxSize()
                        .clickable(remember { MutableInteractionSource() }, indication = null) { finish() }
                        .imePadding()
                        .navigationBarsPadding(),
                    contentAlignment = Alignment.BottomCenter,
                ) {
                    Card(
                        Modifier
                            .fillMaxWidth()
                            .padding(12.dp)
                            // Taps inside the card must not close the window.
                            .clickable(remember { MutableInteractionSource() }, indication = null) {},
                    ) {
                        when {
                            !vm.configured -> NotConfigured()
                            parentPath != null && parentText != null ->
                                SubtaskForm(parentPath, parentLine, parentText)
                            else -> Column(Modifier.padding(top = 8.dp)) {
                                QuickAddContent(vm, date = null, onDone = { finish() })
                            }
                        }
                    }
                }
            }
        }
    }

    @Composable
    private fun NotConfigured() {
        Column(Modifier.padding(20.dp), horizontalAlignment = Alignment.CenterHorizontally) {
            Text("Önce uygulamada sunucuyu bağla.", style = MaterialTheme.typography.titleMedium)
            Spacer(Modifier.size(12.dp))
            Button(onClick = { finish() }) { Text("Tamam") }
        }
    }

    @Composable
    private fun SubtaskForm(path: String, line: Int, parentText: String) {
        var text by remember { mutableStateOf("") }
        var busy by remember { mutableStateOf(false) }
        val focus = remember { FocusRequester() }
        LaunchedEffect(Unit) { runCatching { focus.requestFocus() } }

        fun save() {
            val t = text.trim()
            if (t.isEmpty() || busy) return
            busy = true
            lifecycleScope.launch {
                val core = Core.get(this@QuickAddActivity)
                val parent = io(null) { core.findTask(path, parentText, line.coerceAtLeast(0).toUInt()) }
                if (parent == null) {
                    Toast.makeText(this@QuickAddActivity, "Ana görev bulunamadı.", Toast.LENGTH_SHORT).show()
                    busy = false
                    return@launch
                }
                vm.addSubtask(parent, t)
                finish()
            }
        }

        Column(Modifier.padding(16.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                androidx.compose.foundation.Image(
                    painterResource(R.drawable.crab_happy), null, Modifier.size(32.dp),
                )
                Spacer(Modifier.width(8.dp))
                Column {
                    Text("Alt görev ekle", style = MaterialTheme.typography.labelMedium)
                    Text(parentText, style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold, maxLines = 2)
                }
            }
            Spacer(Modifier.size(12.dp))
            OutlinedTextField(
                value = text,
                onValueChange = { text = it },
                modifier = Modifier.fillMaxWidth().focusRequester(focus),
                placeholder = { Text("Ne yapılacak?") },
                singleLine = true,
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
                keyboardActions = KeyboardActions(onDone = { save() }),
            )
            Spacer(Modifier.size(8.dp))
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
                TextButton(onClick = { finish() }) { Text("Vazgeç") }
                Spacer(Modifier.width(8.dp))
                Button(onClick = { save() }, enabled = text.isNotBlank() && !busy) { Text("Ekle") }
            }
        }
    }

    companion object {
        const val EXTRA_PARENT_PATH = "parent_path"
        const val EXTRA_PARENT_LINE = "parent_line"
        const val EXTRA_PARENT_TEXT = "parent_text"
    }
}
