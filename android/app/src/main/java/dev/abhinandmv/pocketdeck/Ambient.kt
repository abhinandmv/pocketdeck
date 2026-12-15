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
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.Density
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.runtime.CompositionLocalProvider
import android.os.SystemClock
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.geometry.Offset
import androidx.compose.foundation.Canvas
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.draw.clip
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.material3.Icon
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.clickable
import androidx.compose.foundation.border
import androidx.compose.foundation.Image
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

enum class DisplayMode(val wire: String) { AUTO("auto"), DECK_ONLY("keysOnly"), AMBIENT_ONLY("ambientOnly") }

/** How Ambient's clock looks. All from fonts every Android phone has. */
enum class ClockStyle(val wire: String, val label: String) {
    THIN("thin", "Thin"),
    BOLD("bold", "Bold"),
    CONDENSED("condensed", "Condensed"),
    SERIF("serif", "Serif"),
    MONO("mono", "Mono"),
}

/** Where on Ambient the clock or the now-playing card sits: one of 9 spots, 24 dp in from the edges. */
enum class Spot(val wire: String, val alignment: Alignment) {
    TOP_LEFT("topLeft", Alignment.TopStart),
    TOP("top", Alignment.TopCenter),
    TOP_RIGHT("topRight", Alignment.TopEnd),
    LEFT("left", Alignment.CenterStart),
    CENTER("center", Alignment.Center),
    RIGHT("right", Alignment.CenterEnd),
    BOTTOM_LEFT("bottomLeft", Alignment.BottomStart),
    BOTTOM("bottom", Alignment.BottomCenter),
    BOTTOM_RIGHT("bottomRight", Alignment.BottomEnd);

    /** 0 left, 1 centre, 2 right; and 0 top, 1 middle, 2 bottom. */
    val column: Int get() = ordinal % 3
    val row: Int get() = ordinal / 3

    companion object {
        fun of(wire: String?) = entries.firstOrNull { it.wire == wire }
    }
}

/**
 * Where two things on one row start, left to right, for a row [width] wide: each at its column
 * (0 left, 1 centre, 2 right), but a centred one moves aside to stay [gap] clear of the other.
 * If both don't fit side by side, the second follows the first.
 */
fun rowStarts(width: Int, gap: Int, a: Pair<Int, Int>, b: Pair<Int, Int>): Pair<Int, Int> {
    fun at(column: Int, w: Int) = when (column) { 0 -> 0; 1 -> (width - w) / 2; else -> width - w }
    var (xa, xb) = at(a.first, a.second) to at(b.first, b.second)
    val aFirst = a.first < b.first || (a.first == b.first && xa <= xb)
    val (lw, rw) = if (aFirst) a.second to b.second else b.second to a.second
    var (l, r) = if (aFirst) xa to xb else xb to xa
    if (l + lw + gap > r) {
        // The centred one gives way; a left or right one stays at its edge.
        if ((if (aFirst) b.first else a.first) == 1) r = l + lw + gap else l = r - gap - lw
        if (l < 0 || r + rw > width) { l = l.coerceAtLeast(0); r = l + lw + gap }
    }
    if (aFirst) { xa = l; xb = r } else { xb = l; xa = r }
    return xa to xb
}

/** The clock and the card on one row at their own spots, never overlapping (see [rowStarts]). */
@Composable
private fun SharedRow(firstColumn: Int, secondColumn: Int, row: Int, modifier: Modifier, content: @Composable () -> Unit) {
    val gap = with(LocalDensity.current) { 32.dp.roundToPx() }
    Layout(content, modifier) { measurables, constraints ->
        val (a, b) = measurables.map { it.measure(constraints.copy(minWidth = 0, minHeight = 0)) }
        val (xa, xb) = rowStarts(constraints.maxWidth, gap, firstColumn to a.width, secondColumn to b.width)
        val height = maxOf(a.height, b.height)
        // Top row lines up their tops, the middle their centres, the bottom row their bottoms.
        fun y(h: Int) = when (row) { 0 -> 0; 1 -> (height - h) / 2; else -> height - h }
        layout(constraints.maxWidth, height) {
            a.place(xa, y(a.height))
            b.place(xb, y(b.height))
        }
    }
}

