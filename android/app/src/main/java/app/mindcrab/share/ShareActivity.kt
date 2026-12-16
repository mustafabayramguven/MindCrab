package app.mindcrab.share

import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.dynamicDarkColorScheme
import androidx.compose.material3.dynamicLightColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.lifecycle.lifecycleScope
import app.mindcrab.Core
import app.mindcrab.core.CoreException
import app.mindcrab.sync.SyncScheduler
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * Share target: text or a link from any app becomes a note `Inbox/<title>.md`.
 * Shown as a small card over the sending app (translucent theme).
 */
class ShareActivity : ComponentActivity() {

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        val text = intent?.getCharSequenceExtra(Intent.EXTRA_TEXT)?.toString()?.trim().orEmpty()
        val subject = intent?.getStringExtra(Intent.EXTRA_SUBJECT)?.trim().orEmpty()
        val body = text.ifEmpty { subject }
        if (body.isEmpty()) {
            Toast.makeText(applicationContext, "Paylaşılacak metin yok", Toast.LENGTH_SHORT).show()
            finish()
            return
        }
        val initialTitle = defaultTitle(subject, text)

        setContent {
            ShareTheme {
                var saving by remember { mutableStateOf(false) }
                ShareCard(
                    initialTitle = initialTitle,
                    text = body,
                    saving = saving,
                    onCancel = { if (!saving) finish() },
                    onSave = { title ->
                        if (!saving) {
                            saving = true
                            save(title, body)
                        }
                    },
                )
            }
        }
    }

    private fun save(rawTitle: String, text: String) {
        val app = applicationContext
        val title = cleanTitle(rawTitle).ifEmpty { cleanTitle(defaultTitle("", text)) }.ifEmpty { FALLBACK_TITLE }
        lifecycleScope.launch {
            val message = try {
                val result = withContext(Dispatchers.IO) { Core.get(app).capture(title, text) }
                if (!result.sent) SyncScheduler.flushWhenOnline(app)
                Core.notifyChanged()
                if (result.sent) "MindCrab'e kaydedildi" else "Kaydedildi, bağlantı gelince gönderilecek"
            } catch (e: CancellationException) {
                throw e
            } catch (e: CoreException.NotConfigured) {
                "Önce uygulamada sunucuya bağlan"
            } catch (e: CoreException.Unauthorized) {
                "Sunucu girişi geçersiz, uygulamada yeniden bağlan"
            } catch (e: Exception) {
                "Kaydedilemedi"
            }
            Toast.makeText(app, message, Toast.LENGTH_SHORT).show()
            finish()
        }
    }

    private companion object {
        const val FALLBACK_TITLE = "Paylaşılan"
        const val MAX_TITLE = 60

        /** Subject, else the first line of the text cut to 60 characters, else "Paylaşılan". */
        fun defaultTitle(subject: String, text: String): String {
            if (subject.isNotBlank()) return subject.trim().take(MAX_TITLE * 2).trim()
            val firstLine = text.lineSequence().map { it.trim() }.firstOrNull { it.isNotEmpty() }.orEmpty()
            return firstLine.take(MAX_TITLE).trim().ifEmpty { FALLBACK_TITLE }
        }

        /** The title becomes a file name: no folder separators or characters file systems reject. */
        fun cleanTitle(title: String): String =
            title.replace(Regex("""[\\/:*?"<>|#\[\]\r\n\t]+"""), " ")
                .replace(Regex("""\s+"""), " ")
                .trim()
                .trimStart('.')
                .trim()
    }
}

@Composable
private fun ShareTheme(content: @Composable () -> Unit) {
    val dark = isSystemInDarkTheme()
    val context = LocalContext.current
    val scheme: ColorScheme = when {
        Build.VERSION.SDK_INT >= Build.VERSION_CODES.S ->
            if (dark) dynamicDarkColorScheme(context) else dynamicLightColorScheme(context)
        dark -> darkColorScheme(
            primary = Color(0xFFFFB599),
            onPrimary = Color(0xFF5B1B00),
            primaryContainer = Color(0xFF7F2B00),
            onPrimaryContainer = Color(0xFFFFDBCE),
            surface = Color(0xFF1A110E),
            onSurface = Color(0xFFF1DFD9),
            surfaceVariant = Color(0xFF53433E),
            onSurfaceVariant = Color(0xFFD8C2BA),
        )
        else -> lightColorScheme(
            primary = Color(0xFFA33A00),
            onPrimary = Color(0xFFFFFFFF),
            primaryContainer = Color(0xFFFFDBCE),
            onPrimaryContainer = Color(0xFF380D00),
            surface = Color(0xFFFFF8F6),
            onSurface = Color(0xFF231915),
            surfaceVariant = Color(0xFFF5DED6),
            onSurfaceVariant = Color(0xFF53433E),
        )
    }
    MaterialTheme(colorScheme = scheme, content = content)
}

@Composable
private fun ShareCard(
    initialTitle: String,
    text: String,
    saving: Boolean,
    onCancel: () -> Unit,
    onSave: (String) -> Unit,
) {
    var title by rememberSaveable { mutableStateOf(initialTitle) }
    // Tapping the dimmed area outside the card cancels.
    Box(
        modifier = Modifier
            .fillMaxSize()
            .clickable(
                interactionSource = remember { MutableInteractionSource() },
                indication = null,
                onClick = onCancel,
            )
            .padding(24.dp),
        contentAlignment = Alignment.Center,
    ) {
        Surface(
            modifier = Modifier.widthIn(max = 480.dp).fillMaxWidth(),
            shape = RoundedCornerShape(28.dp),
            color = MaterialTheme.colorScheme.surface,
            tonalElevation = 6.dp,
            shadowElevation = 6.dp,
        ) {
            Column(modifier = Modifier.padding(24.dp)) {
                Text(
                    text = "MindCrab'e kaydet",
                    style = MaterialTheme.typography.headlineSmall,
                    color = MaterialTheme.colorScheme.onSurface,
                )
                Spacer(Modifier.height(4.dp))
                Text(
                    text = "Inbox klasörüne yeni not olarak eklenecek",
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Spacer(Modifier.height(16.dp))
                OutlinedTextField(
                    value = title,
                    onValueChange = { title = it },
                    label = { Text("Başlık") },
                    singleLine = true,
                    enabled = !saving,
                    modifier = Modifier.fillMaxWidth(),
                )
                Spacer(Modifier.height(12.dp))
                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .heightIn(max = 180.dp)
                        .background(
                            MaterialTheme.colorScheme.surfaceVariant,
                            RoundedCornerShape(12.dp),
                        )
                        .verticalScroll(rememberScrollState())
                        .padding(12.dp),
                ) {
                    Text(
                        text = text,
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                Spacer(Modifier.height(20.dp))
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.End,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    TextButton(onClick = onCancel, enabled = !saving) { Text("İptal") }
                    Spacer(Modifier.size(8.dp))
                    Button(onClick = { onSave(title) }, enabled = !saving) {
                        if (saving) {
                            CircularProgressIndicator(
                                modifier = Modifier.size(18.dp),
                                strokeWidth = 2.dp,
                                color = LocalContentColor.current,
                            )
                            Spacer(Modifier.size(8.dp))
                        }
                        Text("Kaydet")
                    }
                }
            }
        }
    }
}
