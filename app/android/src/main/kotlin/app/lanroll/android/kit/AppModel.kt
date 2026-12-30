package app.lanroll.android.kit

import app.lanroll.shared.ActivityEvent
import app.lanroll.shared.ApprovalCancelled
import app.lanroll.shared.ApprovalSigner
import app.lanroll.shared.Asset
import app.lanroll.shared.AssetPage
import app.lanroll.shared.Device
import app.lanroll.shared.Fingerprint
import app.lanroll.shared.FormatException
import app.lanroll.shared.LanrollClient
import app.lanroll.shared.LanrollException
import app.lanroll.shared.NasAddress
import app.lanroll.shared.NasQr
import app.lanroll.shared.NewPhone
import app.lanroll.shared.PairRequestCreated
import app.lanroll.shared.PairStatus
import app.lanroll.shared.PendingRequest
import app.lanroll.shared.RecoveryCheck
import app.lanroll.shared.RecoverySheet
import app.lanroll.shared.RecoverySheetQr
import app.lanroll.shared.ScannedCode
import app.lanroll.shared.StopReason
import app.lanroll.shared.SyncEngine
import app.lanroll.shared.ThumbSize
import app.lanroll.shared.Transport
import app.lanroll.shared.toHex
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.withContext
import java.security.MessageDigest
import java.util.concurrent.atomic.AtomicBoolean

/** Everything the app needs from the outside world, so tests can swap it. */
class AppDependencies(
    val config: ConfigStore,
    val keys: PhoneKeys,
    val signer: ApprovalSigner,
    val syncStore: FileSyncStore,
    val photos: PhotoProvider,
    val hasPhotoAccess: () -> Boolean,
    val makeTransport: (NasAddress, Fingerprint, () -> ClientIdentity?) -> Transport = ::PinnedTransport,
    val now: () -> Long = System::currentTimeMillis,
)

/** Where a downloaded original goes. [finish] keeps it; [discard] removes what was written. */
interface DownloadTarget {
    fun write(bytes: ByteArray)
    fun finish()
    fun discard()
}

/** The bytes from the NAS don't have the hash it promised. */
class DamagedDownload : Exception()

/** A recovery sheet to show (and print) once. Never printed by `toString`. */
class ShownSheet(val address: String, sheet: RecoverySheet, val qrText: String) {
    val code: String = sheet.code.grouped()
    val fingerprint: String = sheet.nasFingerprint.grouped()
}

/** What the screens show. */
data class UiState(
    val paired: Boolean = false,
    val deviceName: String = "",
    val sheet: ShownSheet? = null,
    val error: String? = null,
    val busy: Boolean = false,
    val syncing: Boolean = false,
    val syncStatus: SyncStatus? = null,
    val lastSync: SyncSummary? = null,
    /** Unix milliseconds. */
    val lastSyncAt: Long? = null,
    val backedUp: Int = 0,
    /** What to update if this app and the NAS can't work together, for the home screen. */
    val updateNeeded: String? = null,
    val joinRequest: PairRequestCreated? = null,
)

/** The app's state and actions. Screens only read [state] and call these methods. */
class AppModel(private val deps: AppDependencies) {
    /** The paired NAS, with one client so its connections are reused. */
    private class Session(val config: PairedConfig, val address: NasAddress, val pin: Fingerprint, val client: LanrollClient)

    @Volatile private var session: Session? = deps.config.load()?.let(::open)
    private var joinTarget: Pair<NasQr, LanrollClient>? = null
    private val syncing = AtomicBoolean(false)
    private val stop = AtomicBoolean(false)

    private val mutableState = MutableStateFlow(UiState(backedUp = deps.syncStore.finishedCount).with(session))
    val state: StateFlow<UiState> = mutableState.asStateFlow()

    fun dismissError() = mutableState.update { it.copy(error = null) }

    /** The person says the recovery sheet is saved; the app doesn't keep it. */
    fun dismissSheet() = mutableState.update { it.copy(sheet = null) }