/** What Ambient shows: the clock, the now-playing card, both, or nothing. */
enum class Overlay(val label: String, val clock: Boolean, val music: Boolean) {
    CLOCK("Clock", true, false),
    MUSIC("Music", false, true),
    BOTH("Both", true, true),
    NOTHING("Nothing", false, false),
}

/**
 * What's playing on the computer, as the Agent sent it. [receivedAt] (elapsedRealtime) lets the
 * progress bar move on between messages.
 */
data class NowPlaying(
    val app: String,
    val title: String,
    val artist: String,
    val durationMs: Long,
    val positionMs: Long,
    val playing: Boolean,
    val shuffle: Boolean,
    /** "off", "all" or "one". */
    val repeat: String,
    val id: String,
    val receivedAt: Long = 0,
) {
    /** Where playback is at [now]: moving on while playing, never past the end. */
    fun positionAt(now: Long): Long =
        (positionMs + if (playing) (now - receivedAt).coerceAtLeast(0) else 0).coerceAtMost(durationMs)

    companion object {
        /** The card's buttons; the only things the Deck may ask the Agent to do with music. */
        val CONTROLS = listOf("shuffle", "previous", "playpause", "next", "repeat")
    }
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
    /** The now-playing card. With [clock] it makes the Show choice (see [Overlay]). */
    val music: Boolean = false,
    /** Where the clock and the card sit. The computer keeps them apart; if they meet, they share one row. */
    val clockAt: Spot = Spot.BOTTOM_LEFT,
    val musicAt: Spot = Spot.BOTTOM_RIGHT,
    /** Their sizes, in percent of the standard size (see [SCALES]). */
    val clockScale: Int = 100,
    val musicScale: Int = 100,
    /** The card's buttons (shuffle, previous, play/pause, next, repeat); off: just the song. */
    val musicControls: Boolean = true,
) {
    fun save(context: Context) {
        context.getSharedPreferences("ambient", Context.MODE_PRIVATE).edit()
            .putString("mode", mode.name).putInt("idleMinutes", idleMinutes)
            .putInt("rotateSeconds", rotateSeconds).putBoolean("clock", clock)
            .putString("clockStyle", clockStyle.wire).putBoolean("music", music)
            .putString("clockAt", clockAt.wire).putString("musicAt", musicAt.wire)
            .putInt("clockScale", clockScale).putInt("musicScale", musicScale)
            .putBoolean("musicControls", musicControls)
            .apply()
    }

    /**
     * These settings with the Agent's changes applied. Each value is taken only if it's one the
     * phone offers; anything else (or missing) keeps the current value, and the phone's next
     * report shows the Agent what it really has.
     */
    fun merged(
        mode: String?,
        idleMinutes: Int?,
        rotateSeconds: Int?,
        clock: Boolean?,
        clockStyle: String? = null,
        music: Boolean? = null,
        clockAt: String? = null,
        musicAt: String? = null,
        clockScale: Int? = null,
        musicScale: Int? = null,
        musicControls: Boolean? = null,
    ) = AmbientSettings(
        mode = DisplayMode.entries.firstOrNull { it.wire == mode } ?: this.mode,
        idleMinutes = idleMinutes?.takeIf { it in IDLE_CHOICES } ?: this.idleMinutes,
        rotateSeconds = rotateSeconds?.takeIf { it in ROTATE_CHOICES } ?: this.rotateSeconds,
        clock = clock ?: this.clock,
        clockStyle = ClockStyle.entries.firstOrNull { it.wire == clockStyle } ?: this.clockStyle,
        music = music ?: this.music,
        clockAt = Spot.of(clockAt) ?: this.clockAt,
        musicAt = Spot.of(musicAt) ?: this.musicAt,
        clockScale = clockScale?.takeIf { it in SCALES } ?: this.clockScale,
        musicScale = musicScale?.takeIf { it in SCALES } ?: this.musicScale,
        musicControls = musicControls ?: this.musicControls,
    )

    /** What Ambient shows in its corner. */
    val overlay: Overlay get() = Overlay.entries.first { it.clock == clock && it.music == music }

    companion object {
        val IDLE_CHOICES = listOf(1, 2, 5, 10, 30)
        val ROTATE_CHOICES = listOf(0, 30, 60, 300, 1800)
        /** Clock and card sizes: 50 % to 200 % in steps of 10. */
        val SCALES = (50..200 step 10).toList()

        fun load(context: Context): AmbientSettings {
            val p = context.getSharedPreferences("ambient", Context.MODE_PRIVATE)
            val d = AmbientSettings()
            return AmbientSettings(
                mode = runCatching { DisplayMode.valueOf(p.getString("mode", null)!!) }.getOrDefault(d.mode),
                idleMinutes = p.getInt("idleMinutes", d.idleMinutes).takeIf { it in IDLE_CHOICES } ?: d.idleMinutes,
                rotateSeconds = p.getInt("rotateSeconds", d.rotateSeconds).takeIf { it in ROTATE_CHOICES } ?: d.rotateSeconds,
                clock = p.getBoolean("clock", d.clock),
                clockStyle = ClockStyle.entries.firstOrNull { it.wire == p.getString("clockStyle", null) } ?: d.clockStyle,
                music = p.getBoolean("music", d.music),
                clockAt = Spot.of(p.getString("clockAt", null)) ?: d.clockAt,
                musicAt = Spot.of(p.getString("musicAt", null)) ?: d.musicAt,
                clockScale = p.getInt("clockScale", d.clockScale).takeIf { it in SCALES } ?: d.clockScale,
                musicScale = p.getInt("musicScale", d.musicScale).takeIf { it in SCALES } ?: d.musicScale,
                musicControls = p.getBoolean("musicControls", d.musicControls),
            )
        }
    }
}

