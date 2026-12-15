package dev.abhinandmv.pocketdeck

import android.content.Intent
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import androidx.activity.compose.setContent
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.unit.dp
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.geometry.Rect
import androidx.lifecycle.lifecycleScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import android.os.Build
import android.view.WindowManager
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.graphics.Color
import androidx.lifecycle.Lifecycle
import com.journeyapps.barcodescanner.ScanContract
import com.journeyapps.barcodescanner.ScanOptions

class MainActivity : ComponentActivity(), AgentLink.Events {
    private val pairing by lazy { Pairing(this) }
    private val prefs by lazy { getSharedPreferences("deck", MODE_PRIVATE) }
    private val status = mutableStateOf("")
    private val connected = mutableStateOf<Link?>(null)
    private val pages = mutableStateOf<List<DeckPage>>(emptyList())
    private val flashes = mutableStateMapOf<String, Color>()
    private val muted = mutableStateOf(Muted())
    private val main = Handler(Looper.getMainLooper())
    private val library by lazy {
        val store = getSharedPreferences("ambient", MODE_PRIVATE)
        MediaLibrary(
            java.io.File(filesDir, "library"),
            // One selection per computer (#41), so Ambient follows the computer the phone is on.
            // "selection" is the last one shown: what a computer that hasn't chosen yet keeps showing.
            object : MediaLibrary.SelectionStore {
                fun names(s: String?) = s.orEmpty().split('\n').filter { it.isNotEmpty() }
                override fun load() = names(store.getString("selection-${pairing.agentId}", null) ?: store.getString("selection", ""))
                override fun save(names: List<String>) {
                    val joined = names.joinToString("\n")
                    val edit = store.edit().putString("selection", joined)
                    pairing.agentId?.let { edit.putString("selection-$it", joined) }
                    edit.apply()
                }
                override fun kept() = store.all.filterKeys { it.startsWith("selection") }.values.flatMap { names(it as? String) }.toSet()
            },
        )
    }
    private val link by lazy {
        val receiver = MediaReceiver(
            java.io.File(filesDir, "ambient-receiving"),
            canStore = { bytes -> runCatching { library.checkSpace(bytes) }.exceptionOrNull()?.message },
            // Called on the socket's reader thread.
            onProgress = { percent -> main.post { receiving.value = percent } },
        )
        AgentLink(pairing, Finder(this), this, receiver)
    }
    private val ambient by lazy { mutableStateOf(AmbientSettings.load(this)) }
    private val libraryItems = mutableStateOf<List<MediaLibrary.Item>>(emptyList())
    private val selected = mutableStateOf<List<MediaLibrary.Item>>(emptyList())
    /** What's playing on the computer, and its cover (kept per track). */
    private val nowPlaying = mutableStateOf<NowPlaying?>(null)
    private val artwork = mutableStateOf<ImageBitmap?>(null)
    /** Where the now-playing card is on screen: taps there aren't "waking up" taps. */
    private val cardBounds = mutableStateOf<Rect?>(null)
    /** The phone app version in the latest release, as the computer last said. */
    private val latestApp = mutableStateOf<String?>(null)
    /** Percent of media received from the computer, or null when nothing is arriving. */
    private val receiving = mutableStateOf<Int?>(null)
    /** When the computer went away (elapsedRealtime), or 0 while connected. */
    private val awaySince = mutableLongStateOf(SystemClock.elapsedRealtime())

    // The scanner asks for the camera itself; a refusal or Back gives null contents.
    private val scan = registerForActivityResult(ScanContract()) { result ->
        val text = result.contents ?: return@registerForActivityResult
        // Wi-Fi first: the new code can only be redeemed there.
        if (pairing.setFromQr(text)) link.start(Link.WIFI) else status.value = "That isn't a PocketDeck pairing code."
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // A Deck sits on the desk all day; the screen must not time out.
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        fullScreen()
        lifecycleScope.launch(Dispatchers.IO) {
            library.migrateFrom(java.io.File(filesDir, "ambient")) // media from before the library
            withContext(Dispatchers.Main) { refreshLibrary() }
        }
        // The last layout, so the phone shows its Keys (greyed out) before it connects.
        pages.value = parsePages(prefs.getString("pages", null))
        setContent { Root() }
    }

