package io.github.jayskarnam.lanroll.platform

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
import io.github.jayskarnam.lanroll.LanrollApplication
import java.util.concurrent.TimeUnit

/**
 * Backs up without the app being open. Android runs it only on an unmetered network, so away from
 * home it waits, and it runs soon after the phone joins Wi-Fi. The Wi-Fi's name is never trusted:
 * on any other network the pinned TLS handshake simply fails and nothing is sent.
 */
class BackupWorker(context: Context, params: WorkerParameters) : CoroutineWorker(context, params) {
    override suspend fun doWork(): Result {
        val app = applicationContext as LanrollApplication
        app.model.sync(shouldStop = { isStopped })
        if (WATCH in tags && app.model.state.value.paired) BackgroundBackup.watchForNewPhotos(applicationContext, ExistingWorkPolicy.APPEND_OR_REPLACE)
        // Whatever is left is picked up by the next run.
        return Result.success()
    }

    companion object {
        const val WATCH = "lanroll.watch"
    }
}

object BackgroundBackup {
    private const val PERIODIC = "lanroll.periodic"
    private const val NEW_PHOTOS = "lanroll.new-photos"

    /** Safe to call at every start. */
    fun start(context: Context) {
        val home = Constraints.Builder().setRequiredNetworkType(NetworkType.UNMETERED).build()
        val periodic = PeriodicWorkRequestBuilder<BackupWorker>(15, TimeUnit.MINUTES).setConstraints(home).build()
        WorkManager.getInstance(context).enqueueUniquePeriodicWork(PERIODIC, ExistingPeriodicWorkPolicy.KEEP, periodic)
        watchForNewPhotos(context, ExistingWorkPolicy.KEEP)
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
        WorkManager.getInstance(context).cancelUniqueWork(PERIODIC)
        WorkManager.getInstance(context).cancelUniqueWork(NEW_PHOTOS)
    }
}
