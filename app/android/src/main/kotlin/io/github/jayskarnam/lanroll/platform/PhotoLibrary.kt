package io.github.jayskarnam.lanroll.platform

import android.Manifest.permission.ACCESS_MEDIA_LOCATION
import android.Manifest.permission.READ_EXTERNAL_STORAGE
import android.Manifest.permission.READ_MEDIA_IMAGES
import android.Manifest.permission.READ_MEDIA_VIDEO
import android.Manifest.permission.READ_MEDIA_VISUAL_USER_SELECTED
import android.content.ContentUris
import android.content.ContentValues
import android.content.Context
import android.content.pm.PackageManager.PERMISSION_GRANTED
import android.graphics.Bitmap
import android.media.ExifInterface
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.os.ParcelFileDescriptor
import android.provider.MediaStore
import android.provider.MediaStore.MediaColumns
import android.util.Size
import io.github.jayskarnam.lanroll.kit.DownloadTarget
import io.github.jayskarnam.lanroll.kit.PhotoItem
import io.github.jayskarnam.lanroll.kit.PhotoProvider
import io.github.jayskarnam.lanroll.shared.Asset
import io.github.jayskarnam.lanroll.shared.Kind
import io.github.jayskarnam.lanroll.shared.LocalItem
import io.github.jayskarnam.lanroll.shared.MAX_THUMBNAIL_BYTES
import io.github.jayskarnam.lanroll.shared.ThumbSize
import io.github.jayskarnam.lanroll.shared.toHex
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.io.ByteArrayOutputStream
import java.io.FileInputStream
import java.io.IOException
import java.net.URLConnection
import java.nio.ByteBuffer
import java.security.MessageDigest
import java.time.LocalDateTime
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.format.DateTimeParseException

/** Reads the phone's photos and videos through MediaStore. Never changes or deletes any of them. */
class PhotoLibrary(private val context: Context) : PhotoProvider {
    private val resolver = context.contentResolver

    override fun items(): List<PhotoItem> =
        (query(IMAGES, Kind.PHOTO) + query(VIDEOS, Kind.VIDEO)).sortedBy { it.takenAt ?: 0 }

    private fun query(collection: Uri, kind: Kind): List<PhotoItem> {
        val columns = arrayOf(
            MediaColumns._ID, MediaColumns.DISPLAY_NAME, MediaColumns.DATE_TAKEN, MediaColumns.DATE_MODIFIED,
        )
        val cursor = resolver.query(collection, columns, null, null, null) ?: return emptyList()
        return cursor.use { c ->
            List(c.count) {
                c.moveToNext()
                // An edited photo gets a new date, so the edit is backed up as well.
                PhotoItem(
                    localId = "${kind.wire}:${c.getLong(0)}:${c.getLong(3)}",
                    filename = c.getString(1) ?: "unnamed",
                    takenAt = if (c.isNull(2)) null else c.getLong(2) / 1000,
                    kind = kind,
                )
            }
        }
    }

    override fun size(item: PhotoItem): Long? = open(item.localId) { it.statSize.takeIf { size -> size > 0 } }

    /**
     * MediaStore leaves the date out when a photo's file is much newer than the photo, for example
     * after copying from an old phone. Then the camera's own date counts, or else the file's.
     */
    override fun takenAt(item: PhotoItem): Long? =
        item.takenAt ?: open(item.localId) { cameraDate(it) } ?: item.localId.substringAfterLast(':').toLong()

    private fun cameraDate(file: ParcelFileDescriptor): Long? {
        val text = ExifInterface(file.fileDescriptor).getAttribute(ExifInterface.TAG_DATETIME_ORIGINAL) ?: return null
        return try {
            LocalDateTime.parse(text, EXIF_DATE).atZone(ZoneId.systemDefault()).toEpochSecond()
        } catch (e: DateTimeParseException) {
            null
        }
    }

    override suspend fun sha256(item: LocalItem): String? = withContext(Dispatchers.IO) {
        open(item.localId) { file ->
            val hash = MessageDigest.getInstance("SHA-256")
            val buffer = ByteArray(1024 * 1024)
            val input = FileInputStream(file.fileDescriptor)
            while (true) {
                val n = input.read(buffer)
                if (n < 0) break
                hash.update(buffer, 0, n)
            }
            hash.digest().toHex()
        }
    }

    override suspend fun read(item: LocalItem, offset: Long, length: Int): ByteArray? = withContext(Dispatchers.IO) {
        open(item.localId) { file ->
            val buffer = ByteBuffer.allocate(length)
            val channel = FileInputStream(file.fileDescriptor).channel.position(offset)
            while (buffer.hasRemaining()) if (channel.read(buffer) < 0) break
            buffer.array().copyOf(buffer.position())
        }
    }

