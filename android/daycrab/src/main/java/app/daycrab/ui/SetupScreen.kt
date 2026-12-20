package app.daycrab.ui

import android.app.TimePickerDialog
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import app.daycrab.Prefs
import app.daycrab.sync.Reminders
import app.mindcrab.core.CrabMood
import java.time.LocalTime

@Composable
fun SetupScreen(vm: MainViewModel) {
    var url by rememberSaveable { mutableStateOf(vm.serverUrl) }
    var token by rememberSaveable { mutableStateOf("") }
    val busy = vm.setupPhase != SetupPhase.Idle
    Column(
        Modifier.fillMaxSize().verticalScroll(rememberScrollState()).imePadding().padding(24.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.Center,
    ) {
        Spacer(Modifier.height(48.dp))
        CrabFace(CrabMood.HAPPY, 120.dp)
        Text("DayCrab", style = MaterialTheme.typography.headlineLarge, fontWeight = FontWeight.Bold)
        Text(
            "Günün görevleri, alışkanlıklar ve zincir. MindCrab defterindeki görevlerle aynı.",
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.padding(vertical = 12.dp),
        )
        OutlinedTextField(
            value = url, onValueChange = { url = it }, label = { Text("MindCrab sunucu adresi") },
            placeholder = { Text("https://…") }, singleLine = true, enabled = !busy,
            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri),
            modifier = Modifier.fillMaxWidth(),
        )
        Spacer(Modifier.height(8.dp))
        OutlinedTextField(
            value = token, onValueChange = { token = it }, label = { Text("Token") },
            singleLine = true, enabled = !busy, visualTransformation = PasswordVisualTransformation(),
            modifier = Modifier.fillMaxWidth(),
        )
        vm.setupError?.let {
            Text(it, color = MaterialTheme.colorScheme.error, modifier = Modifier.padding(top = 8.dp))
        }
        Spacer(Modifier.height(16.dp))
        Button(onClick = { vm.connect(url, token) }, enabled = !busy, modifier = Modifier.fillMaxWidth()) {
            if (busy) {
                CircularProgressIndicator(Modifier.height(18.dp), strokeWidth = 2.dp)
                Text(if (vm.setupPhase == SetupPhase.Connecting) "  Bağlanıyor…" else "  Görevler iniyor…")
            } else {
                Text("Bağlan")
            }
        }
    }
}

@Composable
fun SettingsScreen(vm: MainViewModel, padding: PaddingValues) {
    val ctx = LocalContext.current
    var morningOn by remember { mutableStateOf(Prefs.morningOn(ctx)) }
    var eveningOn by remember { mutableStateOf(Prefs.eveningOn(ctx)) }
    var morningAt by remember { mutableStateOf(Prefs.morningTime(ctx)) }
    var eveningAt by remember { mutableStateOf(Prefs.eveningTime(ctx)) }
    var askOut by remember { mutableStateOf(false) }

    fun save() {
        Prefs.setMorning(ctx, morningOn, morningAt)
        Prefs.setEvening(ctx, eveningOn, eveningAt)
        Reminders.schedule(ctx, replace = true)
    }

    fun pick(at: LocalTime, done: (LocalTime) -> Unit) {
        TimePickerDialog(ctx, { _, h, m -> done(LocalTime.of(h, m)) }, at.hour, at.minute, true).show()
    }

    Column(
        Modifier.fillMaxSize().verticalScroll(rememberScrollState())
            .padding(top = padding.calculateTopPadding() + 8.dp, bottom = padding.calculateBottomPadding() + 24.dp)
            .padding(horizontal = 16.dp),
    ) {
        Text("Ayarlar", style = MaterialTheme.typography.headlineSmall, fontWeight = FontWeight.Bold)
        Spacer(Modifier.height(12.dp))
        ReminderRow("Sabah planı", "Bugünün görevleri ve alışkanlıklar", morningOn, morningAt,
            onToggle = { morningOn = it; save() }, onPick = { pick(morningAt) { t -> morningAt = t; save() } })
        HorizontalDivider()
        ReminderRow("Akşam özeti", "Ne bitti, zincir durumu, yarın", eveningOn, eveningAt,
            onToggle = { eveningOn = it; save() }, onPick = { pick(eveningAt) { t -> eveningAt = t; save() } })
        if (!Reminders.canNotify(ctx)) {
            Text(
                "Bildirim izni kapalı; sabah ve akşam bildirimi gelmez.",
                color = MaterialTheme.colorScheme.error,
                style = MaterialTheme.typography.bodySmall,
            )
        }
        HorizontalDivider(Modifier.padding(vertical = 12.dp))
        Text("Sunucu", style = MaterialTheme.typography.titleMedium)
        Text(vm.serverUrl, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        Text(
            if (vm.pending > 0u) "${vm.pending} değişiklik gönderilmeyi bekliyor" else "Her şey gönderildi",
            style = MaterialTheme.typography.bodySmall,
        )
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.padding(top = 8.dp)) {
            Button(onClick = { vm.syncNow() }, enabled = !vm.syncing) { Text(if (vm.syncing) "Senkron…" else "Şimdi senkronla") }
            OutlinedButton(onClick = { askOut = true }) { Text("Çıkış yap") }
        }
    }

    if (askOut) {
        AlertDialog(
            onDismissRequest = { askOut = false },
            title = { Text("Çıkış yapılsın mı?") },
            text = { Text("Cihazdaki kopya silinir. Gönderilmemiş değişiklik varsa önce senkronla.") },
            confirmButton = { TextButton(onClick = { askOut = false; vm.signOut() }) { Text("Çıkış yap") } },
            dismissButton = { TextButton(onClick = { askOut = false }) { Text("Vazgeç") } },
        )
    }
}

@Composable
private fun ReminderRow(
    title: String,
    note: String,
    on: Boolean,
    at: LocalTime,
    onToggle: (Boolean) -> Unit,
    onPick: () -> Unit,
) {
    Row(Modifier.fillMaxWidth().padding(vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f)) {
            Text(title, style = MaterialTheme.typography.titleMedium)
            Text(note, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        TextButton(onClick = onPick, enabled = on) { Text("%02d:%02d".format(at.hour, at.minute)) }
        Switch(checked = on, onCheckedChange = onToggle)
    }
}