/**
 * Whether Ambient covers the Keys right now. Times are `SystemClock.elapsedRealtime()` millis;
 * [awaySince] is when the computer went away, or 0 while connected (or never paired: then the
 * Keys screen stays, with its pairing help).
 */
fun shouldShowAmbient(settings: AmbientSettings, now: Long, lastTouch: Long, awaySince: Long): Boolean =
    // The computer gone for 10 s: Ambient in every mode. The Keys can't do anything meanwhile.
    isAway(now, awaySince) || when (settings.mode) {
        DisplayMode.DECK_ONLY -> false
        DisplayMode.AMBIENT_ONLY -> true
        DisplayMode.AUTO -> now - lastTouch >= settings.idleMinutes * 60_000L
    }

fun isAway(now: Long, awaySince: Long) = awaySince != 0L && now - awaySince >= AWAY_GRACE_MS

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

/**
 * Full-screen Ambient: the Ambient selection (rotating or fixed), with the clock and/or the
 * now-playing card (see [Overlay]) each at its [Spot]. [onCardBounds] tells the caller where the
 * card is, so taps on it don't count as waking up.
 */
@Composable
fun AmbientScreen(
    media: List<File>,
    settings: AmbientSettings,
    nowPlaying: NowPlaying?,
    artwork: ImageBitmap?,
    onControl: (String) -> Unit,
    onCardBounds: (Rect?) -> Unit,
    modifier: Modifier = Modifier,
) {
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
        // Underneath everything: what shows with nothing chosen, or when a file won't load.
        DefaultWallpaper(t)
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
        val card = nowPlaying.takeIf { settings.music }
        if (card == null) LaunchedEffect(Unit) { onCardBounds(null) }
        val bounds = Modifier.onGloballyPositioned { onCardBounds(it.boundsInRoot()) }
        // Fixed spots: they stay put. Two at the same spot share one row, the clock first.
        val at = { spot: Spot -> Modifier.align(spot.alignment).padding(24.dp) }
        val clockFace = @Composable { Scaled(settings.clockScale) { ClockFace(settings.clockStyle) } }
        val musicCard = @Composable { Box(bounds) { Scaled(settings.musicScale) { NowPlayingCard(card!!, artwork, settings.musicControls, onControl, Modifier) } } }
        if (settings.clock && card != null && settings.clockAt == settings.musicAt) {
            Row(at(settings.clockAt), verticalAlignment = Alignment.Bottom, horizontalArrangement = Arrangement.spacedBy(32.dp)) {
                clockFace()
                musicCard()
            }
        } else if (settings.clock && card != null && settings.clockAt.row == settings.musicAt.row) {
            // Same row, different spots (the clock bottom-left, the card bottom): placed together so they can't overlap.
            val row = settings.clockAt.row
            val edge = listOf(Alignment.TopCenter, Alignment.Center, Alignment.BottomCenter)[row]
            SharedRow(settings.clockAt.column, settings.musicAt.column, row, Modifier.align(edge).fillMaxWidth().padding(24.dp)) {
                clockFace()
                musicCard()
            }
        } else {
            if (settings.clock) Box(at(settings.clockAt)) { clockFace() }
            if (card != null) Box(at(settings.musicAt)) { musicCard() }
        }
    }
}

