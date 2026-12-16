package app.mindcrab.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.KeyboardArrowRight
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Folder
import androidx.compose.material.icons.filled.Home
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.filled.SearchOff
import androidx.compose.material.icons.outlined.Description
import androidx.compose.material.icons.outlined.FolderOpen
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TextField
import androidx.compose.material3.TextFieldDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.mindcrab.Core
import app.mindcrab.core.FolderView
import app.mindcrab.core.SearchHit
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext

/** "Notlar": search on top, folder browser below. */
@Composable
fun NotesTab(vm: MainViewModel, onOpenNote: (String) -> Unit) {
    var query by rememberSaveable { mutableStateOf("") }
    val focus = LocalFocusManager.current

    BackHandler(enabled = query.isEmpty() && vm.folder.isNotEmpty()) {
        vm.folder = parentFolder(vm.folder)
    }
    BackHandler(enabled = query.isNotEmpty()) {
        query = ""
        focus.clearFocus()
    }

    Column(Modifier.fillMaxSize()) {
        TextField(
            value = query,
            onValueChange = { query = it },
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 16.dp, vertical = 8.dp),
            placeholder = { Text("Notlarda ara") },
            leadingIcon = { Icon(Icons.Filled.Search, contentDescription = null) },
            trailingIcon = if (query.isNotEmpty()) {
                {
                    IconButton(onClick = { query = "" }) {
                        Icon(Icons.Filled.Close, contentDescription = "Temizle")
                    }
                }
            } else {
                null
            },
            singleLine = true,
            shape = CircleShape,
            colors = TextFieldDefaults.colors(
                focusedContainerColor = MaterialTheme.colorScheme.surfaceContainerHigh,
                unfocusedContainerColor = MaterialTheme.colorScheme.surfaceContainerHigh,
                focusedIndicatorColor = Color.Transparent,
                unfocusedIndicatorColor = Color.Transparent,
                disabledIndicatorColor = Color.Transparent,
            ),
            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
            keyboardActions = KeyboardActions(onSearch = { focus.clearFocus() }),
        )
        if (query.isBlank()) {
            FolderBrowser(
                folder = vm.folder,
                onFolder = { vm.folder = it },
                onOpenNote = onOpenNote,
            )
        } else {
            SearchResults(query = query.trim(), onOpenNote = onOpenNote)
        }
    }
}

private fun parentFolder(folder: String): String = folder.substringBeforeLast('/', "")

@Composable
private fun FolderBrowser(folder: String, onFolder: (String) -> Unit, onOpenNote: (String) -> Unit) {
    val load by rememberCoreLoad("browse:$folder", folder) { it.browse(folder) }
    Column(Modifier.fillMaxSize()) {
        if (folder.isNotEmpty()) Breadcrumbs(folder, onFolder)
        when (val s = load) {
            Load.Loading -> LoadingBox()
            is Load.Failed -> ErrorState(s.message)
            is Load.Ready -> FolderList(s.value, onFolder, onOpenNote)
        }
    }
}

@Composable
private fun Breadcrumbs(folder: String, onFolder: (String) -> Unit) {
    val segments = folder.split('/').filter { it.isNotEmpty() }
    val scroll = rememberScrollState()
    LaunchedEffect(folder) { scroll.scrollTo(Int.MAX_VALUE) }
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .horizontalScroll(scroll)
            .padding(horizontal = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        TextButton(onClick = { onFolder("") }) {
            Icon(Icons.Filled.Home, contentDescription = null, modifier = Modifier.size(18.dp))
            Spacer(Modifier.width(6.dp))
            Text("Notlar")
        }
        segments.forEachIndexed { i, segment ->
            Icon(
                Icons.AutoMirrored.Filled.KeyboardArrowRight,
                contentDescription = null,
                tint = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.size(18.dp),
            )
            if (i == segments.lastIndex) {
                Text(
                    text = segment,
                    style = MaterialTheme.typography.labelLarge,
                    modifier = Modifier.padding(horizontal = 12.dp),
                )
            } else {
                val target = segments.take(i + 1).joinToString("/")
                TextButton(onClick = { onFolder(target) }) { Text(segment) }
            }
        }
    }
}

@Composable
private fun FolderList(view: FolderView, onFolder: (String) -> Unit, onOpenNote: (String) -> Unit) {
    if (view.folders.isEmpty() && view.notes.isEmpty()) {
        EmptyState(
            icon = Icons.Outlined.FolderOpen,
            title = if (view.folder.isEmpty()) "Henüz not yok" else "Bu klasör boş",
            body = if (view.folder.isEmpty()) "Senkron düğmesiyle notları sunucudan indir." else null,
        )
        return
    }
    LazyColumn(
        state = rememberLazyListState(),
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(bottom = 24.dp),
    ) {
        items(view.folders, key = { "d:$it" }) { path ->
            ListItem(
                modifier = Modifier.clickable { onFolder(path) },
                leadingContent = {
                    Icon(
                        Icons.Filled.Folder,
                        contentDescription = null,
                        tint = MaterialTheme.colorScheme.primary,
                    )
                },
                headlineContent = {
                    Text(path.substringAfterLast('/'), maxLines = 1, overflow = TextOverflow.Ellipsis)
                },
                trailingContent = {
                    Icon(Icons.AutoMirrored.Filled.KeyboardArrowRight, contentDescription = null)
                },
            )
        }
        items(view.notes, key = { "n:${it.path}" }) { note ->
            val modified = formatModified(note.mtime)
            ListItem(
                modifier = Modifier.clickable { onOpenNote(note.path) },
                leadingContent = {
                    Icon(
                        Icons.Outlined.Description,
                        contentDescription = null,
                        tint = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                },
                headlineContent = {
                    Text(
                        text = note.title.ifBlank { note.path.substringAfterLast('/').removeSuffix(".md") },
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                },
                supportingContent = if (modified.isNotEmpty()) {
                    { Text(modified) }
                } else {
                    null
                },
            )
        }
    }
}

@Composable
private fun SearchResults(query: String, onOpenNote: (String) -> Unit) {
    val context = LocalContext.current.applicationContext
    val version by Core.dataVersion.collectAsStateWithLifecycle()
    val load by produceState<Load<List<SearchHit>>>(Load.Loading, query, version) {
        delay(200) // wait for typing to settle
        value = try {
            Load.Ready(withContext(Dispatchers.IO) { Core.get(context).search(query, 50u) })
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            Load.Failed(e.userMessage())
        }
    }
    when (val s = load) {
        Load.Loading -> LinearProgressIndicator(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 16.dp),
        )
        is Load.Failed -> ErrorState(s.message)
        is Load.Ready -> {
            val hits = s.value
            if (hits.isEmpty()) {
                EmptyState(icon = Icons.Filled.SearchOff, title = "“$query” için sonuç yok")
            } else {
                LazyColumn(
                    modifier = Modifier.fillMaxSize(),
                    contentPadding = PaddingValues(bottom = 24.dp),
                ) {
                    items(hits) { hit ->
                        ListItem(
                            modifier = Modifier.clickable { onOpenNote(hit.path) },
                            leadingContent = {
                                Icon(
                                    Icons.Outlined.Description,
                                    contentDescription = null,
                                    tint = MaterialTheme.colorScheme.primary,
                                )
                            },
                            headlineContent = {
                                Text(
                                    text = hit.title.ifBlank { hit.path },
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                            },
                            supportingContent = {
                                Text(
                                    text = hit.snippet.ifBlank { hit.path },
                                    maxLines = 2,
                                    overflow = TextOverflow.Ellipsis,
                                )
                            },
                        )
                    }
                }
            }
        }
    }
}
