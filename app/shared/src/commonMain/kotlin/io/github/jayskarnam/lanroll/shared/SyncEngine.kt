package io.github.jayskarnam.lanroll.shared

/** A photo or video in the phone's library. */
data class LocalItem(
    /** The platform's id (`PHAsset.localIdentifier`, MediaStore id + resource). */
    val localId: String,
    val filename: String,
    val size: Long,
    /** Unix seconds, if known. */
    val takenAt: Long?,
    val kind: Kind,
) {
    /** Filenames can identify people, so they never appear in logs. */
    override fun toString() = "LocalItem($localId)"
}

/** Reads items from the phone's library. Implemented natively. */
interface MediaSource {
    /** SHA-256 of the item's original bytes as 64 lowercase hex characters, or null if it can't be read. */
    suspend fun sha256(item: LocalItem): String?

    /** Up to [length] bytes from [offset] (fewer only at the end), or null if it can't be read. */
    suspend fun read(item: LocalItem, offset: Long, length: Int): ByteArray?

    /** A JPEG thumbnail made by the OS, or null if it can't make one. */
    suspend fun thumbnail(item: LocalItem, size: ThumbSize): ByteArray?
}

/** Where an item got to, saved so sync can resume after the app is stopped. */
sealed class ItemState {
    abstract val sha256: String

    data class Hashed(override val sha256: String) : ItemState()
    data class Uploading(override val sha256: String, val uploadId: String) : ItemState()

    /** On the NAS; thumbnails may still be missing. */
    data class Uploaded(override val sha256: String, val assetId: String, val thumbnailsDone: Boolean) : ItemState()

    /** Deleted for good on the NAS; never sent again. */
    data class DeletedOnNas(override val sha256: String) : ItemState()

    val finished: Boolean get() = this is DeletedOnNas || (this is Uploaded && thumbnailsDone)
}

/** Persists [ItemState]s. Implemented natively (a small database file). */
interface SyncStore {
    suspend fun get(localId: String): ItemState?
    suspend fun put(localId: String, state: ItemState)
    suspend fun remove(localId: String)
}

/** What one sync run did. */
data class SyncReport(
    val uploaded: Int = 0,
    val alreadyThere: Int = 0,
    val skippedDeletedOnNas: Int = 0,
    val failed: Int = 0,
    val bytesSent: Long = 0,
    /** Why the run stopped before the end, if it did. */
    val stoppedBecause: StopReason? = null,
)

enum class StopReason {
    /** The NAS couldn't be reached; try again when home. */
    CONNECTION_LOST,

    /** This phone was revoked; the app must stop syncing and offer to pair again. */
    PHONE_REMOVED,

    /** The app asked to stop (for example, the OS ended background time). */
    CANCELLED,
}

/** Progress for the UI: item [index] of [total], [sent] of [size] bytes. */
fun interface SyncProgress {
    fun update(index: Int, total: Int, sent: Long, size: Long)
}

/**
 * Backs up [LocalItem]s to the NAS: hash, start (or skip duplicates), send in
 * chunks, resume after drops, complete, then upload thumbnails. Never deletes
 * anything, on the phone or on the NAS.
 */
