package dev.abhinandmv.pocketdeck

import android.content.Intent
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import androidx.activity.compose.setContent
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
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
            object : MediaLibrary.SelectionStore {
                override fun load() = store.getString("selection", "")!!.split('\n').filter { it.isNotEmpty() }
                override fun save(names: List<String>) = store.edit().putString("selection", names.joinToString("\n")).apply()
            },
        )
    }
    private val link by lazy {
        val receiver = MediaReceiver(java.io.File(filesDir, "ambient-receiving")) { bytes ->
            runCatching { library.checkSpace(bytes) }.exceptionOrNull()?.message
        }
        AgentLink(pairing, Finder(this), this, receiver)
    }
    private val ambient by lazy { mutableStateOf(AmbientSettings.load(this)) }
    private val libraryItems = mutableStateOf<List<MediaLibrary.Item>>(emptyList())
    private val selected = mutableStateOf<List<MediaLibrary.Item>>(emptyList())
    private val copying = mutableStateOf<String?>(null)
    /** When the computer went away (elapsedRealtime), or 0 while connected. */
    private val awaySince = mutableLongStateOf(SystemClock.elapsedRealtime())

    // The system photo picker where there is one, else the file picker: no storage permission needed.
    private val pickMedia = registerForActivityResult(ActivityResultContracts.PickMultipleVisualMedia(20)) { uris ->
        if (uris.isEmpty()) return@registerForActivityResult
        copying.value = "Adding ${uris.size}…"
        lifecycleScope.launch(Dispatchers.IO) {
            // Added to the library and ticked; what was already there stays.
            val result = runCatching {
                val added = uris.mapNotNull { uri ->
                    val ext = extensionOf(contentResolver.getType(uri)) ?: return@mapNotNull null
                    contentResolver.openInputStream(uri)?.use { library.add(it, ext) }
                }
                library.select(library.selected().map { it.name } + added.map { it.name })
            }
            withContext(Dispatchers.Main) {
                refreshLibrary()
                copying.value = result.exceptionOrNull()?.let { "Couldn't add: ${it.message}" }
            }
        }
    }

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
        takeUsbCode(intent)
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
        val away = awaySince.longValue
        val showAmbient = !showSettings && shouldShowAmbient(settings, now, lastTouch, away)

        Box(
            Modifier.fillMaxSize().pointerInput(Unit) {
                // Watches every touch (without taking it) to reset the idle timer.
                awaitPointerEventScope {
                    while (true) {
                        awaitPointerEvent(PointerEventPass.Initial)
                        now = SystemClock.elapsedRealtime()
                        lastTouch = now
                    }
                }
            },
        ) {
            DeckScreen(pages.value, connected.value, status.value, flashes, muted.value, ::press, ::scanQr) { showSettings = true }
            if (showAmbient) {
                AmbientScreen(
                    selected.value.map { it.file },
                    settings,
                    // Takes the waking tap, so it never presses the Key underneath.
                    Modifier.clickable(remember { MutableInteractionSource() }, indication = null) {
                        if (settings.mode == DisplayMode.AMBIENT_ONLY) gearUntil = SystemClock.elapsedRealtime() + 5_000
                    },
                )
                if (now < gearUntil) SettingsButton({ showSettings = true }, Modifier.align(Alignment.TopEnd).padding(8.dp))
            }
        }
        if (showSettings) {
            SettingsSheet(
                settings,
                libraryItems.value,
                selected.value.map { it.name }.toSet(),
                copying.value,
                onChange = { ambient.value = it; it.save(this) },
                onAddMedia = { pickMedia.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageAndVideo)) },
                onToggle = { name, on -> library.setSelected(name, on); refreshLibrary() },
                onDelete = { name -> library.delete(name); refreshLibrary() },
                onPair = { showSettings = false; scanQr() },
                onDismiss = { showSettings = false },
            )
        }
    }

    override fun status(text: String, connected: Link?) {
        val justConnected = connected != null && this.connected.value == null
        status.value = text
        this.connected.value = connected
        if (justConnected) reportLibrary()
        if (connected != null) awaySince.longValue = 0L
        else if (awaySince.longValue == 0L) awaySince.longValue = SystemClock.elapsedRealtime()
    }

    override fun pages(json: String) {
        pages.value = parsePages(json)
        // shortcut: with images the layout can be a few hundred KB, which SharedPreferences copes with
        // but isn't meant for; move it to a file if layouts grow (many Pages of images).
        prefs.edit().putString("pages", json).apply()
    }

    /** Media sent from the PC goes into the library and becomes the Ambient selection. */
    /** Media sent from the PC goes into the library; the PC sets what's shown separately. */
    override fun mediaReceived(files: List<MediaReceiver.Received>) {
        files.forEach { library.addVerified(it.file, it.expected.sha256, it.expected.ext) }
        main.post { refreshLibrary() }
    }

    /** The PC chose what Ambient shows. Names the phone doesn't have are ignored; nothing is deleted. */
    override fun select(names: List<String>) {
        library.select(names)
        refreshLibrary()
    }

    private fun refreshLibrary() {
        libraryItems.value = library.items()
        selected.value = library.selected()
        reportLibrary()
    }

    private fun reportLibrary() {
        link.reportLibrary(libraryItems.value.map { it.name }, selected.value.map { it.name })
    }

    /** The file extension for a picked item's type, or null if it isn't a picture or video. */
    private fun extensionOf(type: String?): String? {
        val t = type?.lowercase() ?: return null
        val ext = when {
            t.startsWith("image/") -> t.removePrefix("image/").substringBefore(';').replace("jpeg", "jpg")
            t == "video/quicktime" -> "mov"
            t.startsWith("video/") -> t.removePrefix("video/").substringBefore(';').replace("x-matroska", "mkv")
            else -> return null
        }
        return ext.takeIf { it in MediaReceiver.IMAGES || it in MediaReceiver.VIDEOS }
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

    /** The Agent reopens the app with a one-time USB pairing code every time the phone is plugged in. */
    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        // If the app was in the background, onStart follows and connects instead.
        if (takeUsbCode(intent) && lifecycle.currentState.isAtLeast(Lifecycle.State.STARTED)) link.start()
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

    private fun takeUsbCode(intent: Intent?): Boolean {
        val code = intent?.getStringExtra("code") ?: return false
        return pairing.setUsbCode(code)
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