    @Composable
    private fun Root() {
        var now by remember { mutableLongStateOf(SystemClock.elapsedRealtime()) }
        var lastTouch by remember { mutableLongStateOf(now) }
        var gearUntil by remember { mutableLongStateOf(0L) }
        var showSettings by remember { mutableStateOf(false) }
        LaunchedEffect(Unit) {
            while (true) {
                delay(1_000)
                now = SystemClock.elapsedRealtime()
            }
        }
        // The sheet is its own window, so the touch watcher below never sees taps in it:
        // opening or closing it counts as a touch.
        LaunchedEffect(showSettings) {
            now = SystemClock.elapsedRealtime()
            lastTouch = now
        }
        val settings = ambient.value
        // A phone that was never paired keeps the Keys screen: it shows how to pair.
        val away = if (pairing.agentId != null) awaySince.longValue else 0L
        val awayNow = isAway(now, away)
        val showAmbient = !showSettings && shouldShowAmbient(settings, now, lastTouch, away)

        Box(
            Modifier.fillMaxSize().pointerInput(Unit) {
                // Watches every touch (without taking it) to reset the idle timer.
                awaitPointerEventScope {
                    while (true) {
                        val event = awaitPointerEvent(PointerEventPass.Initial)
                        val at = event.changes.firstOrNull()?.position
                        // A tap on the now-playing card controls the music; it doesn't wake the Keys.
                        if (at != null && cardBounds.value?.contains(at) == true) continue
                        now = SystemClock.elapsedRealtime()
                        lastTouch = now
                    }
                }
            },
        ) {
            DeckScreen(pages.value, connected.value, status.value, flashes, muted.value, nowPlaying.value?.playing == true, ::press, ::scanQr) { showSettings = true }
            if (showAmbient) {
                AmbientScreen(
                    selected.value.map { it.file },
                    // With the computer away: always the clock, and no music card (nothing to control).
                    if (awayNow) settings.copy(clock = true) else settings,
                    nowPlaying.value.takeIf { connected.value != null },
                    artwork.value,
                    onControl = { link.music(it) },
                    onCardBounds = { cardBounds.value = it },
                    // Takes the waking tap, so it never presses the Key underneath.
                    Modifier.clickable(remember { MutableInteractionSource() }, indication = null) {
                        if (settings.mode == DisplayMode.AMBIENT_ONLY || awayNow) gearUntil = SystemClock.elapsedRealtime() + 5_000
                    },
                )
                if (now < gearUntil) SettingsButton({ showSettings = true }, Modifier.align(Alignment.TopEnd).padding(8.dp))
            }
        }
        if (showSettings) {
            SettingsSheet(
                settings,
                libraryItems.value,
                selected.value.size,
                receiving.value,
                update = latestApp.value?.takeIf { isNewer(it, BuildConfig.VERSION_NAME) },
                onUsb = connected.value == Link.USB,
                onMode = { mode ->
                    // Saved on the phone and reported, so the computer shows it too (and gets it on reconnecting).
                    ambient.value = ambient.value.copy(mode = mode).also { it.save(this) }
                    reportLibrary()
                },
                onPair = { showSettings = false; scanQr() },
                computers = pairing.computers(),
                onComputer = { id -> showSettings = false; pairing.use(id); link.start(Link.WIFI) },
                // Its selection goes too, so the next prune can let its media go.
                onForget = { id -> pairing.forget(id); dropSelection(id) },
                onDismiss = { showSettings = false },
            )
        }
    }

    override fun status(text: String, connected: Link?) {
        val justConnected = connected != null && this.connected.value == null
        status.value = text
        this.connected.value = connected
        // Re-read, not just report: the computer may be another one, with its own selection.
        if (justConnected) refreshLibrary()
        if (connected != null) awaySince.longValue = 0L
        else if (awaySince.longValue == 0L) awaySince.longValue = SystemClock.elapsedRealtime()
    }

    override fun pages(json: String) {
        pages.value = parsePages(json)
        // shortcut: with images the layout can be a few hundred KB, which SharedPreferences copes with
        // but isn't meant for; move it to a file if layouts grow (many Pages of images).
        prefs.edit().putString("pages", json).apply()
    }

    /** Media sent from the PC goes into the library; the PC sets what's shown separately. */
    override fun mediaReceived(files: List<MediaReceiver.Received>) {
        files.forEach { library.addVerified(it.file, it.expected.sha256, it.expected.ext) }
        main.post { refreshLibrary() }
    }

    /**
     * The PC chose what Ambient shows (names the phone doesn't have are ignored). A few minutes
     * later, media no longer shown is deleted: the PC sends it again if it's shown again.
     * The wait is longer than the prune's 2-minute keep window, so files that arrived just before
     * this selection are old enough to go if it doesn't show them.
     */
    override fun select(names: List<String>) {
        library.select(names)
        refreshLibrary()
        main.removeCallbacks(prune)
        main.postDelayed(prune, 180_000)
    }

    private val prune = Runnable {
        lifecycleScope.launch(Dispatchers.IO) {
            // Files from the last 2 minutes stay: they may be for a selection still on its way.
            if (library.pruneUnselected(keepAfter = System.currentTimeMillis() - 120_000) > 0) {
                withContext(Dispatchers.Main) { refreshLibrary() }
            }
        }
    }