class SyncEngine(
    private val client: LanrollClient,
    private val source: MediaSource,
    private val store: SyncStore,
    private val chunkSize: Int = 8 * 1024 * 1024,
) {
    init {
        require(chunkSize in 1..MAX_CHUNK_BYTES) { "chunk size must be 1 byte to 64 MiB" }
    }

    /** Syncs [items] in order. [shouldStop] is checked between chunks. */
    @Throws(Exception::class)
    suspend fun sync(
        items: List<LocalItem>,
        progress: SyncProgress = SyncProgress { _, _, _, _ -> },
        shouldStop: () -> Boolean = { false },
    ): SyncReport {
        var report = SyncReport()
        for ((index, item) in items.withIndex()) {
            if (shouldStop()) return report.copy(stoppedBecause = StopReason.CANCELLED)
            val outcome = try {
                syncOne(item, shouldStop) { sent -> progress.update(index, items.size, sent, item.size) }
            } catch (e: TransportException) {
                return report.copy(stoppedBecause = StopReason.CONNECTION_LOST)
            } catch (e: LanrollException) {
                if (e.phoneRemoved) return report.copy(stoppedBecause = StopReason.PHONE_REMOVED)
                Outcome.Failed
            } catch (e: FormatException) {
                Outcome.Failed
            } catch (e: Cancelled) {
                return report.copy(stoppedBecause = StopReason.CANCELLED)
            }
            report = when (outcome) {
                is Outcome.Sent -> report.copy(uploaded = report.uploaded + 1, bytesSent = report.bytesSent + outcome.bytes)
                Outcome.AlreadyThere -> report.copy(alreadyThere = report.alreadyThere + 1)
                Outcome.DeletedOnNas -> report.copy(skippedDeletedOnNas = report.skippedDeletedOnNas + 1)
                Outcome.NothingToDo -> report
                Outcome.Failed -> report.copy(failed = report.failed + 1)
            }
        }
        return report
    }

    private sealed class Outcome {
        class Sent(val bytes: Long) : Outcome()
        data object AlreadyThere : Outcome()
        data object DeletedOnNas : Outcome()
        data object NothingToDo : Outcome()
        data object Failed : Outcome()
    }

    private class Cancelled : Exception()

    private suspend fun syncOne(item: LocalItem, shouldStop: () -> Boolean, onSent: (Long) -> Unit): Outcome {
        var state = store.get(item.localId)
        if (state != null && state.finished) return Outcome.NothingToDo
        if (state is ItemState.Uploaded) {
            uploadThumbnails(item, state)
            return Outcome.NothingToDo
        }
        if (state == null) {
            state = ItemState.Hashed(source.sha256(item) ?: throw FormatException("can't read the item"))
            store.put(item.localId, state)
        }
        val sha = state.sha256

        val (uploadId, startOffset) = when (val start = client.beginUpload(sha, item.size, item.filename, item.takenAt, item.kind)) {
            is UploadStart.AlreadyThere -> {
                val done = ItemState.Uploaded(sha, start.assetId, thumbnailsDone = false)
                store.put(item.localId, done)
                uploadThumbnails(item, done)
                return Outcome.AlreadyThere
            }
            UploadStart.DeletedOnNas -> {
                store.put(item.localId, ItemState.DeletedOnNas(sha))
                return Outcome.DeletedOnNas
            }
            is UploadStart.Started -> start.uploadId to start.offset
        }
        store.put(item.localId, ItemState.Uploading(sha, uploadId))

        var offset = startOffset
        var sent = 0L
        while (offset < item.size) {
            val length = minOf(chunkSize.toLong(), item.size - offset).toInt()
            val bytes = source.read(item, offset, length) ?: throw FormatException("can't read the item")
            if (bytes.isEmpty()) throw FormatException("file is shorter than expected")
            offset = try {
                client.appendUpload(uploadId, offset, bytes).also { sent += it - offset }
            } catch (e: LanrollException) {
                // The server has a different idea of where we are (a chunk landed
                // but the answer was lost): ask, and carry on from there.
                if (e.code != "offset_mismatch") throw e
                client.uploadOffset(uploadId)
            }
            onSent(offset)
            if (offset < item.size && shouldStop()) throw Cancelled()
        }

        val assetId = try {
            client.completeUpload(uploadId)
        } catch (e: LanrollException) {
            // The file changed while uploading, or was damaged in transit: start
            // over from a fresh hash next time.
            if (e.code == "hash_mismatch") store.remove(item.localId)
            throw e
        }
        val done = ItemState.Uploaded(sha, assetId, thumbnailsDone = false)
        store.put(item.localId, done)
        uploadThumbnails(item, done)
        return Outcome.Sent(sent)
    }

    /** Thumbnails are best effort: a failure leaves them for the next run. */
    private suspend fun uploadThumbnails(item: LocalItem, state: ItemState.Uploaded) {
        for (size in ThumbSize.entries) {
            val jpeg = source.thumbnail(item, size) ?: continue
            if (jpeg.size > MAX_THUMBNAIL_BYTES) continue
            try {
                client.putThumbnail(state.assetId, size, jpeg)
            } catch (e: LanrollException) {
                if (e.phoneRemoved) throw e
                return
            }
        }
        store.put(item.localId, state.copy(thumbnailsDone = true))
    }
}

/**
 * For "Restore all to this phone": which NAS items the phone doesn't have yet,
 * by SHA-256, keeping the library's order.
 */
fun missingOnPhone(nas: List<Asset>, phoneSha256s: Set<String>): List<Asset> =
    nas.filter { it.sha256 !in phoneSha256s }.distinctBy { it.sha256 }
