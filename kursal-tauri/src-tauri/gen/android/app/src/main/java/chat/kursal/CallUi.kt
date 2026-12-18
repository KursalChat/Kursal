package chat.kursal

import android.Manifest
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.util.Log
import androidx.core.content.ContextCompat
import androidx.core.telecom.CallsManager
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob

object CallUi {
  private const val TAG = "KursalCallUi"
  const val SCHEME = "kursal"
  const val EXTRA_ACTION = "chat.kursal.call.ACTION"
  const val EXTRA_CALL_ID = "chat.kursal.call.ID"
  const val EXTRA_NAME = "chat.kursal.call.NAME"
  const val ACTION_ANSWER = "answer"
  const val ACTION_DECLINE = "decline"
  const val ACTION_HANGUP = "hangup"

  private val lock = Any()
  private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
  private var appContext: Context? = null
  private var call: TelecomCall? = null
  private var callsManager: CallsManager? = null

  @JvmStatic external fun nativeAction(action: String)

  @JvmStatic external fun nativeUiFailed(id: String)

  @JvmStatic
  fun incoming(context: Context, id: String, name: String): Boolean {
    val started = begin(context, id, name, true)
    if (!CallService.show(context, id, name, CallService.MODE_INCOMING)) {
      synchronized(lock) { if (call === started) call = null }
      return false
    }
    register(context, started)
    return true
  }

  @JvmStatic
  fun outgoing(context: Context, id: String, name: String) {
    val started = begin(context, id, name, false)
    CallService.show(context, id, name, CallService.MODE_OUTGOING)
    register(context, started)
  }

  @JvmStatic
  fun connected(id: String) {
    val context: Context
    val name: String
    synchronized(lock) {
      val current = call?.takeIf { it.id == id } ?: return
      if (!current.markConnected()) return
      context = appContext ?: return
      name = current.name
    }
    CallService.show(context, id, name, CallService.MODE_ONGOING)
  }

  @JvmStatic
  fun ended(id: String, local: Boolean) {
    val context: Context?
    val ending: TelecomCall
    synchronized(lock) {
      ending = call?.takeIf { it.id == id } ?: return
      call = null
      context = appContext
    }
    ending.end(local)
    context?.let { CallService.stop(it) }
  }

  fun activeCall(): TelecomCall? = synchronized(lock) { call }?.takeIf { it.attached }

  fun handleAction(context: Context, action: String, id: String?) {
    synchronized(lock) { if (id == null || id != call?.id) return }
    if (action == ACTION_ANSWER && !hasMicrophone(context)) return
    send(action)
  }

  fun takeIntent(context: Context, intent: Intent?) {
    val action = intent?.getStringExtra(EXTRA_ACTION) ?: return
    val id = intent.getStringExtra(EXTRA_CALL_ID)
    intent.removeExtra(EXTRA_ACTION)
    handleAction(context, action, id)
  }

  fun incomingUiFailed(id: String) {
    synchronized(lock) { if (id != call?.id) return }
    try {
      nativeUiFailed(id)
    } catch (e: UnsatisfiedLinkError) {
      Log.w(TAG, "native call UI fallback unavailable", e)
    }
  }

  internal fun onTelecomAction(source: TelecomCall, action: String) {
    synchronized(lock) { if (source !== call) return }
    send(action)
  }

  fun address(id: String): Uri = Uri.fromParts(SCHEME, id, null)

  private fun begin(context: Context, id: String, name: String, incoming: Boolean): TelecomCall {
    val next = TelecomCall(id, name, incoming)
    val stale: TelecomCall?
    synchronized(lock) {
      appContext = context.applicationContext
      stale = call
      call = next
    }
    stale?.end(true)
    return next
  }

  private fun register(context: Context, started: TelecomCall) {
    callsManager(context)?.let { started.register(scope, it) }
  }

  private fun send(action: String) {
    try {
      nativeAction(action)
    } catch (e: UnsatisfiedLinkError) {
      Log.w(TAG, "native call action unavailable", e)
    }
  }

  private fun hasMicrophone(context: Context): Boolean =
    ContextCompat.checkSelfPermission(context, Manifest.permission.RECORD_AUDIO) ==
      PackageManager.PERMISSION_GRANTED

  private fun callsManager(context: Context): CallsManager? {
    synchronized(lock) {
      callsManager?.let { return it }
      if (!hasTelecom(context)) return null
      return try {
        CallsManager(context.applicationContext).also {
          it.registerAppWithTelecom(CallsManager.CAPABILITY_BASELINE)
          callsManager = it
        }
      } catch (e: Exception) {
        Log.w(TAG, "telecom registration failed", e)
        null
      }
    }
  }

  private fun hasTelecom(context: Context): Boolean {
    val feature =
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
        PackageManager.FEATURE_TELECOM
      } else {
        @Suppress("DEPRECATION") PackageManager.FEATURE_CONNECTION_SERVICE
      }
    return context.packageManager.hasSystemFeature(feature)
  }
}

class CallActionReceiver : BroadcastReceiver() {
  override fun onReceive(context: Context, intent: Intent) {
    val action = intent.getStringExtra(CallUi.EXTRA_ACTION) ?: return
    CallUi.handleAction(context, action, intent.getStringExtra(CallUi.EXTRA_CALL_ID))
  }
}
