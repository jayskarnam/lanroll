package io.github.jayskarnam.lanroll.ui

import android.os.Build
import android.view.WindowManager
import androidx.activity.compose.BackHandler
import androidx.activity.compose.LocalActivity
import androidx.compose.foundation.Image
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Checkbox
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.print.PrintHelper
import io.github.jayskarnam.lanroll.LanrollApplication
import io.github.jayskarnam.lanroll.kit.ShownSheet
import io.github.jayskarnam.lanroll.kit.UiState
import io.github.jayskarnam.lanroll.shared.Fingerprint
import io.github.jayskarnam.lanroll.shared.NasAddress
import io.github.jayskarnam.lanroll.shared.NasQr
import io.github.jayskarnam.lanroll.shared.RecoveryCheck
import io.github.jayskarnam.lanroll.shared.RecoverySheetQr
import io.github.jayskarnam.lanroll.shared.ScannedCode
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** Shows the NAS fingerprint so people can compare it with the admin page. */
@Composable
private fun NasCard(address: NasAddress, fingerprint: Fingerprint) = InfoCard {
    Heading("Your NAS")
    Text(address.toString(), fontFamily = FontFamily.Monospace)
    Quiet("Check this matches the fingerprint on the NAS page:")
    Text(
        fingerprint.grouped().split(" ").chunked(4).joinToString("\n") { it.joinToString("  ") },
        fontFamily = FontFamily.Monospace, fontSize = 15.sp, lineHeight = 22.sp,
    )
}

@Composable
private fun NameCard(name: String, onChange: (String) -> Unit) = InfoCard {
    Heading("Name this phone")
    OutlinedTextField(name, onChange, Modifier.fillMaxWidth(), singleLine = true)
}

@Composable
private fun rememberName() = rememberSaveable { mutableStateOf(Build.MODEL ?: "My phone") }

@Composable
fun PairScreen(app: LanrollApplication, state: UiState, code: ScannedCode.Pairing, onBack: () -> Unit) {
    var name by rememberName()
    Page("Pair", onBack) { padding ->
        Cards(padding) {
            NasCard(code.address, code.fingerprint)
            NameCard(name) { name = it }
            if (app.model.isExpired(code)) Text("This code has expired. Make a new one on the NAS admin page.", color = Palette.red)
            BigButton("Pair this phone", busy = state.busy) { app.scope.launch { app.model.pair(code, name) } }
        }
    }
}

/** Joining with approval from another of the person's phones. */
@Composable
fun JoinScreen(app: LanrollApplication, state: UiState, nas: NasQr, onBack: () -> Unit) {
    var name by rememberName()
    val request = state.joinRequest
    LaunchedEffect(request?.requestId) {
        while (request != null) {
            delay(3000)
            // In the app's scope: the certificate is handed out once, so it must be saved even if this screen closes.
            app.scope.launch { app.model.checkJoin() }.join()
        }
    }
    Page("Join", onBack) { padding ->
        Cards(padding) {
            NasCard(nas.address, nas.fingerprint)
            if (request != null) {
                InfoCard {
                    Heading("Approve on your other phone")
                    Quiet("Open Lanroll there, then Phones. Check it shows this code, then approve.")
                    Text(request.code, Modifier.fillMaxWidth(), fontSize = 44.sp, fontWeight = FontWeight.Bold, fontFamily = FontFamily.Monospace, textAlign = TextAlign.Center)
                    LinearProgressIndicator(Modifier.fillMaxWidth())
                }
                TextButton(app.model::cancelJoin) { Text("Cancel") }
            } else {
                NameCard(name) { name = it }
                BigButton("Ask to join", busy = state.busy) { app.scope.launch { app.model.requestJoin(nas, name) } }
            }
        }
    }
}

