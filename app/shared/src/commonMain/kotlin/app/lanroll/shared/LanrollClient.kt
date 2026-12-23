package app.lanroll.shared

import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.intOrNull
import kotlin.io.encoding.Base64
import kotlin.io.encoding.ExperimentalEncodingApi

/** The text the approval key signs (PROTOCOL.md, "Approval signatures"). */
fun approvalMessage(method: String, pathAndQuery: String, bodySha256Hex: String, nonce: String): ByteArray =
    "lanroll-approval-v1\n$method\n$pathAndQuery\n$bodySha256Hex\n$nonce".encodeToByteArray()

/** Lowercase hex. */
fun ByteArray.toHex(): String = joinToString("") { (it.toInt() and 0xff).toString(16).padStart(2, '0') }

/** Percent-encodes a query value (RFC 3986 unreserved characters pass through). */
internal fun encodeQuery(value: String): String = buildString {
    for (b in value.encodeToByteArray()) {
        val c = (b.toInt() and 0xff).toChar()
        if (c.isLetterOrDigit() && c.code < 128 || c in "-._~") append(c)
        else append('%').append((b.toInt() and 0xff).toString(16).uppercase().padStart(2, '0'))
    }
}

@OptIn(ExperimentalEncodingApi::class)
private fun b64(bytes: ByteArray) = Base64.encode(bytes)

@OptIn(ExperimentalEncodingApi::class)
private fun unb64(text: String): ByteArray =
    try {
        Base64.decode(text)
    } catch (e: IllegalArgumentException) {
        throw FormatException("bad base64")
    }

/**
 * The phone side of the Lanroll API, one method per endpoint. All calls go
 * through [transport]; dangerous ones (delete, purge, approve, revoke) are signed
 * with [signer], which asks for Face ID / fingerprint.
 */
class LanrollClient(private val transport: Transport, private val signer: ApprovalSigner, private val sha256: Sha256) {

    // ---- Pairing and recovery (no client certificate needed) ----

    /** First pairing with the code from the admin page's QR. */
    @Throws(Exception::class)
    suspend fun pair(code: PairingCode, phone: NewPhone): Paired {
        val o = postJson("/v1/pair", phoneFields(phone) + ("pairing_secret" to code.value))
        return Paired(o.string("device_id"), o.string("user_id"), unb64(o.string("client_cert")), sheet(o, "recovery_sheet"))
    }

    /** A new phone asks to join; a paired phone of the same person approves it. */
    @Throws(Exception::class)
    suspend fun requestPairing(phone: NewPhone): PairRequestCreated {
        val o = postJson("/v1/pair/request", phoneFields(phone))
        return PairRequestCreated(o.string("request_id"), o.string("code"))
    }

    /** Polled by the waiting phone. The certificate is handed out once. */
    @Throws(Exception::class)
    suspend fun pairStatus(requestId: String): PairStatus {
        val o = getJson("/v1/pair/status?request_id=${encodeQuery(requestId)}").asObject()
        return when (val s = o.string("state")) {
            "waiting" -> PairStatus.Waiting
            "denied" -> PairStatus.Denied
            "expired" -> PairStatus.Expired
            "approved" -> PairStatus.Approved(o.string("device_id"), o.string("user_id"), unb64(o.string("client_cert")))
            else -> throw FormatException("unknown pairing state `$s`")
        }
    }

    /** Shows whose sheet it is before recovering. Counts as a recovery attempt. */
    @Throws(Exception::class)
    suspend fun checkRecovery(code: RecoveryCode): RecoveryCheck {
        val o = postJson("/v1/recover/check", mapOf("recovery_secret" to code.value))
        val devices = o.array("devices").map { d ->
            val x = d.asObject()
            DeviceSummary(x.string("id"), x.string("name"), x.longOrNull("last_seen"))
        }
        return RecoveryCheck(o.string("user_name"), devices)
    }

    /** Recovers with a sheet. Every phone of that person not in [keepDeviceIds] is revoked. */
    @Throws(Exception::class)
    suspend fun recover(code: RecoveryCode, phone: NewPhone, keepDeviceIds: List<String> = emptyList()): Recovered {
        val fields = phoneFields(phone) + ("recovery_secret" to code.value) + ("keep_device_ids" to keepDeviceIds)
        val o = postJson("/v1/recover", fields)
        val newSheet = sheet(o, "new_recovery_sheet") ?: throw FormatException("`new_recovery_sheet` is missing")
        return Recovered(o.string("device_id"), o.string("user_id"), unb64(o.string("client_cert")), newSheet, o.long("revoked").toInt())
    }

    // ---- The NAS itself ----

