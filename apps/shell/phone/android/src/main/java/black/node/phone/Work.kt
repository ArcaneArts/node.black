package black.node.phone

import android.content.Context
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
import java.util.concurrent.TimeUnit

/** Work while no page is open: a moment after somebody leaves the app, and now and then. */
class Work(context: Context, params: WorkerParameters) : Worker(context, params) {
  override fun doWork(): Result {
    val context = applicationContext
    // Android may have started us for this alone, so the Rust half is not there yet.
    System.loadLibrary("nbk_" + context.packageName.substringAfterLast('.').replace('-', '_'))
    loaded = true
    run(context.dataDir.path, if (tags.contains(LEFT)) 0 else 1)
    Reminders.due(context)
    return Result.success()
  }

  override fun onStopped() = back()

  companion object {
    private const val LEFT = "left"
    @Volatile private var loaded = false
    private val online = Constraints.Builder().setRequiredNetworkType(NetworkType.CONNECTED).build()

    // In the shell, `src/work.rs`.
    @JvmStatic private external fun run(folder: String, why: Int)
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