/** Draws [content] at [percent] of its size: every dp and sp in it scales, so its layout stays right. */
@Composable
private fun Scaled(percent: Int, content: @Composable () -> Unit) {
    val d = LocalDensity.current
    CompositionLocalProvider(LocalDensity provides Density(d.density * percent / 100f, d.fontScale), content = content)
}

/**
 * The built-in wallpaper: soft glows in PocketDeck's colours on graphite, drifting with [t] (the same
 * slow burn-in drift as the pictures). Drawn, not a file, so no update or lost download can break it.
 */
@Composable
private fun DefaultWallpaper(t: Float) {
    Canvas(Modifier.fillMaxSize()) {
        drawRect(Brush.linearGradient(listOf(Color(0xFF0B0D10), Color(0xFF161A21), Color(0xFF0B0D10)), Offset.Zero, Offset(size.width, size.height)))
        val r = size.minDimension
        fun glow(color: Color, alpha: Float, x: Float, y: Float, radius: Float) {
            val center = Offset(size.width * x, size.height * y)
            drawCircle(Brush.radialGradient(listOf(color.copy(alpha = alpha), Color.Transparent), center, r * radius), r * radius, center)
        }
        glow(Color(0xFF3DDC84), 0.20f, 0.22f + 0.08f * t, 0.30f, 0.95f)
        glow(Color(0xFF4F8CFF), 0.18f, 0.80f - 0.08f * t, 0.78f, 0.85f)
        glow(Color(0xFFF5B544), 0.08f, 0.62f, 0.08f + 0.10f * t, 0.6f)
    }
}

