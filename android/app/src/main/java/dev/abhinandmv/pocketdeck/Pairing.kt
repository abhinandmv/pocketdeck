package dev.abhinandmv.pocketdeck

import android.content.ContentProvider
import android.content.ContentValues
import android.content.Context
import android.database.Cursor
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

    /**
     * The pairing code and certificate fingerprint of the computer this phone is plugged into. Only
     * [UsbCodeProvider] calls this, which only adb can reach: a computer allowed USB debugging.
     */
    fun setUsbCode(code: String, fingerprint: String): Boolean {
        if (!isHex(code, 32) || !isHex(fingerprint, 64)) return false
        // commit: adb's `content insert` returns, and `am start` follows, before an apply() would land
        return prefs.edit().putString("code-usb", code).putString("usbFingerprint", fingerprint).commit()
    }

    /** A computer this Deck has paired with, for the ⚙ sheet's list. */
    data class Computer(val id: String, val name: String, val active: Boolean)

    /** The active computer first, then the others this Deck keeps a pairing for. */
    fun computers(): List<Computer> {
        val active = agentId?.let { Computer(it, prefs.getString("agentName", null) ?: host ?: it, true) }
        val others = prefs.all.keys.filter { it.startsWith("agent-") }.sorted().mapNotNull { key ->
            val id = key.removePrefix("agent-")
            saved(id)?.let { Computer(id, it.optString("name").ifEmpty { it.optString("host").ifEmpty { id } }, false) }
        }
        return listOfNotNull(active) + others
    }

    /** Makes a kept computer the active one (the ⚙ sheet's list); the Link then connects to it. */
    fun use(agentId: String) = switchTo(agentId)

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
        switchTo(agentId!!) // keeps the computer this Deck was paired with until now
        prefs.edit()
            .putString("agentId", agentId).putString("host", host).putInt("wifiPort", port)
            .putString("fingerprint", fingerprint).putString("code-wifi", code)
            .apply()
        return true
    }

    /** The Agent's answer to a successful pair on [link]. */
    fun savePaired(msg: JSONObject, link: Link): Boolean {
        val token = msg.optString("token")
        val agentId = msg.optString("agentId")
        val fingerprint = msg.optString("fingerprint")
        val port = msg.optInt("wifiPort")
        if (!isHex(token, 64) || !isHex(agentId, 16) || !isHex(fingerprint, 64) || port !in 1..65535) return false
        // The certificate must be the one that came by another way than this socket: over adb for
        // USB, from the QR code for Wi-Fi. Whatever answers on the port can't choose its own.
        val expected = if (link == Link.USB) prefs.getString("usbFingerprint", null) else this.fingerprint.takeIf { agentId == this.agentId }
        if (!accepts(expected, fingerprint)) return false
        // The other computers' pairings are kept, so plugging back into one needs no new pairing.
        switchTo(agentId)
        val name = msg.optString("computer").filter { !it.isISOControl() }.take(60)
        val edit = prefs.edit()
            .putString("deckToken", token).putString("agentId", agentId)
            .putString("fingerprint", fingerprint).putInt("wifiPort", port)
            .putString("agentName", name.ifEmpty { null })
        msg.optString("host").takeIf { isIpv4(it) }?.let { edit.putString("host", it) }
        edit.apply()
        return true
    }

    /** The pairing kept for another computer: token, fingerprint, host, wifiPort, name. */
    private fun saved(agentId: String): JSONObject? =
        prefs.getString("agent-$agentId", null)?.let { runCatching { JSONObject(it) }.getOrNull() }

    /** Makes [agentId] the active computer: the current one's pairing is kept, a kept one comes back. */
    private fun switchTo(agentId: String) {
        val current = this.agentId
        if (current == agentId) return
        val edit = prefs.edit()
        val (token, fingerprint) = token to fingerprint
        if (current != null && token != null && fingerprint != null) {
            val keep = JSONObject().put("token", token).put("fingerprint", fingerprint).put("host", host)
                .put("wifiPort", wifiPort).put("name", prefs.getString("agentName", null))
            edit.putString("agent-$current", keep.toString())
        }
        val s = saved(agentId)
        edit.putString("agentId", agentId).remove("agent-$agentId")
            .putString("deckToken", s?.optString("token")?.ifEmpty { null })
            .putString("fingerprint", s?.optString("fingerprint")?.ifEmpty { null })
            .putString("host", s?.optString("host")?.ifEmpty { null })
            .putInt("wifiPort", s?.optInt("wifiPort") ?: 0)
            .putString("agentName", s?.optString("name")?.ifEmpty { null })
            .apply()
    }

    /** [agentId] is the one in the Agent's challenge. */
    fun helloOrPair(link: Link, nonce: String, name: String, agentId: String): String? {
        val code = takeCode(link)
        val msg = JSONObject().put("deckId", deckId)
        return if (code != null) {
            msg.put("type", "pair").put("code", code).put("name", name).toString()
        } else {
            // Plugged back into another computer this Deck paired with: answer with that pairing.
            if (link == Link.USB && agentId != this.agentId && saved(agentId) != null) switchTo(agentId)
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

        /** [expected]: the fingerprint that came over adb or in the QR code; none means don't trust. */
        fun accepts(expected: String?, fingerprint: String) = expected != null && expected == fingerprint

        fun isHex(s: String?, length: Int) = s != null && s.length == length && s.all { it in '0'..'9' || it in 'a'..'f' }

        fun isIpv4(s: String?): Boolean {
            val parts = s?.split('.') ?: return false
            return parts.size == 4 && parts.all { p -> p.length in 1..3 && p.all(Char::isDigit) && p.toInt() <= 255 }
        }
    }
}

fun ByteArray.toHex() = joinToString("") { "%02x".format(it) }

/**
 * Takes the USB pairing code and the computer's certificate fingerprint from adb:
 * `adb shell content insert --uri content://dev.abhinandmv.pocketdeck.usb/code --bind code:s:<hex> --bind fp:s:<hex>`.
 * The manifest guards it with android.permission.DUMP, which the adb shell holds and no installed app can get,
 * so another app on the phone can't hand this Deck a computer to trust. (Same approach as PhoneBox's UsbKeyProvider.)
 */
class UsbCodeProvider : ContentProvider() {
    override fun onCreate(): Boolean = true

    override fun insert(uri: Uri, values: ContentValues?): Uri? {
        val ctx = context ?: return null
        if (uri.path != "/code") return null
        val ok = Pairing(ctx).setUsbCode(values?.getAsString("code") ?: return null, values.getAsString("fp") ?: return null)
        return uri.takeIf { ok }
    }

    override fun query(uri: Uri, projection: Array<out String>?, selection: String?, selectionArgs: Array<out String>?, sortOrder: String?): Cursor? = null
    override fun getType(uri: Uri): String? = null
    override fun update(uri: Uri, values: ContentValues?, selection: String?, selectionArgs: Array<out String>?) = 0
    override fun delete(uri: Uri, selection: String?, selectionArgs: Array<out String>?) = 0
}
