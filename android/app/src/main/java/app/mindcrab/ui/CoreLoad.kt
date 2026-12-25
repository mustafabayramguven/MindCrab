package app.mindcrab.ui

import androidx.compose.runtime.Composable
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.produceState
import androidx.compose.ui.platform.LocalContext
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.mindcrab.Core
import app.mindcrab.core.CoreException
import app.mindcrab.core.MindCrab
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.util.concurrent.ConcurrentHashMap

/** The state of a read from the core. */
sealed interface Load<out T> {
    data object Loading : Load<Nothing>
    data class Ready<out T>(val value: T) : Load<T>
    data class Failed(val message: String) : Load<Nothing>
}

/**
 * Last result per screen, so a screen coming back (from a note, another tab) shows
 * its list at once and keeps its scroll position while it reloads.
 */
internal object LoadCache {
    private val map = ConcurrentHashMap<String, Any>()
    operator fun get(key: String): Any? = map[key]
    operator fun set(key: String, value: Any) {
        map[key] = value
    }
    fun clear() = map.clear()
}

/**
 * Runs [block] against the core on Dispatchers.IO and reruns it whenever
 * [Core.dataVersion] or one of [keys] changes. Earlier results stay on screen while
 * a reload runs.
 */
@Composable
fun <T : Any> rememberCoreLoad(
    cacheKey: String,
    vararg keys: Any?,
    block: (MindCrab) -> T,
): State<Load<T>> {
    val context = LocalContext.current.applicationContext
    val version by Core.dataVersion.collectAsStateWithLifecycle()
    return key(cacheKey) {
        @Suppress("UNCHECKED_CAST")
        val cached = LoadCache[cacheKey] as T?
        val initial: Load<T> = if (cached != null) Load.Ready(cached) else Load.Loading
        produceState(initial, *arrayOf<Any?>(cacheKey, version, *keys)) {
            value = try {
                val result = withContext(Dispatchers.IO) { block(Core.get(context)) }
                LoadCache[cacheKey] = result
                Load.Ready(result)
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                Load.Failed(e.userMessage())
            }
        }
    }
}

/** A short Turkish message for an error from the core (or anything else). */
fun Throwable.userMessage(): String = when (val e = this) {
    is CoreException.NotConfigured -> "Sunucu henüz ayarlanmamış."
    is CoreException.Insecure -> "Sunucu adresi https:// ile başlamalı. Ayarlardan adresi düzeltip yeniden bağlan."
    is CoreException.Unauthorized -> "Token geçersiz ya da yetkisi yok. Token'ı kontrol et."
    is CoreException.Network -> "Sunucuya ulaşılamadı. Bağlantını kontrol et." + detail(e.msg)
    is CoreException.Server -> "Sunucu hatası (${e.status})." + detail(e.msg)
    is CoreException.NotFound -> "Bulunamadı." + detail(e.msg)
    is CoreException.Conflict -> "Not bu arada değişmiş; senkronlayıp tekrar dene." + detail(e.msg)
    is CoreException.Storage -> "Cihazdaki kayıtta sorun var." + detail(e.msg)
    else -> e.localizedMessage?.takeIf { it.isNotBlank() } ?: e.javaClass.simpleName
}

private fun detail(msg: String): String {
    val m = msg.trim()
    if (m.isEmpty()) return ""
    return " (" + (if (m.length > 120) m.take(117) + "…" else m) + ")"
}
