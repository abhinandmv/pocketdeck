package dev.abhinandmv.pocketdeck

import android.graphics.BitmapFactory
import android.util.Base64
import android.view.HapticFeedbackConstants
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.launch
import org.json.JSONObject

data class DeckKey(
    val id: String, val row: Int, val col: Int, val label: String, val icon: String, val color: Color,
    val image: ImageBitmap?, val goToPage: String?,
    /** "mic" or "speaker" for a live mute Key. */
    val toggle: String?,
)

/** What's muted on the computer, from the Agent's `state` messages. */
data class Muted(val mic: Boolean = false, val speaker: Boolean = false)
data class DeckPage(val id: String, val name: String, val rows: Int, val cols: Int, val keys: List<DeckKey>)

/** Reads a `pages` message. It comes over the network, so anything odd is dropped rather than drawn. */
fun parsePages(json: String?): List<DeckPage> = runCatching {
    val list = JSONObject(json ?: return emptyList()).getJSONArray("pages")
    (0 until list.length()).map { i ->
        val p = list.getJSONObject(i)
        val rows = p.getInt("rows").coerceIn(1, 6)
        val cols = p.getInt("cols").coerceIn(1, 8)
        val keys = p.getJSONArray("keys")
        DeckPage(
            id = p.getString("id"),
            name = p.getString("name"),
            rows = rows,
            cols = cols,
            keys = (0 until keys.length()).mapNotNull { k ->
                val key = keys.getJSONObject(k)
                runCatching {
                    DeckKey(
                        id = key.getString("id"),
                        row = key.getInt("row").takeIf { it in 0 until rows }!!,
                        col = key.getInt("col").takeIf { it in 0 until cols }!!,
                        label = key.optString("label").take(30),
                        icon = key.optString("icon").take(8),
                        color = Color(android.graphics.Color.parseColor(key.getString("color"))),
                        image = decodeImage(key.optString("image")),
                        goToPage = key.optString("goToPage").ifEmpty { null },
                        toggle = key.optString("toggle").takeIf { it in setOf("mic", "speaker", "playpause") },
                    )
                }.getOrNull()
            },
        )
    }
}.getOrDefault(emptyList())

/** A Key image: a small PNG `data:` URL. Anything else, or a picture too big to be a Key icon, is ignored. */
private fun decodeImage(url: String): ImageBitmap? {
    val data = url.removePrefix("data:image/png;base64,").takeIf { it != url && it.length <= 90_000 } ?: return null
    val bytes = runCatching { Base64.decode(data, Base64.DEFAULT) }.getOrNull() ?: return null
    val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
    if (bounds.outWidth !in 1..512 || bounds.outHeight !in 1..512) return null
    return BitmapFactory.decodeByteArray(bytes, 0, bytes.size)?.asImageBitmap()
}

@Composable
fun DeckScreen(
    pages: List<DeckPage>,
    connected: Link?,
    status: String,
    flashes: Map<String, Color>,
    muted: Muted,
    /** Music is playing on the computer (from Ambient's now-playing): Play / Pause Keys show ⏸. */
    playing: Boolean,
    onPress: (DeckKey) -> Unit,
    onPair: () -> Unit,
    onSettings: () -> Unit,
) {
    val view = LocalView.current
    val scope = rememberCoroutineScope()
    val pager = rememberPagerState { pages.size }

    Box(Modifier.fillMaxSize().background(Color.Black)) {
        if (pages.isEmpty()) {
            Text(status, color = Color.White, textAlign = TextAlign.Center, modifier = Modifier.align(Alignment.Center))
            TextButton(onClick = onPair, modifier = Modifier.align(Alignment.BottomEnd).padding(16.dp)) {
                Text("Pair over Wi-Fi", color = Color.Gray)
            }
            SettingsButton(onSettings, Modifier.align(Alignment.TopEnd).padding(8.dp))
            return@Box
        }
        Column(Modifier.fillMaxSize()) {
            // A fixed-height bar above the grid, so status and buttons never cover a Key.
            Row(Modifier.fillMaxWidth().height(40.dp).padding(horizontal = 16.dp), verticalAlignment = Alignment.CenterVertically) {
                if (connected == null) {
                    Text(status, color = Color.White, fontSize = 13.sp, maxLines = 1, modifier = Modifier.weight(1f))
                    TextButton(onClick = onPair) { Text("Pair over Wi-Fi", color = Color.Gray, fontSize = 13.sp) }
                } else {
                    Spacer(Modifier.weight(1f))
                    Text(if (connected == Link.USB) "USB" else "Wi-Fi", color = Color.Gray, fontSize = 11.sp)
                }
                SettingsButton(onSettings)
            }
            HorizontalPager(pager, Modifier.weight(1f).alpha(if (connected != null) 1f else 0.3f)) { index ->
                PageGrid(pages[index], flashes, muted, playing) { key ->
                    view.performHapticFeedback(HapticFeedbackConstants.VIRTUAL_KEY)
                    val target = key.goToPage?.let { id -> pages.indexOfFirst { it.id == id } }
                    if (target != null && target >= 0) scope.launch { pager.animateScrollToPage(target) } else onPress(key)
                }
            }
        }
    }
}

