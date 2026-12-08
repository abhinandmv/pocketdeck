package dev.abhinandmv.pocketdeck

import android.os.Handler
import android.os.Looper
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import java.util.concurrent.TimeUnit

/** The Deck's side of the Link: connects to the Agent, says hello and reconnects with backoff. See docs/protocol.md. */
class AgentLink(
    private val hello: () -> String?,
    private val onStatus: (String) -> Unit,
) {
    // Pings make a pulled cable show up as a failure within seconds; adb reverse doesn't always close the socket.
    private val client = OkHttpClient.Builder().pingInterval(5, TimeUnit.SECONDS).build()
    private val main = Handler(Looper.getMainLooper())
    private var socket: WebSocket? = null
    private var running = false
    private var retryMs = 1_000L

    /** (Re)connects; any previous socket is closed first so there is only ever one. */
    fun start() {
        stop()
        running = true
        connect()
    }

    fun stop() {
        running = false
        main.removeCallbacksAndMessages(null)
        socket?.close(1000, null)
        socket = null
    }

    private fun connect() {
        val helloJson = hello() ?: return onStatus("Not paired yet.\nPlug this phone into a computer running PocketDeck.")
        onStatus("Looking for the Agent…")
        val request = Request.Builder().url("ws://127.0.0.1:$PORT").build()
        socket = client.newWebSocket(request, object : WebSocketListener() {
            override fun onOpen(webSocket: WebSocket, response: Response) {
                webSocket.send(helloJson)
            }

            override fun onMessage(webSocket: WebSocket, text: String) = onMain(webSocket) {
                retryMs = 1_000L
                onStatus("Connected over USB")
            }

            override fun onClosed(webSocket: WebSocket, code: Int, reason: String) = lost(webSocket)
            override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) = lost(webSocket)
        })
    }

    private fun lost(webSocket: WebSocket) = onMain(webSocket) {
        socket = null
        onStatus("Agent not reachable. Retrying…")
        main.postDelayed(::connect, retryMs)
        retryMs = (retryMs * 2).coerceAtMost(30_000L)
    }

    /** Runs [block] on the main thread, unless this socket has since been replaced or the link stopped. */
    private fun onMain(webSocket: WebSocket, block: () -> Unit) {
        main.post { if (running && socket === webSocket) block() }
    }

    companion object {
        const val PORT = 47321
    }
}