    /** The NAS's version and optional features. A NAS too old to know the request still gets an answer. */
    @Throws(Exception::class)
    suspend fun nasInfo(): NasInfo {
        val o = try {
            getJson("/v1/info").asObject()
        } catch (e: LanrollException) {
            if (e.code == "not_found") return NasInfo.BEFORE_INFO else throw e
        }
        val versions = o.array("api_versions").map {
            (it as? JsonPrimitive)?.takeUnless { p -> p.isString }?.intOrNull ?: throw FormatException("`api_versions` must be whole numbers")
        }
        if (versions.isEmpty()) throw FormatException("`api_versions` is empty")
        val features = o.array("features").map {
            (it as? JsonPrimitive)?.takeIf { p -> p.isString }?.content ?: throw FormatException("`features` must be text")
        }
        return NasInfo(o.string("server_version"), versions, features.toSet())
    }

    // ---- Phones ----

    @Throws(Exception::class)
    suspend fun devices(): List<Device> = getJson("/v1/devices").asArrayOf { o ->
        Device(o.string("id"), o.string("name"), o.long("created_at"), o.longOrNull("last_seen"), o.bool("this_device"))
    }

    /** Requests from new phones that this phone may approve. */
    @Throws(Exception::class)
    suspend fun pendingRequests(): List<PendingRequest> = getJson("/v1/pair/requests").asArrayOf { o ->
        PendingRequest(o.string("request_id"), o.string("device_name"), o.string("code"), o.long("created_at"))
    }

    /** Approves a new phone (asks for Face ID / fingerprint). Returns the new phone's id. */
    @Throws(Exception::class)
    suspend fun approve(requestId: String, code: String): String {
        val body = Js.encode(mapOf("request_id" to requestId, "code" to code)).encodeToByteArray()
        return Js.obj(signed("POST", "/v1/pair/approve", body).text()).string("device_id")
    }

    @Throws(Exception::class)
    suspend fun deny(requestId: String) {
        send("POST", "/v1/pair/deny", Js.encode(mapOf("request_id" to requestId)).encodeToByteArray())
    }

    /** Revokes one of the person's phones, including this one (asks for Face ID / fingerprint). */
    @Throws(Exception::class)
    suspend fun revoke(deviceId: String) {
        signed("DELETE", "/v1/devices/${encodeQuery(deviceId)}", null)
    }

    @Throws(Exception::class)
    suspend fun activity(since: Long? = null): List<ActivityEvent> {
        val path = if (since == null) "/v1/activity" else "/v1/activity?since=$since"
        return getJson(path).asArrayOf { o -> ActivityEvent(o.long("at"), o.string("event"), o.string("detail")) }
    }

    // ---- Uploads ----

    @Throws(Exception::class)
    suspend fun beginUpload(sha256Hex: String, size: Long, filename: String, takenAt: Long?, kind: Kind): UploadStart {
        val o = postJson(
            "/v1/uploads",
            mapOf("sha256" to sha256Hex, "size" to size, "filename" to filename, "taken_at" to takenAt, "kind" to kind.wire),
        )
        return when {
            o.bool("duplicate") && o.bool("deleted") -> UploadStart.DeletedOnNas
            o.bool("duplicate") -> UploadStart.AlreadyThere(o.string("asset_id"))
            else -> UploadStart.Started(o.string("upload_id"), o.long("offset"))
        }
    }

    /** Sends bytes starting at [offset]; returns the new offset. */
    @Throws(Exception::class)
    suspend fun appendUpload(uploadId: String, offset: Long, bytes: ByteArray): Long {
        require(bytes.size <= MAX_CHUNK_BYTES) { "chunk too large" }
        val r = send("PATCH", "/v1/uploads/${encodeQuery(uploadId)}", bytes, mapOf("Upload-Offset" to offset.toString()))
        return Js.obj(r.text()).long("offset")
    }

    /** How many bytes the server has (to resume after a dropped connection). */
    @Throws(Exception::class)
    suspend fun uploadOffset(uploadId: String): Long {
        val r = send("HEAD", "/v1/uploads/${encodeQuery(uploadId)}", null)
        return r.headers["upload-offset"]?.toLongOrNull() ?: throw FormatException("`Upload-Offset` is missing")
    }

    /** Asks the server to check the hash. Returns the new asset's id. */
    @Throws(Exception::class)
    suspend fun completeUpload(uploadId: String): String =
        postJson("/v1/uploads/${encodeQuery(uploadId)}/complete", null).string("asset_id")

    @Throws(Exception::class)
    suspend fun putThumbnail(assetId: String, size: ThumbSize, jpeg: ByteArray) {
        send("PUT", "/v1/assets/${encodeQuery(assetId)}/thumbnail/${size.wire}", jpeg, mapOf("Content-Type" to "image/jpeg"))
    }

    /** JPEG bytes, or null if the NAS has none (the app then makes it again). */
    @Throws(Exception::class)
    suspend fun thumbnail(assetId: String, size: ThumbSize): ByteArray? =
        try {
            send("GET", "/v1/assets/${encodeQuery(assetId)}/thumbnail/${size.wire}", null).body
        } catch (e: LanrollException) {
            if (e.code == "not_found") null else throw e
        }

