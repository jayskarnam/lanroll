package io.github.jayskarnam.lanroll.ui

import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.unit.dp
import io.github.jayskarnam.lanroll.LanrollApplication
import io.github.jayskarnam.lanroll.shared.ActivityEvent
import io.github.jayskarnam.lanroll.shared.Device
import io.github.jayskarnam.lanroll.shared.PendingRequest
import kotlinx.coroutines.launch

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun PhonesScreen(app: LanrollApplication) {
    val scope = rememberCoroutineScope()
    val model = app.model
    var devices by remember { mutableStateOf(emptyList<Device>()) }
    var requests by remember { mutableStateOf(emptyList<PendingRequest>()) }
    var activity by remember { mutableStateOf(emptyList<ActivityEvent>()) }
    var loading by remember { mutableStateOf(false) }
    var showQr by remember { mutableStateOf(false) }
    var removing by remember { mutableStateOf<Device?>(null) }
    suspend fun reload() {
        loading = true
        // Stop at the first failure, so being away from home shows one message and not three.
        model.devices()?.let { d ->
            devices = d
            model.pendingRequests()?.let { r ->
                requests = r
                model.activity()?.let { activity = it }
            }
        }
        loading = false
    }
    LaunchedEffect(Unit) { reload() }

    Page("Phones") { padding ->
        PullToRefreshBox(loading, { scope.launch { reload() } }, Modifier.fillMaxSize().padding(padding)) {
            Cards(androidx.compose.foundation.layout.PaddingValues()) {
                requests.forEach { r ->
                    InfoCard {
                        Heading("${r.deviceName} wants to join")
                        Text("Approve only if the new phone shows ${r.code}.")
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            Button({ app.scope.launch { if (model.approve(r)) reload() } }) { Text("Approve") }
                            TextButton({ app.scope.launch { if (model.deny(r)) reload() } }) { Text("Deny", color = Palette.red) }
                        }
                    }
                }
                InfoCard {
                    Heading("Your phones")
                    devices.forEach { d ->
                        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                            Column(Modifier.weight(1f)) {
                                Text(d.name + if (d.thisDevice) " (this phone)" else "")
                                Quiet(d.lastSeen?.let { "Last seen ${shortTime(it * 1000)}" } ?: "Never connected")
                            }
                            TextButton({ removing = d }) { Text("Remove", color = Palette.red) }
                        }
                    }
                    TextButton({ showQr = true }) { Text("Add a phone") }
                }
                if (activity.isNotEmpty()) {
                    InfoCard {
                        Heading("Recent activity")
                        activity.takeLast(20).asReversed().forEach { Quiet("${shortTime(it.at * 1000)} · ${it.event.replace('_', ' ')}") }
                    }
                }
            }
        }
    }
    removing?.let { d ->
        Confirm(
            "Remove ${d.name}?", "It can't reach your NAS any more. Its backups stay on the NAS. You'll be asked to unlock.",
            "Remove", { removing = null },
        ) { app.scope.launch { if (model.revoke(d) && !d.thisDevice) reload() } }
    }
    if (showQr) {
        AlertDialog(
            onDismissRequest = { showQr = false },
            title = { Text("Add a phone") },
            text = {
                Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    Text("On the new phone, open Lanroll and scan this. Then approve it here.")
                    model.nasQrText()?.let { text ->
                        val qr = remember(text) { qrBitmap(text, 720).asImageBitmap() }
                        Image(qr, "Code for the new phone", Modifier.size(240.dp))
                    }
                }
            },
            confirmButton = {
                TextButton({
                    showQr = false
                    scope.launch { reload() }
                }) { Text("Done") }
            },
        )
    }
}
