package io.github.jayskarnam.lanroll.kit

import io.github.jayskarnam.lanroll.shared.ItemState
import io.github.jayskarnam.lanroll.shared.SyncStore
import java.io.File
import java.io.IOException

/**
 * Remembers how far each photo got, so a backup resumes after the app is stopped. Holds hashes and
 * NAS ids only: no filenames.
 *
 * Each change is one line added to the end of the file, so a library of many thousands of photos
 * isn't rewritten for every photo. Opening the file tidies it up. A line cut short by a crash is
 * ignored; that photo is simply checked again.
 */
class FileSyncStore(private val file: File) : SyncStore {
    private val states = HashMap<String, ItemState>()

    init {
        var lines = 0
        try {
            file.forEachLine {
                lines++
                apply(it)
            }
        } catch (e: IOException) {
            // No file yet, or unreadable: start again. Nothing is uploaded twice, the NAS knows the hashes.
        }
        if (lines > states.size) {
            replaceFile(file) { out -> states.forEach { (id, s) -> out.write(line(id, s).toByteArray()) } }
        }
    }

    @Synchronized
    override fun get(localId: String): ItemState? = states[localId]

    @Synchronized
    override fun put(localId: String, state: ItemState) {
        states[localId] = state
        file.appendText(line(localId, state))
    }

    @Synchronized
    override fun remove(localId: String) {
        if (states.remove(localId) != null) file.appendText("$localId\t$REMOVED\t-\t$END\n")
    }

    /** Forgets everything (after unpairing). */
    @Synchronized
    fun clear() {
        states.clear()
        file.delete()
    }

    /** How many items are fully backed up (or deleted for good on the NAS). */
    @get:Synchronized
    val finishedCount: Int get() = states.values.count { it.finished }

    fun isFinished(localId: String): Boolean = get(localId)?.finished ?: false

    private fun line(id: String, s: ItemState): String {
        val fields = when (s) {
            is ItemState.Hashed -> listOf("hashed", s.sha256)
            is ItemState.Uploading -> listOf("uploading", s.sha256, s.uploadId)
            is ItemState.Uploaded -> listOf(if (s.thumbnailsDone) "done" else "uploaded", s.sha256, s.assetId)
            is ItemState.DeletedOnNas -> listOf("deleted", s.sha256)
        }
        return (listOf(id) + fields + END).joinToString("\t", postfix = "\n")
    }

    private fun apply(line: String) {
        val f = line.split('\t')
        if (f.size < 4 || f.last() != END) return
        val (id, state, sha) = f
        val nasId = f[3]
        when (state) {
            "hashed" -> states[id] = ItemState.Hashed(sha)
            "uploading" -> states[id] = ItemState.Uploading(sha, nasId)
            "uploaded" -> states[id] = ItemState.Uploaded(sha, nasId, thumbnailsDone = false)
            "done" -> states[id] = ItemState.Uploaded(sha, nasId, thumbnailsDone = true)
            "deleted" -> states[id] = ItemState.DeletedOnNas(sha)
            REMOVED -> states.remove(id)
        }
    }

    private companion object {
        const val REMOVED = "removed"
        const val END = "."
    }
}
