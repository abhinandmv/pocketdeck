package dev.abhinandmv.pocketdeck

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp

// The computer app's palette: near-black panels, one green for "on".
private val SheetColor = Color(0xFF111418)
private val CardColor = Color(0xFF1A1E24)
private val Green = Color(0xFF3DDC84)
private val OnGreen = Color(0xFF062B16)
private val SoftText = Color(0xFF9AA3AD)
private val FaintText = Color(0xFF6B737C)

/**
 * The ⚙ sheet: what this phone is set to (read-only: everything is changed in PocketDeck on the
 * computer), plus the two things done on the phone: Show mode and pairing. Two columns on a
 * landscape phone, so it fits without scrolling there.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SettingsSheet(
    settings: AmbientSettings,
    library: List<MediaLibrary.Item>,
    shown: Int,
    receiving: Int?,
    /** A newer phone app version, if the computer has one. */
    update: String?,
    onUsb: Boolean,
    onMode: (DisplayMode) -> Unit,
    onPair: () -> Unit,
    /** Paired computers, the active one first; tapping another switches to it over Wi-Fi. */
    computers: List<Pairing.Computer>,
    onComputer: (String) -> Unit,
    onForget: (String) -> Unit,
    onDismiss: () -> Unit,
) {
    MaterialTheme(colorScheme = darkColorScheme(primary = Green, onPrimary = OnGreen, surface = SheetColor)) {
        // No dragging the sheet itself: its drag took swipes meant for scrolling (#36), and an upward
        // swipe could close it. Tap outside, Back or Close shuts it.
        ModalBottomSheet(
            onDismiss,
            sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
            containerColor = SheetColor,
            sheetMaxWidth = 880.dp,
            sheetGesturesEnabled = false,
            dragHandle = null,
        ) {
            Column(
                Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(horizontal = 20.dp).padding(bottom = 20.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Spacer(Modifier.size(4.dp))
                Header(update, onUsb, onDismiss)
                BoxWithConstraints {
                    val display = @Composable { DisplayCard(settings, library, shown, receiving, onMode) }
                    val connect = @Composable { ComputersCard(computers, onUsb, onComputer, onForget, onPair) }
                    if (maxWidth >= 560.dp) {
                        Row(horizontalArrangement = Arrangement.spacedBy(14.dp)) {
                            Box(Modifier.weight(1f)) { display() }
                            Box(Modifier.weight(1f)) { connect() }
                        }
                    } else {
                        Column(verticalArrangement = Arrangement.spacedBy(14.dp)) { display(); connect() }
                    }
                }
            }
        }
    }
}

@Composable
private fun Header(update: String?, onUsb: Boolean, onClose: () -> Unit) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f)) {
            Text("This phone", style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.SemiBold)
            Text("Everything else is set in PocketDeck on your computer.", color = SoftText, style = MaterialTheme.typography.bodySmall)
        }
        Column(horizontalAlignment = Alignment.End) {
            Text("App ${BuildConfig.VERSION_NAME}", color = SoftText, style = MaterialTheme.typography.labelLarge)
            if (update != null) {
                Pill("$update available", Green, OnGreen)
                Text(if (onUsb) "Update from PocketDeck on your computer" else "Plug in USB to update", color = FaintText, style = MaterialTheme.typography.labelSmall)
            }
        }
        TextButton(onClick = onClose) { Text("Close", color = Green) }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun DisplayCard(
    settings: AmbientSettings,
    library: List<MediaLibrary.Item>,
    shown: Int,
    receiving: Int?,
    onMode: (DisplayMode) -> Unit,
) = Card("Display") {
    val modes = listOf(DisplayMode.AUTO to "Auto", DisplayMode.DECK_ONLY to "Keys only", DisplayMode.AMBIENT_ONLY to "Ambient only")
    SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth()) {
        modes.forEachIndexed { i, (mode, label) ->
            SegmentedButton(
                selected = settings.mode == mode,
                onClick = { onMode(mode) },
                shape = SegmentedButtonDefaults.itemShape(i, modes.size),
                // The same green as the computer's choices.
                colors = SegmentedButtonDefaults.colors(activeContainerColor = Green, activeContentColor = OnGreen),
                icon = {},
                label = { Text(label, maxLines = 1) },
            )
        }
    }
    Text(
        when (settings.mode) {
            DisplayMode.AUTO -> "Keys while you use them; Ambient after ${settings.idleMinutes} min untouched or when the computer is away."
            DisplayMode.DECK_ONLY -> "Always the Keys. Ambient still shows while the computer is away."
            DisplayMode.AMBIENT_ONLY -> "Always Ambient. Tap the screen to bring back ⚙."
        },
        color = FaintText,
        style = MaterialTheme.typography.bodySmall,
    )
    Spacer(Modifier.size(2.dp))
    Line("Pictures and videos", if (shown == 0) "None yet" else "$shown${librarySize(library)}")
    if (receiving != null) {
        Text("Receiving from your computer… $receiving%", color = SoftText, style = MaterialTheme.typography.bodySmall)
        LinearProgressIndicator(progress = { receiving / 100f }, Modifier.fillMaxWidth(), color = Green)
    }
    if (shown > 1) {
        Line(
            "Change picture",
            when (val s = settings.rotateSeconds) {
                0 -> "Never"
                in 1..59 -> "Every $s s"
                else -> "Every ${s / 60} min"
            },
        )
    }
    Line("On Ambient", settings.overlay.label + if (settings.clock) " · ${settings.clockStyle.label} clock" else "", last = true)
}

