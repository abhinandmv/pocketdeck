package dev.abhinandmv.pocketdeck

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp

/** The ⚙ sheet: display mode and Ambient settings, plus pairing. Changes apply straight away. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SettingsSheet(
    settings: AmbientSettings,
    library: List<MediaLibrary.Item>,
    shown: Int,
    receiving: Int?,
    onChange: (AmbientSettings) -> Unit,
    onPair: () -> Unit,
    onDismiss: () -> Unit,
) {
    MaterialTheme(colorScheme = darkColorScheme()) {
        ModalBottomSheet(onDismiss, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
            Column(
                Modifier.padding(horizontal = 24.dp).padding(bottom = 24.dp).verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(14.dp),
            ) {
                Label("Show")
                Choices(
                    listOf(DisplayMode.AUTO to "Auto", DisplayMode.DECK_ONLY to "Keys only", DisplayMode.AMBIENT_ONLY to "Ambient only"),
                    settings.mode,
                ) { onChange(settings.copy(mode = it)) }
                Hint(
                    when (settings.mode) {
                        DisplayMode.AUTO -> "Keys while you use them; Ambient after a while untouched or when the computer is away. Tap to wake."
                        DisplayMode.DECK_ONLY -> "Always the Keys. Greyed out while the computer is away."
                        DisplayMode.AMBIENT_ONLY -> "Always Ambient, like a live wallpaper. Tap it to reach this menu."
                    },
                )

                if (settings.mode == DisplayMode.AUTO) {
                    Label("Switch to Ambient after")
                    Choices(AmbientSettings.IDLE_CHOICES.map { it to "$it min" }, settings.idleMinutes) {
                        onChange(settings.copy(idleMinutes = it))
                    }
                }

                Label("Pictures and videos")
                if (receiving != null) Text("Receiving from your computer… $receiving%")
                Hint(
                    if (shown == 0) "None yet: Ambient shows the clock. Choose pictures and videos in PocketDeck on your computer."
                    else "Showing $shown${librarySize(library)} · chosen in PocketDeck on your computer",
                )

                if (shown > 1) {
                    Label("Change picture")
                    Choices(
                        AmbientSettings.ROTATE_CHOICES.map { it to if (it == 0) "Never" else if (it < 60) "${it}s" else "${it / 60} min" },
                        settings.rotateSeconds,
                    ) { onChange(settings.copy(rotateSeconds = it)) }
                    if (settings.rotateSeconds == 0) Hint("Keeps the first one on screen, like a fixed live wallpaper.")
                }

                Label("On Ambient")
                Choices(Overlay.entries.map { it to it.label }, settings.overlay) {
                    onChange(settings.copy(clock = it.clock, music = it.music))
                }
                Hint(
                    when (settings.overlay) {
                        Overlay.CLOCK -> "The clock in a corner."
                        Overlay.MUSIC -> "What's playing on your computer (Spotify or Apple Music), with its controls."
                        Overlay.BOTH -> "The clock and what's playing, side by side."
                        Overlay.NOTHING -> "Just the pictures and videos."
                    },
                )
                if (settings.clock) {
                    Label("Clock style")
                    Choices(ClockStyle.entries.map { it to it.label }, settings.clockStyle) { onChange(settings.copy(clockStyle = it)) }
                }

                TextButton(onClick = onPair) { Text("Pair with a computer over Wi-Fi") }
            }
        }
    }
}

/** " (12 MB)": what the library takes on the phone. */
private fun librarySize(library: List<MediaLibrary.Item>): String {
    val mb = library.sumOf { it.size } / (1024.0 * 1024.0)
    return if (mb < 10) " (%.1f MB)".format(mb) else " (%.0f MB)".format(mb)
}

@Composable
private fun Label(text: String) = Text(text, style = MaterialTheme.typography.titleSmall)

@Composable
private fun Hint(text: String) = Text(text, color = Color.Gray, style = MaterialTheme.typography.bodySmall)

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun <T> Choices(options: List<Pair<T, String>>, selected: T, onSelect: (T) -> Unit) {
    SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth()) {
        options.forEachIndexed { i, (value, text) ->
            SegmentedButton(
                selected = value == selected,
                onClick = { onSelect(value) },
                shape = SegmentedButtonDefaults.itemShape(i, options.size),
                label = { Text(text, maxLines = 1) },
            )
        }
    }
}
