package io.github.jayskarnam.lanroll.kit

import io.github.jayskarnam.lanroll.shared.ApprovalSigner
import io.github.jayskarnam.lanroll.shared.Fingerprint
import io.github.jayskarnam.lanroll.shared.HttpRequest
import io.github.jayskarnam.lanroll.shared.HttpResponse
import io.github.jayskarnam.lanroll.shared.Kind
import io.github.jayskarnam.lanroll.shared.LocalItem
import io.github.jayskarnam.lanroll.shared.ThumbSize
import io.github.jayskarnam.lanroll.shared.Transport
import io.github.jayskarnam.lanroll.shared.toHex
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.long
import okhttp3.tls.HeldCertificate
import java.io.ByteArrayOutputStream
import java.io.File
import java.security.KeyPair
import java.security.KeyPairGenerator
import java.security.PrivateKey
import java.security.Signature
import java.security.spec.ECGenParameterSpec
import java.util.Base64

fun tempFile(name: String): File = File(kotlin.io.path.createTempDirectory("lanroll").toFile(), name)
fun b64(bytes: ByteArray): String = Base64.getEncoder().encodeToString(bytes)
fun pinOf(c: HeldCertificate): Fingerprint = Fingerprint.parse(sha256(c.keyPair.public.encoded).toHex())

val nasCertificate: HeldCertificate = HeldCertificate.Builder().ecdsa256().commonName("nas").build()
val phoneCertificate: HeldCertificate = HeldCertificate.Builder().ecdsa256().commonName("phone").build()

/** Software keys, for tests only. */
class SoftwareKeys : PhoneKeys, ApprovalSigner {
    private var connection: KeyPair? = null
    private var approval: KeyPair? = null
    var failure: KeyException? = null
    var cancelPrompt = false

    override fun create(): PublicKeys {
        failure?.let { throw it }
        fun make() = KeyPairGenerator.getInstance("EC").apply { initialize(ECGenParameterSpec("secp256r1")) }.generateKeyPair()
        val c = make().also { connection = it }
        val a = make().also { approval = it }
        return PublicKeys(c.public.encoded, a.public.encoded)
    }

    override fun connectionKey(): PrivateKey? = connection?.private

    override fun delete() {
        connection = null
        approval = null
    }

    override suspend fun sign(message: ByteArray): ByteArray? {
        val key = approval?.private?.takeUnless { cancelPrompt } ?: return null
        return Signature.getInstance("SHA256withECDSA").run {
            initSign(key)
            update(message)
            sign()
        }
    }
}

class FakePhotos : PhotoProvider {
    val files = LinkedHashMap<String, ByteArray>()
    val unreadable = mutableSetOf<String>()
    override fun items() = files.keys.map { PhotoItem(it, "$it.jpg", 1_700_000_000, Kind.PHOTO) }
    override fun size(item: PhotoItem) = files[item.localId]?.takeIf { item.localId !in unreadable }?.size?.toLong()
    override suspend fun sha256(item: LocalItem) = files[item.localId]?.let { sha256(it).toHex() }
    override suspend fun read(item: LocalItem, offset: Long, length: Int) =
        files[item.localId]?.let { it.copyOfRange(offset.toInt(), minOf(it.size, offset.toInt() + length)) }
    override suspend fun thumbnail(item: LocalItem, size: ThumbSize) = byteArrayOf(-1, -40, -1, size.ordinal.toByte())
}

class MemoryTarget : DownloadTarget {
    val bytes = ByteArrayOutputStream()
    var finished = false
    var discarded = false
    override fun write(bytes: ByteArray) = this.bytes.write(bytes)
    override fun finish() { finished = true }
    override fun discard() { discarded = true }
}

fun ok(body: String = "{}", status: Int = 200) = HttpResponse(status, body = body.encodeToByteArray())
fun refused(status: Int, code: String) = HttpResponse(status, body = """{"error":"$code","message":""}""".encodeToByteArray())

/** Enough of the NAS's rules to run backups; [answers] adds or overrides requests by "METHOD /path". */
class FakeNas : Transport {
    val requests = mutableListOf<HttpRequest>()
    val answers = HashMap<String, () -> HttpResponse>()
    val assets = LinkedHashMap<String, ByteArray>()
    private val uploads = HashMap<String, ByteArrayOutputStream>()

    fun on(request: String, answer: () -> HttpResponse) { answers[request] = answer }

    override suspend fun send(request: HttpRequest): HttpResponse {
        requests += request
        val path = request.path.substringBefore('?')
        answers["${request.method} $path"]?.let { return it() }
        val parts = path.split("/")
        return when {
            path == "/v1/approval/nonce" -> ok("""{"nonce":"bm9uY2U=","expires_in":60}""")
            path == "/v1/uploads" -> {
                val body = Json.parseToJsonElement(request.body!!.decodeToString()).jsonObject
                val sha = body["sha256"]!!.jsonPrimitive.content
                assets.entries.firstOrNull { sha256(it.value).toHex() == sha }?.let { return ok("""{"asset_id":"${it.key}","duplicate":true}""") }
                check(body["size"]!!.jsonPrimitive.long > 0)
                val id = "p_${requests.size}"
                uploads[id] = ByteArrayOutputStream()
                ok("""{"upload_id":"$id","offset":0}""", 201)
            }
            request.method == "PATCH" -> uploads.getValue(parts[3]).let {
                it.write(request.body!!)
                ok("""{"offset":${it.size()}}""")
            }
            path.endsWith("/complete") -> {
                val id = "a_${requests.size}"
                assets[id] = uploads.remove(parts[3])!!.toByteArray()
                ok("""{"asset_id":"$id"}""")
            }
            request.method == "PUT" -> HttpResponse(204)
            path.endsWith("/original") -> {
                val (from, to) = request.headers.getValue("Range").removePrefix("bytes=").split("-").map { it.toInt() }
                HttpResponse(206, body = assets.getValue(parts[3]).copyOfRange(from, to + 1))
            }
            else -> refused(404, "not_found")
        }
    }
}
