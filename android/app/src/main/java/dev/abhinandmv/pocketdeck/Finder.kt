package dev.abhinandmv.pocketdeck

import android.content.Context
import android.net.nsd.NsdManager
import android.net.nsd.NsdServiceInfo
import android.os.Handler
import android.os.Looper

/** Looks up the paired Agent's current address with mDNS, for when its IP has changed. */
class Finder(context: Context) {
    private val nsd = context.getSystemService(NsdManager::class.java)
    private val main = Handler(Looper.getMainLooper())
    private var listener: NsdManager.DiscoveryListener? = null

    /** Calls [done] once, on the main thread, with the address or null after a few seconds. */
    fun find(agentId: String, done: (String?) -> Unit) {
        stop()
        var finished = false
        fun finish(host: String?) = main.post {
            if (!finished) {
                finished = true
                stop()
                done(host)
            }
        }
        val discovery = object : NsdManager.DiscoveryListener {
            override fun onServiceFound(info: NsdServiceInfo) {
                if (info.serviceName != "PocketDeck-$agentId") return
                @Suppress("DEPRECATION") // replacements need API 34; minSdk is 24
                nsd.resolveService(info, object : NsdManager.ResolveListener {
                    override fun onServiceResolved(resolved: NsdServiceInfo) {
                        @Suppress("DEPRECATION")
                        finish(resolved.host?.hostAddress?.takeIf { Pairing.isIpv4(it) })
                    }

                    override fun onResolveFailed(info: NsdServiceInfo, error: Int) {}
                })
            }

            override fun onStartDiscoveryFailed(type: String, error: Int) {
                finish(null)
            }

            override fun onDiscoveryStarted(type: String) {}
            override fun onDiscoveryStopped(type: String) {}
            override fun onServiceLost(info: NsdServiceInfo) {}
            override fun onStopDiscoveryFailed(type: String, error: Int) {}
        }
        listener = discovery
        nsd.discoverServices("_pocketdeck._tcp", NsdManager.PROTOCOL_DNS_SD, discovery)
        main.postDelayed({ finish(null) }, 4_000)
    }

    fun stop() {
        listener?.let { l -> runCatching { nsd.stopServiceDiscovery(l) }.onFailure { /* already stopped */ } }
        listener = null
    }
}
