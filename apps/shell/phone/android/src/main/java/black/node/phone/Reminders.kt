package black.node.phone

import android.app.AlarmManager
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import androidx.core.app.NotificationCompat
import app.tauri.annotation.InvokeArg
import org.json.JSONArray
import org.json.JSONObject

@InvokeArg class Reminder {
  lateinit var id: String
  var at: Long = 0
  lateinit var title: String
  var body: String = ""
  var link: String = ""
  /** On the list, without a sound. */
  var quiet: Boolean = false
}

@InvokeArg class AllReminders { var all: List<Reminder> = emptyList() }

/**
 * Notices at a time. We keep the list, and Android only ever knows about the next one. So there is
 * no limit, and after a restart nothing is lost: what was due in the meantime is shown at once.
 */
internal object Reminders {
  private const val CHANNEL = "reminders"

  private fun store(context: Context) = context.getSharedPreferences("reminders", Context.MODE_PRIVATE)

  @Synchronized fun all(context: Context): List<Reminder> {
    val kept = JSONArray(store(context).getString("all", "[]"))
    return (0 until kept.length()).map { kept.getJSONObject(it) }.map { one ->
      Reminder().apply { id = one.getString("id"); at = one.getLong("at"); title = one.getString("title"); body = one.optString("body"); link = one.optString("link") }
    }.sortedBy { it.at }
  }

  @Synchronized private fun keep(context: Context, all: List<Reminder>) {
    val out = JSONArray()
    for (one in all) out.put(JSONObject().put("id", one.id).put("at", one.at).put("title", one.title).put("body", one.body).put("link", one.link))
    store(context).edit().putString("all", out.toString()).commit()
  }

  fun set(context: Context, all: List<Reminder>) {
    val now = System.currentTimeMillis()
    keep(context, all.filter { it.at > now })
    plan(context)
  }

  /** Shows what is due, and plans the next. */
  @Synchronized fun due(context: Context) {
    val (past, later) = all(context).partition { it.at <= System.currentTimeMillis() }
    // Shown first and crossed off second. If we die in between it is shown again, over itself.
    past.forEach { show(context, it) }
    keep(context, later)
    plan(context)
  }

  private fun plan(context: Context) {
    val clock = context.getSystemService(AlarmManager::class.java)
    val wake = PendingIntent.getBroadcast(context, 0, Intent(context, Due::class.java), PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
    val next = all(context).firstOrNull() ?: return clock.cancel(wake)
    // To the minute where the app may, as a calendar does. Otherwise Android takes a few minutes.
    if (Build.VERSION.SDK_INT < 31 || clock.canScheduleExactAlarms()) clock.setExactAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, next.at, wake)
    else clock.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, next.at, wake)
  }

  fun show(context: Context, one: Reminder) {
    val board = context.getSystemService(NotificationManager::class.java)
    val name = context.applicationInfo.loadLabel(context.packageManager)
    val channel = if (one.quiet) "$CHANNEL.quiet" else CHANNEL
    board.createNotificationChannel(if (one.quiet) NotificationChannel(channel, "$name, quiet hours", NotificationManager.IMPORTANCE_LOW) else NotificationChannel(channel, name, NotificationManager.IMPORTANCE_HIGH))
    val open = context.packageManager.getLaunchIntentForPackage(context.packageName)!!
    // The same as a link from outside, so there is one way in.
    if (one.link.isNotEmpty()) open.setAction(Intent.ACTION_VIEW).setData(Uri.parse("${context.packageName.substringAfterLast('.').let { "nbk-$it" }}:/${one.link}"))
    val tap = PendingIntent.getActivity(context, one.id.hashCode(), open, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
    board.notify(one.id, 0, NotificationCompat.Builder(context, channel)
      .setSmallIcon(R.drawable.nbk_notice).setContentTitle(one.title).setContentText(one.body.ifEmpty { null })
      .setStyle(NotificationCompat.BigTextStyle().bigText(one.body)).setContentIntent(tap).setAutoCancel(true)
      .setPriority(if (one.quiet) NotificationCompat.PRIORITY_LOW else NotificationCompat.PRIORITY_HIGH).setWhen(if (one.at > 0) one.at else System.currentTimeMillis()).build())
  }
}

/** Android wakes this when a reminder is due, after a restart, and when the clock was changed. */
class Due : BroadcastReceiver() {
  override fun onReceive(context: Context, intent: Intent?) = Reminders.due(context)
}
