package dev.xiaoxinlin.wifiassistant

import android.content.Context
import android.location.LocationManager
import android.net.wifi.ScanResult
import android.net.wifi.WifiConfiguration
import android.net.wifi.WifiInfo
import android.net.wifi.WifiManager
import android.net.wifi.WifiNetworkSuggestion
import android.os.Build
import android.provider.Settings

/**
 * What the system's Wi-Fi service will say, read here and put into plain maps
 * in the words the whole app uses. Android hands the facts out only to an app
 * that holds the location permission with location services switched on;
 * callers check [locationGranted] and [locationEnabled] first.
 */
class WifiFacts(context: Context) {
    private val wifi: WifiManager? =
        context.applicationContext.getSystemService(WifiManager::class.java)

    /** The security of a network, named the way the Windows side names it. */
    class Security(val auth: String, val cipher: String)

    fun enabled(): Boolean = wifi?.isWifiEnabled == true

    fun locationGranted(context: Context): Boolean =
        context.checkSelfPermission(android.Manifest.permission.ACCESS_FINE_LOCATION) ==
            android.content.pm.PackageManager.PERMISSION_GRANTED

    /** Whether the system's location switch is on; without it no Wi-Fi fact is given. */
    fun locationEnabled(context: Context): Boolean {
        val manager = context.getSystemService(LocationManager::class.java) ?: return true
        return if (Build.VERSION.SDK_INT >= 28) {
            manager.isLocationEnabled
        } else {
            Settings.Secure.getInt(
                context.contentResolver,
                Settings.Secure.LOCATION_MODE,
                Settings.Secure.LOCATION_MODE_OFF,
            ) != Settings.Secure.LOCATION_MODE_OFF
        }
    }

    /** The link as it is right now; null when the adapter is on no network. */
    @Suppress("DEPRECATION")
    fun link(): Map<String, Any?>? {
        val info: WifiInfo = wifi?.connectionInfo ?: return null
        val ssid = info.getSSID().orEmpty().removeSurrounding("\"")
        if (ssid.isEmpty() || ssid == "<unknown ssid>") return null
        val link = info.linkSpeed
        val rx = if (Build.VERSION.SDK_INT >= 29) info.rxLinkSpeedMbps else link
        val tx = if (Build.VERSION.SDK_INT >= 29) info.txLinkSpeedMbps else link
        return mapOf(
            "ssid" to ssid,
            "bssid" to info.getBSSID().orEmpty().removeSurrounding("\""),
            "rssi" to info.rssi,
            "frequencyMhz" to info.frequency,
            "rxMbps" to maxOf(rx, 0),
            "txMbps" to maxOf(tx, 0),
        )
    }

    /** The link plus what the last scan learned about its security. */
    @Suppress("DEPRECATION")
    fun connection(): Map<String, Any?>? {
        val now = link() ?: return null
        val bssid = now["bssid"] as? String ?: ""
        val seen = scanResults().firstOrNull { it.BSSID.equals(bssid, ignoreCase = true) }
        val security = securityOf(seen?.capabilities.orEmpty())
        return now + mapOf(
            "auth" to security.auth,
            "cipher" to security.cipher,
            "standard" to standardOf(seen),
        )
    }

    /** Whether the adapter is on the network named `ssid` now. */
    @Suppress("DEPRECATION")
    fun onNetwork(ssid: String): Boolean {
        val now = wifi?.connectionInfo?.getSSID().orEmpty().removeSurrounding("\"")
        return now == ssid
    }

    /** Asks the system to look for access points. False when it refused: it
     * limits apps to a few scans every two minutes. */
    @Suppress("DEPRECATION")
    fun startScan(): Boolean = try {
        wifi?.startScan() == true
    } catch (e: SecurityException) {
        false
    }

    /** What the last scan, by this app or any other, found. */
    @Suppress("DEPRECATION")
    fun scanResults(): List<ScanResult> = try {
        wifi?.scanResults.orEmpty()
    } catch (e: SecurityException) {
        emptyList()
    }

    /** One access point of the scan, in the shape the Dart side reads. */
    @Suppress("DEPRECATION")
    fun networkOf(result: ScanResult): Map<String, Any?> {
        val security = securityOf(result.capabilities.orEmpty())
        return mapOf(
            "ssid" to result.SSID.orEmpty(),
            "bssid" to result.BSSID.orEmpty(),
            "rssi" to result.level,
            "frequencyMhz" to result.frequency,
            "standard" to standardOf(result),
            "auth" to security.auth,
            "cipher" to security.cipher,
        )
    }

