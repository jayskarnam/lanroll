package io.github.jayskarnam.lanroll

import android.content.Intent
import android.os.Bundle
import android.util.Base64
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import io.github.jayskarnam.lanroll.shared.ScannedCode
import io.github.jayskarnam.lanroll.ui.LanrollTheme
import io.github.jayskarnam.lanroll.ui.RootScreen

class MainActivity : ComponentActivity() {
    private val app get() = application as LanrollApplication

    /** A code that was scanned or pasted, waiting for the person to confirm. */
    private var scanned by mutableStateOf<ScannedCode?>(null)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        if (savedInstanceState == null) readDevelopmentCode(intent)
        setContent {
            LanrollTheme { RootScreen(app, scanned) { scanned = it } }
        }
    }

    override fun onResume() {
        super.onResume()
        app.presence.attach(this)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        readDevelopmentCode(intent)
    }

    /**
     * Lets `dev/sim-nas.sh pair` open the pairing screen on an emulator, which has no real camera.
     * Debug builds only, and the person still has to confirm.
     */
    private fun readDevelopmentCode(intent: Intent) {
        if (!BuildConfig.DEBUG) return
        val code = intent.getStringExtra("lanroll.code") ?: return
        val text = try {
            Base64.decode(code, Base64.DEFAULT).decodeToString()
        } catch (e: IllegalArgumentException) {
            return
        }
        app.model.scan(text)?.let { scanned = it }
    }
}
