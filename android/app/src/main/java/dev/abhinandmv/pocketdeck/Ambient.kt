package dev.abhinandmv.pocketdeck

import android.content.Context
import android.media.MediaPlayer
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
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import coil3.ImageLoader
import coil3.compose.AsyncImage
import coil3.gif.AnimatedImageDecoder
import coil3.gif.GifDecoder
import coil3.video.VideoFrameDecoder
import kotlinx.coroutines.delay
import java.io.File
import java.text.DateFormat
import java.util.Date
import kotlin.random.Random

enum class DisplayMode(val wire: String) { AUTO("auto"), DECK_ONLY("keysOnly"), AMBIENT_ONLY("ambientOnly") }

/** How Ambient's clock looks. All from fonts every Android phone has. */
enum class ClockStyle(val wire: String, val label: String) {
    THIN("thin", "Thin"),
    BOLD("bold", "Bold"),
    CONDENSED("condensed", "Condensed"),
    SERIF("serif", "Serif"),
    MONO("mono", "Mono"),
}

/** Ambient mode's settings, kept on the phone so Ambient works with no computer at all. */
data class AmbientSettings(
    val mode: DisplayMode = DisplayMode.AUTO,
    /** Auto mode: switch to Ambient after this long without a touch. */
    val idleMinutes: Int = 5,
    /** 0 = never: keep showing the first item, like a fixed live wallpaper. */
    val rotateSeconds: Int = 60,
    val clock: Boolean = true,
    val clockStyle: ClockStyle = ClockStyle.THIN,
) {
    fun save(context: Context) {
        context.getSharedPreferences("ambient", Context.MODE_PRIVATE).edit()
            .putString("mode", mode.name).putInt("idleMinutes", idleMinutes)
            .putInt("rotateSeconds", rotateSeconds).putBoolean("clock", clock)
            .putString("clockStyle", clockStyle.wire)
            .apply()
    }

    /**
     * These settings with the Agent's changes applied. Each value is taken only if it's one the
     * phone offers; anything else (or missing) keeps the current value, and the phone's next
     * report shows the Agent what it really has.
     */
    fun merged(mode: String?, idleMinutes: Int?, rotateSeconds: Int?, clock: Boolean?, clockStyle: String? = null) = AmbientSettings(
        mode = DisplayMode.entries.firstOrNull { it.wire == mode } ?: this.mode,
        idleMinutes = idleMinutes?.takeIf { it in IDLE_CHOICES } ?: this.idleMinutes,
        rotateSeconds = rotateSeconds?.takeIf { it in ROTATE_CHOICES } ?: this.rotateSeconds,
        clock = clock ?: this.clock,
        clockStyle = ClockStyle.entries.firstOrNull { it.wire == clockStyle } ?: this.clockStyle,
    )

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
                clockStyle = ClockStyle.entries.firstOrNull { it.wire == p.getString("clockStyle", null) } ?: d.clockStyle,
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

/** Pictures, GIFs (animated on Android 7 too) and video frames, for Ambient and the thumbnails. */
@Composable
fun rememberMediaImages(): ImageLoader {
    val context = LocalContext.current
    return remember {
        ImageLoader.Builder(context).components {
            if (Build.VERSION.SDK_INT >= 28) add(AnimatedImageDecoder.Factory()) else add(GifDecoder.Factory())
            add(VideoFrameDecoder.Factory())
        }.build()
    }
}

fun isVideo(file: File) = file.extension.lowercase() in MediaReceiver.VIDEOS

/** Full-screen Ambient: the Ambient selection (rotating or fixed), an optional drifting clock. */
@Composable
fun AmbientScreen(media: List<File>, settings: AmbientSettings, modifier: Modifier = Modifier) {
    val images = rememberMediaImages()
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
                if (isVideo(shown)) {
                    LoopingVideo(shown, moving)
                } else {
                    AsyncImage(shown, contentDescription = null, imageLoader = images, contentScale = ContentScale.Crop, modifier = moving)
                }
            }
        }
        if (settings.clock) DriftingClock(settings.clockStyle, Modifier.align(Alignment.BottomStart))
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
private fun DriftingClock(style: ClockStyle, modifier: Modifier) {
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
        val (family, weight) = when (style) {
            ClockStyle.THIN -> FontFamily.SansSerif to FontWeight.Light
            ClockStyle.BOLD -> FontFamily.SansSerif to FontWeight.Bold
            ClockStyle.CONDENSED -> condensed to FontWeight.Normal
            ClockStyle.SERIF -> FontFamily.Serif to FontWeight.Normal
            ClockStyle.MONO -> FontFamily.Monospace to FontWeight.Normal
        }
        Text(DateFormat.getTimeInstance(DateFormat.SHORT).format(now), color = Color.White.copy(alpha = 0.85f), fontSize = 64.sp, fontWeight = weight, fontFamily = family)
        Text(DateFormat.getDateInstance(DateFormat.FULL).format(now), color = Color.White.copy(alpha = 0.6f), fontSize = 18.sp, fontWeight = weight, fontFamily = family) // the date follows the style too
    }
}

/** Android's narrow sans-serif ("sans-serif-condensed"), on every phone since Android 4.1. */
private val condensed by lazy { FontFamily(android.graphics.Typeface.create("sans-serif-condensed", android.graphics.Typeface.NORMAL)) }
