package chat.kursal

import android.Manifest
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.SystemClock
import androidx.core.app.NotificationCompat
import androidx.core.content.ContextCompat

class P2pForegroundService : Service() {
  companion object {
    private const val CHANNEL_ID = "kursal_connection"
    private const val NOTIF_ID = 1
    private const val CHECK_INTERVAL_MS = 30_000L

    fun start(context: Context) {
      if (BackgroundPrefs.minutes(context) <= 0) return
      try {
        context.startForegroundService(Intent(context, P2pForegroundService::class.java))
      } catch (e: IllegalStateException) {
        // Android refused the background start. The app just goes unreachable.
      }
    }

    fun stop(context: Context) {
      context.stopService(Intent(context, P2pForegroundService::class.java))
    }
  }

  private val handler = Handler(Looper.getMainLooper())
  private var deadline = 0L

  // Handler delays pause in deep sleep, so the deadline is re-checked on the elapsed clock.
  private val checkDeadline =
    object : Runnable {
      override fun run() {
        val left = deadline - SystemClock.elapsedRealtime()
        if (left <= 0) {
          stopSelf()
        } else {
          handler.postDelayed(this, minOf(left, CHECK_INTERVAL_MS))
        }
      }
    }

  override fun onBind(intent: Intent?): IBinder? = null

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    val durationMs = BackgroundPrefs.minutes(this) * 60_000L
    deadline = SystemClock.elapsedRealtime() + durationMs
    try {
      val notification = buildNotification(System.currentTimeMillis() + durationMs)
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
        startForeground(NOTIF_ID, notification, serviceTypes())
      } else {
        startForeground(NOTIF_ID, notification)
      }
    } catch (e: RuntimeException) {
      // Android can refuse the start (background limits, missing permission).
      stopSelf()
      return START_NOT_STICKY
    }
    handler.removeCallbacks(checkDeadline)
    checkDeadline.run()
    return START_NOT_STICKY
  }

  override fun onTimeout(startId: Int, fgsType: Int) {
    stopSelf()
  }

  override fun onDestroy() {
    handler.removeCallbacks(checkDeadline)
    super.onDestroy()
  }

  private fun buildNotification(endsAt: Long): Notification {
    val strings = BackgroundPrefs.strings(this)
    val appName = applicationInfo.loadLabel(packageManager).toString()
    createChannel(strings.channelName ?: appName, strings.channelDescription)
    val open =
      packageManager.getLaunchIntentForPackage(packageName)?.let {
        PendingIntent.getActivity(this, 0, it, PendingIntent.FLAG_IMMUTABLE)
      }
    return NotificationCompat.Builder(this, CHANNEL_ID)
      .setContentTitle(strings.title ?: appName)
      .setContentText(strings.text)
      .setSmallIcon(applicationInfo.icon)
      .setContentIntent(open)
      .setOngoing(true)
      .setPriority(NotificationCompat.PRIORITY_LOW)
      .setWhen(endsAt)
      .setUsesChronometer(true)
      .setChronometerCountDown(true)
      .build()
  }

  private fun serviceTypes(): Int {
    var types = ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S || hasBluetoothPermission()) {
      types = types or ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE
    }
    return types
  }

  private fun hasBluetoothPermission(): Boolean =
    listOf(
      Manifest.permission.BLUETOOTH_ADVERTISE,
      Manifest.permission.BLUETOOTH_CONNECT,
      Manifest.permission.BLUETOOTH_SCAN,
    )
      .any { ContextCompat.checkSelfPermission(this, it) == PackageManager.PERMISSION_GRANTED }

  private fun createChannel(name: String, description: String?) {
    val channel = NotificationChannel(CHANNEL_ID, name, NotificationManager.IMPORTANCE_LOW)
    channel.description = description
    getSystemService(NotificationManager::class.java).createNotificationChannel(channel)
  }
}