    // ---- Pairing ----

    /** Reads a scanned QR code or pasted text. */
    fun scan(text: String): ScannedCode? = try {
        ScannedCode.parse(text.trim())
    } catch (e: FormatException) {
        fail(e)
        null
    }

    fun isExpired(code: ScannedCode.Pairing) = code.isExpired(deps.now() / 1000)

    /** First pairing with the admin page's code. Shows the recovery sheet for a person's first phone. */
    suspend fun pair(code: ScannedCode.Pairing, deviceName: String): Boolean = run {
        val phone = newPhone(deviceName)
        val paired = client(code.address, code.fingerprint) { null }.pair(code.code, phone)
        finishPairing(code.address, code.fingerprint, paired.deviceId, paired.userId, phone.deviceName, paired.clientCert)
        paired.recoverySheet?.let { show(code.address, it) }
    }

    /** A new phone asks to join; a paired phone of the same person approves. */
    suspend fun requestJoin(nas: NasQr, deviceName: String): Boolean = run {
        val phone = newPhone(deviceName)
        val client = client(nas.address, nas.fingerprint) { null }
        val request = client.requestPairing(phone)
        joinTarget = nas to client
        mutableState.update { it.copy(joinRequest = request, deviceName = phone.deviceName) }
    }

    /** Checks once whether the request was answered. A dropped connection is just "not yet". */
    suspend fun checkJoin() {
        val request = state.value.joinRequest ?: return
        val (nas, client) = joinTarget ?: return
        val status = try {
            client.pairStatus(request.requestId)
        } catch (e: app.lanroll.shared.TransportException) {
            return
        } catch (e: LanrollException) {
            cancelJoin()
            return fail(e)
        }
        // Cancelled while waiting for the answer.
        if (state.value.joinRequest !== request) return
        when (status) {
            PairStatus.Waiting -> return
            is PairStatus.Approved -> run {
                finishPairing(nas.address, nas.fingerprint, status.deviceId, status.userId, state.value.deviceName, status.clientCert)
            }
            PairStatus.Denied -> mutableState.update { it.copy(error = "The request was declined.") }
            PairStatus.Expired -> mutableState.update { it.copy(error = "The request expired. Try again.") }
        }
        cancelJoin()
    }

    fun cancelJoin() {
        joinTarget = null
        mutableState.update { it.copy(joinRequest = null) }
    }

    // ---- Recovery ----

    suspend fun checkRecovery(sheet: RecoverySheetQr): RecoveryCheck? =
        load { client(sheet.address, sheet.fingerprint) { null }.checkRecovery(sheet.code) }

    /** Recovers with a sheet; the person's other phones are removed unless kept. */
    suspend fun recover(sheet: RecoverySheetQr, keep: Set<String>, deviceName: String): Boolean = run {
        val phone = newPhone(deviceName)
        val done = client(sheet.address, sheet.fingerprint) { null }.recover(sheet.code, phone, keep.toList())
        finishPairing(sheet.address, sheet.fingerprint, done.deviceId, done.userId, phone.deviceName, done.clientCert)
        show(sheet.address, done.newSheet)
    }

    /** What a paired phone shows so a new phone can find this NAS. Holds no secret. */
    fun nasQrText(): String? = session?.let { NasQr(it.address, it.pin).encode() }

    /** Forgets the NAS on this phone (keys, certificate, records). Nothing on the NAS changes. */
    fun forget() {
        stopSync()
        session = null
        deps.keys.delete()
        deps.syncStore.clear()
        deps.config.clear()
        mutableState.update { UiState(error = it.error) }
    }

    // ---- Backup ----

    /** Asks a running backup to pause after the current chunk. */
    fun stopSync() = stop.set(true)

    /** The "Back up now" button. */
    suspend fun backUpNow() {
        if (deps.hasPhotoAccess()) {
            sync()
        } else {
            mutableState.update { it.copy(error = "Allow Lanroll to read your photos and videos in Settings to back them up.") }
        }
    }

