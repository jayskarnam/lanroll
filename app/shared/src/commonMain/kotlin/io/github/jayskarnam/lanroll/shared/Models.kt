package io.github.jayskarnam.lanroll.shared

/** A phone's two public keys, as DER SubjectPublicKeyInfo, plus its name. */
class NewPhone(val deviceName: String, val connectionSpki: ByteArray, val approvalSpki: ByteArray)

/** Returned once, to the person's first phone and after every recovery. */
data class RecoverySheet(val nasFingerprint: Fingerprint, val code: RecoveryCode)

/** A successful pairing: the phone's certificate for its connection key. */
class Paired(
    val deviceId: String,
    val userId: String,
    /** DER X.509 certificate for the connection key. */
    val clientCert: ByteArray,
    /** Only for the person's first phone; the app must show it to be printed or saved. */
    val recoverySheet: RecoverySheet?,
)

/** A new phone's request to join, waiting for a paired phone to approve it. */
data class PairRequestCreated(val requestId: String, val code: String)

/** What happened to a pair request. */
sealed class PairStatus {
    data object Waiting : PairStatus()
    data object Denied : PairStatus()
    data object Expired : PairStatus()
    class Approved(val deviceId: String, val userId: String, val clientCert: ByteArray) : PairStatus()
}

/** A request another phone made, shown on a paired phone for approval. */
data class PendingRequest(val requestId: String, val deviceName: String, val code: String, val createdAt: Long)

/** One of the person's phones, as shown before recovery. */
data class DeviceSummary(val id: String, val name: String, val lastSeen: Long?)

/** Whose recovery sheet this is, and their phones (to choose any to keep). */
data class RecoveryCheck(val userName: String, val devices: List<DeviceSummary>)

/** A successful recovery. */
class Recovered(
    val deviceId: String,
    val userId: String,
    val clientCert: ByteArray,
    /** The old sheet no longer works; the app must show this one. */
    val newSheet: RecoverySheet,
    /** How many of the person's other phones were revoked. */
    val revoked: Int,
)

/** One of the calling person's phones. */
data class Device(val id: String, val name: String, val createdAt: Long, val lastSeen: Long?, val thisDevice: Boolean)

/** A security event: phones added, approved, revoked, recoveries. */
data class ActivityEvent(val at: Long, val event: String, val detail: String)

/** Photo or video. A Live Photo is uploaded as one of each. */
enum class Kind(val wire: String) {
    PHOTO("photo"),
    VIDEO("video"),
    ;

    companion object {
        fun parse(s: String) = entries.firstOrNull { it.wire == s } ?: throw FormatException("unknown kind `$s`")
    }
}

/** An item in the person's library or Trash. */
data class Asset(
    val id: String,
    val sha256: String,
    val size: Long,
    val kind: Kind,
    val filename: String,
    val takenAt: Long?,
    val createdAt: Long,
    val trashedAt: Long?,
    val purgeAt: Long?,
) {
    /** Filenames can identify people, so they never appear in logs. */
    override fun toString() = "Asset($id)"
}

/** One page of the library, newest first. */
data class AssetPage(val assets: List<Asset>, val nextCursor: String?)

/** The answer to starting an upload. */
sealed class UploadStart {
    /** Already in this person's library; nothing to send. */
    data class AlreadyThere(val assetId: String) : UploadStart()

    /** Deleted for good on the NAS; don't send it back. */
    data object DeletedOnNas : UploadStart()

    /** Send bytes from [offset]. */
    data class Started(val uploadId: String, val offset: Long) : UploadStart()
}

/** Thumbnail sizes the server keeps: ≈256 px and ≈1024 px. */
enum class ThumbSize(val wire: String) {
    SMALL("s"),
    MEDIUM("m"),
}

/** Largest thumbnail the server accepts. */
const val MAX_THUMBNAIL_BYTES = 512 * 1024

/** Largest chunk the server accepts in one PATCH. */
const val MAX_CHUNK_BYTES = 64L * 1024 * 1024
