package app.mindcrab.ui

import android.content.ActivityNotFoundException
import android.content.Intent
import android.net.Uri
import android.webkit.WebResourceRequest
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.viewinterop.AndroidView
import app.mindcrab.Core
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.util.Locale

/** Reads one note: rendered HTML in a WebView, wikilinks open other notes. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun NoteScreen(path: String, onBack: () -> Unit, onOpenNote: (String) -> Unit) {
    BackHandler(onBack = onBack)
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val snackbar = remember { SnackbarHostState() }
    val load by rememberCoreLoad("note:$path", path) { it.readNote(path) }

    val fallbackTitle = path.substringAfterLast('/').removeSuffix(".md")
    val loaded = load
    val docTitle = if (loaded is Load.Ready) loaded.value.title else null
    val title = docTitle?.takeIf { it.isNotBlank() } ?: fallbackTitle
    val folder = path.substringBeforeLast('/', "")

    fun showMessage(text: String) {
        scope.launch { snackbar.showSnackbar(text) }
    }

    fun openTarget(target: String) {
        if (target.isBlank()) return
        scope.launch {
            val resolved = withContext(Dispatchers.IO) {
                val core = Core.get(context)
                runCatching { core.resolveLink(path, target) }.getOrNull()
                    ?: target.takeIf { it.endsWith(".md", ignoreCase = true) }
                        ?.let { runCatching { core.resolveLink(path, it.dropLast(3)) }.getOrNull() }
            }
            if (resolved != null) onOpenNote(resolved) else snackbar.showSnackbar("“$target” notu bulunamadı")
        }
    }

    fun handleLink(url: String): Boolean {
        val lower = url.lowercase(Locale.ROOT)
        return when {
            lower.startsWith("mindcrab:") -> {
                val raw = url.substringAfter("?t=", "").substringBefore('&').substringBefore('#')
                openTarget(Uri.decode(raw))
                true
            }
            lower.startsWith("http://") || lower.startsWith("https://") ||
                lower.startsWith("mailto:") || lower.startsWith("tel:") -> {
                try {
                    context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url)))
                } catch (e: ActivityNotFoundException) {
                    showMessage("Bu bağlantıyı açacak uygulama yok")
                }
                true
            }
            else -> {
                // A plain Markdown link to another note, like [x](Klasör/Not.md).
                val tail = Uri.decode(url.substringBefore('#').substringBefore('?'))
                    .substringAfter("about:blank")
                    .trimStart('/')
                // Anything else (data:, content:, …) stays closed: the note is the only page here.
                if (tail.endsWith(".md", ignoreCase = true)) openTarget(tail)
                true
            }
        }
    }

    Scaffold(
        topBar = {
            TopAppBar(
                title = {
                    Column {
                        Text(title, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        if (folder.isNotEmpty()) {
                            Text(
                                text = folder,
                                style = MaterialTheme.typography.labelMedium,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                    }
                },
                navigationIcon = {
                    IconButton(onClick = onBack) {
                        Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = "Geri")
                    }
                },
            )
        },
        snackbarHost = { SnackbarHost(snackbar) },
    ) { inner ->
        Box(
            Modifier
                .fillMaxSize()
                .padding(inner),
        ) {
            when (val s = load) {
                Load.Loading -> LoadingBox()
                is Load.Failed -> ErrorState(s.message)
                is Load.Ready -> NoteWebView(
                    html = s.value.html,
                    onLink = { handleLink(it) },
                    modifier = Modifier.fillMaxSize(),
                )
            }
        }
    }
}

@Composable
private fun NoteWebView(html: String, onLink: (String) -> Boolean, modifier: Modifier = Modifier) {
    val colors = MaterialTheme.colorScheme
    val dark = colors.surface.luminance() < 0.5f
    val page = remember(html, colors, dark) { notePage(html, colors, dark) }
    val linkHandler by rememberUpdatedState(onLink)

    AndroidView(
        modifier = modifier,
        factory = { ctx ->
            WebView(ctx).apply {
                settings.javaScriptEnabled = false
                settings.blockNetworkImage = true // no image downloads: saves data
                settings.blockNetworkLoads = true
                settings.allowFileAccess = false
                settings.allowContentAccess = false
                setBackgroundColor(android.graphics.Color.TRANSPARENT)
                webViewClient = object : WebViewClient() {
                    override fun shouldOverrideUrlLoading(view: WebView?, request: WebResourceRequest?): Boolean {
                        val url = request?.url?.toString() ?: return false
                        return linkHandler(url)
                    }
                }
            }
        },
        update = { web ->
            if (web.tag != page) {
                web.tag = page
                web.loadDataWithBaseURL(null, page, "text/html", "utf-8", null)
            }
        },
        onRelease = { web ->
            web.stopLoading()
            web.destroy()
        },
    )
}

private fun Color.css(): String = String.format(Locale.ROOT, "#%06X", toArgb() and 0xFFFFFF)

private fun Color.cssAlpha(alpha: Float): String {
    val argb = toArgb()
    val r = (argb shr 16) and 0xFF
    val g = (argb shr 8) and 0xFF
    val b = argb and 0xFF
    return String.format(Locale.ROOT, "rgba(%d,%d,%d,%.2f)", r, g, b, alpha)
}

/** The note body inside a page whose CSS follows the app's color scheme. */
private fun notePage(body: String, c: ColorScheme, dark: Boolean): String {
    val css = """
        :root { color-scheme: ${if (dark) "dark" else "light"}; }
        * { box-sizing: border-box; }
        html, body { margin: 0; padding: 0; background: ${c.surface.css()}; color: ${c.onSurface.css()}; }
        body {
          font-family: system-ui, "Roboto", sans-serif;
          font-size: 17px; line-height: 1.65;
          padding: 4px 20px 48px;
          overflow-wrap: break-word; word-wrap: break-word;
          -webkit-text-size-adjust: 100%;
        }
        h1, h2, h3, h4, h5, h6 { line-height: 1.3; margin: 1.4em 0 .5em; font-weight: 650; }
        h1 { font-size: 1.6em; } h2 { font-size: 1.35em; } h3 { font-size: 1.15em; }
        h4, h5, h6 { font-size: 1em; color: ${c.onSurfaceVariant.css()}; }
        article > :first-child { margin-top: .6em; }
        p { margin: .6em 0; }
        a { color: ${c.primary.css()}; text-decoration: underline; text-decoration-color: ${c.primary.cssAlpha(0.4f)}; text-underline-offset: 3px; }
        a[href^="mindcrab:"] {
          text-decoration: none; color: ${c.onPrimaryContainer.css()};
          background: ${c.primaryContainer.css()}; padding: .05em .4em; border-radius: 8px;
        }
        strong { font-weight: 650; }
        del { color: ${c.onSurfaceVariant.css()}; }
        code {
          font-family: ui-monospace, "Roboto Mono", monospace; font-size: .88em;
          background: ${c.surfaceContainerHigh.css()}; padding: .12em .38em; border-radius: 6px;
        }
        pre {
          background: ${c.surfaceContainerHigh.css()}; padding: 12px 14px; border-radius: 14px;
          overflow-x: auto; line-height: 1.45;
        }
        pre code { background: none; padding: 0; font-size: .85em; }
        blockquote {
          margin: 1em 0; padding: .4em 1em; border-left: 4px solid ${c.primary.css()};
          background: ${c.surfaceContainerLow.css()}; border-radius: 0 14px 14px 0;
          color: ${c.onSurfaceVariant.css()};
        }
        blockquote p { margin: .3em 0; }
        table { border-collapse: collapse; display: block; overflow-x: auto; max-width: 100%; margin: 1em 0; font-size: .95em; }
        th, td { border: 1px solid ${c.outlineVariant.css()}; padding: 6px 10px; text-align: left; vertical-align: top; }
        th { background: ${c.surfaceContainerHigh.css()}; font-weight: 650; }
        tr:nth-child(even) td { background: ${c.surfaceContainerLow.css()}; }
        hr { border: none; border-top: 1px solid ${c.outlineVariant.css()}; margin: 1.6em 0; }
        img { max-width: 100%; height: auto; border-radius: 10px; }
        ul, ol { padding-left: 1.4em; }
        li { margin: .25em 0; }
        li::marker { color: ${c.primary.css()}; }
        li:has(> input[type=checkbox]) { list-style: none; margin-left: -1.4em; }
        input[type=checkbox] {
          -webkit-appearance: none; appearance: none; position: relative;
          width: 1.1em; height: 1.1em; margin: 0 .55em 0 0; vertical-align: -0.18em;
          border: 2px solid ${c.outline.css()}; border-radius: 5px; background: transparent; opacity: 1;
        }
        input[type=checkbox]:checked { background: ${c.primary.css()}; border-color: ${c.primary.css()}; }
        input[type=checkbox]:checked::after {
          content: ""; position: absolute; left: .27em; top: .05em; width: .3em; height: .58em;
          border: solid ${c.onPrimary.css()}; border-width: 0 2px 2px 0; transform: rotate(45deg);
        }
        li:has(> input[type=checkbox]:checked) { color: ${c.onSurfaceVariant.css()}; }
        .footnote-definition { font-size: .9em; color: ${c.onSurfaceVariant.css()}; }
        .footnote-definition p { display: inline; }
        sup { line-height: 0; }
    """.trimIndent()

    return buildString {
        append("<!DOCTYPE html><html><head><meta charset=\"utf-8\">")
        append("<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline'\">")
        append("<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">")
        append("<meta name=\"color-scheme\" content=\"").append(if (dark) "dark" else "light").append("\">")
        append("<style>").append(css).append("</style></head><body><article>")
        append(body)
        append("</article></body></html>")
    }
}
