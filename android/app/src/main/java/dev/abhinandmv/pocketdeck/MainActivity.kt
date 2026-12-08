package dev.abhinandmv.pocketdeck

import android.content.Intent
import android.os.Bundle
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.Text
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.style.TextAlign
import androidx.lifecycle.Lifecycle
import org.json.JSONObject
import java.util.UUID

class MainActivity : ComponentActivity() {
    private val prefs by lazy { getSharedPreferences("deck", MODE_PRIVATE) }
    private val status = mutableStateOf("")
    private val link = AgentLink(::helloJson) { status.value = it }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // A Deck sits on the desk all day; the screen must not time out.
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        saveToken(intent)
        setContent {
            Box(Modifier.fillMaxSize().background(Color.Black), contentAlignment = Alignment.Center) {
                Text(status.value, color = Color.White, textAlign = TextAlign.Center)
            }
        }
    }

    /** The Agent reopens the app with its token every time the phone is plugged in. */
    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        // If the app was in the background, onStart follows and connects instead.
        if (saveToken(intent) && lifecycle.currentState.isAtLeast(Lifecycle.State.STARTED)) link.start()
    }

    override fun onStart() {
        super.onStart()
        link.start()
    }

    override fun onStop() {
        link.stop()
        super.onStop()
    }

    private fun saveToken(intent: Intent?): Boolean {
        val token = intent?.getStringExtra("token") ?: return false
        prefs.edit().putString("token", token).apply()
        return true
    }

    private fun helloJson(): String? {
        val token = prefs.getString("token", null) ?: return null
        val deckId = prefs.getString("deckId", null)
            ?: UUID.randomUUID().toString().also { prefs.edit().putString("deckId", it).apply() }
        return JSONObject()
            .put("type", "hello")
            .put("deckId", deckId)
            .put("token", token)
            .put("appVersion", BuildConfig.VERSION_NAME)
            .toString()
    }
}
