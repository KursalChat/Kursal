package chat.kursal

import android.content.Context

object BackgroundPrefs {
  private const val FILE = "kursal_background"
  private const val KEY_MINUTES = "minutes"
  private const val KEY_TITLE = "title"
  private const val KEY_TEXT = "text"
  private const val KEY_CHANNEL_NAME = "channel_name"
  private const val KEY_CHANNEL_DESCRIPTION = "channel_description"
  private const val DEFAULT_MINUTES = 30
  private const val MAX_MINUTES = 120

  class Strings(
    val title: String?,
    val text: String?,
    val channelName: String?,
    val channelDescription: String?,
  )

  private fun prefs(context: Context) = context.getSharedPreferences(FILE, Context.MODE_PRIVATE)

  fun minutes(context: Context): Int = prefs(context).getInt(KEY_MINUTES, DEFAULT_MINUTES)

  fun setMinutes(context: Context, minutes: Int) {
    prefs(context).edit().putInt(KEY_MINUTES, minutes.coerceIn(0, MAX_MINUTES)).apply()
  }

  fun strings(context: Context): Strings {
    val p = prefs(context)
    return Strings(
      p.getString(KEY_TITLE, null),
      p.getString(KEY_TEXT, null),
      p.getString(KEY_CHANNEL_NAME, null),
      p.getString(KEY_CHANNEL_DESCRIPTION, null),
    )
  }

  fun setStrings(context: Context, strings: Strings) {
    prefs(context)
      .edit()
      .putString(KEY_TITLE, strings.title)
      .putString(KEY_TEXT, strings.text)
      .putString(KEY_CHANNEL_NAME, strings.channelName)
      .putString(KEY_CHANNEL_DESCRIPTION, strings.channelDescription)
      .apply()
  }
}