    /**
     * Asks the NAS for its version and shows whether something needs updating. Returns false only if the
     * NAS says they can't work together; no answer means nothing is known, so nothing changes.
     */
    suspend fun checkNas(): Boolean {
        val client = session?.client ?: return true
        val info = try {
            client.nasInfo()
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            return state.value.updateNeeded == null
        }
        val problem = ErrorText.message(info.compatibility)
        // Unpaired while waiting for the answer.
        if (session?.client === client) mutableState.update { it.copy(updateNeeded = problem) }
        return problem == null
    }

    /**
     * Backs up what's new. Returns null if not paired, not allowed to read photos, already running, or
     * the NAS and the app are too far apart.
     */
    suspend fun sync(shouldStop: () -> Boolean = { false }): SyncSummary? {
        val client = session?.client ?: return null
        if (!deps.hasPhotoAccess() || !syncing.compareAndSet(false, true)) return null
        stop.set(false)
        mutableState.update { it.copy(syncing = true) }
        try {
            val summary = withContext(Dispatchers.IO) {
                val coordinator = SyncCoordinator(SyncEngine(client, deps.photos, deps.syncStore), deps.syncStore, deps.photos)
                // Only when there is something to send, so an idle check never wakes the network.
                if (coordinator.pending().isNotEmpty() && !checkNas()) return@withContext null
                coordinator.run(
                    progress = { s -> mutableState.update { it.copy(syncStatus = s, backedUp = deps.syncStore.finishedCount) } },
                    shouldStop = { stop.get() || shouldStop() },
                )
            } ?: return null
            if (summary.stopped == StopReason.PHONE_REMOVED) {
                mutableState.update { it.copy(error = ErrorText.message(summary.stopped)) }
                forget()
            } else {
                mutableState.update { it.copy(lastSync = summary, lastSyncAt = deps.now()) }
            }
            return summary
        } finally {
            syncing.set(false)
            mutableState.update { it.copy(syncing = false, syncStatus = null, backedUp = deps.syncStore.finishedCount) }
        }
    }

    // ---- Library and Trash ----

    suspend fun assets(cursor: String?): AssetPage? = load { paired().assets(cursor, limit = 60) }

    /** JPEG bytes, or null if there's no thumbnail (or no connection). */
    suspend fun thumbnail(assetId: String, size: ThumbSize): ByteArray? = try {
        session?.client?.thumbnail(assetId, size)
    } catch (e: CancellationException) {
        throw e
    } catch (e: Exception) {
        null
    }

    /** Downloads the original in pieces, checks its hash, and only then keeps it. */
    suspend fun download(asset: Asset, open: () -> DownloadTarget): Boolean = run {
        withContext(Dispatchers.IO) {
            val client = paired()
            val target = open()
            try {
                val hash = MessageDigest.getInstance("SHA-256")
                var offset = 0L
                while (offset < asset.size) {
                    val end = minOf(offset + DOWNLOAD_CHUNK, asset.size) - 1
                    val bytes = client.original(asset.id, offset, end)
                    if (bytes.size.toLong() != end - offset + 1) throw DamagedDownload()
                    hash.update(bytes)
                    target.write(bytes)
                    offset = end + 1
                }
                if (hash.digest().toHex() != asset.sha256) throw DamagedDownload()
                target.finish()
            } catch (e: Exception) {
                target.discard()
                throw e
            }
        }
    }

    /** Moves to the NAS Trash. Asks for fingerprint, face or PIN. */
    suspend fun delete(asset: Asset): Boolean = run { paired().delete(asset.id) }

    suspend fun trash(): List<Asset>? = load { paired().trash() }

    suspend fun restore(asset: Asset): Boolean = run { paired().restore(asset.id) }

    /** Deletes for good (asks for fingerprint, face or PIN). `null` empties the Trash. */
    suspend fun purge(ids: List<String>?): Boolean = run { paired().purge(ids) }