@Composable
private fun LoopingVideo(file: File, modifier: Modifier) {
    // VideoView letterboxes to keep the video's shape; scale it up so it covers the screen and
    // the edges are cropped instead, like the pictures.
    var cover by remember(file) { mutableFloatStateOf(1f) }
    // An unplayable file is dropped, so the default wallpaper shows instead of a black video surface.
    var broken by remember(file) { mutableStateOf(false) }
    if (broken) return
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
                setOnErrorListener { _, _, _ -> broken = true; true }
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

/** Time and date in the chosen style. */
@Composable
private fun ClockFace(style: ClockStyle) {
    var now by remember { mutableStateOf(Date()) }
    LaunchedEffect(Unit) {
        while (true) {
            delay(60_000L - System.currentTimeMillis() % 60_000L) // on the minute
            now = Date()
        }
    }
    Column {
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

/**
 * The now-playing card: cover, title, artist, progress and the controls, on glass tinted by
 * the cover. Taps on its buttons go to the computer; taps elsewhere on it do nothing.
 */
@Composable
private fun NowPlayingCard(track: NowPlaying, artwork: ImageBitmap?, controls: Boolean, onControl: (String) -> Unit, modifier: Modifier) {
    var now by remember { mutableLongStateOf(SystemClock.elapsedRealtime()) }
    LaunchedEffect(track) {
        while (true) {
            now = SystemClock.elapsedRealtime()
            delay(500)
        }
    }
    val shape = RoundedCornerShape(22.dp)
    val white = Color.White
    Row(
        modifier.width(320.dp).clip(shape)
            // Clear glass: a faint frosted fill and a bright edge, so the wallpaper shows through.
            .background(Brush.linearGradient(listOf(white.copy(alpha = 0.10f), white.copy(alpha = 0.03f))))
            .border(1.dp, Brush.linearGradient(listOf(white.copy(alpha = 0.45f), white.copy(alpha = 0.12f))), shape)
            .clickable(remember { MutableInteractionSource() }, indication = null) {}
            .padding(start = 10.dp, top = 10.dp, bottom = 10.dp, end = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Box(Modifier.size(68.dp).clip(RoundedCornerShape(14.dp)).background(white.copy(alpha = 0.1f))) {
            if (artwork != null) Image(artwork, null, contentScale = ContentScale.Crop, modifier = Modifier.fillMaxSize())
        }
        Column(Modifier.weight(1f)) {
            Text(track.title, color = white, fontSize = 15.sp, fontWeight = FontWeight.Bold, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(track.artist, color = white.copy(alpha = 0.75f), fontSize = 12.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
            val at = track.positionAt(now)
            // Browsers often don't tell Windows a video's length: then there's no time to show.
            if (track.durationMs > 0) Row(Modifier.padding(top = 5.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                Text(minutes(at), color = white.copy(alpha = 0.8f), fontSize = 10.sp)
                Box(Modifier.weight(1f).height(3.dp).clip(CircleShape).background(white.copy(alpha = 0.25f))) {
                    val done = if (track.durationMs > 0) at.toFloat() / track.durationMs else 0f
                    Box(Modifier.fillMaxWidth(done).height(3.dp).background(white))
                }
                Text(minutes(track.durationMs), color = white.copy(alpha = 0.8f), fontSize = 10.sp)
            }
            if (controls) Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
                Control(Icons.shuffle, "Shuffle", on = track.shuffle) { onControl("shuffle") }
                Control(Icons.previous, "Previous") { onControl("previous") }
                Control(if (track.playing) Icons.pause else Icons.play, if (track.playing) "Pause" else "Play", big = true) { onControl("playpause") }
                Control(Icons.next, "Next") { onControl("next") }
                Control(if (track.repeat == "one") Icons.repeatOne else Icons.repeat, "Repeat", on = track.repeat != "off") { onControl("repeat") }
            }
        }
    }
}

@Composable
private fun Control(icon: ImageVector, label: String, on: Boolean = true, big: Boolean = false, onClick: () -> Unit) {
    Icon(
        icon,
        contentDescription = label,
        tint = Color.White.copy(alpha = if (on) 1f else 0.75f), // off: still easy to see, just dimmer
        // Small, since the card is mostly for looks, but still at least 32 dp to tap.
        modifier = Modifier.size(if (big) 38.dp else 32.dp).clip(CircleShape).clickable(onClick = onClick).padding(7.dp),
    )
}

/** 263400 → "4:23". */
private fun minutes(ms: Long): String {
    val s = ms / 1000
    return "%d:%02d".format(s / 60, s % 60)
}

/** Material's media icons, as paths (no icon library needed), plus line icons for the Keys screen. */
internal object Icons {
    private fun icon(name: String, path: String) = ImageVector.Builder(name, 24.dp, 24.dp, 24f, 24f)
        .addPath(PathParser().parsePathString(path).toNodes(), fill = SolidColor(Color.White))
        .build()

    private fun line(name: String, path: String) = ImageVector.Builder(name, 24.dp, 24.dp, 24f, 24f)
        .addPath(
            PathParser().parsePathString(path).toNodes(),
            stroke = SolidColor(Color.White),
            strokeLineWidth = 1.8f,
            strokeLineCap = androidx.compose.ui.graphics.StrokeCap.Round,
        )
        .build()

    /** The ⚙ settings button: two sliders. */
    val settings = line("settings", "M4,7h10M18,7h2M4,17h4M12,17h8M14,5v4M8,15v4")

    val play = icon("play", "M8,5v14l11,-7z")
    val pause = icon("pause", "M6,19h4V5H6v14zM14,5v14h4V5h-4z")
    val next = icon("next", "M6,18l8.5,-6L6,6v12zM16,6v12h2V6h-2z")
    val previous = icon("previous", "M6,6h2v12H6zM9.5,12l8.5,6V6z")
    val shuffle = icon("shuffle", "M10.59,9.17L5.41,4L4,5.41l5.17,5.17 1.42,-1.41zM14.5,4l2.04,2.04L4,18.59 5.41,20 17.96,7.46 20,9.5V4h-5.5zM14.83,13.41l-1.41,1.41 3.13,3.13L14.5,20H20v-5.5l-2.04,2.04 -3.13,-3.13z")
    val repeat = icon("repeat", "M7,7h10v3l4,-4 -4,-4v3H5v6h2V7zM17,17H7v-3l-4,4 4,4v-3h12v-6h-2v4z")
    val repeatOne = icon("repeatOne", "M7,7h10v3l4,-4 -4,-4v3H5v6h2V7zM17,17H7v-3l-4,4 4,4v-3h12v-6h-2v4zM13,15V9h-1l-2,1v1h1.5v4H13z")
}
