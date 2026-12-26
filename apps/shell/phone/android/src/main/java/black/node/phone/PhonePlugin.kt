package black.node.phone

import android.Manifest
import android.app.Activity
import android.content.ClipData
import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.Context
import android.content.ActivityNotFoundException
import android.content.Intent
import android.content.res.Configuration
import android.net.Uri
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.PersistableBundle
import android.provider.OpenableColumns
import android.webkit.MimeTypeMap
import android.view.View
import android.view.ViewGroup
import android.view.WindowManager
import android.webkit.WebView
import androidx.activity.OnBackPressedCallback
import androidx.appcompat.app.AppCompatActivity
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.FileProvider
import androidx.core.content.IntentCompat
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.Permission
import app.tauri.annotation.PermissionCallback
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSArray
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.io.File
import java.util.UUID
import kotlin.concurrent.thread

/** A color for when it is light, and one for when it is dark. */
@InvokeArg class Pair {
  var light: String? = null
  var dark: String? = null
}

@InvokeArg class LookArgs {
  var dark: Boolean? = null
  var edge: Pair? = null
}

@InvokeArg class LeaveArgs { lateinit var link: String }

@InvokeArg class CoverArgs { var on: Boolean = false }

@InvokeArg class CopySecretArgs {
  lateinit var text: String
  var seconds: Double = 60.0
}

@InvokeArg class ShareArgs {
  var text: String? = null
  var url: String? = null
  var files: List<String> = emptyList()
}

/** The phone, for the pages and for Rust. */
@TauriPlugin(permissions = [Permission(strings = [Manifest.permission.POST_NOTIFICATIONS], alias = "tell")])
class PhonePlugin(first: Activity) : Plugin(first) {
  private val main = Handler(Looper.getMainLooper())
  /** The screen we have now. Android may end one and start another while the app goes on. */
  private var activity = first
  private var web: WebView? = null
  private var edges: Edges? = null
  private val shared = mutableListOf<JSObject>()
  private var link: String? = null
  private var changing = false
  /** Something is open that must not be in a picture of the screen. */
  private var covers = false

  override fun load(webView: WebView) {
    hook(webView)
    Work.plan(activity)
    Reminders.due(activity)
    take(activity.intent)
  }

  private fun hook(webView: WebView) {
    web = webView
    edges = Edges(activity, webView)
    Handed.listen(webView)
    // The last one that is added is asked first.
    main.post { (activity as AppCompatActivity).onBackPressedDispatcher.addCallback(activity as AppCompatActivity, Back(webView)) }
  }

  override fun onConfigurationChanged(newConfig: Configuration) {
    edges?.paint(newConfig)
    web?.settings?.textZoom = (newConfig.fontScale * 100).toInt()
  }
  override fun onNewIntent(intent: Intent) = take(intent)
  override fun onStop(activity: AppCompatActivity) = Work.left(activity)
  override fun onRestart(activity: AppCompatActivity) = Work.back()
  override fun onDestroy(activity: AppCompatActivity) { changing = activity.isChangingConfigurations }

  /** Tauri gives a new screen a new page, and does not tell its plugins. */
  override fun onResume(activity: AppCompatActivity) {
    if (activity === this.activity) return
    this.activity = activity
    coverNow()
    findPage(activity, 200)
    // The same screen again brings the same intent again.
    val again = changing || activity.intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY != 0
    changing = false
    if (!again) take(activity.intent)
  }

  private fun findPage(on: Activity, tries: Int) {
    if (on !== activity) return
    val found = pageIn(on.window.decorView)
    if (found == null && tries > 0) main.postDelayed({ findPage(on, tries - 1) }, 20)
    if (found == null || found === web) return
    hook(found)
    // What a page may use is decided when it begins, and this one has begun.
    found.reload()
  }

  private fun pageIn(view: View): WebView? = view as? WebView ?: (view as? ViewGroup)?.let { group ->
    (0 until group.childCount).firstNotNullOfOrNull { pageIn(group.getChildAt(it)) }
  }

  /**
   * Back closes what is open on the page, then goes a page back. On the first page the app steps
   * aside and stays as it is. Tauri would end it there, and what another app shares in the next
   * second would be lost with it.
   */
  private inner class Back(private val web: WebView) : OnBackPressedCallback(true) {
    override fun handleOnBackPressed() {
      web.evaluateJavascript("window.nbkBack?.() === true") { closed ->
        if (closed == "true") return@evaluateJavascript
        if (web.canGoBack()) web.goBack() else activity.moveTaskToBack(true)
      }
    }
  }

