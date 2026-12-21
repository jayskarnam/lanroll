package io.github.jayskarnam.lanroll.kit

import io.github.jayskarnam.lanroll.shared.Kind
import io.github.jayskarnam.lanroll.shared.LocalItem
import io.github.jayskarnam.lanroll.shared.MediaSource
import io.github.jayskarnam.lanroll.shared.StopReason
import io.github.jayskarnam.lanroll.shared.SyncEngine

/** A photo or video in the phone's library. */
class PhotoItem(
    val localId: String,
    val filename: String,
    /** Unix seconds, if the phone's photo index knows it. */
    val takenAt: Long?,
    val kind: Kind,
)

/** The phone's photo library. `PhotoLibrary` reads MediaStore; tests use a fake. */
interface PhotoProvider : MediaSource {
    /** Oldest first. */
    fun items(): List<PhotoItem>

    /** Size of the original in bytes, or null if it can't be read. */
    fun size(item: PhotoItem): Long?

    /** When it was taken, looking inside the file if the phone's photo index doesn't know. */
    fun takenAt(item: PhotoItem): Long? = item.takenAt
}

/** What a backup did, for the home screen. */
data class SyncSummary(
    val uploaded: Int = 0,
    val alreadyThere: Int = 0,
    val skipped: Int = 0,
    val failed: Int = 0,
    val bytes: Long = 0,
    val remaining: Int = 0,
    val stopped: StopReason? = null,
)

/** Live progress for the home screen. */
data class SyncStatus(val done: Int, val total: Int)

/** Runs the shared [SyncEngine] over the photo library, a batch at a time. */
class SyncCoordinator(
    private val engine: SyncEngine,
    private val store: FileSyncStore,
    private val photos: PhotoProvider,
    private val batchSize: Int = 20,
) {
    /** Items not yet fully backed up. */
    fun pending(): List<PhotoItem> = photos.items().filterNot { store.isFinished(it.localId) }

    suspend fun run(progress: (SyncStatus) -> Unit = {}, shouldStop: () -> Boolean = { false }): SyncSummary {
        val todo = pending()
        var sum = SyncSummary()
        var started = 0
        progress(SyncStatus(0, todo.size))
        for (batch in todo.chunked(batchSize)) {
            val items = batch.mapNotNull(::localItem)
            sum = sum.copy(failed = sum.failed + batch.size - items.size)
            val report = engine.sync(items, { index, _, _, _ -> progress(SyncStatus(started + index, todo.size)) }, shouldStop)
            started += batch.size
            sum = sum.copy(
                uploaded = sum.uploaded + report.uploaded,
                alreadyThere = sum.alreadyThere + report.alreadyThere,
                skipped = sum.skipped + report.skippedDeletedOnNas,
                failed = sum.failed + report.failed,
                bytes = sum.bytes + report.bytesSent,
                stopped = report.stoppedBecause,
            )
            if (sum.stopped != null) break
            progress(SyncStatus(started, todo.size))
        }
        return sum.copy(remaining = pending().size)
    }

    private fun localItem(item: PhotoItem): LocalItem? {
        val size = photos.size(item)?.takeIf { it > 0 } ?: return null
        return LocalItem(item.localId, cleanFilename(item.filename), size, photos.takenAt(item), item.kind)
    }

    companion object {
        /** The NAS takes 1–255 bytes without slashes or control characters. Keeps the extension. */
        fun cleanFilename(name: String): String {
            val clean = name.map { if (it == '/' || it == '\\' || it.isISOControl()) '_' else it }.joinToString("").ifEmpty { "unnamed" }
            if (clean.encodeToByteArray().size <= 255) return clean
            val extension = clean.substringAfterLast('.', "").takeIf { it.length in 1..10 }?.let { ".$it" } ?: ""
            var stem = clean.removeSuffix(extension)
            while ((stem + extension).encodeToByteArray().size > 255) {
                // Drop a whole character, never half of a surrogate pair.
                stem = stem.dropLast(if (stem.last().isLowSurrogate()) 2 else 1)
            }
            return stem + extension
        }
    }
}