    // ---- Library and Trash ----

    @Throws(Exception::class)
    suspend fun assets(cursor: String? = null, limit: Int = 100): AssetPage {
        val q = "limit=$limit" + (cursor?.let { "&cursor=${encodeQuery(it)}" } ?: "")
        val o = getJson("/v1/assets?$q").asObject()
        return AssetPage(o.array("assets").map { asset(it.asObject()) }, o.stringOrNull("next_cursor"))
    }

    @Throws(Exception::class)
    suspend fun asset(id: String): Asset = asset(getJson("/v1/assets/${encodeQuery(id)}").asObject())

    /** Original bytes, or a range of them for resumable downloads. */
    @Throws(Exception::class)
    suspend fun original(id: String, from: Long = 0, toInclusive: Long? = null): ByteArray {
        val headers = if (from == 0L && toInclusive == null) emptyMap() else mapOf("Range" to "bytes=$from-${toInclusive ?: ""}")
        return send("GET", "/v1/assets/${encodeQuery(id)}/original", null, headers).body
    }

    /** Moves to the NAS Trash (asks for Face ID / fingerprint). Nothing is removed from disk. */
    @Throws(Exception::class)
    suspend fun delete(id: String) {
        signed("DELETE", "/v1/assets/${encodeQuery(id)}", null)
    }

    @Throws(Exception::class)
    suspend fun trash(): List<Asset> = getJson("/v1/trash").asArrayOf(::asset)

    @Throws(Exception::class)
    suspend fun restore(id: String) {
        send("POST", "/v1/trash/${encodeQuery(id)}/restore", null)
    }

    /** Deletes Trash items for good (asks for Face ID / fingerprint). `ids == null` empties the Trash. */
    @Throws(Exception::class)
    suspend fun purge(ids: List<String>?): Int {
        val fields: Map<String, Any?> = if (ids == null) mapOf("all" to true) else mapOf("ids" to ids)
        return Js.obj(signed("POST", "/v1/trash/purge", Js.encode(fields).encodeToByteArray()).text()).long("purged").toInt()
    }

    // ---- Plumbing ----

    private fun phoneFields(phone: NewPhone): Map<String, Any?> = mapOf(
        "device_name" to phone.deviceName,
        "connection_pubkey" to b64(phone.connectionSpki),
        "approval_pubkey" to b64(phone.approvalSpki),
    )

    private fun sheet(o: kotlinx.serialization.json.JsonObject, key: String): RecoverySheet? =
        o.objOrNull(key)?.let { RecoverySheet(Fingerprint.parse(it.string("nas_fingerprint")), RecoveryCode.parse(it.string("code"))) }

    private fun asset(o: kotlinx.serialization.json.JsonObject) = Asset(
        id = o.string("id"),
        sha256 = o.string("sha256"),
        size = o.long("size"),
        kind = Kind.parse(o.string("kind")),
        filename = o.string("filename"),
        takenAt = o.longOrNull("taken_at"),
        createdAt = o.long("created_at"),
        trashedAt = o.longOrNull("trashed_at"),
        purgeAt = o.longOrNull("purge_at"),
    )

    private fun <T> kotlinx.serialization.json.JsonElement.asArrayOf(
        f: (kotlinx.serialization.json.JsonObject) -> T,
    ): List<T> = (this as? kotlinx.serialization.json.JsonArray ?: throw FormatException("expected a list")).map { f(it.asObject()) }

    private suspend fun getJson(path: String) = Js.parse(send("GET", path, null).text())

    private suspend fun postJson(path: String, fields: Map<String, Any?>?) =
        Js.obj(send("POST", path, fields?.let { Js.encode(it).encodeToByteArray() }).text())

    private suspend fun send(method: String, path: String, body: ByteArray?, extra: Map<String, String> = emptyMap()): HttpResponse {
        val headers = if (body != null && "Content-Type" !in extra) {
            extra + ("Content-Type" to if (method == "PATCH") "application/octet-stream" else "application/json")
        } else {
            extra
        }
        val response = transport.send(HttpRequest(method, path, headers, body))
        response.networkError?.let { throw TransportException(it) }
        if (response.status !in 200..299) throw LanrollException.from(response)
        return response
    }

    /** Gets a nonce, has the approval key sign the request, and sends it. */
    private suspend fun signed(method: String, path: String, body: ByteArray?): HttpResponse {
        val nonce = postJson("/v1/approval/nonce", null).string("nonce")
        val message = approvalMessage(method, path, sha256.digest(body ?: ByteArray(0)).toHex(), nonce)
        val signature = signer.sign(message) ?: throw ApprovalCancelled()
        return send(method, path, body, mapOf("Lanroll-Approval" to b64(signature), "Lanroll-Nonce" to nonce))
    }
}
