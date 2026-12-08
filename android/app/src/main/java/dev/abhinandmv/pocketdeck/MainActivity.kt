package dev.abhinandmv.pocketdeck

import android.content.Intent
import android.os.Bundle
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import com.journeyapps.barcodescanner.ScanContract
import com.journeyapps.barcodescanner.ScanOptions

class MainActivity : ComponentActivity() {
    private val pairing by lazy { Pairing(this) }
    private val status = mutableStateOf("")
    private val link by lazy { AgentLink(pairing, Finder(this)) { status.value = it } }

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
        setContent {
            Box(Modifier.fillMaxSize().background(Color.Black)) {
                Text(status.value, color = Color.White, textAlign = TextAlign.Center, modifier = Modifier.align(Alignment.Center))
                TextButton(onClick = ::scanQr, modifier = Modifier.align(Alignment.BottomEnd).padding(16.dp)) {
                    Text("Pair over Wi-Fi", color = Color.Gray)
                }
            }
        }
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
