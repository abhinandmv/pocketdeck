package dev.abhinandmv.pocketdeck

import android.content.Context
import android.media.MediaPlayer
import android.net.Uri
import android.os.Build
import android.widget.VideoView
import androidx.compose.animation.Crossfade
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.offset
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import coil3.ImageLoader
import coil3.compose.AsyncImage
import coil3.gif.AnimatedImageDecoder
import coil3.gif.GifDecoder
import kotlinx.coroutines.delay
import java.io.File
import java.text.DateFormat
import java.util.Date
import kotlin.random.Random

enum class DisplayMode { AUTO, DECK_ONLY, AMBIENT_ONLY }

/** Ambient mode's settings, kept on the phone so Ambient works with no computer at all. */
data class AmbientSettings(
    val mode: DisplayMode = DisplayMode.AUTO,
    /** Auto mode: switch to Ambient after this long without a touch. */
    val idleMinutes: Int = 5,
    /** 0 = never: keep showing the first item, like a fixed live wallpaper. */
    val rotateSeconds: Int = 60,
    val clock: Boolean = true,
) {
    fun save(context: Context) {
        context.getSharedPreferences("ambient", Context.MODE_PRIVATE).edit()
            .putString("mode", mode.name).putInt("idleMinutes", idleMinutes)
            .putInt("rotateSeconds", rotateSeconds).putBoolean("clock", clock)
            .apply()
    }

    companion object {
        val IDLE_CHOICES = listOf(1, 2, 5, 10, 30)
        val ROTATE_CHOICES = listOf(0, 30, 60, 300, 1800)

        fun load(context: Context): AmbientSettings {
            val p = context.getSharedPreferences("ambient", Context.MODE_PRIVATE)
            val d = AmbientSettings()
            return AmbientSettings(
                mode = runCatching { DisplayMode.valueOf(p.getString("mode", null)!!) }.getOrDefault(d.mode),
                idleMinutes = p.getInt("idleMinutes", d.idleMinutes).takeIf { it in IDLE_CHOICES } ?: d.idleMinutes,
                rotateSeconds = p.getInt("rotateSeconds", d.rotateSeconds).takeIf { it in ROTATE_CHOICES } ?: d.rotateSeconds,
                clock = p.getBoolean("clock", d.clock),
            )
        }
    }
}

/**
 * Whether Ambient covers the Keys right now. Times are `SystemClock.elapsedRealtime()` millis;
 * [awaySince] is when the computer went away, or 0 while connected.
 */
fun shouldShowAmbient(settings: AmbientSettings, now: Long, lastTouch: Long, awaySince: Long): Boolean =
    when (settings.mode) {
        DisplayMode.DECK_ONLY -> false
        DisplayMode.AMBIENT_ONLY -> true
        // Untouched for the idle time, or the computer gone for 10 s with no touch since. A tap
        // after it went away wakes the Keys (greyed) until the idle time runs out again.
        DisplayMode.AUTO -> now - lastTouch >= settings.idleMinutes * 60_000L ||
            (awaySince != 0L && lastTouch < awaySince && now - awaySince >= AWAY_GRACE_MS)
    }

/** Long enough to ride out a USB↔Wi-Fi switch or a PC app restart without flashing Ambient. */
const val AWAY_GRACE_MS = 10_000L

/** Ambient media: copies of the picked files, so they keep working if the originals are deleted. */
object AmbientMedia {
    private const val MAX_FILE_BYTES = 500L * 1024 * 1024
    private val VIDEO = setOf("mp4", "webm", "mkv", "3gp", "mov")

    private fun dir(context: Context) = File(context.filesDir, "ambient")

    fun list(context: Context): List<File> = dir(context).listFiles()?.filter { it.isFile }?.sortedBy { it.name } ?: emptyList()

    fun isVideo(file: File) = file.extension.lowercase() in VIDEO

    /**
     * Replaces the current set with copies of [uris]. Copies go to a fresh folder first, so a
     * failure part-way leaves the old set in place. Runs on a background thread. Returns how
     * many files were kept, or an error message.
     */
    fun replace(context: Context, uris: List<Uri>): Result<Int> = runCatching {
        val incoming = File(context.filesDir, "ambient-incoming").apply { deleteRecursively(); mkdirs() }
        var kept = 0
        uris.forEachIndexed { i, uri ->
            val type = context.contentResolver.getType(uri) ?: ""
            val ext = when {
                type == "image/gif" -> "gif"
                type.startsWith("image/") -> type.removePrefix("image/").substringBefore(';').ifEmpty { "jpg" }
                type.startsWith("video/") -> type.removePrefix("video/").substringBefore(';').let { if (it == "quicktime") "mov" else it }
                else -> return@forEachIndexed // not a picture or video
            }
            val target = File(incoming, "%03d.%s".format(i, ext))
            context.contentResolver.openInputStream(uri)?.use { input ->
                target.outputStream().use { output ->
                    val buffer = ByteArray(64 * 1024)
                    var total = 0L
                    while (true) {
                        val n = input.read(buffer)
                        if (n < 0) break
                        total += n
                        require(total <= MAX_FILE_BYTES) { "A video is bigger than 500 MB." }
                        output.write(buffer, 0, n)
                    }
                }
            }
            kept++
        }
        install(context, incoming)
        kept
    }

