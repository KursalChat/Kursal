package chat.kursal

import android.content.Context
import android.media.AudioAttributes
import android.media.AudioDeviceCallback
import android.media.AudioDeviceInfo
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import android.util.Log
import androidx.annotation.RequiresApi

object CallAudio {
    private const val TAG = "KursalCallAudio"

    private val BLUETOOTH = setOf(
        AudioDeviceInfo.TYPE_BLE_HEADSET,
        AudioDeviceInfo.TYPE_BLUETOOTH_SCO,
        AudioDeviceInfo.TYPE_HEARING_AID,
    )
    private val WIRED = setOf(
        AudioDeviceInfo.TYPE_WIRED_HEADSET,
        AudioDeviceInfo.TYPE_WIRED_HEADPHONES,
        AudioDeviceInfo.TYPE_USB_HEADSET,
    )

    private val lock = Any()
    private var active = false
    private var audioManager: AudioManager? = null
    private var telecom: TelecomCall? = null
    private var focus: AudioFocusRequest? = null
    private var proximity: PowerManager.WakeLock? = null
    private var speaker = false
    private var scoOn = false

    private val deviceCallback = object : AudioDeviceCallback() {
        override fun onAudioDevicesAdded(addedDevices: Array<out AudioDeviceInfo>) = route()
        override fun onAudioDevicesRemoved(removedDevices: Array<out AudioDeviceInfo>) = route()
    }

    @JvmStatic
    fun start(context: Context, speakerOn: Boolean) {
        synchronized(lock) {
            if (active) return
            active = true
            speaker = speakerOn
            try {
                val power = context.getSystemService(Context.POWER_SERVICE) as PowerManager
                if (power.isWakeLockLevelSupported(PowerManager.PROXIMITY_SCREEN_OFF_WAKE_LOCK)) {
                    proximity = power
                        .newWakeLock(PowerManager.PROXIMITY_SCREEN_OFF_WAKE_LOCK, "kursal:call")
                        .apply { setReferenceCounted(false) }
                }
                telecom = CallUi.activeCall()
                if (telecom == null) startManaged(context)
            } catch (e: Exception) {
                Log.e(TAG, "call audio start failed", e)
            }
            route()
        }
    }

    @JvmStatic
    fun setSpeaker(on: Boolean) {
        synchronized(lock) {
            speaker = on
            route()
        }
    }

    @JvmStatic
    fun headsetConnected(context: Context): Boolean {
        val am = context.getSystemService(Context.AUDIO_SERVICE) as AudioManager
        val devices = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            am.availableCommunicationDevices
        } else {
            am.getDevices(AudioManager.GET_DEVICES_OUTPUTS).toList()
        }
        return devices.any { it.type in BLUETOOTH || it.type in WIRED }
    }

    @JvmStatic
    fun stop() {
        synchronized(lock) {
            if (!active) return
            active = false
            telecom = null
            audioManager?.let { stopManaged(it) }
            audioManager = null
            proximity?.let {
                if (it.isHeld) it.release(PowerManager.RELEASE_FLAG_WAIT_FOR_NO_PROXIMITY)
            }
            proximity = null
            speaker = false
        }
    }

    fun refreshRoute() = route()

    private fun startManaged(context: Context) {
        val am = context.getSystemService(Context.AUDIO_SERVICE) as AudioManager
        audioManager = am
        focus = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN_TRANSIENT)
            .setAudioAttributes(
                AudioAttributes.Builder()
                    .setUsage(AudioAttributes.USAGE_VOICE_COMMUNICATION)
                    .setContentType(AudioAttributes.CONTENT_TYPE_SPEECH)
                    .build()
            )
            .build()
            .also { am.requestAudioFocus(it) }
        am.mode = AudioManager.MODE_IN_COMMUNICATION
        am.registerAudioDeviceCallback(deviceCallback, Handler(Looper.getMainLooper()))
    }

    private fun stopManaged(am: AudioManager) {
        try {
            am.unregisterAudioDeviceCallback(deviceCallback)
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                am.clearCommunicationDevice()
            } else {
                resetLegacy(am)
            }
            am.mode = AudioManager.MODE_NORMAL
            focus?.let { am.abandonAudioFocusRequest(it) }
        } catch (e: Exception) {
            Log.e(TAG, "call audio stop failed", e)
        }
        focus = null
    }

    private fun route() {
        synchronized(lock) {
            if (!active) return
            val conn = telecom
            val am = audioManager
            val earpiece = try {
                when {
                    conn != null -> conn.route(speaker)
                    am == null -> false
                    Build.VERSION.SDK_INT >= Build.VERSION_CODES.S -> routeModern(am)
                    else -> routeLegacy(am)
                }
            } catch (e: Exception) {
                Log.e(TAG, "audio routing failed", e)
                false
            }
            proximity?.let {
                if (earpiece && !it.isHeld) {
                    it.acquire()
                } else if (!earpiece && it.isHeld) {
                    it.release(PowerManager.RELEASE_FLAG_WAIT_FOR_NO_PROXIMITY)
                }
            }
        }
    }

    @RequiresApi(Build.VERSION_CODES.S)
    private fun routeModern(am: AudioManager): Boolean {
        val available = am.availableCommunicationDevices
        val target = if (speaker) {
            available.firstOrNull { it.type == AudioDeviceInfo.TYPE_BUILTIN_SPEAKER }
        } else {
            available.firstOrNull { it.type in BLUETOOTH }
                ?: available.firstOrNull { it.type in WIRED }
                ?: available.firstOrNull { it.type == AudioDeviceInfo.TYPE_BUILTIN_EARPIECE }
        }
        if (target == null) {
            am.clearCommunicationDevice()
        } else if (am.communicationDevice?.id != target.id) {
            am.setCommunicationDevice(target)
        }
        return target?.type == AudioDeviceInfo.TYPE_BUILTIN_EARPIECE
    }

    @Suppress("DEPRECATION")
    private fun routeLegacy(am: AudioManager): Boolean {
        val outputs = am.getDevices(AudioManager.GET_DEVICES_OUTPUTS)
        val bluetooth = !speaker && outputs.any { it.type == AudioDeviceInfo.TYPE_BLUETOOTH_SCO }
        if (bluetooth != scoOn) {
            if (bluetooth) am.startBluetoothSco() else am.stopBluetoothSco()
            am.isBluetoothScoOn = bluetooth
            scoOn = bluetooth
        }
        am.isSpeakerphoneOn = speaker
        return !speaker && !bluetooth && outputs.none { it.type in WIRED }
    }

    @Suppress("DEPRECATION")
    private fun resetLegacy(am: AudioManager) {
        if (scoOn) {
            am.stopBluetoothSco()
            am.isBluetoothScoOn = false
            scoOn = false
        }
        am.isSpeakerphoneOn = false
    }
}
