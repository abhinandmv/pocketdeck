package dev.abhinandmv.pocketdeck

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.FilterChipDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp

/**
 * The ⚙ sheet: what this phone is set to (read-only: everything is changed in PocketDeck on the
 * computer), plus pairing, which has to happen on the phone.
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
    onDismiss: () -> Unit,
) {
    MaterialTheme(colorScheme = darkColorScheme()) {
        ModalBottomSheet(
            onDismiss,
            sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
            containerColor = Color(0xFF15181D),
        ) {
            Column(
                Modifier.padding(horizontal = 24.dp).padding(bottom = 24.dp).verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Text("This phone", style = MaterialTheme.typography.titleMedium)

                // The one setting the phone changes itself; the computer's phone page follows.
                Text("Show", style = MaterialTheme.typography.titleSmall)
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    for ((mode, label) in listOf(DisplayMode.AUTO to "Auto", DisplayMode.DECK_ONLY to "Keys only", DisplayMode.AMBIENT_ONLY to "Ambient only")) {
                        FilterChip(
                            selected = settings.mode == mode,
                            onClick = { onMode(mode) },
                            label = { Text(label) },
                            // The same green as the computer's choices.
                            colors = FilterChipDefaults.filterChipColors(selectedContainerColor = Color(0xFF3DDC84), selectedLabelColor = Color(0xFF062B16)),
                        )
                    }
                }
                Hint(
                    when (settings.mode) {
                        DisplayMode.AUTO -> "Keys while you use them; Ambient after ${settings.idleMinutes} min untouched or when the computer is away."
                        DisplayMode.DECK_ONLY -> "Always the Keys (Ambient still shows while the computer is away)."
                        DisplayMode.AMBIENT_ONLY -> "Always Ambient. Tap the screen to bring back ⚙ and reach this menu."
                    },
                )
                Hint("Pictures, the clock and the rest are set in PocketDeck on your computer.")

                Setting(
                    "Pictures and videos",
                    if (shown == 0) "None yet" else "Showing $shown${librarySize(library)}",
                )
                if (receiving != null) Text("Receiving from your computer… $receiving%")
                if (shown > 1) {
                    Setting(
                        "Change picture",
                        when (val s = settings.rotateSeconds) {
                            0 -> "Never: keeps the first one on screen"
                            in 1..59 -> "Every $s s"
                            else -> "Every ${s / 60} min"
                        },
                    )
                }
                Setting(
                    "On Ambient",
                    settings.overlay.label + if (settings.clock) " · ${settings.clockStyle.label} clock" else "",
                )
                Setting(
                    "App",
                    BuildConfig.VERSION_NAME + when {
                        update == null -> ""
                        onUsb -> "  ·  $update ↑ (update from PocketDeck on your computer)"
                        else -> "  ·  $update ↑ (plug in USB to update)"
                    },
                )

                if (computers.size > 1) {
                    Text("Computers", style = MaterialTheme.typography.titleSmall)
                    for (c in computers) {
                        when {
                            c.active -> Setting(c.name, "In use")
                            // Over USB the phone always uses the computer it's plugged into: switching would only bounce back.
                            onUsb -> Setting(c.name, "Unplug USB to switch")
                            else -> TextButton(onClick = { onComputer(c.id) }) { Text("Switch to ${c.name}") }
                        }
                    }
                    Hint("Plugging in USB always switches to that computer.")
                }

                TextButton(onClick = onPair) { Text("Pair with a computer over Wi-Fi") }
            }
        }
    }
}

/** One read-only line: its name, then its value. */
@Composable
private fun Setting(name: String, value: String) {
    Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        Text(name, style = MaterialTheme.typography.titleSmall)
        Text(value, color = Color.LightGray, style = MaterialTheme.typography.bodyMedium)
    }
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

@Composable
private fun Hint(text: String) = Text(text, color = Color.Gray, style = MaterialTheme.typography.bodySmall)
