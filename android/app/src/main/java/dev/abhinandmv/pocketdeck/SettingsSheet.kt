package dev.abhinandmv.pocketdeck

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AlertDialog
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.sp
import coil3.compose.AsyncImage
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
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
    selected: Set<String>,
    busy: String?,
    onChange: (AmbientSettings) -> Unit,
    onAddMedia: () -> Unit,
    onToggle: (name: String, on: Boolean) -> Unit,
    onDelete: (name: String) -> Unit,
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
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    OutlinedButton(onClick = onAddMedia, enabled = busy == null) { Text("Add…") }
                    Text(busy ?: librarySummary(library, selected), color = Color.Gray)
                }
                if (library.isNotEmpty()) {
                    Hint("Tap to show or hide in Ambient. Everything stays here until you delete it.")
                    LibraryGrid(library, selected, onToggle, onDelete)
                }

                if (selected.size > 1) {
                    Label("Change picture")
                    Choices(
                        AmbientSettings.ROTATE_CHOICES.map { it to if (it == 0) "Never" else if (it < 60) "${it}s" else "${it / 60} min" },
                        settings.rotateSeconds,
                    ) { onChange(settings.copy(rotateSeconds = it)) }
                    if (settings.rotateSeconds == 0) Hint("Keeps the first one on screen, like a fixed live wallpaper.")
                }

                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text("Clock", Modifier.weight(1f))
                    Switch(settings.clock, { onChange(settings.copy(clock = it)) })
                }

                TextButton(onClick = onPair) { Text("Pair with a computer over Wi-Fi") }
            }
        }
    }
}

private fun librarySummary(library: List<MediaLibrary.Item>, selected: Set<String>): String {
    if (library.isEmpty()) return "None yet: Ambient shows the clock"
    val mb = library.sumOf { it.size } / (1024.0 * 1024.0)
    val size = if (mb < 10) "%.1f MB".format(mb) else "%.0f MB".format(mb)
    return "${library.size} in library · ${selected.size} shown · $size"
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun LibraryGrid(
    library: List<MediaLibrary.Item>,
    selected: Set<String>,
    onToggle: (String, Boolean) -> Unit,
    onDelete: (String) -> Unit,
) {
    val images = rememberMediaImages()
    var confirmDelete by remember { mutableStateOf<MediaLibrary.Item?>(null) }
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        library.forEach { item ->
            val on = item.name in selected
            Box(
                Modifier.size(84.dp).clip(RoundedCornerShape(10.dp))
                    .border(if (on) 3.dp else 1.dp, if (on) Color(0xFF3DDC84) else Color.DarkGray, RoundedCornerShape(10.dp))
                    .clickable { onToggle(item.name, !on) }
                    .semantics { contentDescription = (if (item.isVideo) "Video" else "Picture") + if (on) ", shown" else ", not shown" },
            ) {
                AsyncImage(item.file, null, imageLoader = images, contentScale = ContentScale.Crop, modifier = Modifier.fillMaxSize().alpha(if (on) 1f else 0.45f))
                if (on) Badge("✓", Color(0xFF3DDC84), Modifier.align(Alignment.TopStart))
                if (item.isVideo) Badge("▶", Color.Black.copy(alpha = 0.6f), Modifier.align(Alignment.BottomStart))
                Box(
                    Modifier.align(Alignment.TopEnd).size(28.dp).clickable { confirmDelete = item }
                        .semantics { contentDescription = "Delete" },
                    contentAlignment = Alignment.Center,
                ) { Badge("✕", Color.Black.copy(alpha = 0.6f)) }
            }
        }
    }
    confirmDelete?.let { item ->
        AlertDialog(
            onDismissRequest = { confirmDelete = null },
            title = { Text(if (item.isVideo) "Delete this video?" else "Delete this picture?") },
            text = { Text("It's removed from the phone. You can add it again later.") },
            confirmButton = { TextButton(onClick = { onDelete(item.name); confirmDelete = null }) { Text("Delete") } },
            dismissButton = { TextButton(onClick = { confirmDelete = null }) { Text("Cancel") } },
        )
    }
}

@Composable
private fun Badge(text: String, background: Color, modifier: Modifier = Modifier) {
    Box(modifier.padding(4.dp).size(20.dp).clip(CircleShape).background(background), contentAlignment = Alignment.Center) {
        Text(text, color = Color.White, fontSize = 11.sp)
    }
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
