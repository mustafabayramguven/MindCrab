package app.mindcrab.ui

import android.net.Uri
import androidx.activity.compose.BackHandler
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.Logout
import androidx.compose.material.icons.filled.CalendarMonth
import androidx.compose.material.icons.filled.Description
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.filled.Sync
import androidx.compose.material.icons.filled.Today
import androidx.compose.material.icons.outlined.CalendarMonth
import androidx.compose.material.icons.outlined.Description
import androidx.compose.material.icons.outlined.Today
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.mindcrab.Core
import app.mindcrab.core.CoreStatus

enum class MainTab(val label: String, val selectedIcon: ImageVector, val icon: ImageVector) {
    Today("Bugün", Icons.Filled.Today, Icons.Outlined.Today),
    Notes("Notlar", Icons.Filled.Description, Icons.Outlined.Description),
    Calendar("Takvim", Icons.Filled.CalendarMonth, Icons.Outlined.CalendarMonth),
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun MainScreen(vm: MainViewModel, onOpenNote: (String) -> Unit) {
    val snackbar = remember { SnackbarHostState() }
    val version by Core.dataVersion.collectAsStateWithLifecycle()
    LaunchedEffect(version) { vm.refreshStatus() }
    LaunchedEffect(Unit) {
        vm.messages.collect { snackbar.showSnackbar(it) }
    }

    // Back on another tab returns to "Bugün" first (tabs register their own, later handlers).
    BackHandler(enabled = vm.tab != MainTab.Today) { vm.tab = MainTab.Today }

    var menuOpen by remember { mutableStateOf(false) }
    var confirmSignOut by remember { mutableStateOf(false) }
    val scrollBehavior = TopAppBarDefaults.pinnedScrollBehavior()
    val tabStates = rememberSaveableStateHolder()

    Scaffold(
        modifier = Modifier.nestedScroll(scrollBehavior.nestedScrollConnection),
        topBar = {
            TopAppBar(
                title = { Text(vm.tab.label) },
                actions = {
                    SyncButton(syncing = vm.syncing, onClick = { vm.sync() })
                    Box {
                        IconButton(onClick = { menuOpen = true }) {
                            Icon(Icons.Filled.MoreVert, contentDescription = "Diğer")
                        }
                        OverflowMenu(
                            expanded = menuOpen,
                            status = vm.status,
                            onDismiss = { menuOpen = false },
                            onSignOut = {
                                menuOpen = false
                                confirmSignOut = true
                            },
                        )
                    }
                },
                scrollBehavior = scrollBehavior,
            )
        },
        bottomBar = {
            NavigationBar {
                MainTab.entries.forEach { tab ->
                    val selected = vm.tab == tab
                    NavigationBarItem(
                        selected = selected,
                        onClick = { vm.tab = tab },
                        icon = { Icon(if (selected) tab.selectedIcon else tab.icon, contentDescription = null) },
                        label = { Text(tab.label) },
                    )
                }
            }
        },
        snackbarHost = { SnackbarHost(snackbar) },
    ) { inner ->
        Box(
            Modifier
                .fillMaxSize()
                .padding(inner),
        ) {
            val tab = vm.tab
            tabStates.SaveableStateProvider(tab.name) {
                when (tab) {
                    MainTab.Today -> TodayTab(vm, onOpenNote)
                    MainTab.Notes -> NotesTab(vm, onOpenNote)
                    MainTab.Calendar -> CalendarTab(vm, onOpenNote)
                }
            }
        }
    }

    if (confirmSignOut) {
        AlertDialog(
            onDismissRequest = { confirmSignOut = false },
            icon = { Icon(Icons.AutoMirrored.Filled.Logout, contentDescription = null) },
            title = { Text("Çıkış yapılsın mı?") },
            text = {
                Text(
                    "Sunucu adresi, token ve bu cihazdaki not kopyası silinir. " +
                        "Sunucudaki notların olduğu gibi kalır.",
                )
            },
            confirmButton = {
                TextButton(onClick = {
                    confirmSignOut = false
                    vm.signOut()
                }) { Text("Çıkış yap") }
            },
            dismissButton = {
                TextButton(onClick = { confirmSignOut = false }) { Text("Vazgeç") }
            },
        )
    }
}

@Composable
private fun SyncButton(syncing: Boolean, onClick: () -> Unit) {
    IconButton(onClick = onClick) {
        if (syncing) {
            val transition = rememberInfiniteTransition(label = "sync")
            val angle by transition.animateFloat(
                initialValue = 0f,
                targetValue = -360f,
                animationSpec = infiniteRepeatable(tween(durationMillis = 1000, easing = LinearEasing)),
                label = "syncAngle",
            )
            Icon(
                Icons.Filled.Sync,
                contentDescription = "Senkronlanıyor",
                tint = MaterialTheme.colorScheme.primary,
                modifier = Modifier.rotate(angle),
            )
        } else {
            Icon(Icons.Filled.Sync, contentDescription = "Şimdi senkronla")
        }
    }
}

@Composable
private fun OverflowMenu(
    expanded: Boolean,
    status: CoreStatus?,
    onDismiss: () -> Unit,
    onSignOut: () -> Unit,
) {
    DropdownMenu(expanded = expanded, onDismissRequest = onDismiss) {
        Column(
            modifier = Modifier
                .widthIn(min = 200.dp, max = 300.dp)
                .padding(horizontal = 16.dp, vertical = 8.dp),
        ) {
            Text(
                text = formatLastSync(status?.lastSync),
                style = MaterialTheme.typography.bodyMedium,
            )
            if (status != null) {
                val host = status.serverUrl.takeIf { it.isNotBlank() }
                    ?.let { Uri.parse(it).host ?: it }
                val details = buildList {
                    add("${status.noteCount} not")
                    if (status.pending > 0u) add("${status.pending} değişiklik bekliyor")
                    if (host != null) add(host)
                }.joinToString(" · ")
                Text(
                    text = details,
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
        HorizontalDivider()
        DropdownMenuItem(
            text = { Text("Çıkış yap") },
            onClick = onSignOut,
            leadingIcon = { Icon(Icons.AutoMirrored.Filled.Logout, contentDescription = null) },
        )
    }
}