    private fun refreshLibrary() {
        libraryItems.value = library.items()
        selected.value = library.selected()
        reportLibrary()
    }

    override fun appUpdate(version: String) {
        latestApp.value = version.ifEmpty { null }
    }

    override fun forgotten(agentId: String) {
        dropSelection(agentId)
        // With no computer in use now, this shows how to pair instead of retrying one that's gone.
        link.start()
    }

    /** A forgotten computer's Ambient choice goes too, so the next prune can let its media go. */
    private fun dropSelection(agentId: String) =
        getSharedPreferences("ambient", MODE_PRIVATE).edit().remove("selection-$agentId").apply()

    /** What's playing changed. A new track's cover comes with it; otherwise the last one stays. */
    override fun nowPlaying(track: NowPlaying?, artwork: String?) {
        val before = nowPlaying.value
        nowPlaying.value = track?.copy(receivedAt = SystemClock.elapsedRealtime())
        if (artwork != null) {
            this.artwork.value = runCatching {
                val bytes = android.util.Base64.decode(artwork.substringAfter("base64,"), android.util.Base64.DEFAULT)
                android.graphics.BitmapFactory.decodeByteArray(bytes, 0, bytes.size)?.asImageBitmap()
            }.getOrNull()
        } else if (track == null || track.id != before?.id || track.app != before.app) {
            this.artwork.value = null
        }
        if (track == null) cardBounds.value = null
    }

    /** The PC changed Ambient settings: apply what's valid, save, and report what we now have. */
    override fun settings(mode: String?, idleMinutes: Int?, rotateSeconds: Int?, clock: Boolean?, clockStyle: String?, music: Boolean?, clockAt: String?, musicAt: String?, clockScale: Int?, musicScale: Int?, musicControls: Boolean?) {
        main.post {
            ambient.value = ambient.value.merged(mode, idleMinutes, rotateSeconds, clock, clockStyle, music, clockAt, musicAt, clockScale, musicScale, musicControls).also { it.save(this) }
            reportLibrary()
        }
    }

    private fun reportLibrary() {
        link.reportLibrary(libraryItems.value.map { it.name }, selected.value.map { it.name }, ambient.value, screenDp())
    }

    /** The whole screen (Ambient hides the system bars), landscape, in dp. */
    private fun screenDp(): Pair<Int, Int> {
        val view = window.decorView
        val metrics = resources.displayMetrics
        val (w, h) = if (view.width > 0) view.width to view.height else metrics.widthPixels to metrics.heightPixels
        return Math.round(maxOf(w, h) / metrics.density) to Math.round(minOf(w, h) / metrics.density)
    }

    override fun muted(muted: Muted) {
        this.muted.value = muted
    }

    override fun result(keyId: String, ok: Boolean) {
        if (!ok) flash(keyId, Color.Red, 700)
    }

    private fun press(key: DeckKey) {
        if (link.press(key.id)) flash(key.id, Color.White, 150) else flash(key.id, Color.Red, 700)
    }

    private fun flash(keyId: String, color: Color, ms: Long) {
        flashes[keyId] = color
        main.postDelayed({ if (flashes[keyId] == color) flashes.remove(keyId) }, ms)
    }

    /**
     * The Agent reopens the app every time the phone is plugged in, after handing it a one-time USB
     * pairing code over adb ([UsbCodeProvider]). The intent's own `code` extra is for older apps: ignored.
     */
    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        // If the app was in the background, onStart follows and connects instead.
        if (pairing.pendingCode(Link.USB) != null && lifecycle.currentState.isAtLeast(Lifecycle.State.STARTED)) link.start()
    }

    /** Hides the status and navigation bars; a swipe from an edge shows them for a moment. */
    private fun fullScreen() {
        WindowCompat.setDecorFitsSystemWindows(window, false)
        if (Build.VERSION.SDK_INT >= 28) {
            // Draw into a notch or camera cutout too, so the edges aren't left as black bars.
            window.attributes.layoutInDisplayCutoutMode = WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES
        }
        WindowCompat.getInsetsController(window, window.decorView).apply {
            systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
            hide(WindowInsetsCompat.Type.systemBars())
        }
    }

    // Dialogs, the photo picker and the QR scanner can bring the bars back; hide them again.
    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (hasFocus) fullScreen()
    }

    override fun onStart() {
        super.onStart()
        link.start()
    }

    override fun onStop() {
        link.stop()
        super.onStop()
    }

    private fun scanQr() {
        scan.launch(
            ScanOptions()
                .setDesiredBarcodeFormats(ScanOptions.QR_CODE)
                .setPrompt("Scan the QR code shown in PocketDeck on your computer")
                .setBeepEnabled(false)
                .setCaptureActivity(PortraitScanActivity::class.java)
                .setOrientationLocked(true),
        )
    }
}
