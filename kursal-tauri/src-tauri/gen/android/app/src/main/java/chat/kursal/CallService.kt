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
import android.media.AudioAttributes
import android.media.RingtoneManager
import android.os.Build
import android.os.IBinder
import android.util.Log
import androidx.core.app.NotificationCompat
import androidx.core.app.Person
import androidx.core.content.ContextCompat

class CallService : Service() {
  companion object {
    private const val TAG = "KursalCallService"
    private const val NOTIF_ID = 2
    private const val CHANNEL_INCOMING = "kursal_call_incoming"
    private const val CHANNEL_ONGOING = "kursal_call_ongoing"
    private const val EXTRA_MODE = "chat.kursal.call.MODE"
    private const val ACTION_STOP = "chat.kursal.call.STOP"
    private const val PREFS = "kursal_calls"
    private const val KEY_INCOMING_NAME = "incoming_name"
    private const val KEY_INCOMING_DESCRIPTION = "incoming_description"
    private const val KEY_ONGOING_NAME = "ongoing_name"
    private const val KEY_ONGOING_DESCRIPTION = "ongoing_description"
    const val MODE_INCOMING = 0
    const val MODE_OUTGOING = 1
    const val MODE_ONGOING = 2

    fun show(context: Context, id: String, name: String, mode: Int): Boolean {
      val intent =
        Intent(context, CallService::class.java)
          .putExtra(CallUi.EXTRA_CALL_ID, id)
          .putExtra(CallUi.EXTRA_NAME, name)
          .putExtra(EXTRA_MODE, mode)
      return try {
        ContextCompat.startForegroundService(context, intent)
        true
      } catch (e: IllegalStateException) {
        Log.w(TAG, "call service start refused", e)
        false
      } catch (e: SecurityException) {
        Log.w(TAG, "call service start refused", e)
        false
      }
    }

    fun stop(context: Context) {
      try {
        context.startService(Intent(context, CallService::class.java).setAction(ACTION_STOP))
      } catch (e: IllegalStateException) {
        Log.w(TAG, "call service stop refused", e)
      }
    }

    fun setStrings(
      context: Context,
      incomingName: String,
      incomingDescription: String,
      ongoingName: String,
      ongoingDescription: String,
    ) {
      prefs(context)
        .edit()
        .putString(KEY_INCOMING_NAME, incomingName)
        .putString(KEY_INCOMING_DESCRIPTION, incomingDescription)
        .putString(KEY_ONGOING_NAME, ongoingName)
        .putString(KEY_ONGOING_DESCRIPTION, ongoingDescription)
        .apply()
    }

    private fun prefs(context: Context) =
      context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
  }

  private var connectedAt = 0L

