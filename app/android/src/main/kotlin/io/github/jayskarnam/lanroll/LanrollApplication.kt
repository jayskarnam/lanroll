package io.github.jayskarnam.lanroll

import android.app.Application
import io.github.jayskarnam.lanroll.kit.AppDependencies
import io.github.jayskarnam.lanroll.kit.AppModel
import io.github.jayskarnam.lanroll.kit.ConfigStore
import io.github.jayskarnam.lanroll.kit.FileSyncStore
import io.github.jayskarnam.lanroll.platform.BackgroundBackup
import io.github.jayskarnam.lanroll.platform.HardwareKeys
import io.github.jayskarnam.lanroll.platform.PhotoLibrary
import io.github.jayskarnam.lanroll.platform.UserPresence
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
        scope.launch {
            model.state.map { it.paired }.distinctUntilChanged().collect { paired ->
                if (paired) BackgroundBackup.start(this@LanrollApplication) else BackgroundBackup.stop(this@LanrollApplication)
            }
        }
    }
}
