package dev.xiaoxinlin.wifiassistant

import android.Manifest
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.net.ConnectivityManager
import android.net.Network
import android.net.Uri
import android.net.wifi.WifiManager
import android.os.Build
import android.os.Environment
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import android.os.SystemClock
import android.provider.OpenableColumns
import android.provider.Settings
import android.webkit.MimeTypeMap
import io.flutter.embedding.engine.FlutterEngine
import io.flutter.plugin.common.EventChannel
import io.flutter.plugin.common.MethodCall
import io.flutter.plugin.common.MethodChannel
import java.io.File
import java.util.concurrent.Executors

/**
 * The Android side of the app: what the core cannot do here. The Dart side
 * calls `wifi_assistant/platform`; the signal of the current network comes
 * on `wifi_assistant/signal`, and a change of the active network on
 * `wifi_assistant/network`.
 *
 * Every call arrives on the main thread and is answered on it.
 */
class PlatformPlugin(private val activity: MainActivity) : MethodChannel.MethodCallHandler {
    private val context: Context get() = activity.applicationContext
    private val facts = WifiFacts(context)
    private val notifications = Notifications(context)
    private val main = Handler(Looper.getMainLooper())
    private val worker = Executors.newSingleThreadExecutor()

    private var signalSink: EventChannel.EventSink? = null
    private var networkSink: EventChannel.EventSink? = null
    private var watchingNetworks = false
    private var multicast: WifiManager.MulticastLock? = null

    private var scanResult: MethodChannel.Result? = null
    private var scanFresh = false

    /** A refusal to answer, with the code the Dart side tells the user about. */
    private class Failure(val code: String, message: String) : Exception(message)

    fun attach(engine: FlutterEngine) {
        val messenger = engine.dartExecutor.binaryMessenger
        MethodChannel(messenger, METHODS).setMethodCallHandler(this)
        EventChannel(messenger, SIGNAL).setStreamHandler(object : EventChannel.StreamHandler {
            override fun onListen(arguments: Any?, events: EventChannel.EventSink) {
                signalSink = events
                events.success(sample())
                main.postDelayed(tick, SECOND)
            }

            override fun onCancel(arguments: Any?) {
                main.removeCallbacks(tick)
                signalSink = null
            }
        })
        EventChannel(messenger, NETWORK).setStreamHandler(object : EventChannel.StreamHandler {
            override fun onListen(arguments: Any?, events: EventChannel.EventSink) {
                networkSink = events
                watchNetworks()
            }

            override fun onCancel(arguments: Any?) {
                networkSink = null
            }
        })
        clearOldPicks()
        holdMulticast()
    }

    fun detach() {
        signalSink = null
        networkSink = null
        main.removeCallbacks(tick)
        main.removeCallbacks(scanDone)
        stopWatchingNetworks()
        multicast?.let { if (it.isHeld) it.release() }
        multicast = null
        worker.shutdown()
    }

