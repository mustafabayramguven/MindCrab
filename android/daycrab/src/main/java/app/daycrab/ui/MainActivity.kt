package app.daycrab.ui

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.viewModels
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.BarChart
import androidx.compose.material.icons.filled.CalendarMonth
import androidx.compose.material.icons.filled.CheckCircle
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material.icons.filled.Whatshot
import androidx.compose.material3.ExtendedFloatingActionButton
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.material3.Icon
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.core.content.ContextCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.lifecycleScope
import androidx.lifecycle.repeatOnLifecycle
import app.daycrab.Core
import app.daycrab.sync.SyncScheduler
import app.mindcrab.core.HabitView
import app.mindcrab.core.TaskItem
import kotlinx.coroutines.launch

class MainActivity : ComponentActivity() {
    private val vm: MainViewModel by viewModels()

    private val askNotify = registerForActivityResult(ActivityResultContracts.RequestPermission()) {}

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        openScreen(intent)
        if (Build.VERSION.SDK_INT >= 33 &&
            ContextCompat.checkSelfPermission(this, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
        ) {
            askNotify.launch(Manifest.permission.POST_NOTIFICATIONS)
        }
        // Read again when the app comes back (a widget or a sync may have changed things).
        lifecycleScope.launch {
            repeatOnLifecycle(Lifecycle.State.RESUMED) {
                if (vm.configured) {
                    vm.refresh()
                    SyncScheduler.syncNow(this@MainActivity)
                }
            }
        }
        setContent { DayCrabTheme { DayCrabRoot(vm) } }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        openScreen(intent)
    }

    private fun openScreen(intent: Intent?) {
        when (intent?.getStringExtra(EXTRA_SCREEN)) {
            "today" -> vm.screen = Screen.Today
            "calendar" -> vm.screen = Screen.Calendar
            "habits" -> vm.screen = Screen.Habits
            "stats" -> vm.screen = Screen.Stats
        }
    }

    companion object {
        const val EXTRA_SCREEN = "screen"
    }
}

private data class AddAt(val date: String?, val start: String?, val end: String?)

@Composable
fun DayCrabRoot(vm: MainViewModel) {
    if (!vm.configured) {
        SetupScreen(vm)
        return
    }
    val snack = remember { SnackbarHostState() }
    var adding by remember { mutableStateOf<AddAt?>(null) }
    var editing by remember { mutableStateOf<TaskItem?>(null) }
    var habitDialog by remember { mutableStateOf(false) }
    var habitEditing by remember { mutableStateOf<HabitView?>(null) }

    LaunchedEffect(Unit) { vm.messages.collect { snack.showSnackbar(it) } }

    Box(Modifier.fillMaxSize()) {
        Scaffold(
            snackbarHost = { SnackbarHost(snack) },
            bottomBar = {
                NavigationBar {
                    tab(vm, Screen.Today, "Bugün") { Icon(Icons.Filled.CheckCircle, null) }
                    tab(vm, Screen.Calendar, "Takvim") { Icon(Icons.Filled.CalendarMonth, null) }
                    tab(vm, Screen.Habits, "Alışkanlık") { Icon(Icons.Filled.Whatshot, null) }
                    tab(vm, Screen.Stats, "İstatistik") { Icon(Icons.Filled.BarChart, null) }
                    tab(vm, Screen.Settings, "Ayarlar") { Icon(Icons.Filled.Settings, null) }
                }
            },
            floatingActionButton = {
                AnimatedVisibility(
                    vm.screen != Screen.Stats && vm.screen != Screen.Settings,
                    enter = scaleIn() + fadeIn(),
                    exit = scaleOut() + fadeOut(),
                ) {
                    ExtendedFloatingActionButton(
                        modifier = Modifier.semantics {
                            contentDescription = if (vm.screen == Screen.Habits) "Yeni alışkanlık" else "Yeni görev"
                        },
                        onClick = {
                            when (vm.screen) {
                                Screen.Habits -> {
                                    habitEditing = null
                                    habitDialog = true
                                }
                                Screen.Calendar -> adding = AddAt(vm.calDay.toString(), null, null)
                                else -> adding = AddAt(null, null, null)
                            }
                        },
                        icon = { Icon(Icons.Filled.Add, null) },
                        text = { Text(if (vm.screen == Screen.Habits) "Alışkanlık" else "Görev") },
                    )
                }
            },
        ) { padding ->
            AnimatedContent(vm.screen, transitionSpec = { fadeIn() togetherWith fadeOut() }, label = "screen") { s ->
                when (s) {
                    Screen.Today -> TodayScreen(vm, onEdit = { editing = it }, padding = padding)
                    Screen.Calendar -> CalendarScreen(
                        vm,
                        onEdit = { editing = it },
                        onAddAt = { d, st, en -> adding = AddAt(d, st, en) },
                        padding = padding,
                    )
                    Screen.Habits -> HabitsScreen(vm, padding, onAdd = {
                        habitEditing = null
                        habitDialog = true
                    }, onEdit = {
                        habitEditing = it
                        habitDialog = true
                    })
                    Screen.Stats -> StatsScreen(vm, padding)
                    Screen.Settings -> SettingsScreen(vm, padding)
                }
            }
        }

        adding?.let { a ->
            QuickAddSheet(vm, a.date, onClose = { adding = null }, startAt = a.start, endAt = a.end)
        }
        editing?.let { t -> EditSheet(vm, t, onClose = { editing = null }) }
        if (habitDialog) HabitDialog(vm, habitEditing, onClose = { habitDialog = false })

        val m = vm.celebrate
        if (m != null) Celebration(m, onClose = { vm.celebrated() })
    }
}

@Composable
private fun androidx.compose.foundation.layout.RowScope.tab(vm: MainViewModel, s: Screen, label: String, icon: @Composable () -> Unit) {
    NavigationBarItem(
        selected = vm.screen == s,
        onClick = {
            vm.screen = s
            if (s == Screen.Stats) vm.loadStats()
            if (s == Screen.Calendar) vm.loadCalendar()
        },
        icon = icon,
        label = { Text(label) },
    )
}

@Suppress("unused")
private fun keepCore() = Core
