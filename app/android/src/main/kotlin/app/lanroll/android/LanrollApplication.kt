package app.lanroll.android

import android.app.Application
import app.lanroll.android.kit.AppDependencies
import app.lanroll.android.kit.AppModel
import app.lanroll.android.kit.ConfigStore
import app.lanroll.android.kit.FileSyncStore
import app.lanroll.android.platform.BackgroundBackup
import app.lanroll.android.platform.HardwareKeys
import app.lanroll.android.platform.PhotoLibrary
import app.lanroll.android.platform.UserPresence
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import java.io.File

/** Holds the one [AppModel] that the screens and the background backup share. */
class LanrollApplication : Application() {
    lateinit var model: AppModel
        private set
    lateinit var photos: PhotoLibrary
        private set
    lateinit var presence: UserPresence
        private set

    /** Actions outlive the screen that started them: leaving a screen never cuts off a pairing or a delete. */
    val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)

    override fun onCreate() {
        super.onCreate()
        val keys = HardwareKeys(this)
        photos = PhotoLibrary(this)
        presence = UserPresence(keys)
        model = AppModel(
            AppDependencies(
                config = ConfigStore(File(filesDir, "nas.properties")),
                keys = keys,
                signer = presence,
                syncStore = FileSyncStore(File(filesDir, "backup.log")),
                photos = photos,
                hasPhotoAccess = photos::hasAccess,
            ),
        )
        // Automatic backup: Android itself starts BackupWorker when the phone joins Wi-Fi or a photo is
        // added, even if the app is closed. See BackgroundBackup for why this isn't a service of our own.
        scope.launch {
            model.state.map { it.paired }.distinctUntilChanged().collect { paired ->
                if (paired) BackgroundBackup.start(this@LanrollApplication) else BackgroundBackup.stop(this@LanrollApplication)
            }
        }
    }
}