    override fun onMethodCall(call: MethodCall, result: MethodChannel.Result) {
        try {
            when (call.method) {
                "ping" -> result.success(true)
                "permissions" -> result.success(permissions())
                "requestPermissions" -> requestPermissions(result)
                "openAppSettings" -> result.success(activity.openAppSettings())
                "connection" -> {
                    checkReady()
                    result.success(facts.connection())
                }
                "scan" -> scan(result)
                "savedNetworks" -> {
                    if (!facts.enabled()) throw Failure("off", "Wi-Fi 没有打开")
                    result.success(facts.savedNetworks())
                }
                "join" -> join(
                    call.argument<String>("ssid").orEmpty(),
                    call.argument<String>("password").orEmpty(),
                    call.argument<Boolean>("hidden") == true,
                    result,
                )
                "dnsServers" -> result.success(dnsServers())
                "pickImage" -> activity.pickImage { uri ->
                    copied(listOfNotNull(uri)) { paths -> result.success(paths.firstOrNull()) }
                }
                "pickFiles" -> activity.pickFiles { uris ->
                    copied(uris) { paths -> result.success(paths) }
                }
                "downloadsDirectory" -> result.success(downloadsDirectory())
                "notify" -> {
                    notifications.alert(
                        call.argument<String>("title").orEmpty(),
                        call.argument<String>("body").orEmpty(),
                    )
                    result.success(null)
                }
                "startWatch" -> {
                    WatchService.start(context)
                    result.success(null)
                }
                "stopWatch" -> {
                    WatchService.stop(context)
                    result.success(null)
                }
                "moveToBackground" -> {
                    activity.moveTaskToBack(true)
                    result.success(true)
                }
                "batteryIgnored" -> result.success(batteryIgnored())
                "requestIgnoreBatteryOptimizations" -> result.success(requestIgnoreBattery())
                else -> result.notImplemented()
            }
        } catch (e: Failure) {
            result.error(e.code, e.message, null)
        }
    }

    // ---- Wi-Fi ----

    /** Throws [Failure] when the system would hand out nothing. */
    private fun checkReady() {
        if (!facts.enabled()) throw Failure("off", "Wi-Fi 没有打开")
        if (!facts.locationGranted(context)) {
            throw Failure("permission", "需要定位权限：安卓只向有定位权限的应用提供 WiFi 信息")
        }
        if (!facts.locationEnabled(context)) {
            throw Failure("locationOff", "定位服务没有打开：安卓只在定位服务开启时提供 WiFi 信息")
        }
    }

    private fun scan(result: MethodChannel.Result) {
        checkReady()
        if (scanResult != null) throw Failure("busy", "上一次扫描还没有结束")
        scanResult = result
        scanFresh = false
        context.registerReceiver(scanArrived, IntentFilter(WifiManager.SCAN_RESULTS_AVAILABLE_ACTION))
        // False when this app asked too often; the results of somebody else's
        // scan may still arrive, and the last ones are there either way.
        facts.startScan()
        main.postDelayed(scanDone, SCAN_WAIT)
    }

