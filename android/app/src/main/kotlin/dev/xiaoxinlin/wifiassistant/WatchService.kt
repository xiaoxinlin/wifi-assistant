package dev.xiaoxinlin.wifiassistant

import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.net.wifi.WifiManager
import android.os.Build
import android.os.IBinder

/**
 * Keeps the process alive while the user wants the network watched or the
 * share page served: Android freezes a process whose activity is in the
 * background, but lets one with a visible foreground service keep its
 * timers. It does no work itself; the core's watch runs in the Flutter
 * engine. On Android 9 and before it also holds the Wi-Fi lock that keeps
 * the radio from dozing off in between two rounds; later systems ignore
 * that lock, and for them being let out of battery optimisation is what
 * keeps the rounds going.
 */
class WatchService : Service() {
    private var wifiLock: WifiManager.WifiLock? = null

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val notification = Notifications(this).watch()
        if (Build.VERSION.SDK_INT >= 29) {
            startForeground(NOTIFICATION, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE)
        } else {
            startForeground(NOTIFICATION, notification)
        }
        hold()
        // If the system kills the process there is nothing left to bring back:
        // the app starts the watch again when the user opens it.
        return START_NOT_STICKY
    }

    private fun hold() {
        if (wifiLock?.isHeld == true) return
        val manager = getSystemService(WifiManager::class.java) ?: return
        val lock = manager.createWifiLock(WifiManager.WIFI_MODE_FULL, "wifi-assistant:watch")
        lock.setReferenceCounted(false)
        lock.acquire()
        wifiLock = lock
    }

    private fun release() {
        wifiLock?.let { if (it.isHeld) it.release() }
        wifiLock = null
    }

    override fun onDestroy() {
        release()
        super.onDestroy()
    }

    companion object {
        private const val NOTIFICATION = 1

        fun start(context: Context) {
            val intent = Intent(context, WatchService::class.java)
            if (Build.VERSION.SDK_INT >= 26) {
                context.startForegroundService(intent)
            } else {
                context.startService(intent)
            }
        }

        fun stop(context: Context) {
            context.stopService(Intent(context, WatchService::class.java))
        }
    }
}
