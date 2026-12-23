package app.lanroll.android.ui

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts.RequestMultiplePermissions
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.CheckCircle
import androidx.compose.material.icons.filled.PauseCircle
import androidx.compose.material.icons.filled.Sync
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import app.lanroll.android.LanrollApplication
import app.lanroll.android.kit.ErrorText
import app.lanroll.android.kit.SyncSummary
import app.lanroll.android.kit.UiState
import app.lanroll.android.platform.PhotoLibrary
import kotlinx.coroutines.launch

@Composable
fun HomeScreen(app: LanrollApplication, state: UiState) {
    val ask = rememberLauncherForActivityResult(RequestMultiplePermissions()) { app.scope.launch { app.model.backUpNow() } }
    val last = state.lastSync
    val unfinished = state.updateNeeded != null || last != null && (last.remaining > 0 || last.stopped != null)
    LifecycleEventEffect(Lifecycle.Event.ON_START) { app.scope.launch { app.model.checkNas() } }
    Page("Backup") { padding ->
        Cards(padding) {
            InfoCard {
                Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
                    val icon = if (state.syncing) Icons.Filled.Sync else if (unfinished) Icons.Filled.PauseCircle else Icons.Filled.CheckCircle
                    Icon(icon, null, Modifier.size(36.dp), tint = if (unfinished && !state.syncing) Palette.amber else Palette.teal)
                    Column {
                        Heading(
                            when {
                                state.syncing -> "Backing up…"
                                unfinished -> "Not everything is backed up yet"
                                last != null -> "Everything is backed up"
                                else -> "Paired with your NAS"
                            },
                        )
                        Quiet("${state.backedUp} ${if (state.backedUp == 1) "item" else "items"} from this phone on your NAS")
                    }
                }
                state.syncStatus?.takeIf { it.total > 0 }?.let { s ->
                    LinearProgressIndicator({ s.done.toFloat() / s.total }, Modifier.fillMaxWidth())
                    Quiet("${s.done} of ${s.total}")
                }
                state.updateNeeded?.let { Notice(it) }
                if (last != null && !state.syncing) {
                    ErrorText.message(last.stopped)?.let { Notice(it) }
                    Quiet(summary(last))
                    state.lastSyncAt?.let { Quiet("Last checked ${shortTime(it)}") }
                }
            }
            if (state.syncing) {
                BigButton("Pause", color = Palette.ink, onClick = app.model::stopSync)
            } else {
                BigButton("Back up now") {
                    if (app.photos.hasAccess()) app.scope.launch { app.model.backUpNow() } else ask.launch(PhotoLibrary.PERMISSIONS)
                }
            }
            InfoCard { Quiet("New photos and videos back up by themselves when this phone is on your home Wi-Fi.") }
            InfoCard { Quiet("Deleting a photo on this phone never deletes it from your NAS.") }
        }
    }
}

@Composable
private fun Notice(text: String) =
    Text(text, Modifier.fillMaxWidth().background(Palette.amberTint, RoundedCornerShape(10.dp)).padding(10.dp), color = Palette.amber)

private fun summary(s: SyncSummary): String = buildList {
    add("${s.uploaded} uploaded")
    if (s.alreadyThere > 0) add("${s.alreadyThere} already there")
    if (s.failed > 0) add("${s.failed} to retry")
    if (s.remaining > 0) add("${s.remaining} left")
}.joinToString(" · ")