    override suspend fun thumbnail(item: LocalItem, size: ThumbSize): ByteArray? = withContext(Dispatchers.IO) {
        val px = if (size == ThumbSize.SMALL) 256 else 1024
        try {
            val bitmap = resolver.loadThumbnail(uri(item.localId), Size(px, px), null)
            // Lower the quality until it fits the server's limit.
            listOf(80, 60, 40, 20).firstNotNullOfOrNull { quality ->
                ByteArrayOutputStream().also { bitmap.compress(Bitmap.CompressFormat.JPEG, quality, it) }
                    .toByteArray().takeIf { it.size <= MAX_THUMBNAIL_BYTES }
            }
        } catch (e: IOException) {
            null
        }
    }

    private fun uri(localId: String): Uri {
        val (kind, id) = localId.split(":")
        return ContentUris.withAppendedId(if (kind == Kind.VIDEO.wire) VIDEOS else IMAGES, id.toLong())
    }

    /** Opens the untouched original, with the photo's location. Null if it can't be read any more. */
    private fun <T> open(localId: String, use: (ParcelFileDescriptor) -> T): T? = try {
        resolver.openFileDescriptor(MediaStore.setRequireOriginal(uri(localId)), "r")?.use(use)
    } catch (e: IOException) {
        null
    } catch (e: SecurityException) {
        null
    } catch (e: UnsupportedOperationException) {
        // MediaStore says this when the location permission is missing.
        null
    }

    /** Saves a photo or video from the NAS to this phone, hidden from other apps until it's complete. */
    fun save(asset: Asset): DownloadTarget {
        val video = asset.kind == Kind.VIDEO
        val folder = if (video) Environment.DIRECTORY_MOVIES else Environment.DIRECTORY_PICTURES
        val mime = URLConnection.guessContentTypeFromName(asset.filename)
            ?: android.webkit.MimeTypeMap.getSingleton().getMimeTypeFromExtension(asset.filename.substringAfterLast('.', "").lowercase())
            ?: if (video) "video/mp4" else "image/jpeg"
        val values = ContentValues().apply {
            put(MediaColumns.DISPLAY_NAME, asset.filename)
            put(MediaColumns.MIME_TYPE, mime)
            put(MediaColumns.RELATIVE_PATH, "$folder/Lanroll")
            put(MediaColumns.IS_PENDING, 1)
            asset.takenAt?.let { put(MediaColumns.DATE_TAKEN, it * 1000) }
        }
        val uri = resolver.insert(if (video) VIDEOS else IMAGES, values) ?: throw IOException("can't save")
        val out = resolver.openOutputStream(uri) ?: throw IOException("can't save")
        return object : DownloadTarget {
            override fun write(bytes: ByteArray) = out.write(bytes)
            override fun finish() {
                out.close()
                resolver.update(uri, ContentValues().apply { put(MediaColumns.IS_PENDING, 0) }, null, null)
            }

            // Only ever the unfinished file this download created.
            override fun discard() {
                out.close()
                resolver.delete(uri, null, null)
            }
        }
    }

    fun hasAccess(): Boolean {
        fun granted(permission: String) = context.checkSelfPermission(permission) == PERMISSION_GRANTED
        val reads = when {
            Build.VERSION.SDK_INT >= 34 -> granted(READ_MEDIA_IMAGES) || granted(READ_MEDIA_VISUAL_USER_SELECTED)
            Build.VERSION.SDK_INT >= 33 -> granted(READ_MEDIA_IMAGES)
            else -> granted(READ_EXTERNAL_STORAGE)
        }
        return reads && granted(ACCESS_MEDIA_LOCATION)
    }

    companion object {
        val IMAGES: Uri = MediaStore.Images.Media.EXTERNAL_CONTENT_URI
        val VIDEOS: Uri = MediaStore.Video.Media.EXTERNAL_CONTENT_URI

        private val EXIF_DATE = DateTimeFormatter.ofPattern("yyyy:MM:dd HH:mm:ss")

        /** What to ask for before the first backup. */
        val PERMISSIONS: Array<String> = when {
            Build.VERSION.SDK_INT >= 34 ->
                arrayOf(READ_MEDIA_IMAGES, READ_MEDIA_VIDEO, READ_MEDIA_VISUAL_USER_SELECTED, ACCESS_MEDIA_LOCATION)
            Build.VERSION.SDK_INT >= 33 -> arrayOf(READ_MEDIA_IMAGES, READ_MEDIA_VIDEO, ACCESS_MEDIA_LOCATION)
            else -> arrayOf(READ_EXTERNAL_STORAGE, ACCESS_MEDIA_LOCATION)
        }
    }
}