/** Recovery with a printed sheet: see whose it is, choose phones to keep, recover. */
@Composable
fun RecoverScreen(app: LanrollApplication, state: UiState, sheet: RecoverySheetQr, onBack: () -> Unit) {
    var name by rememberName()
    var check by remember { mutableStateOf<RecoveryCheck?>(null) }
    var keep by remember { mutableStateOf(emptySet<String>()) }
    var checking by remember { mutableStateOf(false) }
    Page("Recover", onBack) { padding ->
        Cards(padding) {
            NasCard(sheet.address, sheet.fingerprint)
            val found = check
            if (found == null) {
                InfoCard {
                    Heading("Recovery sheet")
                    Quiet("Each sheet works once. After recovering you'll get a new one to print.")
                }
                BigButton("Check this sheet", busy = checking) {
                    app.scope.launch {
                        checking = true
                        check = app.model.checkRecovery(sheet)
                        checking = false
                    }
                }
            } else {
                InfoCard {
                    Heading("Recover ${found.userName}'s backups")
                    Quiet("Your other phones will be removed, so a lost phone can't reach your NAS. Keep any you still have:")
                    found.devices.forEach { d ->
                        val on = d.id in keep
                        val toggle = { keep = if (on) keep - d.id else keep + d.id }
                        Row(Modifier.fillMaxWidth().clickable(onClick = toggle), verticalAlignment = Alignment.CenterVertically) {
                            Checkbox(on, { toggle() })
                            Column {
                                Text(d.name)
                                d.lastSeen?.let { Quiet("Last seen ${shortTime(it * 1000)}") }
                            }
                        }
                    }
                }
                NameCard(name) { name = it }
                BigButton("Recover to this phone", busy = state.busy) { app.scope.launch { app.model.recover(sheet, keep, name) } }
            }
        }
    }
}

/** The recovery sheet, shown once. People print it or save it as a PDF somewhere safe. */
@Composable
fun RecoverySheetScreen(sheet: ShownSheet, onDone: () -> Unit) {
    val activity = LocalActivity.current
    var saved by rememberSaveable { mutableStateOf(false) }
    // Keep the recovery code out of screenshots and the recent-apps picture.
    DisposableEffect(activity) {
        activity?.window?.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
        onDispose { activity?.window?.clearFlags(WindowManager.LayoutParams.FLAG_SECURE) }
    }
    BackHandler {}
    Scaffold { padding ->
        Cards(padding) {
            Text("Your recovery sheet", style = MaterialTheme.typography.headlineMedium, fontWeight = FontWeight.Bold)
            Quiet("If you lose this phone, this sheet gets your backups onto a new one and cuts the lost phone off. Print it, or save it as a PDF somewhere safe that isn't this phone. It's shown only now.")
            InfoCard {
                Column(Modifier.fillMaxWidth(), Arrangement.spacedBy(12.dp), Alignment.CenterHorizontally) {
                    val qr = remember(sheet) { qrBitmap(sheet.qrText, 660).asImageBitmap() }
                    Image(qr, "Recovery QR code", Modifier.size(220.dp))
                    Text(
                        sheet.code.split("-").chunked(4).joinToString("\n") { it.joinToString("-") },
                        fontFamily = FontFamily.Monospace, fontWeight = FontWeight.Bold, fontSize = 18.sp, textAlign = TextAlign.Center,
                    )
                    Text("NAS ${sheet.address}", fontFamily = FontFamily.Monospace, fontSize = 13.sp)
                }
            }
            BigButton("Print or save as PDF") {
                activity?.let { PrintHelper(it).apply { scaleMode = PrintHelper.SCALE_MODE_FIT }.printBitmap("Lanroll recovery sheet", sheetBitmap(sheet)) }
            }
            Row(Modifier.fillMaxWidth().clickable { saved = !saved }, verticalAlignment = Alignment.CenterVertically) {
                Checkbox(saved, { saved = it })
                Text("I've printed or saved it")
            }
            TextButton(onDone, enabled = saved) { Text("Done") }
        }
    }
}