    // ---- Phones ----

    suspend fun devices(): List<Device>? = load { paired().devices() }

    suspend fun pendingRequests(): List<PendingRequest>? = load { paired().pendingRequests() }

    suspend fun activity(): List<ActivityEvent>? = load { paired().activity() }

    suspend fun approve(request: PendingRequest): Boolean = run { paired().approve(request.requestId, request.code) }

    suspend fun deny(request: PendingRequest): Boolean = run { paired().deny(request.requestId) }

    /** Removes a phone (asks for fingerprint, face or PIN). Removing this phone also forgets the NAS here. */
    suspend fun revoke(device: Device): Boolean {
        val ok = run { paired().revoke(device.id) }
        if (ok && device.thisDevice) forget()
        return ok
    }

    // ---- Plumbing ----

    private class NotPaired : Exception()

    private fun paired(): LanrollClient = session?.client ?: throw NotPaired()

    private fun UiState.with(s: Session?) = copy(paired = s != null, deviceName = s?.config?.deviceName ?: "")

    private fun show(address: NasAddress, sheet: RecoverySheet) {
        val qr = RecoverySheetQr(address, sheet.nasFingerprint, sheet.code).encode()
        mutableState.update { it.copy(sheet = ShownSheet(address.toString(), sheet, qr)) }
    }

    private suspend fun newPhone(name: String): NewPhone {
        val keys = withContext(Dispatchers.IO) { deps.keys.create() }
        return NewPhone(cleanName(name), keys.connection, keys.approval)
    }

    private fun finishPairing(address: NasAddress, pin: Fingerprint, deviceId: String, userId: String, name: String, certificate: ByteArray) {
        val config = PairedConfig(address.toString(), pin.hex, deviceId, userId, name, certificate)
        val opened = open(config) ?: throw FormatException("bad certificate")
        // Records from another NAS or person would hide photos this library doesn't have.
        deps.syncStore.clear()
        deps.config.save(config)
        session = opened
        mutableState.update { it.with(opened).copy(backedUp = 0) }
    }

    /** Null if the saved pairing can't be used any more; the app then asks to pair again. */
    private fun open(config: PairedConfig): Session? = try {
        val address = NasAddress.parse(config.address)
        val pin = Fingerprint.parse(config.fingerprint)
        val certificate = parseCertificate(config.certificate)
        val key = deps.keys.connectionKey()
        if (key == null) null else Session(config, address, pin, client(address, pin) { ClientIdentity(certificate, key) })
    } catch (e: FormatException) {
        null
    } catch (e: java.security.cert.CertificateException) {
        null
    }

    private fun client(address: NasAddress, pin: Fingerprint, identity: () -> ClientIdentity?) =
        LanrollClient(deps.makeTransport(address, pin, identity), deps.signer, ::sha256)

    private fun fail(e: Throwable) {
        mutableState.update { it.copy(error = ErrorText.message(e)) }
        if ((e as? LanrollException)?.phoneRemoved == true) forget()
    }

    /** Runs an action with a spinner. Returns true on success; failures become [UiState.error]. */
    private suspend fun run(action: suspend () -> Unit): Boolean {
        mutableState.update { it.copy(busy = true) }
        try {
            return load { action() } != null
        } finally {
            mutableState.update { it.copy(busy = false) }
        }
    }

    /** Reads something. Null on failure, which becomes [UiState.error]. */
    private suspend fun <T : Any> load(action: suspend () -> T): T? = try {
        action()
    } catch (e: CancellationException) {
        throw e
    } catch (e: ApprovalCancelled) {
        null
    } catch (e: Exception) {
        fail(e)
        null
    }

    companion object {
        private const val DOWNLOAD_CHUNK = 8L * 1024 * 1024

        internal fun cleanName(name: String): String = name.trim().take(64).trim().ifEmpty { "Android phone" }
    }
}
