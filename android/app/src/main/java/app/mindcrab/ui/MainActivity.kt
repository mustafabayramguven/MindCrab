package app.mindcrab.ui

import android.content.Intent
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.runtime.Composable
import androidx.compose.runtime.key
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.ui.Modifier
import androidx.lifecycle.ViewModelProvider
import app.mindcrab.ui.theme.MindCrabTheme

class MainActivity : ComponentActivity() {

    private lateinit var vm: MainViewModel

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        vm = ViewModelProvider(this)[MainViewModel::class.java]
        if (savedInstanceState == null) handleIntent(intent)
        setContent {
            MindCrabTheme {
                MindCrabRoot(vm)
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        handleIntent(intent)
    }

    /** Widgets and other parts of the app can open a tab or a note. */
    private fun handleIntent(intent: Intent?) {
        if (intent == null) return
        intent.getStringExtra(EXTRA_TAB)?.let { name ->
            MainTab.entries.firstOrNull { it.name.equals(name, ignoreCase = true) }?.let { vm.tab = it }
        }
        intent.getStringExtra(EXTRA_NOTE_PATH)?.takeIf { it.isNotBlank() }?.let { vm.openNoteFromOutside(it) }
    }

    companion object {
        /** String extra: a note path (as in TaskItem.path) to open on launch. */
        const val EXTRA_NOTE_PATH = "app.mindcrab.extra.NOTE_PATH"

        /** String extra: "today", "notes" or "calendar". */
        const val EXTRA_TAB = "app.mindcrab.extra.TAB"
    }
}

@Composable
fun MindCrabRoot(vm: MainViewModel) {
    val screens = rememberSaveableStateHolder()
    Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
        when (vm.configured) {
            null -> Box(Modifier.fillMaxSize())
            false -> SetupScreen(vm)
            true -> {
                val stack = vm.noteStack
                if (stack.isEmpty()) {
                    screens.SaveableStateProvider("main") {
                        MainScreen(vm, onOpenNote = { vm.openNote(it) })
                    }
                } else {
                    val path = stack.last()
                    key(stack.size, path) {
                        NoteScreen(
                            path = path,
                            onBack = { vm.popNote() },
                            onOpenNote = { vm.openNote(it) },
                        )
                    }
                }
            }
        }
    }
}