    /** The networks the system remembers, without their keys: Android keeps
     * those to itself. Empty on systems that no longer show the list to apps. */
    @Suppress("DEPRECATION")
    fun savedNetworks(): List<Map<String, Any?>> {
        val saved = try {
            wifi?.configuredNetworks.orEmpty()
        } catch (e: Exception) {
            emptyList()
        }
        return saved
            .filter { it.SSID.isNotBlank() }
            .distinctBy { it.SSID }
            .map { config ->
                val keys = config.allowedKeyManagement
                val (auth, open) = when {
                    keys.get(WifiConfiguration.KeyMgmt.WPA2_PSK) -> "WPA2-Personal" to false
                    keys.get(WifiConfiguration.KeyMgmt.WPA_PSK) -> "WPA-Personal" to false
                    keys.get(KEY_SAE) -> "WPA3-Personal" to false
                    keys.get(KEY_SUITE_B) -> "WPA3-Enterprise" to false
                    keys.get(WifiConfiguration.KeyMgmt.IEEE8021X) -> "WPA2-Enterprise" to false
                    keys.get(WifiConfiguration.KeyMgmt.WPA_EAP) -> "WPA-Enterprise" to false
                    keys.get(KEY_OWE) -> OWE to false
                    else -> "开放" to true
                }
                mapOf(
                    "ssid" to config.SSID.removeSurrounding("\""),
                    "auth" to auth,
                    "open" to open,
                    "hidden" to config.hiddenSSID,
                )
            }
    }

    /**
     * Asks the system to join a network. Returns null when it took the request,
     * or the code of a refusal: `invalid` (it will not take such a network),
     * `disallowed` (the user turned this app off as a network suggester) or
     * `refused` (anything else).
     *
     * Up to Android 9 the key is saved the way the Settings app saves it and
     * the adapter is switched over. From Android 10 on this app (which
     * targets that version, as every build must that reads the neighbours'
     * addresses) may only suggest the network: the system connects by
     * itself, after the user has allowed the app to do so once.
     */
    @Suppress("DEPRECATION")
    fun join(ssid: String, password: String, hidden: Boolean): String? {
        val manager = wifi ?: return "refused"
        return try {
            if (Build.VERSION.SDK_INT >= 29) {
                val suggestion = WifiNetworkSuggestion.Builder().setSsid(ssid)
                if (password.isNotEmpty()) suggestion.setWpa2Passphrase(password)
                suggestion.setIsHiddenSsid(hidden)
                val list = listOf(suggestion.build())
                var status = manager.addNetworkSuggestions(list)
                if (status == WifiManager.STATUS_NETWORK_SUGGESTIONS_ERROR_ADD_DUPLICATE) {
                    // Suggested before; asking again re-offers the notification.
                    manager.removeNetworkSuggestions(list)
                    status = manager.addNetworkSuggestions(list)
                }
                when (status) {
                    WifiManager.STATUS_NETWORK_SUGGESTIONS_SUCCESS -> null
                    WifiManager.STATUS_NETWORK_SUGGESTIONS_ERROR_APP_DISALLOWED -> "disallowed"
                    else -> "invalid"
                }
            } else {
                val config = WifiConfiguration()
                config.SSID = "\"$ssid\""
                config.hiddenSSID = hidden
                if (password.isEmpty()) {
                    config.allowedKeyManagement.set(WifiConfiguration.KeyMgmt.NONE)
                } else {
                    config.preSharedKey = "\"$password\""
                    config.allowedKeyManagement.set(WifiConfiguration.KeyMgmt.WPA2_PSK)
                }
                val id = manager.addNetwork(config)
                if (id < 0) {
                    "refused"
                } else {
                    manager.enableNetwork(id, true)
                    null
                }
            }
        } catch (e: IllegalArgumentException) {
            "invalid"
        } catch (e: SecurityException) {
            "refused"
        } catch (e: IllegalStateException) {
            "refused"
        }
    }

    /** The security a scan result's `capabilities` string describes. */
    fun securityOf(capabilities: String): Security {
        // The separator between the pieces changed from "_" to "-" along the way.
        val caps = capabilities.replace('_', '-')
        return when {
            caps.contains("EAP") -> {
                if (caps.contains("SUITE-B-192")) {
                    Security("WPA3-Enterprise", "AES-256")
                } else {
                    Security("WPA2-Enterprise", cipherOf(caps))
                }
            }
            caps.contains("FT/SAE") || (caps.contains("SAE") && !caps.contains("PSK")) ->
                Security("WPA3-Personal", cipherOf(caps))
            // A transition-mode access point takes open clients and upgraded ones alike.
            caps.contains("OWE_TRANSITION") -> Security("开放", "无")
            caps.contains("OWE") -> Security(OWE, cipherOf(caps))
            caps.contains("FT/PSK") || caps.contains("PSK") -> Security("WPA2-Personal", cipherOf(caps))
            caps.contains("WEP") -> Security("WEP", "WEP")
            else -> Security("开放", "无")
        }
    }

    private fun cipherOf(caps: String): String = when {
        caps.contains("GCMP-256") -> "GCMP-256"
        caps.contains("CCMP-256") -> "AES-256"
        caps.contains("GCMP") -> "GCMP"
        caps.contains("CCMP") -> "AES"
        caps.contains("TKIP") -> "TKIP"
        else -> ""
    }

    /** The generation a scan result says its network is; 0 when it does not say. */
    private fun standardOf(result: ScanResult?): Int =
        if (Build.VERSION.SDK_INT >= 23 && result != null) result.wifiStandard else 0

    companion object {
        const val OWE = "增强开放 (OWE)"

        // Key management bits with no public constant below API 29.
        private const val KEY_OWE = 6
        private const val KEY_SUITE_B = 7
        private const val KEY_SAE = 8
    }
}