    private val scanArrived = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            if (intent.action != WifiManager.SCAN_RESULTS_AVAILABLE_ACTION) return
            scanFresh = intent.getBooleanExtra(WifiManager.EXTRA_RESULTS_UPDATED, false)
            finishScan()
        }
    }

    private val scanDone = Runnable { finishScan() }

    private fun finishScan() {
        val result = scanResult ?: return
        scanResult = null
        main.removeCallbacks(scanDone)
        try {
            context.unregisterReceiver(scanArrived)
        } catch (e: IllegalArgumentException) {
            // It was already taken off.
        }
        val networks: List<Map<String, Any?>> = facts.scanResults().map(facts::networkOf)
        result.success(mapOf("networks" to networks, "fresh" to scanFresh))
    }

    /**
     * Asks the system to join, then waits for the adapter to be on the
     * network. Up to Android 10 the switch follows at once. From Android 11
     * on the system connects on its own terms: at once when the user has
     * already allowed this app to connect, otherwise after a tap on the
     * notification it puts up, so the wait is short there and ends with
     * `suggested` when nothing switched.
     */
    private fun join(ssid: String, password: String, hidden: Boolean, result: MethodChannel.Result) {
        checkReady()
        when (val refused = facts.join(ssid, password, hidden)) {
            "invalid" -> throw Failure("invalid", "系统不接受这个网络：请检查名字和密码的格式")
            "disallowed" -> throw Failure(
                "disallowed",
                "你禁止了 WiFi 助手连接网络：请在系统的 WiFi 设置里重新允许",
            )
            null -> Unit
            else -> throw Failure(
                "refused",
                "系统不允许应用直接连接，请在系统的 WiFi 设置里手动连接",
            )
        }
        val suggested = Build.VERSION.SDK_INT >= 30
        worker.execute {
            val wait = if (suggested) SHORT_WAIT else JOIN_WAIT
            val deadline = SystemClock.elapsedRealtime() + wait
            var reached = false
            while (!reached && SystemClock.elapsedRealtime() < deadline) {
                reached = facts.onNetwork(ssid)
                if (!reached) SystemClock.sleep(400)
            }
            main.post {
                if (reached) {
                    result.success(facts.connection())
                } else if (suggested) {
                    result.error("suggested", "已交给系统：请在通知栏允许 WiFi 助手连接网络，系统会自动连接「$ssid」", null)
                } else {
                    result.error("timeout", "15 秒内没有连上：请确认密码正确、信号可用", null)
                }
            }
        }
    }

    private fun sample(): Map<String, Any?> {
        val now = System.currentTimeMillis()
        val link = if (
            facts.enabled() && facts.locationGranted(context) && facts.locationEnabled(context)
        ) {
            facts.link()
        } else {
            null
        }
        return if (link == null) {
            mapOf("atMs" to now, "connected" to false)
        } else {
            link + mapOf("atMs" to now, "connected" to true)
        }
    }

    private val tick = object : Runnable {
        override fun run() {
            val sink = signalSink ?: return
            sink.success(sample())
            main.postDelayed(this, SECOND)
        }
    }

    private val networkChanges = object : ConnectivityManager.NetworkCallback() {
        override fun onAvailable(network: Network) = networkChanged()

        override fun onLost(network: Network) = networkChanged()
    }

    private fun networkChanged() {
        main.post { networkSink?.success(true) }
    }

    private fun watchNetworks() {
        if (watchingNetworks) return
        val manager = context.getSystemService(ConnectivityManager::class.java) ?: return
        try {
            manager.registerDefaultNetworkCallback(networkChanges)
            watchingNetworks = true
        } catch (e: SecurityException) {
            // Without ACCESS_NETWORK_STATE nothing can be watched; the Dart
            // side refreshes on its own when the app comes back.
        }
    }

    private fun stopWatchingNetworks() {
        if (!watchingNetworks) return
        watchingNetworks = false
        context.getSystemService(ConnectivityManager::class.java)
            ?.unregisterNetworkCallback(networkChanges)
    }

    private fun dnsServers(): List<String> {
        val manager = context.getSystemService(ConnectivityManager::class.java) ?: return emptyList()
        val link = manager.getLinkProperties(manager.activeNetwork) ?: return emptyList()
        // Link-local addresses carry the interface after a "%"; the core wants the address.
        return link.dnsServers.mapNotNull { it.hostAddress?.substringBefore('%') }
    }

    /** Without this the Wi-Fi stack drops every multicast datagram, so no
     * mDNS name would ever be heard. Held for as long as the app is open. */
    private fun holdMulticast() {
        val manager = context.getSystemService(WifiManager::class.java) ?: return
        val lock = manager.createMulticastLock("wifi-assistant:names")
        lock.setReferenceCounted(false)
        try {
            lock.acquire()
            multicast = lock
        } catch (e: SecurityException) {
            // Without CHANGE_WIFI_MULTICAST_STATE there is nothing to hold.
        }
    }

    // ---- Permissions ----

    private fun permissions(): Map<String, Any> = mapOf(
        "location" to stateOf(Manifest.permission.ACCESS_FINE_LOCATION),
        "notifications" to if (Build.VERSION.SDK_INT < 33) {
            "granted"
        } else {
            stateOf(Manifest.permission.POST_NOTIFICATIONS)
        },
    )

    /** `granted`, `notAsked`, `denied` (asked, may ask again) or `neverAsk`. */
    private fun stateOf(permission: String): String {
        if (context.checkSelfPermission(permission) == PackageManager.PERMISSION_GRANTED) return "granted"
        if (!asked.getBoolean(permission, false)) return "notAsked"
        val again = activity.shouldShowRequestPermissionRationale(permission)
        return if (again) "denied" else "neverAsk"
    }

    private fun requestPermissions(result: MethodChannel.Result) {
        val location = listOf(
            Manifest.permission.ACCESS_FINE_LOCATION,
            Manifest.permission.ACCESS_COARSE_LOCATION,
        ).filter { context.checkSelfPermission(it) != PackageManager.PERMISSION_GRANTED }
        val notifications = listOf(Manifest.permission.POST_NOTIFICATIONS).filter {
            Build.VERSION.SDK_INT >= 33 &&
                context.checkSelfPermission(it) != PackageManager.PERMISSION_GRANTED
        }
        val wanted = location + notifications
        if (wanted.isEmpty()) return result.success(permissions())
        asked.edit().apply {
            wanted.forEach { putBoolean(it, true) }
        }.apply()
        activity.requestPermissions(wanted) { result.success(permissions()) }
    }

    private val asked by lazy { context.getSharedPreferences("platform", Context.MODE_PRIVATE) }

    // ---- Files ----

    /** Copies what a picker handed over into the app's cache, where the core
     * can read it by name, and calls `done` on the main thread. */
    private fun copied(uris: List<Uri>, done: (List<String>) -> Unit) {
        worker.execute {
            val paths = uris.mapNotNull { copyToCache(it) }
            main.post { done(paths) }
        }
    }

    private fun picksFolder(): File = File(context.cacheDir, "picked")

    /** Copies `uri`'s content into the cache; null when it could not be read. */
    private fun copyToCache(uri: Uri): String? = try {
        val target = File(picksFolder(), "${System.currentTimeMillis()}-${nameOf(uri)}")
        context.contentResolver.openInputStream(uri)?.use { input ->
            target.outputStream().use { input.copyTo(it) }
        }
        if (target.isFile) target.absolutePath else null
    } catch (e: Exception) {
        null
    }

    /** The name the picker shows for what it handed over, with nothing in it
     * that could climb out of the folder. */
    private fun nameOf(uri: Uri): String {
        val shown = try {
            context.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)
                ?.use { cursor -> if (cursor.moveToFirst()) cursor.getString(0) else null }
        } catch (e: Exception) {
            null
        }
        val type = context.contentResolver.getType(uri)
        val extension = type?.let { MimeTypeMap.getSingleton().getExtensionFromMimeType(it) }
        val name = shown
            ?.substringAfterLast('/')
            ?.substringAfterLast('\\')
            ?.take(120)
            ?.takeIf { it.isNotBlank() }
        if (name != null) {
            return if (extension != null && !name.contains('.')) "$name.$extension" else name
        }
        return listOfNotNull("picked", extension).joinToString(".")
    }

    /** Picks of an earlier run are of no use to anyone. */
    private fun clearOldPicks() {
        picksFolder().deleteRecursively()
    }

    private fun downloadsDirectory(): String {
        val folder = context.getExternalFilesDir(Environment.DIRECTORY_DOWNLOADS)
            ?: File(context.filesDir, "downloads")
        return folder.absolutePath
    }

    // ---- Power and the background ----

    private fun batteryIgnored(): Boolean =
        context.getSystemService(PowerManager::class.java)
            ?.isIgnoringBatteryOptimizations(context.packageName) == true

    private fun requestIgnoreBattery(): Boolean = try {
        val page = Uri.parse("package:${context.packageName}")
        activity.startActivity(Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, page))
        true
    } catch (e: Exception) {
        false
    }

    companion object {
        private const val METHODS = "wifi_assistant/platform"
        private const val SIGNAL = "wifi_assistant/signal"
        private const val NETWORK = "wifi_assistant/network"
        private const val SECOND = 1_000L
        private const val SCAN_WAIT = 8_000L
        private const val JOIN_WAIT = 15_000L
        private const val SHORT_WAIT = 6_000L
    }
}