@Composable
private fun ComputersCard(
    computers: List<Pairing.Computer>,
    onUsb: Boolean,
    onComputer: (String) -> Unit,
    onForget: (String) -> Unit,
    onPair: () -> Unit,
) = Card("Computers") {
    // Forgotten ones leave the list at once; the sheet reads the saved list again when it next opens.
    var forgotten by remember { mutableStateOf(emptySet<String>()) }
    var asking by remember { mutableStateOf<Pairing.Computer?>(null) }
    val computers = computers.filter { it.id !in forgotten }
    asking?.let { c ->
        AlertDialog(
            onDismissRequest = { asking = null },
            title = { Text("Forget ${c.name}?") },
            text = { Text("This phone stops connecting to it. To use it again, pair again over USB or Wi-Fi.") },
            confirmButton = { TextButton({ onForget(c.id); forgotten = forgotten + c.id; asking = null }) { Text("Forget") } },
            dismissButton = { TextButton({ asking = null }) { Text("Cancel") } },
        )
    }
    if (computers.isEmpty()) {
        Text("Not paired yet. Plug in USB, or pair over Wi-Fi.", color = SoftText, style = MaterialTheme.typography.bodyMedium)
    }
    for (c in computers) {
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Box(Modifier.size(8.dp).background(if (c.active) Green else FaintText, CircleShape))
            Spacer(Modifier.width(10.dp))
            Text(c.name, Modifier.weight(1f), style = MaterialTheme.typography.bodyLarge, maxLines = 1, overflow = TextOverflow.Ellipsis)
            when {
                c.active -> Pill("In use", Green.copy(alpha = 0.16f), Green)
                else -> {
                    TextButton({ asking = c }, contentPadding = ButtonDefaults.TextButtonContentPadding) { Text("Forget", color = SoftText) }
                    // Over USB the phone always uses the computer it's plugged into: switching would only bounce back.
                    if (onUsb) Text("Unplug USB to switch", color = FaintText, style = MaterialTheme.typography.labelMedium)
                    else OutlinedButton(onClick = { onComputer(c.id) }, contentPadding = ButtonDefaults.TextButtonContentPadding) { Text("Switch") }
                }
            }
        }
    }
    if (computers.size > 1) Text("Plugging in USB always switches to that computer.", color = FaintText, style = MaterialTheme.typography.bodySmall)
    FilledTonalButton(
        onClick = onPair,
        Modifier.fillMaxWidth(),
        colors = ButtonDefaults.filledTonalButtonColors(containerColor = Green.copy(alpha = 0.14f), contentColor = Green),
    ) { Text("Pair with a computer over Wi-Fi") }
}

/** A rounded panel with a small title. */
@Composable
private fun Card(title: String, content: @Composable ColumnScope.() -> Unit) {
    Surface(color = CardColor, shape = RoundedCornerShape(16.dp)) {
        Column(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 14.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text(title.uppercase(), color = FaintText, style = MaterialTheme.typography.labelMedium, fontWeight = FontWeight.SemiBold)
            content()
        }
    }
}

/** One read-only line: its name on the left, its value on the right. */
@Composable
private fun Line(name: String, value: String, last: Boolean = false) {
    Column {
        Row(Modifier.fillMaxWidth().padding(vertical = 2.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(name, Modifier.weight(1f), style = MaterialTheme.typography.bodyMedium)
            Text(value, color = SoftText, style = MaterialTheme.typography.bodyMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        if (!last) HorizontalDivider(Modifier.padding(top = 4.dp), color = Color.White.copy(alpha = 0.06f))
    }
}

@Composable
private fun Pill(text: String, background: Color, color: Color) {
    Text(
        text,
        Modifier.background(background, RoundedCornerShape(50)).padding(horizontal = 10.dp, vertical = 3.dp),
        color = color,
        style = MaterialTheme.typography.labelMedium,
    )
}

/** Whether version [a] is newer than [b] ("0.2.0" > "0.1.9"). Unreadable counts as not newer. */
internal fun isNewer(a: String, b: String): Boolean {
    fun parse(v: String) = v.substringBefore('-').split('.').map { it.toIntOrNull() }
        .takeIf { it.size == 3 && it.all { n -> n != null } }?.map { it!! }
    val (x, y) = (parse(a) ?: return false) to (parse(b) ?: return false)
    val i = x.indices.firstOrNull { x[it] != y[it] } ?: return false
    return x[i] > y[i]
}

/** " (12 MB)": what the library takes on the phone. */
private fun librarySize(library: List<MediaLibrary.Item>): String {
    val mb = library.sumOf { it.size } / (1024.0 * 1024.0)
    return if (mb < 10) " (%.1f MB)".format(mb) else " (%.0f MB)".format(mb)
}

