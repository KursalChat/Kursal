package chat.kursal

import android.telecom.DisconnectCause
import android.util.Log
import androidx.core.telecom.CallAttributesCompat
import androidx.core.telecom.CallControlResult
import androidx.core.telecom.CallControlScope
import androidx.core.telecom.CallEndpointCompat
import androidx.core.telecom.CallsManager
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.cancel
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.launch

class TelecomCall(val id: String, val name: String, private val incoming: Boolean) {
  private companion object {
    const val TAG = "KursalTelecomCall"
  }

  private sealed interface Op

  private object Activate : Op

  private class End(val cause: Int) : Op

  private val ops = Channel<Op>(Channel.UNLIMITED)
  @Volatile private var control: CallControlScope? = null
  @Volatile private var endpoints: List<CallEndpointCompat> = emptyList()
  @Volatile private var endpoint: CallEndpointCompat? = null
  @Volatile private var connected = false
  @Volatile private var answered = false
  @Volatile private var endedByTelecom = false

  val attached: Boolean
    get() = control != null

  private val ringing: Boolean
    get() = incoming && !connected && !answered

  fun register(scope: CoroutineScope, manager: CallsManager) {
    val attributes =
      CallAttributesCompat(
        name,
        CallUi.address(id),
        if (incoming) CallAttributesCompat.DIRECTION_INCOMING
        else CallAttributesCompat.DIRECTION_OUTGOING,
        callType = CallAttributesCompat.CALL_TYPE_AUDIO_CALL,
        callCapabilities = 0,
        isLogExcluded = true,
      )
    scope.launch {
      try {
        manager.addCall(
          attributes,
          onAnswer = {
            answered = true
            CallUi.onTelecomAction(this@TelecomCall, CallUi.ACTION_ANSWER)
          },
          onDisconnect = {
            val action = if (ringing) CallUi.ACTION_DECLINE else CallUi.ACTION_HANGUP
            endedByTelecom = true
            CallUi.onTelecomAction(this@TelecomCall, action)
          },
          onSetActive = {},
          onSetInactive = {},
        ) {
          attach(this)
        }
      } catch (e: CancellationException) {
        throw e
      } catch (e: Exception) {
        Log.w(TAG, "telecom call failed", e)
      }
    }
  }

  fun markConnected(): Boolean {
    if (connected) return false
    connected = true
    ops.trySend(Activate)
    return true
  }

  fun end(local: Boolean) {
    val cause =
      when {
        ringing && local -> DisconnectCause.REJECTED
        ringing -> DisconnectCause.MISSED
        local -> DisconnectCause.LOCAL
        else -> DisconnectCause.REMOTE
      }
    ops.trySend(End(cause))
  }

  fun route(speaker: Boolean): Boolean {
    val available = endpoints
    val current = endpoint
    val target =
      if (speaker) {
        available.firstOrNull { it.type == CallEndpointCompat.TYPE_SPEAKER }
      } else {
        available.firstOrNull { it.type == CallEndpointCompat.TYPE_BLUETOOTH }
          ?: available.firstOrNull { it.type == CallEndpointCompat.TYPE_WIRED_HEADSET }
          ?: available.firstOrNull { it.type == CallEndpointCompat.TYPE_EARPIECE }
      }
    val scope = control
    if (scope != null && target != null && target.identifier != current?.identifier) {
      scope.launch { report(scope.requestEndpointChange(target), "endpoint change") }
    }
    return (target ?: current)?.type == CallEndpointCompat.TYPE_EARPIECE
  }

  private fun attach(scope: CallControlScope) {
    control = scope
    scope.launch {
      launch {
        scope.availableEndpoints.collect {
          endpoints = it
          CallAudio.refreshRoute()
        }
      }
      launch {
        scope.currentCallEndpoint.collect {
          endpoint = it
          CallAudio.refreshRoute()
        }
      }
      for (op in ops) {
        when (op) {
          Activate ->
            when {
              !incoming -> report(scope.setActive(), "set active")
              !answered -> report(scope.answer(CallAttributesCompat.CALL_TYPE_AUDIO_CALL), "answer")
            }
          is End -> {
            if (!endedByTelecom) report(scope.disconnect(DisconnectCause(op.cause)), "disconnect")
            control = null
            cancel()
          }
        }
      }
    }
  }

  private fun report(result: CallControlResult, action: String) {
    if (result is CallControlResult.Error) Log.w(TAG, "telecom $action failed: ${result.errorCode}")
  }
}
