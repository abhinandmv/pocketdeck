package dev.abhinandmv.pocketdeck

import android.annotation.SuppressLint
import android.os.Build
import android.os.Handler
import android.os.Looper
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import okio.ByteString
import org.json.JSONObject
import java.security.MessageDigest
import java.security.cert.CertificateException
import java.security.cert.X509Certificate
import java.util.concurrent.TimeUnit
import javax.net.ssl.SSLContext
import javax.net.ssl.X509TrustManager

/**
 * The Deck's side of the Link: tries USB, then Wi-Fi, then looks the Agent up with mDNS,
 * and retries with backoff. See docs/protocol.md.
 */
class AgentLink(
    private val pairing: Pairing,
    private val finder: Finder,
    private val events: Events,
    private val media: MediaReceiver,
) {
    interface Events {
        /** [connected] is the Link in use, or null while not connected. */
        fun status(text: String, connected: Link?)
        fun pages(json: String)
        fun result(keyId: String, ok: Boolean)
        fun muted(muted: Muted)

        /** Media from the Agent arrived intact: add it to the library. Off the main thread. */
        fun mediaReceived(files: List<MediaReceiver.Received>)

        /** The Agent set the Ambient selection (library item names). */
        fun select(names: List<String>)

        /** The Agent changed Ambient settings; null = not sent. Unchecked: see [AmbientSettings.merged]. */
        fun settings(mode: String?, idleMinutes: Int?, rotateSeconds: Int?, clock: Boolean?, clockStyle: String?, music: Boolean?, clockAt: String?, musicAt: String?, clockScale: Int?, musicScale: Int?, musicControls: Boolean?)

        /** What's playing on the computer (null: nothing), and its cover as a `data:` URL when it's new. */
        fun nowPlaying(track: NowPlaying?, artwork: String?)

        /** The phone app version in the latest release (the ⚙ sheet shows it when it's newer). */
        fun appUpdate(version: String)

        /** The computer [agentId] forgot this Deck, and its pairing is gone (#44). */
        fun forgotten(agentId: String)
    }

    // Pings make a pulled cable or a lost Wi-Fi show up as a failure within seconds.
    private val client = OkHttpClient.Builder().pingInterval(5, TimeUnit.SECONDS).build()
    private val main = Handler(Looper.getMainLooper())
    private var socket: WebSocket? = null
    private var connectedOn: Link? = null
    /** The socket this Deck sent `pair` on; a `paired` reply is accepted only there. */
    private var pairingOn: WebSocket? = null
    private var running = false
    private var generation = 0
    private var retryMs = 1_000L

    /**
     * (Re)connects, trying [first] before the other Link. Any previous socket is closed first
     * so there is only ever one.
     */
    fun start(first: Link = Link.USB) {
        stop()
        running = true
        if (!pairing.canTry(Link.USB) && !pairing.canTry(Link.WIFI)) {
            return events.status("Not paired yet.\nPlug this phone into a computer running PocketDeck,\nor tap Pair over Wi-Fi.", null)
        }
        attempt(first)
    }

    fun stop() {
        running = false
        generation++
        main.removeCallbacksAndMessages(null)
        finder.stop()
        socket?.close(1000, null)
        socket = null
        connectedOn = null
    }

    /** Asks the Agent to run a Key's Action. False if there's no connection to send it on. */
    /**
     * Tells the Agent what's in the library and what Ambient shows (item names only). Sent on
     * connecting and after every change; dropped while not connected (the next connect resends).
     */
    fun reportLibrary(items: List<String>, selected: List<String>, settings: AmbientSettings, screen: Pair<Int, Int>) {
        val open = socket.takeIf { connectedOn != null } ?: return
        open.send(
            JSONObject().put("type", "library")
                .put("items", org.json.JSONArray(items.take(MAX_REPORTED)))
                .put("selected", org.json.JSONArray(selected.take(MAX_REPORTED)))
                .put("appVersion", BuildConfig.VERSION_NAME)
                // Landscape width and height in dp, so the computer can preview Ambient at its real size.
                .put("screen", JSONObject().put("w", screen.first).put("h", screen.second))
                .put(
                    "settings",
                    JSONObject().put("mode", settings.mode.wire).put("idleMinutes", settings.idleMinutes)
                        .put("rotateSeconds", settings.rotateSeconds).put("clock", settings.clock)
                        .put("clockStyle", settings.clockStyle.wire).put("music", settings.music)
                        .put("clockAt", settings.clockAt.wire).put("musicAt", settings.musicAt.wire)
                        .put("clockScale", settings.clockScale).put("musicScale", settings.musicScale)
                        .put("musicControls", settings.musicControls),
                )
                .toString(),
        )
    }

    /** A tap on the now-playing card: one of [NowPlaying.CONTROLS], nothing else (ADR 0002). */
    fun music(control: String): Boolean {
        if (control !in NowPlaying.CONTROLS) return false
        val open = socket.takeIf { connectedOn != null } ?: return false
        return open.send(JSONObject().put("type", "music").put("control", control).toString())
    }

    fun press(keyId: String): Boolean {
        val open = socket.takeIf { connectedOn != null } ?: return false
        return open.send(JSONObject().put("type", "press").put("keyId", keyId).toString())
    }

    private fun attempt(link: Link) {
        if (!pairing.canTry(link)) return failed(link)
        events.status("Looking for the Agent…", null)
        val request: Request
        val http: OkHttpClient
        if (link == Link.USB) {
            http = client
            request = Request.Builder().url("ws://127.0.0.1:47321").build()
        } else {
            val target = pairing.wifiTarget() ?: return failed(link)
            http = pinned(client, target.fingerprint)
            request = Request.Builder().url("wss://${target.host}:${target.port}").build()
        }
        socket = http.newWebSocket(request, object : WebSocketListener() {
            override fun onMessage(webSocket: WebSocket, text: String) {
                if (text.contains("\"media")) receiveMedia(webSocket, text) else onMain(webSocket) { receive(webSocket, link, text) }
            }

            // Media pieces are written here on OkHttp's reader thread, so disk work never blocks the UI.
            override fun onMessage(webSocket: WebSocket, bytes: ByteString) {
                if (socket === webSocket) media.chunk(bytes.toByteArray())
            }

            override fun onClosed(webSocket: WebSocket, code: Int, reason: String) {
                media.abort()
                onMain(webSocket) { ended(link) }
            }

            override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
                media.abort()
                onMain(webSocket) { ended(link) }
            }
        })
    }

    private fun receive(webSocket: WebSocket, link: Link, text: String) {
        val msg = runCatching { JSONObject(text) }.getOrNull() ?: return run { webSocket.close(1000, null) }
        when (msg.optString("type")) {
            "challenge" -> {
                if (pairing.pendingCode(link) != null) pairingOn = webSocket
                val reply = pairing.helloOrPair(link, msg.optString("nonce"), Build.MODEL)
                if (reply == null) webSocket.close(1000, null) else webSocket.send(reply)
            }
            "paired" -> {
                // Unasked-for or mismatched answers could swap this Deck's trust anchor: refuse them.
                val asked = pairingOn === webSocket
                pairingOn = null
                if (!asked || !pairing.savePaired(msg, link)) webSocket.close(1000, null)
            }
            "forgotten" -> {
                pairing.forgotten(link, msg.optString("agentId"))?.let(events::forgotten)
                webSocket.close(1000, null)
            }
            "pages" -> {
                events.pages(text)
                connectedOn = link
                retryMs = 1_000L
                events.status(if (link == Link.USB) "Connected over USB" else "Connected over Wi-Fi", link)
            }
            "result" -> events.result(msg.optString("keyId"), msg.optBoolean("ok"))
            "select" -> msg.optJSONArray("names")?.let { a -> events.select((0 until a.length()).map { a.optString(it) }) }
            "settings" -> events.settings(
                msg.optString("mode").ifEmpty { null },
                if (msg.has("idleMinutes")) msg.optInt("idleMinutes", -1) else null,
                if (msg.has("rotateSeconds")) msg.optInt("rotateSeconds", -1) else null,
                if (msg.opt("clock") is Boolean) msg.getBoolean("clock") else null,
                msg.optString("clockStyle").ifEmpty { null },
                if (msg.opt("music") is Boolean) msg.getBoolean("music") else null,
                msg.optString("clockAt").ifEmpty { null },
                msg.optString("musicAt").ifEmpty { null },
                if (msg.has("clockScale")) msg.optInt("clockScale", -1) else null,
                if (msg.has("musicScale")) msg.optInt("musicScale", -1) else null,
                if (msg.opt("musicControls") is Boolean) msg.getBoolean("musicControls") else null,
            )
            "nowPlaying" -> events.nowPlaying(
                msg.optJSONObject("track")?.let { t ->
                    NowPlaying(
                        app = t.optString("app"),
                        title = t.optString("title"),
                        artist = t.optString("artist"),
                        durationMs = t.optLong("durationMs"),
                        positionMs = t.optLong("positionMs"),
                        playing = t.optBoolean("playing"),
                        shuffle = t.optBoolean("shuffle"),
                        repeat = t.optString("repeat", "off"),
                        id = t.optString("id"),
                    )
                },
                msg.optString("artwork").ifEmpty { null },
            )
            "state" -> msg.optJSONObject("muted")?.let { events.muted(Muted(it.optBoolean("mic"), it.optBoolean("speaker"))) }
            "appUpdate" -> events.appUpdate(msg.optString("version"))
        }
    }

    /** `mediaBegin` / `mediaEnd` from the Agent, on the reader thread (in order with the pieces). */
    private fun receiveMedia(webSocket: WebSocket, text: String) {
        if (socket !== webSocket) return
        val msg = runCatching { JSONObject(text) }.getOrNull() ?: return
        val transfer = msg.optString("transfer")
        when (msg.optString("type")) {
            "mediaBegin" -> {
                val list = msg.optJSONArray("files")
                val files = (0 until (list?.length() ?: 0)).map { i ->
                    val f = list!!.getJSONObject(i)
                    MediaReceiver.Expected(f.optString("ext").lowercase(), f.optLong("size", -1), f.optString("sha256"))
                }
                media.begin(transfer, files)
            }
            "mediaEnd" -> {
                val reply = JSONObject().put("type", "mediaDone").put("transfer", transfer)
                media.end(transfer)
                    .mapCatching { files -> events.mediaReceived(files) }
                    .onSuccess { reply.put("ok", true) }
                    .onFailure { reply.put("ok", false).put("error", it.message ?: "Couldn't save the media.") }
                media.abort() // clears whatever the library didn't take
                webSocket.send(reply.toString())
            }
        }
    }

    private fun ended(link: Link) {
        socket = null
        if (connectedOn != null) {
            // Was working: start over from USB straight away (it may have been unplugged, or plugged in).
            connectedOn = null
            retryMs = 1_000L
            return attempt(Link.USB)
        }
        failed(link)
    }

    private fun failed(link: Link) {
        if (link == Link.USB) return attempt(Link.WIFI)
        // (A Wi-Fi-first attempt that fails falls through to mDNS and then the normal USB-first retry.)
        val agentId = pairing.agentId
        if (agentId == null || !pairing.canTry(Link.WIFI)) return retryLater()
        // The Agent may have a new address; mDNS finds it by its ID.
        val gen = generation
        finder.find(agentId) { host ->
            if (gen != generation) return@find
            if (host != null && host != pairing.host) {
                pairing.host = host
                attempt(Link.WIFI)
            } else {
                retryLater()
            }
        }
    }

    private fun retryLater() {
        events.status("Agent not reachable. Retrying…", null)
        main.postDelayed({ attempt(Link.USB) }, retryMs)
        retryMs = (retryMs * 2).coerceAtMost(30_000L)
    }

    /** Runs [block] on the main thread, unless this socket has since been replaced or the link stopped. */
    private fun onMain(webSocket: WebSocket, block: () -> Unit) {
        main.post { if (running && socket === webSocket) block() }
    }

    companion object {
        /** Keeps the report inside the Agent's 64 KiB message limit (names are ~70 bytes). */
        const val MAX_REPORTED = 800

        /**
         * Trusts exactly one certificate: the Agent's, whose SHA-256 came from the pairing QR or
         * a USB pairing. Anything else, including a missing certificate, fails the connection.
         */
        @SuppressLint("CustomX509TrustManager")
        fun pinned(base: OkHttpClient, fingerprint: String): OkHttpClient {
            val trust = object : X509TrustManager {
                override fun checkServerTrusted(chain: Array<X509Certificate>?, authType: String?) {
                    val leaf = chain?.firstOrNull() ?: throw CertificateException("no certificate")
                    val got = MessageDigest.getInstance("SHA-256").digest(leaf.encoded).toHex()
                    if (!MessageDigest.isEqual(got.toByteArray(), fingerprint.toByteArray())) {
                        throw CertificateException("not the paired Agent")
                    }
                }

                override fun checkClientTrusted(chain: Array<X509Certificate>?, authType: String?) =
                    throw CertificateException("not used")

                override fun getAcceptedIssuers(): Array<X509Certificate> = emptyArray()
            }
            val tls = SSLContext.getInstance("TLS").apply { init(null, arrayOf(trust), null) }
            // The pin above already proves which machine this is; its IP isn't in the certificate.
            @SuppressLint("BadHostnameVerifier")
            val anyHost = javax.net.ssl.HostnameVerifier { _, _ -> true }
            return base.newBuilder().sslSocketFactory(tls.socketFactory, trust).hostnameVerifier(anyHost).build()
        }
    }
}
