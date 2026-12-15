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
        Link.WIFI -> wifiTarget() != null && (token != null || pendingCode(Link.WIFI) != null)
    }

    data class WifiTarget(val host: String, val port: Int, val fingerprint: String)

    /** Where Wi-Fi connects: a scanned QR code's computer while its code waits, otherwise the active one. */
    fun wifiTarget(): WifiTarget? {
        val qr = pendingCode(Link.WIFI) != null
        val host = if (qr) prefs.getString("qr-host", null) else host
        val port = if (qr) prefs.getInt("qr-wifiPort", 0) else wifiPort
        val fingerprint = if (qr) prefs.getString("qr-fingerprint", null) else fingerprint
        return if (host != null && port > 0 && fingerprint != null) WifiTarget(host, port, fingerprint) else null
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

    /** Drops a kept computer's pairing (the ⚙ sheet's Forget). The one in use isn't kept under "agent-", so it stays. */
    fun forget(agentId: String) = prefs.edit().remove("agent-$agentId").apply()

    /**
     * The computer in use says it forgot this Deck (#44): its pairing goes, so the ⚙ sheet stops offering it.
     * Believed only from that computer: over Wi-Fi the socket is pinned to its certificate (unless a QR code's
     * computer is being tried); over USB, only when adb delivered its fingerprint, i.e. the cable is in it.
     * Returns the ID dropped, or null if not believed.
     */
    fun forgotten(link: Link, agentId: String): String? {
        val active = this.agentId ?: return null
        val believed = believesForgotten(link, active, agentId, prefs.getString("usbFingerprint", null), pendingCode(Link.WIFI) != null)
        if (!believed) return null
        prefs.edit().remove("agentId").remove("deckToken").remove("fingerprint").remove("host").remove("wifiPort")
            .remove("agentName").apply()
        return active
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
        // Set aside until the pairing succeeds (savePaired): a bad or expired code leaves the active computer alone.
        prefs.edit()
            .putString("qr-agentId", agentId).putString("qr-host", host).putInt("qr-wifiPort", port)
            .putString("qr-fingerprint", fingerprint).putString("code-wifi", code)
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
        val expected = if (link == Link.USB) prefs.getString("usbFingerprint", null)
        else prefs.getString("qr-fingerprint", null).takeIf { agentId == prefs.getString("qr-agentId", null) }
        if (!accepts(expected, fingerprint)) return false
        val qrHost = prefs.getString("qr-host", null).takeIf { link == Link.WIFI }
        // The other computers' pairings are kept, so plugging back into one needs no new pairing.
        switchTo(agentId)
        val name = msg.optString("computer").filter { !it.isISOControl() }.take(60)
        val edit = prefs.edit()
            .putString("deckToken", token).putString("agentId", agentId)
            .putString("fingerprint", fingerprint).putInt("wifiPort", port)
            .putString("agentName", name.ifEmpty { null })
        (msg.optString("host").takeIf { isIpv4(it) } ?: qrHost)?.let { edit.putString("host", it) }
        if (link == Link.WIFI) edit.remove("qr-agentId").remove("qr-host").remove("qr-wifiPort").remove("qr-fingerprint")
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

    /**
     * Never switches computers on what the other end says: over USB it can't prove who it is, and with no
     * cable in, any app on the phone can answer on the USB port. Plugging in switches instead: the computer
     * sends a fresh code over adb each time, and [savePaired] checks it against the adb-delivered fingerprint.
     */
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

        /** See [forgotten]. An agent ID is the first 16 characters of its certificate's fingerprint. */
        fun believesForgotten(link: Link, active: String, claimed: String, usbFingerprint: String?, qrPending: Boolean) =
            claimed == active && when (link) {
                Link.WIFI -> !qrPending
                Link.USB -> usbFingerprint?.startsWith(active) == true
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
 * so another app on the phone can't hand this Deck a computer to trust.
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