/** ⚙: opens display and Ambient settings. */
@Composable
fun SettingsButton(onClick: () -> Unit, modifier: Modifier = Modifier) {
    TextButton(onClick = onClick, modifier = modifier.semantics { contentDescription = "Settings" }) {
        Text("⚙", color = Color.Gray, fontSize = 20.sp)
    }
}

@Composable
private fun PageGrid(page: DeckPage, flashes: Map<String, Color>, muted: Muted, playing: Boolean, onTap: (DeckKey) -> Unit) {
    Column(Modifier.fillMaxSize().padding(8.dp)) {
        for (row in 0 until page.rows) {
            Row(Modifier.weight(1f)) {
                for (col in 0 until page.cols) {
                    val key = page.keys.firstOrNull { it.row == row && it.col == col }
                    Box(Modifier.weight(1f).fillMaxSize().padding(6.dp)) {
                        if (key != null) KeyTile(key, flashes[key.id], muted, playing) { onTap(key) }
                    }
                }
            }
        }
    }
}

private val MutedRed = Color(0xFFC62828)

/** Sound: 🔊 or 🔇. Mic: 🎙️, crossed out with a slash while muted (there's no muted-mic emoji). */
@Composable
private fun ToggleIcon(toggle: String, isMuted: Boolean) {
    if (toggle == "speaker") return Text(if (isMuted) "🔇" else "🔊", fontSize = 34.sp)
    Box(contentAlignment = Alignment.Center) {
        Text("🎙️", fontSize = 34.sp)
        if (isMuted) {
            Canvas(Modifier.size(48.dp)) {
                val stroke = size.width / 9
                drawLine(Color.White, Offset(0f, 0f), Offset(size.width, size.height), strokeWidth = stroke * 1.8f, cap = StrokeCap.Round)
                drawLine(MutedRed, Offset(0f, 0f), Offset(size.width, size.height), strokeWidth = stroke, cap = StrokeCap.Round)
            }
        }
    }
}

@Composable
private fun KeyTile(key: DeckKey, flash: Color?, muted: Muted, playing: Boolean, onTap: () -> Unit) {
    val isMuted = when (key.toggle) {
        "mic" -> muted.mic
        "speaker" -> muted.speaker
        else -> false
    }
    Box(
        Modifier
            .fillMaxSize()
            .clip(RoundedCornerShape(16.dp))
            .background(if (isMuted) MutedRed else key.color)
            .clickable(onClick = onTap)
            .semantics { contentDescription = key.label.ifEmpty { key.icon } },
        contentAlignment = Alignment.Center,
    ) {
        Column(horizontalAlignment = Alignment.CenterHorizontally) {
            if (key.toggle == "playpause" && key.image == null) {
                // Live: ⏸ while music plays (press to pause), ▶ otherwise. A Key's own picture stays.
                Text(if (playing) "⏸️" else "▶️", fontSize = 34.sp)
            } else if (key.toggle == "mic" || key.toggle == "speaker") {
                ToggleIcon(key.toggle, isMuted)
            } else if (key.image != null) {
                Image(key.image, contentDescription = null, contentScale = ContentScale.Crop, modifier = Modifier.size(56.dp).clip(RoundedCornerShape(10.dp)))
            } else {
                Text(key.icon, fontSize = 34.sp)
            }
            if (key.label.isNotEmpty()) {
                Text(key.label, color = Color.White, fontSize = 14.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
        if (flash != null) Box(Modifier.fillMaxSize().background(flash.copy(alpha = 0.55f)))
    }
}