  /** The colors that the page has on. */
  @Command fun look(invoke: Invoke) {
    val args = invoke.parseArgs(LookArgs::class.java)
    main.post { edges?.look(args.dark, args.edge?.light, args.edge?.dark); invoke.resolve() }
  }

  // What must not be seen or lie around.

  /** Android takes a picture for its list of open apps, and leaves these out. */
  private fun coverNow() {
    val secure = WindowManager.LayoutParams.FLAG_SECURE
    if (covers) activity.window.setFlags(secure, secure) else activity.window.clearFlags(secure)
  }

  @Command fun cover(invoke: Invoke) {
    covers = invoke.parseArgs(CoverArgs::class.java).on
    main.post { coverNow(); invoke.resolve() }
  }

  /**
   * Copies something that Android does not show while it does so, and that is gone after a while.
   * What somebody copied since then stays, as far as we may look.
   */
  @Command fun copySecret(invoke: Invoke) {
    val args = invoke.parseArgs(CopySecretArgs::class.java)
    val clipboard = activity.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
    val label = "node.black ${UUID.randomUUID()}"
    val clip = ClipData.newPlainText(label, args.text)
    clip.description.extras = PersistableBundle().apply { putBoolean(ClipDescription.EXTRA_IS_SENSITIVE, true) }
    clipboard.setPrimaryClip(clip)
    main.postDelayed({
      // An app that is not in front reads nothing, and then nobody knows whose it is.
      val now = clipboard.primaryClipDescription?.label
      if (now == null || now == label) clipboard.clearPrimaryClip()
    }, (args.seconds * 1000).toLong())
    invoke.resolve()
  }

  // Notices.

  private fun may(): String = when {
    NotificationManagerCompat.from(activity).areNotificationsEnabled() -> "yes"
    Build.VERSION.SDK_INT < 33 -> "no"
    getPermissionState("tell") == app.tauri.PermissionState.DENIED -> "no"
    else -> "ask"
  }

  private fun say(invoke: Invoke) = invoke.resolve(JSObject().apply { put("may", may()) })

  @Command fun mayTell(invoke: Invoke) = say(invoke)

  @Command fun askToTell(invoke: Invoke) {
    if (may() == "ask") requestPermissionForAlias("tell", invoke, "asked") else say(invoke)
  }

  @PermissionCallback fun asked(invoke: Invoke) = say(invoke)

  @Command fun tell(invoke: Invoke) {
    Reminders.show(activity, invoke.parseArgs(Reminder::class.java))
    invoke.resolve()
  }

  @Command fun remind(invoke: Invoke) {
    Reminders.set(activity, invoke.parseArgs(AllReminders::class.java).all)
    invoke.resolve()
  }

  /** Android has no number of ours on an icon. It counts the notices that wait. */
  @Command fun badge(invoke: Invoke) = invoke.resolve()

