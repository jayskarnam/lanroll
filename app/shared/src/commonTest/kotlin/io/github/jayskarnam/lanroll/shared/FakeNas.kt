package io.github.jayskarnam.lanroll.shared

/**
 * An in-memory NAS that follows the upload rules in PROTOCOL.md closely enough
 * to test the sync engine: offsets, resume, duplicates, deleted-for-good, hash check.
 */
class FakeNas : Transport {
    class Upload(val sha: String, val size: Long, val data: MutableList<Byte> = mutableListOf())

    val uploads = mutableMapOf<String, Upload>()
    val assets = mutableMapOf<String, String>() // sha -> asset id
    val purged = mutableSetOf<String>()
    val thumbnails = mutableMapOf<String, ByteArray>()
    val requests = mutableListOf<String>()

    /** Return this for the next matching request instead of handling it. */
    var intercept: ((HttpRequest) -> HttpResponse?)? = null

    /** Throw a transport failure after this many more requests. */
    var dropAfter: Int? = null

    /** Keep the chunk but lose the answer, once. */
    var loseNextPatchAnswer = false

    private var nextId = 1

    override suspend fun send(request: HttpRequest): HttpResponse {
        requests += "${request.method} ${request.path}"
        dropAfter?.let {
            if (it <= 0) return HttpResponse.failed("connection lost")
            dropAfter = it - 1
        }
        intercept?.invoke(request)?.let { return it }
        val parts = request.path.split("/")
        return when {
            request.method == "POST" && request.path == "/v1/uploads" -> begin(Js.obj(request.body!!.decodeToString()))
            request.method == "PATCH" -> patch(parts[3], request)
            request.method == "HEAD" -> uploads[parts[3]]?.let {
                HttpResponse(204, mapOf("upload-offset" to it.data.size.toString(), "upload-length" to it.size.toString()))
            } ?: err(404, "not_found")
            request.method == "POST" && request.path.endsWith("/complete") -> complete(parts[3])
            request.method == "PUT" && "/thumbnail/" in request.path -> {
                thumbnails["${parts[3]}-${parts[5]}"] = request.body!!
                HttpResponse(204)
            }
            else -> err(404, "not_found")
        }
    }

    private fun begin(o: kotlinx.serialization.json.JsonObject): HttpResponse {
        val sha = o.string("sha256")
        if (sha in purged) return ok("""{"duplicate":true,"deleted":true}""")
        assets[sha]?.let { return ok("""{"asset_id":"$it","duplicate":true}""") }
        val existing = uploads.entries.firstOrNull { it.value.sha == sha }
        if (existing != null) return ok("""{"upload_id":"${existing.key}","offset":${existing.value.data.size}}""")
        val id = "p_${nextId++}"
        uploads[id] = Upload(sha, o.long("size"))
        return ok("""{"upload_id":"$id","offset":0}""")
    }

    private fun patch(id: String, r: HttpRequest): HttpResponse {
        val up = uploads[id] ?: return err(404, "not_found")
        val offset = r.headers["Upload-Offset"]!!.toLong()
        if (offset != up.data.size.toLong()) return err(409, "offset_mismatch")
        val body = r.body!!
        if (offset + body.size > up.size) return err(413, "too_large")
        up.data += body.toList()
        if (loseNextPatchAnswer) {
            loseNextPatchAnswer = false
            return err(409, "offset_mismatch")
        }
        return ok("""{"offset":${up.data.size}}""")
    }

    private fun complete(id: String): HttpResponse {
        val up = uploads[id] ?: return err(404, "not_found")
        if (up.data.size.toLong() != up.size) return err(409, "incomplete")
        uploads.remove(id)
        if (fakeHashHex(up.data.toByteArray()) != up.sha) return err(422, "hash_mismatch")
        val asset = "a_${nextId++}"
        assets[up.sha] = asset
        return ok("""{"asset_id":"$asset"}""")
    }
}

/** A phone library in memory. */
class FakeMedia(val files: MutableMap<String, ByteArray>) : MediaSource {
    var thumbnailBytes: ByteArray? = byteArrayOf(-1, -40, -1, 1)
    var hashed = 0
    val unreadable = mutableSetOf<String>()

    fun item(id: String, kind: Kind = Kind.PHOTO) = LocalItem(id, "$id.jpg", files.getValue(id).size.toLong(), 100, kind)

    override suspend fun sha256(item: LocalItem): String? {
        if (item.localId in unreadable) return null
        hashed++
        return fakeHashHex(files.getValue(item.localId))
    }

    override suspend fun read(item: LocalItem, offset: Long, length: Int): ByteArray? {
        if ("read:" + item.localId in unreadable) return null
        val f = files.getValue(item.localId)
        return f.copyOfRange(offset.toInt(), minOf(f.size, offset.toInt() + length))
    }

    override suspend fun thumbnail(item: LocalItem, size: ThumbSize) = thumbnailBytes
}

class MemoryStore : SyncStore {
    val map = mutableMapOf<String, ItemState>()
    override suspend fun get(localId: String) = map[localId]
    override suspend fun put(localId: String, state: ItemState) {
        map[localId] = state
    }
    override suspend fun remove(localId: String) {
        map.remove(localId)
    }
}
