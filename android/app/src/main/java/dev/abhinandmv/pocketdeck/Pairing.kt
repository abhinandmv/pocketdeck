package dev.abhinandmv.pocketdeck

import android.content.Context
import android.net.Uri
import org.json.JSONObject
import java.util.UUID
import javax.crypto.Mac
import javax.crypto.spec.SecretKeySpec

enum class Link(val label: String) { USB("usb"), WIFI("wifi") }

/** What this Deck knows about its Agent, saved across restarts. See docs/protocol.md. */
class Pairing(context: Context) {
    private val prefs = context.getSharedPreferences("deck", Context.MODE_PRIVATE)

    val deckId: String
        get() = prefs.getString("deckId", null)
            ?: UUID.randomUUID().toString().also { prefs.edit().putString("deckId", it).apply() }
    val token: String? get() = prefs.getString("deckToken", null)
    val agentId: String? get() = prefs.getString("agentId", null)
    val fingerprint: String? get() = prefs.getString("fingerprint", null)
    var host: String?
        get() = prefs.getString("host", null)
        set(value) = prefs.edit().putString("host", value).apply()
    val wifiPort: Int get() = prefs.getInt("wifiPort", 0)

    fun pendingCode(link: Link): String? = prefs.getString("code-${link.label}", null)

    /** Codes are single-use, so one is dropped as soon as it is sent. The token stays until a pairing succeeds. */
    fun takeCode(link: Link): String? = pendingCode(link)?.also { prefs.edit().remove("code-${link.label}").apply() }

    fun canTry(link: Link): Boolean = when (link) {
        Link.USB -> token != null || pendingCode(Link.USB) != null
        Link.WIFI -> fingerprint != null && host != null && wifiPort > 0 && (token != null || pendingCode(Link.WIFI) != null)
    }

    /** A code the Agent sent over adb when the phone was plugged in. */
    fun setUsbCode(code: String): Boolean {
        if (!isHex(code, 32)) return false
        prefs.edit().putString("code-usb", code).apply()
        return true
    }

    /** Reads a pairing QR code. It comes from a camera, so every field is checked. */
    fun setFromQr(text: String): Boolean {
        val uri = runCatching { Uri.parse(text) }.getOrNull() ?: return false
        if (uri.scheme != "pocketdeck" || uri.host != "pair" || uri.getQueryParameter("v") != "1") return false
        val agentId = uri.getQueryParameter("a")
        val host = uri.getQueryParameter("h")
        val port = uri.getQueryParameter("p")?.toIntOrNull()
        val fingerprint = uri.getQueryParameter("f")
        val code = uri.getQueryParameter("c")
        if (!isHex(agentId, 16) || !isIpv4(host) || port == null || port !in 1..65535 ||
            !isHex(fingerprint, 64) || !isHex(code, 32)
        ) return false
        prefs.edit()
            .putString("agentId", agentId).putString("host", host).putInt("wifiPort", port)
            .putString("fingerprint", fingerprint).putString("code-wifi", code)
            .apply()
        return true
    }

    /** The Agent's answer to a successful pair. */
    fun savePaired(msg: JSONObject): Boolean {
        val token = msg.optString("token")
        val agentId = msg.optString("agentId")
        val fingerprint = msg.optString("fingerprint")
        val port = msg.optInt("wifiPort")
        if (!isHex(token, 64) || !isHex(agentId, 16) || !isHex(fingerprint, 64) || port !in 1..65535) return false
        // Only a QR scan (which carries the new fingerprint) can move this Deck to another computer;
        // over USB, whatever answers on the local port can't replace the pinned certificate.
        if (this.fingerprint.let { it != null && it != fingerprint }) return false
        val edit = prefs.edit()
            .putString("deckToken", token).putString("agentId", agentId)
            .putString("fingerprint", fingerprint).putInt("wifiPort", port)
        msg.optString("host").takeIf { isIpv4(it) }?.let { edit.putString("host", it) }
        edit.apply()
        return true
    }

    fun helloOrPair(link: Link, nonce: String, name: String): String? {
        val code = takeCode(link)
        val msg = JSONObject().put("deckId", deckId)
        return if (code != null) {
            msg.put("type", "pair").put("code", code).put("name", name).toString()
        } else {
            val token = token ?: return null
            msg.put("type", "hello").put("proof", proof(token, link, nonce)).toString()
        }
    }

    companion object {
        /** Must match proof_message in the Agent (agent.rs). The Link is signed so a proof can't be replayed on the other one. */
        fun proof(token: String, link: Link, nonce: String): String {
            val mac = Mac.getInstance("HmacSHA256")
            mac.init(SecretKeySpec(token.toByteArray(), "HmacSHA256"))
            return mac.doFinal("pocketdeck/1|${link.label}|$nonce".toByteArray()).toHex()
        }

        fun isHex(s: String?, length: Int) = s != null && s.length == length && s.all { it in '0'..'9' || it in 'a'..'f' }

        fun isIpv4(s: String?): Boolean {
            val parts = s?.split('.') ?: return false
            return parts.size == 4 && parts.all { p -> p.length in 1..3 && p.all(Char::isDigit) && p.toInt() <= 255 }
        }
    }
}

fun ByteArray.toHex() = joinToString("") { "%02x".format(it) }