  /** Opens a link that another app of ours takes. */
  @Command fun leave(invoke: Invoke) {
    val link = Uri.parse(invoke.parseArgs(LeaveArgs::class.java).link)
    val went = try {
      activity.startActivity(Intent(Intent.ACTION_VIEW, link).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
      true
    } catch (e: ActivityNotFoundException) { false }
    invoke.resolve(JSObject().apply { put("went", went) })
  }

  @Command fun reminders(invoke: Invoke) {
    val waiting = JSArray()
    for (one in Reminders.all(activity)) waiting.put(JSObject().apply { put("id", one.id); put("title", one.title); put("at", one.at) })
    invoke.resolve(JSObject().apply { put("waiting", waiting); put("all", waiting.length()) })
  }

  // Secrets. Only Rust asks for these: they are missing from what a page may use.

  @Command fun keepSecret(invoke: Invoke) {
    val args = invoke.parseArgs(KeepSecretArgs::class.java)
    try { Secrets.keep(activity, args.name, args.value); invoke.resolve() } catch (e: Exception) { invoke.reject(e.message ?: "the keystore refused") }
  }

  @Command fun secret(invoke: Invoke) {
    try {
      val value = Secrets.get(activity, invoke.parseArgs(SecretArgs::class.java).name)
      invoke.resolve(JSObject().apply { put("value", value) })
    } catch (e: Exception) {
      // After a phone was restored from a backup, the old secrets cannot be opened any more. Then
      // there are none, and somebody signs in again.
      app.tauri.Logger.error("Could not open a secret", e)
      invoke.resolve(JSObject())
    }
  }

  // Sharing.

  @Command fun share(invoke: Invoke) {
    val args = invoke.parseArgs(ShareArgs::class.java)
    val files = ArrayList(args.files.map { FileProvider.getUriForFile(activity, "${activity.packageName}.fileprovider", File(it)) })
    val words = listOfNotNull(args.text, args.url).filter { it.isNotEmpty() }.joinToString("\n")
    val send = Intent(if (files.size > 1) Intent.ACTION_SEND_MULTIPLE else Intent.ACTION_SEND)
    if (words.isNotEmpty()) send.putExtra(Intent.EXTRA_TEXT, words)
    when (files.size) {
      0 -> send.type = "text/plain"
      1 -> { send.type = activity.contentResolver.getType(files[0]) ?: "*/*"; send.putExtra(Intent.EXTRA_STREAM, files[0]) }
      else -> { send.type = "*/*"; send.putParcelableArrayListExtra(Intent.EXTRA_STREAM, files) }
    }
    send.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
    activity.startActivity(Intent.createChooser(send, null))
    // Android does not say whether somebody went through with it.
    invoke.resolve(JSObject().apply { put("done", true) })
  }

  /** A link, a tapped notice, or something from another app. */
  private fun take(intent: Intent?) {
    when (intent?.action) {
      Intent.ACTION_VIEW -> { link = intent.dataString ?: return; tellPage() }
      Intent.ACTION_SEND, Intent.ACTION_SEND_MULTIPLE -> {
        val text = intent.getStringExtra(Intent.EXTRA_TEXT)
        val title = intent.getStringExtra(Intent.EXTRA_SUBJECT)
        val files = if (intent.action == Intent.ACTION_SEND) listOfNotNull(IntentCompat.getParcelableExtra(intent, Intent.EXTRA_STREAM, Uri::class.java))
          else IntentCompat.getParcelableArrayListExtra(intent, Intent.EXTRA_STREAM, Uri::class.java) ?: arrayListOf()
        // We may read them only as long as this screen lives, so they are copied at once.
        thread {
          val copies = JSArray()
          for (file in files) copy(file)?.let { copies.put(it) }
          if (text != null || copies.length() > 0) {
            synchronized(shared) { shared.add(JSObject().apply { put("text", text); put("title", title); put("files", copies) }) }
            tellPage()
          }
        }
      }
      else -> return
    }
    // Turning the phone must not bring it again.
    activity.intent = Intent(activity, activity.javaClass)
  }

  private fun copy(file: Uri): JSObject? = try {
    // Another app could name one of our own files, and we would hand it out as if it came from there.
    require(file.scheme == "content" && file.authority?.startsWith(activity.packageName) != true) { "not a file of another app" }
    val from = activity.contentResolver
    val type = from.getType(file)
    var name = "file"
    from.query(file, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { if (it.moveToFirst()) name = it.getString(0) ?: name }
    name = name.replace('/', '_')
    if (!name.contains('.')) MimeTypeMap.getSingleton().getExtensionFromMimeType(type)?.let { name += ".$it" }
    val folder = File(Handed.folder(activity), UUID.randomUUID().toString()).apply { mkdirs() }
    val copy = File(folder, name)
    from.openInputStream(file)!!.use { input -> copy.outputStream().use { input.copyTo(it) } }
    JSObject().apply { put("path", copy.path); put("name", name); put("type", type); put("size", copy.length()) }
  } catch (e: Exception) {
    app.tauri.Logger.error("Could not read what was shared", e)
    null
  }

  private fun tellPage() { main.post { trigger("arrived", JSObject()) } }

  @Command fun arrived(invoke: Invoke) {
    val out = JSObject()
    link?.let { out.put("link", it) }
    link = null
    val all = JSArray()
    synchronized(shared) { shared.forEach { all.put(it) }; shared.clear() }
    out.put("shared", all)
    invoke.resolve(out)
  }
}
