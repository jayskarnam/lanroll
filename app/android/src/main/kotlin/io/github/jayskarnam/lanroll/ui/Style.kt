package io.github.jayskarnam.lanroll.ui

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import java.text.DateFormat
import java.util.Date

/** Colours from the mockups, the same as the iPhone app. */
object Palette {
    val ground = Color(0xFFF6F7F4)
    val ink = Color(0xFF14161A)
    val quiet = Color(0xFF5B616B)
    val teal = Color(0xFF0E6B5E)
    val tealTint = Color(0xFFE3F1EE)
    val amberTint = Color(0xFFFEF3E2)
    val amber = Color(0xFF92400E)
    val red = Color(0xFFB42318)
    val line = Color(0x14000000)
}

@Composable
fun LanrollTheme(content: @Composable () -> Unit) = MaterialTheme(
    colorScheme = lightColorScheme(
        primary = Palette.teal,
        onPrimary = Color.White,
        primaryContainer = Palette.tealTint,
        onPrimaryContainer = Palette.teal,
        secondaryContainer = Palette.tealTint,
        onSecondaryContainer = Palette.teal,
        error = Palette.red,
        background = Palette.ground,
        onBackground = Palette.ink,
        surface = Palette.ground,
        onSurface = Palette.ink,
        onSurfaceVariant = Palette.quiet,
        surfaceContainer = Color.White,
        surfaceContainerHigh = Color.White,
    ),
    content = content,
)

/** A screen with a title bar. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun Page(
    title: String,
    onBack: (() -> Unit)? = null,
    actions: @Composable () -> Unit = {},
    content: @Composable (PaddingValues) -> Unit,
) = Scaffold(
    topBar = {
        TopAppBar(
            title = { Text(title, fontWeight = FontWeight.Bold, maxLines = 1) },
            navigationIcon = {
                if (onBack != null) IconButton(onBack) { Icon(Icons.AutoMirrored.Filled.ArrowBack, "Back") }
            },
            actions = { actions() },
            colors = TopAppBarDefaults.topAppBarColors(containerColor = Palette.ground),
        )
    },
    content = content,
)

/** A scrolling column of cards. */
@Composable
fun Cards(padding: PaddingValues, content: @Composable ColumnScope.() -> Unit) = Column(
    Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(padding).padding(20.dp),
    verticalArrangement = Arrangement.spacedBy(16.dp),
    content = content,
)

@Composable
fun InfoCard(content: @Composable ColumnScope.() -> Unit) = Surface(
    Modifier.fillMaxWidth(),
    shape = RoundedCornerShape(16.dp),
    color = Color.White,
    border = BorderStroke(1.dp, Palette.line),
) {
    Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(10.dp), content = content)
}

@Composable
fun Heading(text: String) = Text(text, style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold)

@Composable
fun Quiet(text: String, modifier: Modifier = Modifier) =
    Text(text, modifier, style = MaterialTheme.typography.bodyMedium, color = Palette.quiet)

@Composable
fun BigButton(text: String, modifier: Modifier = Modifier, color: Color = Palette.teal, enabled: Boolean = true, busy: Boolean = false, onClick: () -> Unit) =
    Button(
        onClick,
        modifier.fillMaxWidth().heightIn(min = 52.dp),
        enabled = enabled && !busy,
        shape = RoundedCornerShape(14.dp),
        colors = ButtonDefaults.buttonColors(containerColor = color),
    ) {
        if (busy) CircularProgressIndicator(Modifier.size(22.dp), color = Palette.teal, strokeWidth = 2.dp) else Text(text, fontWeight = FontWeight.SemiBold)
    }

@Composable
fun Confirm(title: String, text: String, action: String, onDismiss: () -> Unit, onConfirm: () -> Unit) = AlertDialog(
    onDismissRequest = onDismiss,
    title = { Text(title) },
    text = { Text(text) },
    confirmButton = {
        TextButton({
            onDismiss()
            onConfirm()
        }) { Text(action, color = Palette.red) }
    },
    dismissButton = { TextButton(onDismiss) { Text("Cancel") } },
)

fun shortTime(millis: Long): String = DateFormat.getDateTimeInstance(DateFormat.MEDIUM, DateFormat.SHORT).format(Date(millis))
fun shortDate(millis: Long): String = DateFormat.getDateInstance(DateFormat.MEDIUM).format(Date(millis))
