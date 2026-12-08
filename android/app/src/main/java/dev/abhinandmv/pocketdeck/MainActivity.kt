package dev.abhinandmv.pocketdeck

import android.content.Intent
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.view.WindowManager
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
    private val link by lazy { AgentLink(pairing, Finder(this), this) }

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
        takeUsbCode(intent)
        // The last layout, so the phone shows its Keys (greyed out) before it connects.
        pages.value = parsePages(prefs.getString("pages", null))
        setContent {
            DeckScreen(pages.value, connected.value, status.value, flashes, muted.value, ::press, ::scanQr)
        }
    }

    override fun status(text: String, connected: Link?) {
        status.value = text
        this.connected.value = connected
    }

    override fun pages(json: String) {
        pages.value = parsePages(json)
        // shortcut: with images the layout can be a few hundred KB, which SharedPreferences copes with
        // but isn't meant for; move it to a file if layouts grow (many Pages of images).
        prefs.edit().putString("pages", json).apply()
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
