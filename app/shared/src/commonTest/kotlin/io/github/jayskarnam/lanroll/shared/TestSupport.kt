package io.github.jayskarnam.lanroll.shared

import kotlin.coroutines.Continuation
import kotlin.coroutines.EmptyCoroutineContext
import kotlin.coroutines.startCoroutine

/** Runs a test body whose fakes never really suspend. Returns Unit, as test methods must. */
fun runSuspend(block: suspend () -> Unit) {
    var result: Result<Unit>? = null
    block.startCoroutine(Continuation(EmptyCoroutineContext) { result = it })
    (result ?: error("the block suspended")).getOrThrow()
}

/** A stand-in hash for tests: not SHA-256, but stable and 32 bytes. */
val fakeSha = Sha256 { data ->
    ByteArray(32) { i -> (data.fold(i * 31) { acc, b -> acc * 131 + b }).toByte() }
}

fun fakeHashHex(data: ByteArray) = fakeSha.digest(data).toHex()

/** Signs by prefixing "sig:" so tests can see what was signed. */
class RecordingSigner(private val cancel: Boolean = false) : ApprovalSigner {
    val signed = mutableListOf<String>()
    override suspend fun sign(message: ByteArray): ByteArray {
        if (cancel) throw ApprovalCancelled()
        signed += message.decodeToString()
        return "sig".encodeToByteArray()
    }
}

/** Replies from a script and records every request. */
class ScriptedTransport(private val reply: (HttpRequest) -> HttpResponse) : Transport {
    val requests = mutableListOf<HttpRequest>()
    override suspend fun send(request: HttpRequest): HttpResponse {
        requests += request
        return reply(request)
    }
}

fun ok(json: String, status: Int = 200) = HttpResponse(status, mapOf("content-type" to "application/json"), json.encodeToByteArray())

fun err(status: Int, code: String) = ok("""{"error":"$code","message":"m"}""", status)

const val FPR = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff"
const val RCODE = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567"
