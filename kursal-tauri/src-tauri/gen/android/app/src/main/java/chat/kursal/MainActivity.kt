package chat.kursal

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.content.res.Configuration
import android.graphics.Color
import android.os.Build
import android.os.Bundle
import android.view.ActionMode
import android.view.Menu
import android.view.WindowManager
import android.webkit.JavascriptInterface
import android.webkit.WebView
import androidx.activity.result.contract.ActivityResultContracts
import androidx.core.content.ContextCompat
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat

class MainActivity : TauriActivity() {
  private val insets = InsetsBridge()
  private val bars = BarsBridge()
  private val perms = PermsBridge()
  private val background = BackgroundBridge()
  private val calls = CallsBridge()
  private val format = FormatBridge()
  private var webView: WebView? = null

  private class PermRequest(val token: String, val permissions: Array<String>)

  private val permQueue = ArrayDeque<PermRequest>()
  private var permInFlight: PermRequest? = null
  private var nextPermToken = 0

  private val permLauncher =
    registerForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) { result ->
      val done = permInFlight
      permInFlight = null
      if (done != null) {
        val granted = result.isNotEmpty() && result.values.all { it }
        replyPermission(done.token, granted)
      }
      launchNextPermission()
    }

  override fun onCreate(savedInstanceState: Bundle?) {
    // removed because this is a second init call
    // io.crates.keyring.Keyring.initializeNdkContext(applicationContext)
    super.onCreate(savedInstanceState)
    goEdgeToEdge()
    takeShareIntent(intent)
    CallUi.takeIntent(this, intent)
  }

  override fun onStart() {
    super.onStart()
    P2pForegroundService.stop(this)
  }

  override fun onStop() {
    super.onStop()
    // A relaunch runs onStop then onStart at once, before startForeground could run.
    if (!isChangingConfigurations) P2pForegroundService.start(this)
  }

  override fun onConfigurationChanged(newConfig: Configuration) {
    super.onConfigurationChanged(newConfig)
    webView?.settings?.textZoom = (100 * newConfig.fontScale).toInt()
  }

  // Android 15+ forces edge-to-edge and ignores all of this
  @Suppress("DEPRECATION")
  private fun goEdgeToEdge() {
    WindowCompat.setDecorFitsSystemWindows(window, false)
    window.statusBarColor = Color.TRANSPARENT
    window.navigationBarColor = Color.TRANSPARENT

    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
      window.isStatusBarContrastEnforced = false
      window.isNavigationBarContrastEnforced = false
    }

    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
      val mode =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
          WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_ALWAYS
        } else {
          WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES
        }
      window.attributes = window.attributes.apply { layoutInDisplayCutoutMode = mode }
    }
  }

  override fun onNewIntent(intent: Intent) {
    super.onNewIntent(intent)
    takeShareIntent(intent)
    CallUi.takeIntent(this, intent)
  }

  private fun takeShareIntent(intent: Intent?) {
    ShareIntake.handle(this, intent) {
      runOnUiThread {
        webView?.evaluateJavascript("window.__kursalOnShare && window.__kursalOnShare()", null)
      }
    }
  }

  override fun onWebViewCreate(webView: WebView) {
    this.webView = webView
    webView.addJavascriptInterface(insets, "__kursalInsets")
    webView.addJavascriptInterface(bars, "__kursalBars")
    webView.addJavascriptInterface(perms, "__kursalPerms")
    webView.addJavascriptInterface(background, "__kursalBackground")
    webView.addJavascriptInterface(calls, "__kursalCalls")
    webView.addJavascriptInterface(format, "__kursalFormat")

    ViewCompat.setOnApplyWindowInsetsListener(webView) { view, windowInsets ->
      val barInsets = windowInsets.getInsets(
        WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout(),
      )
      val ime = windowInsets.getInsets(WindowInsetsCompat.Type.ime())
      val density = view.resources.displayMetrics.density
      insets.update(
        barInsets.left / density,
        barInsets.top / density,
        barInsets.right / density,
        barInsets.bottom / density,
        ime.bottom / density,
      )
      webView.evaluateJavascript(
        "window.__kursalOnInsets && window.__kursalOnInsets(${insets.read()})",
        null,
      )
      windowInsets
    }
    ViewCompat.requestApplyInsets(webView)
  }

  override fun onActionModeStarted(mode: ActionMode) {
    super.onActionModeStarted(mode)
    val labels = format.labels ?: return
    if (mode.type != ActionMode.TYPE_FLOATING) return
    FORMAT_ACTIONS.forEachIndexed { i, action ->
      mode.menu
        .add(FORMAT_GROUP, Menu.NONE, Menu.CATEGORY_SECONDARY + i, labels[i])
        .setOnMenuItemClickListener {
          webView?.evaluateJavascript(
            "window.__kursalOnFormat && window.__kursalOnFormat('$action')",
            null,
          )
          true
        }
    }
    mode.invalidateContentRect()
  }

  class FormatBridge {
    @Volatile
    var labels: List<String>? = null
      private set

    @JavascriptInterface
    fun enable(
      bold: String,
      italic: String,
      strike: String,
      code: String,
      spoiler: String,
      link: String,
    ) {
      labels = listOf(bold, italic, strike, code, spoiler, link)
    }

    @JavascriptInterface
    fun disable() {
      labels = null
    }
  }

  inner class BarsBridge {
    @JavascriptInterface
    fun setLightBackground(light: Boolean) {
      runOnUiThread {
        WindowCompat.getInsetsController(window, window.decorView).apply {
          isAppearanceLightStatusBars = light
          isAppearanceLightNavigationBars = light
        }
      }
    }
  }

  class InsetsBridge {
    @Volatile private var left = 0f
    @Volatile private var top = 0f
    @Volatile private var right = 0f
    @Volatile private var bottom = 0f
    @Volatile private var ime = 0f

    fun update(l: Float, t: Float, r: Float, b: Float, imeBottom: Float) {
      left = l
      top = t
      right = r
      bottom = b
      ime = imeBottom
    }

    @JavascriptInterface
    fun read(): String = "$top,$right,$bottom,$left,$ime"
  }

  private fun permissionsFor(group: String): Array<String> =
    when (group) {
      "bluetooth" ->
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
          arrayOf(
            Manifest.permission.BLUETOOTH_ADVERTISE,
            Manifest.permission.BLUETOOTH_CONNECT,
            Manifest.permission.BLUETOOTH_SCAN,
          )
        } else {
          arrayOf(Manifest.permission.ACCESS_FINE_LOCATION)
        }
      "microphone" -> arrayOf(Manifest.permission.RECORD_AUDIO)
      "camera" -> arrayOf(Manifest.permission.CAMERA)
      else -> emptyArray()
    }

  private fun launchNextPermission() {
    if (permInFlight != null) return
    val next = permQueue.removeFirstOrNull() ?: return
    permInFlight = next
    permLauncher.launch(next.permissions)
  }

  private fun replyPermission(token: String, granted: Boolean) {
    runOnUiThread {
      webView?.evaluateJavascript(
        "window.__kursalOnPerms && window.__kursalOnPerms('$token', $granted)",
        null,
      )
    }
  }

  inner class PermsBridge {
    @JavascriptInterface
    fun has(group: String): Boolean =
      permissionsFor(group).all {
        ContextCompat.checkSelfPermission(this@MainActivity, it) ==
          PackageManager.PERMISSION_GRANTED
      }

    @JavascriptInterface
    fun request(group: String): String {
      val token = (nextPermToken++).toString()
      val wanted = permissionsFor(group)
      if (wanted.isEmpty() || has(group)) {
        replyPermission(token, true)
        return token
      }
      runOnUiThread {
        permQueue.addLast(PermRequest(token, wanted))
        launchNextPermission()
      }
      return token
    }
  }

  inner class BackgroundBridge {
    @JavascriptInterface
    fun getMinutes(): Int = BackgroundPrefs.minutes(this@MainActivity)

    @JavascriptInterface
    fun setMinutes(minutes: Int) {
      BackgroundPrefs.setMinutes(this@MainActivity, minutes)
    }

    @JavascriptInterface
    fun setStrings(title: String, text: String, channelName: String, channelDescription: String) {
      BackgroundPrefs.setStrings(
        this@MainActivity,
        BackgroundPrefs.Strings(title, text, channelName, channelDescription),
      )
    }

    @JavascriptInterface
    fun moveToBack() {
      runOnUiThread { moveTaskToBack(true) }
    }
  }

  inner class CallsBridge {
    @JavascriptInterface
    fun setStrings(
      incomingName: String,
      incomingDescription: String,
      ongoingName: String,
      ongoingDescription: String,
    ) {
      CallService.setStrings(
        this@MainActivity,
        incomingName,
        incomingDescription,
        ongoingName,
        ongoingDescription,
      )
    }
  }

  private companion object {
    const val FORMAT_GROUP = 0x6b72
    val FORMAT_ACTIONS = listOf("bold", "italic", "strike", "code", "spoiler", "link")
  }
}
