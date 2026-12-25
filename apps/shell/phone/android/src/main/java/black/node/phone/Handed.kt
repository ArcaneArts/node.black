package black.node.phone

import android.content.Context
import android.webkit.WebView
import androidx.webkit.JavaScriptReplyProxy
import androidx.webkit.WebMessageCompat
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewFeature
import java.io.File
import java.io.FileOutputStream
import java.util.concurrent.Executors

/**
 * Bytes from the page, into a file that Rust opens.
 *
 * On Android, a page cannot send bytes to Rust the usual way: they would turn into text, twice the
 * size and thousands of times slower. So they come here in pieces, as they are. The page sends a
 * name, then pieces, and gets "ok" for each once it is in the file.
 */
internal object Handed {
  private val writing = Executors.newSingleThreadExecutor()
  private val open = HashMap<String, FileOutputStream>()

  fun folder(context: Context) = File(context.cacheDir, "handed").apply { mkdirs() }

  fun listen(web: WebView) {
    if (!WebViewFeature.isFeatureSupported(WebViewFeature.WEB_MESSAGE_LISTENER) || !WebViewFeature.isFeatureSupported(WebViewFeature.WEB_MESSAGE_ARRAY_BUFFER)) return
    var name: String? = null
    val folder = folder(web.context)
    WebViewCompat.addWebMessageListener(web, "nbkHand", setOf("http://tauri.localhost", "https://tauri.localhost", "http://nbk-dev.localhost")) { _: WebView, message: WebMessageCompat, _, isMain: Boolean, answer: JavaScriptReplyProxy ->
      if (!isMain) return@addWebMessageListener
      if (message.type == WebMessageCompat.TYPE_STRING) {
        name = message.data?.takeIf { it.matches(Regex("[a-z0-9-]{8,64}")) }
        answer.postMessage(if (name == null) "no" else "ok")
        return@addWebMessageListener
      }
      val file = name ?: return@addWebMessageListener answer.postMessage("no")
      val bytes = message.arrayBuffer
      writing.execute {
        val said = try {
          FileOutputStream(File(folder, file), true).use { it.write(bytes) }
          "ok"
        } catch (e: Exception) { "no" }
        web.post { answer.postMessage(said) }
      }
    }
  }
}
