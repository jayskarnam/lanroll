package io.github.jayskarnam.lanroll.ui

import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.CloudUpload
import androidx.compose.material.icons.outlined.Delete
import androidx.compose.material.icons.outlined.PhoneAndroid
import androidx.compose.material.icons.outlined.PhotoLibrary
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.sp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.journeyapps.barcodescanner.ScanContract
import com.journeyapps.barcodescanner.ScanOptions
import io.github.jayskarnam.lanroll.LanrollApplication
import io.github.jayskarnam.lanroll.shared.ScannedCode

@Composable
fun RootScreen(app: LanrollApplication, scanned: ScannedCode?, onScanned: (ScannedCode?) -> Unit) {
    val state by app.model.state.collectAsStateWithLifecycle()
    val sheet = state.sheet
    when {
        sheet != null -> RecoverySheetScreen(sheet, app.model::dismissSheet)
        state.paired -> MainTabs(app, state)
        scanned != null -> {
            val back = {
                app.model.cancelJoin()
                onScanned(null)
            }
            BackHandler(onBack = back)
            when (scanned) {
                is ScannedCode.Pairing -> PairScreen(app, state, scanned, back)
                is ScannedCode.Nas -> JoinScreen(app, state, scanned.qr, back)
                is ScannedCode.Recovery -> RecoverScreen(app, state, scanned.sheet, back)
            }
        }
        else -> WelcomeScreen { text -> app.model.scan(text)?.let(onScanned) }
    }
    // Once paired, the code is used up.
    if (state.paired && scanned != null) onScanned(null)
    state.error?.let { message ->
        AlertDialog(
            onDismissRequest = app.model::dismissError,
            title = { Text("Lanroll") },
            text = { Text(message) },
            confirmButton = { TextButton(app.model::dismissError) { Text("OK") } },
        )
    }
}

private enum class Tab(val label: String, val icon: ImageVector) {
    BACKUP("Backup", Icons.Outlined.CloudUpload),
    LIBRARY("Library", Icons.Outlined.PhotoLibrary),
    TRASH("Trash", Icons.Outlined.Delete),
    PHONES("Phones", Icons.Outlined.PhoneAndroid),
}

@Composable
private fun MainTabs(app: LanrollApplication, state: io.github.jayskarnam.lanroll.kit.UiState) {
    var selected by rememberSaveable { mutableIntStateOf(0) }
    // The app lock: photos on the NAS stay hidden until the person unlocks, and again after leaving the app.
    var unlocked by remember { mutableStateOf(false) }
    LifecycleEventEffect(Lifecycle.Event.ON_STOP) { unlocked = false }
    BackHandler(enabled = selected != 0) { selected = 0 }
    Scaffold(
        bottomBar = {
            NavigationBar {
                Tab.entries.forEachIndexed { i, tab ->
                    NavigationBarItem(selected == i, { selected = i }, { Icon(tab.icon, null) }, label = { Text(tab.label) })
                }
            }
        },
    ) { padding ->
        Box(Modifier.fillMaxSize().padding(bottom = padding.calculateBottomPadding())) {
            when (Tab.entries[selected]) {
                Tab.BACKUP -> HomeScreen(app, state)
                Tab.LIBRARY -> if (unlocked) LibraryScreen(app, state) else LockedScreen(app, "Library") { unlocked = true }
                Tab.TRASH -> if (unlocked) TrashScreen(app) else LockedScreen(app, "Trash") { unlocked = true }
                Tab.PHONES -> PhonesScreen(app)
            }
        }
    }
}

/** First screen: pair with the admin page's code, join from another phone, or recover. */
@Composable
private fun WelcomeScreen(onText: (String) -> Unit) {
    var pasted by rememberSaveable { mutableStateOf("") }
    val scan = rememberLauncherForActivityResult(ScanContract()) { result -> result.contents?.let(onText) }
    Scaffold { padding ->
        Cards(padding) {
            Text("Back up to your NAS, at home.", fontSize = 34.sp, lineHeight = 40.sp, fontWeight = FontWeight.Bold)
            Quiet("Your photos go only to your own NAS, over your home network. Nothing goes to the internet.")
            InfoCard {
                Heading("Scan a Lanroll code")
                Quiet("The pairing code on your NAS admin page, the code on another of your phones, or your recovery sheet.")
                BigButton("Scan") {
                    scan.launch(
                        ScanOptions().setDesiredBarcodeFormats(ScanOptions.QR_CODE).setBeepEnabled(false)
                            .setOrientationLocked(false).setPrompt("Point the camera at the Lanroll code"),
                    )
                }
            }
            InfoCard {
                Heading("Or paste a code")
                OutlinedTextField(pasted, { pasted = it }, Modifier.fillMaxWidth(), label = { Text("Pasted code") }, maxLines = 3)
                TextButton({ onText(pasted) }, enabled = pasted.isNotBlank()) { Text("Continue") }
            }
        }
    }
}
