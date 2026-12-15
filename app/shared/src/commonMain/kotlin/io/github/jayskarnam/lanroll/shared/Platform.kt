package io.github.jayskarnam.lanroll.shared

/**
 * What the shared code needs from each app. Keys, TLS and hashing stay native:
 * the shared module never touches a private key or opens a connection itself.
 */

/** One HTTP request to the NAS. `path` includes the query string. */
class HttpRequest(
    val method: String,
    val path: String,
    val headers: Map<String, String> = emptyMap(),
    val body: ByteArray? = null,
)

/** The NAS's answer. Header names are lowercase. */
class HttpResponse(val status: Int, val headers: Map<String, String> = emptyMap(), val body: ByteArray = ByteArray(0)) {
    fun text(): String = body.decodeToString()
}

/** Thrown by a [Transport] when the NAS can't be reached or the connection drops. */
class TransportException(message: String, cause: Throwable? = null) : Exception(message, cause)

/**
 * Sends requests to the NAS over TLS 1.3, presenting the connection key's client
 * certificate (when paired) and accepting only the pinned NAS fingerprint.
 * Implemented natively: `URLSession` on iOS, OkHttp on Android.
 */
interface Transport {
    /** Throws [TransportException] if the request couldn't be completed. */
    suspend fun send(request: HttpRequest): HttpResponse
}

/** Signs with the approval key, asking for Face ID / fingerprint every time. */
interface ApprovalSigner {
    /**
     * Returns an ASN.1 DER ECDSA P-256 SHA-256 signature of [message].
     * Throws [ApprovalCancelled] if the user cancels the prompt.
     */
    suspend fun sign(message: ByteArray): ByteArray
}

/** The user dismissed the Face ID / fingerprint prompt. */
class ApprovalCancelled : Exception("approval cancelled")

/** SHA-256 from the platform (CryptoKit / `MessageDigest`). */
fun interface Sha256 {
    fun digest(data: ByteArray): ByteArray
}
