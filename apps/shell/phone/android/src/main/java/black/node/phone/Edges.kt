package black.node.phone

import android.app.Activity
import android.content.Context
import android.content.res.Configuration
import android.graphics.Color
import android.view.View
import android.webkit.WebView
import androidx.core.graphics.Insets
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsCompat.Type
import kotlin.math.max

/**
 * What the clock, the camera and the keyboard cover, and the color of the clock.
 *
 * A web view from 144 on tells its page about the edges of the screen, the way an iPhone does. An
 * older one does not, so there the page simply ends before them, on the same color. The keyboard
 * makes the page shorter on both.
 */
internal class Edges(private val activity: Activity, private val web: WebView) {
  private val knows = (WebView.getCurrentWebViewPackage()?.versionName?.substringBefore('.')?.toIntOrNull() ?: 0) >= 144
  /** What the page had on last. It is on before there is a page. */
  private val kept = activity.getSharedPreferences("nbk-look", Context.MODE_PRIVATE)

  init {
    ViewCompat.setOnApplyWindowInsetsListener(web) { _, all ->
      val bars = all.getInsets(Type.systemBars() or Type.displayCutout())
      val keyboard = all.getInsets(Type.ime()).bottom
      val holder = web.parent as? View ?: web
      if (knows) holder.setPadding(0, 0, 0, keyboard)
      else holder.setPadding(bars.left, bars.top, bars.right, max(bars.bottom, keyboard))
      val left = WindowInsetsCompat.Builder(all).setInsets(Type.ime(), Insets.NONE)
      // Under the keyboard there is no bar of the system to stay away from.
      if (!knows) left.setInsets(Type.systemBars(), Insets.NONE).setInsets(Type.displayCutout(), Insets.NONE)
      else if (keyboard > 0) left.setInsets(Type.systemBars(), Insets.of(bars.left, bars.top, bars.right, 0))
      ViewCompat.onApplyWindowInsets(web, left.build())
    }
    paint(activity.resources.configuration)
  }

  fun look(dark: Boolean?, light: String?, night: String?) {
    val next = kept.edit().putString("light", light).putString("night", night)
    if (dark == null) next.remove("dark") else next.putBoolean("dark", dark)
    next.apply()
    paint(activity.resources.configuration)
  }

  private fun color(name: String, plain: String) =
    runCatching { Color.parseColor(kept.getString(name, null) ?: plain) }.getOrDefault(Color.parseColor(plain))

  fun paint(now: Configuration) {
    val dark = if (kept.contains("dark")) kept.getBoolean("dark", false) else (now.uiMode and Configuration.UI_MODE_NIGHT_MASK == Configuration.UI_MODE_NIGHT_YES)
    val window = activity.window
    val clock = WindowCompat.getInsetsController(window, window.decorView)
    clock.isAppearanceLightStatusBars = !dark
    clock.isAppearanceLightNavigationBars = !dark
    // So nothing flashes before the page is there. The two plain ones are from `packages/ui`.
    val color = if (dark) color("night", "#0e0e0f") else color("light", "#fbfbfa")
    window.decorView.setBackgroundColor(color)
    (web.parent as? View)?.setBackgroundColor(color)
    web.setBackgroundColor(color)
    web.requestApplyInsets()
  }
}
