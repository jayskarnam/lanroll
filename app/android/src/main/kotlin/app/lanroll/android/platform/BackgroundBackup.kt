package app.lanroll.android.platform

import android.content.Context
import androidx.work.Constraints
import androidx.work.CoroutineWorker
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.ExistingWorkPolicy
import androidx.work.NetworkType
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.PeriodicWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import app.lanroll.android.LanrollApplication
import java.util.concurrent.TimeUnit

/**
 * Backs up without the app being open. Android runs it only on an unmetered network, so away from
 * home it waits, and it runs soon after the phone joins Wi-Fi. The Wi-Fi's name is never trusted:
 * on any other network the pinned TLS handshake simply fails and nothing is sent.
 */
class BackupWorker(context: Context, params: WorkerParameters) : CoroutineWorker(context, params) {
    override suspend fun doWork(): Result {
        val app = applicationContext as LanrollApplication
        val summary = app.model.sync(shouldStop = { isStopped })
        if (WATCH in tags && app.model.state.value.paired) BackgroundBackup.watchForNewPhotos(applicationContext, ExistingWorkPolicy.APPEND_OR_REPLACE)
        // Another backup is running and Android may stop it, so look again shortly. Otherwise the next
        // run picks up whatever is left.
        return if (summary == null && app.model.state.value.syncing) Result.retry() else Result.success()
    }

    companion object {
        const val WATCH = "lanroll.watch"
    }
}

/**
 * Asks Android to run [BackupWorker] at the right moments. These requests are kept by the system, so
 * they work while the app is closed and after a restart.
 *
 * Not a service that stays running: it would drain the battery just waiting for Wi-Fi and show a
 * permanent notification, and Android 15 stops data-sync services after 6 hours a day anyway.
 *
 * - Coming home: every request waits for unmetered Wi-Fi, so work that came due while the phone was
 *   out runs when it joins.
 * - Already home: a new photo starts a backup within about 2 minutes.
 */
object BackgroundBackup {
    private const val PERIODIC = "lanroll.periodic"
    private const val NEW_PHOTOS = "lanroll.new-photos"
    private const val CATCH_UP = "lanroll.catch-up"

    /** Safe to call at every start. */
    fun start(context: Context) {
        val home = Constraints.Builder().setRequiredNetworkType(NetworkType.UNMETERED).build()
        val periodic = PeriodicWorkRequestBuilder<BackupWorker>(15, TimeUnit.MINUTES).setConstraints(home).build()
        WorkManager.getInstance(context).enqueueUniquePeriodicWork(PERIODIC, ExistingPeriodicWorkPolicy.KEEP, periodic)
        watchForNewPhotos(context, ExistingWorkPolicy.KEEP)
        // When the app was swiped away, WorkManager reschedules everything the next time Android starts
        // it, which cancels the very backup Android started it for. So always look once more.
        val catchUp = OneTimeWorkRequestBuilder<BackupWorker>().setConstraints(home).build()
        WorkManager.getInstance(context).enqueueUniqueWork(CATCH_UP, ExistingWorkPolicy.KEEP, catchUp)
    }

    /** Runs once, soon after a photo or video is added; the worker then queues the next watch behind itself. */
    fun watchForNewPhotos(context: Context, policy: ExistingWorkPolicy) {
        val constraints = Constraints.Builder()
            .setRequiredNetworkType(NetworkType.UNMETERED)
            .addContentUriTrigger(PhotoLibrary.IMAGES, true)
            .addContentUriTrigger(PhotoLibrary.VIDEOS, true)
            .setTriggerContentUpdateDelay(10, TimeUnit.SECONDS)
            .setTriggerContentMaxDelay(2, TimeUnit.MINUTES)
            .build()
        val request = OneTimeWorkRequestBuilder<BackupWorker>().addTag(BackupWorker.WATCH).setConstraints(constraints).build()
        WorkManager.getInstance(context).enqueueUniqueWork(NEW_PHOTOS, policy, request)
    }

    fun stop(context: Context) {
        listOf(PERIODIC, NEW_PHOTOS, CATCH_UP).forEach(WorkManager.getInstance(context)::cancelUniqueWork)
    }
}
