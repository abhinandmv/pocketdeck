package dev.abhinandmv.pocketdeck

import android.view.HapticFeedbackConstants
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
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.launch
import org.json.JSONObject

data class DeckKey(val id: String, val row: Int, val col: Int, val label: String, val icon: String, val color: Color, val goToPage: String?)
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
                        goToPage = key.optString("goToPage").ifEmpty { null },
                    )
                }.getOrNull()
            },
        )
    }
}.getOrDefault(emptyList())

@Composable
fun DeckScreen(
    pages: List<DeckPage>,
    connected: Link?,
    status: String,
    flashes: Map<String, Color>,
    onPress: (DeckKey) -> Unit,
    onPair: () -> Unit,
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
            }
            HorizontalPager(pager, Modifier.weight(1f).alpha(if (connected != null) 1f else 0.3f)) { index ->
                PageGrid(pages[index], flashes) { key ->
                    view.performHapticFeedback(HapticFeedbackConstants.VIRTUAL_KEY)
                    val target = key.goToPage?.let { id -> pages.indexOfFirst { it.id == id } }
                    if (target != null && target >= 0) scope.launch { pager.animateScrollToPage(target) } else onPress(key)
                }
            }
        }
    }
}

@Composable
private fun PageGrid(page: DeckPage, flashes: Map<String, Color>, onTap: (DeckKey) -> Unit) {
    Column(Modifier.fillMaxSize().padding(8.dp)) {
        for (row in 0 until page.rows) {
            Row(Modifier.weight(1f)) {
                for (col in 0 until page.cols) {
                    val key = page.keys.firstOrNull { it.row == row && it.col == col }
                    Box(Modifier.weight(1f).fillMaxSize().padding(6.dp)) {
                        if (key != null) KeyTile(key, flashes[key.id]) { onTap(key) }
                    }
                }
            }
        }
    }
}

@Composable
private fun KeyTile(key: DeckKey, flash: Color?, onTap: () -> Unit) {
    Box(
        Modifier
            .fillMaxSize()
            .clip(RoundedCornerShape(16.dp))
            .background(key.color)
            .clickable(onClick = onTap)
            .semantics { contentDescription = key.label.ifEmpty { key.icon } },
        contentAlignment = Alignment.Center,
    ) {
        Column(horizontalAlignment = Alignment.CenterHorizontally) {
            Text(key.icon, fontSize = 34.sp)
            if (key.label.isNotEmpty()) {
                Text(key.label, color = Color.White, fontSize = 14.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
        if (flash != null) Box(Modifier.fillMaxSize().background(flash.copy(alpha = 0.55f)))
    }
}
