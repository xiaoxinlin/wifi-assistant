package dev.xiaoxinlin.wifiassistant

import android.Manifest
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build

/**
 * The app's two notification channels: the one the watch service lives in,
 * and the one its findings go out on.
 */
class Notifications(private val context: Context) {
    private val manager: NotificationManager?
        get() = context.getSystemService(NotificationManager::class.java)

    /** Makes sure the channels exist; safe to call again. */
    fun channels() {
        if (Build.VERSION.SDK_INT < 26) return
        val manager = manager ?: return
        val watch = NotificationChannel(
            WATCH,
            context.getString(R.string.watch_channel),
            NotificationManager.IMPORTANCE_MIN,
        )
        watch.setShowBadge(false)
        manager.createNotificationChannel(watch)
        manager.createNotificationChannel(
            NotificationChannel(
                ALERTS,
                context.getString(R.string.alerts_channel),
                NotificationManager.IMPORTANCE_DEFAULT,
            ),
        )
    }

    /** What the watch service shows for as long as it runs. */
    fun watch(): Notification = builder(WATCH)
        .setContentTitle(context.getString(R.string.watch_title))
        .setContentText(context.getString(R.string.watch_text))
        .setOngoing(true)
        .build()

    /**
     * Tells the user something the watch found. Nothing happens when the user
     * keeps the app's notifications off.
     */
    fun alert(title: String, text: String) {
        val manager = manager ?: return
        if (Build.VERSION.SDK_INT >= 33 &&
            context.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) !=
            PackageManager.PERMISSION_GRANTED
        ) {
            return
        }
        if (!manager.areNotificationsEnabled()) return
        val note = builder(ALERTS)
            .setContentTitle(title)
            .setContentText(text)
            .setStyle(Notification.BigTextStyle().bigText(text))
            .setAutoCancel(true)
            .build()
        try {
            manager.notify(nextAlertId++, note)
        } catch (e: SecurityException) {
            // The user turned the app's notifications off between the check and the call.
        }
    }

    private var nextAlertId = FIRST_ALERT

    /** Opens the app when the user taps a notification. */
    private fun open(): PendingIntent {
        val flags = PendingIntent.FLAG_UPDATE_CURRENT or
            (if (Build.VERSION.SDK_INT >= 23) PendingIntent.FLAG_IMMUTABLE else 0)
        return PendingIntent.getActivity(context, 0, Intent(context, MainActivity::class.java), flags)
    }

    @Suppress("DEPRECATION")
    private fun builder(channel: String): Notification.Builder {
        channels()
        val builder = if (Build.VERSION.SDK_INT >= 26) {
            Notification.Builder(context, channel)
        } else {
            Notification.Builder(context)
        }
        val watching = channel == WATCH
        return builder
            .setSmallIcon(R.drawable.ic_notification)
            .setContentIntent(open())
            .setPriority(if (watching) Notification.PRIORITY_MIN else Notification.PRIORITY_DEFAULT)
            .setCategory(if (watching) Notification.CATEGORY_SERVICE else Notification.CATEGORY_STATUS)
    }

    companion object {
        const val WATCH = "watch"
        const val ALERTS = "alerts"
        private const val FIRST_ALERT = 1000
    }
}