  override fun onBind(intent: Intent?): IBinder? = null

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    if (intent?.action == ACTION_STOP) {
      stopSelf(startId)
      return START_NOT_STICKY
    }
    val id = intent?.getStringExtra(CallUi.EXTRA_CALL_ID)
    if (id == null) {
      stopSelf()
      return START_NOT_STICKY
    }
    val name = intent.getStringExtra(CallUi.EXTRA_NAME).orEmpty()
    val mode = intent.getIntExtra(EXTRA_MODE, MODE_ONGOING)
    connectedAt =
      when {
        mode != MODE_ONGOING -> 0L
        connectedAt == 0L -> System.currentTimeMillis()
        else -> connectedAt
      }
    try {
      startInForeground(build(id, name, mode), mode)
    } catch (e: RuntimeException) {
      Log.w(TAG, "call notification failed", e)
      if (mode == MODE_INCOMING) CallUi.incomingUiFailed(id)
      stopSelf()
    }
    return START_NOT_STICKY
  }

  private fun startInForeground(notification: Notification, mode: Int) {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) {
      startForeground(NOTIF_ID, notification)
      return
    }
    val phoneCall = ServiceInfo.FOREGROUND_SERVICE_TYPE_PHONE_CALL
    if (mode != MODE_INCOMING && Build.VERSION.SDK_INT >= Build.VERSION_CODES.R && hasMicrophone()) {
      try {
        startForeground(
          NOTIF_ID,
          notification,
          phoneCall or ServiceInfo.FOREGROUND_SERVICE_TYPE_MICROPHONE,
        )
        return
      } catch (e: SecurityException) {
        Log.w(TAG, "microphone service type refused", e)
      }
    }
    startForeground(NOTIF_ID, notification, phoneCall)
  }

  private fun hasMicrophone(): Boolean =
    ContextCompat.checkSelfPermission(this, Manifest.permission.RECORD_AUDIO) ==
      PackageManager.PERMISSION_GRANTED

  private fun build(id: String, name: String, mode: Int): Notification {
    val incoming = mode == MODE_INCOMING
    createChannels()
    val person = Person.Builder().setName(name.ifEmpty { appName() }).setImportant(true).build()
    val style =
      if (incoming) {
        NotificationCompat.CallStyle.forIncomingCall(
          person,
          broadcast(CallUi.ACTION_DECLINE, id),
          activity(CallUi.ACTION_ANSWER, id),
        )
      } else {
        NotificationCompat.CallStyle.forOngoingCall(person, broadcast(CallUi.ACTION_HANGUP, id))
      }
    val builder =
      NotificationCompat.Builder(this, if (incoming) CHANNEL_INCOMING else CHANNEL_ONGOING)
        .setSmallIcon(applicationInfo.icon)
        .setStyle(style)
        .setCategory(NotificationCompat.CATEGORY_CALL)
        .setOngoing(true)
        .setContentIntent(activity(null, id))
        .setVisibility(NotificationCompat.VISIBILITY_PUBLIC)
        .setPriority(
          if (incoming) NotificationCompat.PRIORITY_MAX else NotificationCompat.PRIORITY_LOW
        )
    if (mode == MODE_ONGOING) builder.setUsesChronometer(true).setWhen(connectedAt)
    val notification = builder.build()
    if (incoming) notification.flags = notification.flags or Notification.FLAG_INSISTENT
    return notification
  }

  private fun activity(action: String?, id: String): PendingIntent {
    val intent =
      Intent(this, MainActivity::class.java)
        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP)
        .putExtra(CallUi.EXTRA_CALL_ID, id)
    if (action != null) intent.putExtra(CallUi.EXTRA_ACTION, action)
    return PendingIntent.getActivity(
      this,
      if (action == null) 10 else 11,
      intent,
      PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
    )
  }

  private fun broadcast(action: String, id: String): PendingIntent {
    val intent =
      Intent(this, CallActionReceiver::class.java)
        .putExtra(CallUi.EXTRA_ACTION, action)
        .putExtra(CallUi.EXTRA_CALL_ID, id)
    return PendingIntent.getBroadcast(
      this,
      if (action == CallUi.ACTION_DECLINE) 12 else 13,
      intent,
      PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
    )
  }

  private fun appName(): String = applicationInfo.loadLabel(packageManager).toString()

  private fun createChannels() {
    val p = prefs(this)
    val fallback = appName()
    val ringing =
      NotificationChannel(
          CHANNEL_INCOMING,
          p.getString(KEY_INCOMING_NAME, null) ?: fallback,
          NotificationManager.IMPORTANCE_HIGH,
        )
        .apply {
          description = p.getString(KEY_INCOMING_DESCRIPTION, null)
          setSound(
            RingtoneManager.getDefaultUri(RingtoneManager.TYPE_RINGTONE),
            AudioAttributes.Builder()
              .setUsage(AudioAttributes.USAGE_NOTIFICATION_RINGTONE)
              .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
              .build(),
          )
          enableVibration(true)
          lockscreenVisibility = Notification.VISIBILITY_PUBLIC
        }
    val ongoing =
      NotificationChannel(
          CHANNEL_ONGOING,
          p.getString(KEY_ONGOING_NAME, null) ?: fallback,
          NotificationManager.IMPORTANCE_LOW,
        )
        .apply { description = p.getString(KEY_ONGOING_DESCRIPTION, null) }
    getSystemService(NotificationManager::class.java)
      .createNotificationChannels(listOf(ringing, ongoing))
  }
}