    /** Swaps a complete, checked set in for the current one (from the phone's picker or the PC). */
    @Synchronized
    fun install(context: Context, ready: File) {
        val current = dir(context)
        current.deleteRecursively()
        check(ready.renameTo(current)) { "Couldn't save the media." }
    }

    fun clear(context: Context) {
        dir(context).deleteRecursively()
    }
}

/** Full-screen Ambient: the picked media (rotating or fixed), an optional drifting clock. */
@Composable
fun AmbientScreen(media: List<File>, settings: AmbientSettings, modifier: Modifier = Modifier) {
    val context = LocalContext.current
    val images = remember {
        ImageLoader.Builder(context).components {
            if (Build.VERSION.SDK_INT >= 28) add(AnimatedImageDecoder.Factory()) else add(GifDecoder.Factory())
        }.build()
    }
    var index by remember(media) { mutableIntStateOf(0) }
    LaunchedEffect(media, settings.rotateSeconds) {
        if (settings.rotateSeconds == 0 || media.size < 2) return@LaunchedEffect
        while (true) {
            delay(settings.rotateSeconds * 1000L)
            index = (index + 1) % media.size
        }
    }

    // Burn-in care (AMOLED): a very slow pan and zoom, so no pixel stays lit the same way for hours.
    val drift = rememberInfiniteTransition(label = "drift")
    val t by drift.animateFloat(0f, 1f, infiniteRepeatable(tween(90_000, easing = LinearEasing), RepeatMode.Reverse), label = "t")

    Box(modifier.fillMaxSize().background(Color.Black)) {
        val file = media.getOrNull(index)
        if (file != null) {
            Crossfade(file, label = "media") { shown ->
                val moving = Modifier.fillMaxSize().graphicsLayer {
                    scaleX = 1.06f + 0.04f * t
                    scaleY = 1.06f + 0.04f * t
                    translationX = (t - 0.5f) * 24.dp.toPx()
                    translationY = (0.5f - t) * 12.dp.toPx()
                }
                if (AmbientMedia.isVideo(shown)) {
                    LoopingVideo(shown, moving)
                } else {
                    AsyncImage(shown, contentDescription = null, imageLoader = images, contentScale = ContentScale.Crop, modifier = moving)
                }
            }
        }
        if (settings.clock) DriftingClock(Modifier.align(Alignment.BottomStart))
    }
}

@Composable
private fun LoopingVideo(file: File, modifier: Modifier) {
    // VideoView letterboxes to keep the video's shape; scale it up so it covers the screen and
    // the edges are cropped instead, like the pictures.
    var cover by remember(file) { mutableFloatStateOf(1f) }
    BoxWithConstraints(modifier) {
        val screen = constraints.maxWidth.toFloat() / constraints.maxHeight.coerceAtLeast(1)
        AndroidView(
        factory = { ctx ->
            VideoView(ctx).apply {
                setOnPreparedListener { player: MediaPlayer ->
                    player.isLooping = true
                    player.setVolume(0f, 0f) // a wallpaper, not a video player
                    if (player.videoHeight > 0) {
                        val ratio = (player.videoWidth.toFloat() / player.videoHeight) / screen
                        cover = maxOf(ratio, 1f / ratio)
                    }
                    start()
                }
                setOnErrorListener { _, _, _ -> true } // an unplayable file just stays dark
                setVideoPath(file.path)
            }
        },
        onRelease = { it.stopPlayback() },
        modifier = Modifier.fillMaxSize().graphicsLayer {
            scaleX = cover
            scaleY = cover
        },
    )
    }
}

/** Time and date in a corner, moving to a new nearby spot every minute so they don't burn in. */
@Composable
private fun DriftingClock(modifier: Modifier) {
    var now by remember { mutableStateOf(Date()) }
    var spot by remember { mutableStateOf(0 to 0) }
    LaunchedEffect(Unit) {
        while (true) {
            delay(60_000L - System.currentTimeMillis() % 60_000L) // on the minute
            now = Date()
            spot = Random.nextInt(0, 48) to Random.nextInt(-32, 0)
        }
    }
    Column(modifier.offset((24 + spot.first).dp, (-24 + spot.second).dp)) {
        Text(DateFormat.getTimeInstance(DateFormat.SHORT).format(now), color = Color.White.copy(alpha = 0.85f), fontSize = 64.sp, fontWeight = FontWeight.Light)
        Text(DateFormat.getDateInstance(DateFormat.FULL).format(now), color = Color.White.copy(alpha = 0.6f), fontSize = 18.sp)
    }
}
