package black.node.phone

import android.content.Context
import android.content.pm.PackageManager
import androidx.work.Constraints
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.ExistingWorkPolicy
import androidx.work.NetworkType
import androidx.work.OneTimeWorkRequest
import androidx.work.OutOfQuotaPolicy
import androidx.work.PeriodicWorkRequest
import androidx.work.WorkManager
import androidx.work.Worker
import androidx.work.WorkerParameters
import java.io.File
import java.util.concurrent.TimeUnit
import org.json.JSONArray
import org.json.JSONObject

/** Work while no page is open: a moment after somebody leaves the app, and now and then. */
class Work(context: Context, params: WorkerParameters) : Worker(context, params) {
  override fun doWork(): Result {
    val context = applicationContext
    // Android may have started us for this alone, so the Rust half is not there yet.
    System.loadLibrary("nbk_" + context.packageName.substringAfterLast('.').replace('-', '_'))
    loaded = true
    run(context.dataDir.path, if (tags.contains(LEFT)) 0 else 1, told(context))
    tell(context)
    Reminders.due(context)
    return Result.success()
  }

  override fun onStopped() = back()

  /** What the Rust half cannot find out by itself. `Told` in `work.rs`. */
  private fun told(context: Context): String {
    val key = try { Secrets.get(context, "server") } catch (e: Exception) { null }
    val others = APPS.filter { it != context.packageName.substringAfterLast('.') && has(context, it) }
    return JSONObject().put("key", key).put("app", context.packageName.substringAfterLast('.')).put("others", JSONArray(others)).put("tell", found(context).path).toString()
  }

  private fun found(context: Context) = File(context.noBackupFilesDir, "tell.json")

  private fun has(context: Context, app: String) = try {
    context.packageManager.getPackageInfo("black.node.$app", 0)
    true
  } catch (e: PackageManager.NameNotFoundException) { false }

  /** Shows what the Rust half found. */
  private fun tell(context: Context) {
    val file = found(context)
    val news = try { JSONObject(file.readText()) } catch (e: Exception) { return }
    file.delete()
    for (one in list(news.optJSONArray("tell"))) Reminders.show(context, one)
    // Without an answer the phone keeps what it has.
    news.optJSONArray("remind")?.let { Reminders.set(context, list(it)) }
  }

  private fun list(all: JSONArray?) = (0 until (all?.length() ?: 0)).map {
    val one = all!!.getJSONObject(it)
    Reminder().apply { id = one.getString("id"); at = one.optLong("at"); title = one.getString("title"); body = one.optString("body"); link = one.optString("link"); quiet = one.optBoolean("quiet") }
  }

  companion object {
    private const val LEFT = "left"
    /** Also in the manifest, because Android only answers about apps that are named there. */
    private val APPS = listOf("main", "calendar", "chat", "code", "mail", "notes", "tables")
    @Volatile private var loaded = false
    private val online = Constraints.Builder().setRequiredNetworkType(NetworkType.CONNECTED).build()

    // In the shell, `src/work.rs`.
    @JvmStatic private external fun run(folder: String, why: Int, told: String)
    @JvmStatic private external fun stop()

    fun plan(context: Context) {
      val regular = PeriodicWorkRequest.Builder(Work::class.java, 15, TimeUnit.MINUTES).setConstraints(online).build()
      WorkManager.getInstance(context).enqueueUniquePeriodicWork("regular", ExistingPeriodicWorkPolicy.KEEP, regular)
    }

    /** Finishes what is moving. Android gives this some minutes. */
    fun left(context: Context) {
      val rest = OneTimeWorkRequest.Builder(Work::class.java).addTag(LEFT).setConstraints(online).setExpedited(OutOfQuotaPolicy.RUN_AS_NON_EXPEDITED_WORK_REQUEST).build()
      WorkManager.getInstance(context).enqueueUniqueWork(LEFT, ExistingWorkPolicy.REPLACE, rest)
    }

    fun back() { if (loaded) stop() }
  }
}
