package io.github.jayskarnam.lanroll.kit

import io.github.jayskarnam.lanroll.shared.Fingerprint
import io.github.jayskarnam.lanroll.shared.HttpRequest
import io.github.jayskarnam.lanroll.shared.HttpResponse
import io.github.jayskarnam.lanroll.shared.NasAddress
import io.github.jayskarnam.lanroll.shared.Transport
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import okhttp3.CipherSuite
import okhttp3.ConnectionSpec
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import okhttp3.TlsVersion
import java.io.IOException
import java.net.Proxy
import java.net.Socket
import java.security.MessageDigest
import java.security.Principal
import java.security.PrivateKey
import java.security.cert.Certificate
import java.security.cert.CertificateException
import java.security.cert.X509Certificate
import java.util.concurrent.TimeUnit
import javax.net.ssl.SSLContext
import javax.net.ssl.SSLEngine
import javax.net.ssl.SSLPeerUnverifiedException
import javax.net.ssl.SSLSession
import javax.net.ssl.X509ExtendedKeyManager
import javax.net.ssl.X509TrustManager

/** SHA-256 from the platform. */
fun sha256(data: ByteArray): ByteArray = MessageDigest.getInstance("SHA-256").digest(data)

/** True if [certificate] holds the pinned NAS key. */
internal fun Fingerprint.pins(certificate: Certificate): Boolean = matches(sha256(certificate.publicKey.encoded))

/**
 * Accepts only the NAS key pinned at pairing. The system's certificate authorities are never asked.
 * TLS 1.3 itself proves that the other side holds that key.
 */
internal class PinnedTrustManager(private val pin: Fingerprint) : X509TrustManager {
    override fun checkServerTrusted(chain: Array<out X509Certificate>?, authType: String?) {
        val leaf = chain?.firstOrNull() ?: throw CertificateException("no NAS certificate")
        if (!pin.pins(leaf)) throw CertificateException("this is not the paired NAS")
    }

    override fun checkClientTrusted(chain: Array<out X509Certificate>?, authType: String?) =
        throw CertificateException("this app is never a server")

    override fun getAcceptedIssuers(): Array<X509Certificate> = emptyArray()
}

/** Presents the connection key's certificate. Without one (before pairing), sends none. */
internal class IdentityKeyManager(private val identity: () -> ClientIdentity?) : X509ExtendedKeyManager() {
    private fun alias() = if (identity() == null) null else ALIAS

    override fun chooseClientAlias(keyTypes: Array<out String>?, issuers: Array<out Principal>?, socket: Socket?) = alias()
    override fun chooseEngineClientAlias(keyTypes: Array<out String>?, issuers: Array<out Principal>?, engine: SSLEngine?) = alias()
    override fun getClientAliases(keyType: String?, issuers: Array<out Principal>?) = alias()?.let { arrayOf(it) }
    override fun getCertificateChain(alias: String?): Array<X509Certificate>? = identity()?.let { arrayOf(it.certificate) }
    override fun getPrivateKey(alias: String?): PrivateKey? = identity()?.key

    override fun chooseServerAlias(keyType: String?, issuers: Array<out Principal>?, socket: Socket?): String? = null
    override fun getServerAliases(keyType: String?, issuers: Array<out Principal>?): Array<String>? = null

    private companion object {
        const val ALIAS = "lanroll"
    }
}

/**
 * Talks to the NAS: TLS 1.3 only, the NAS key checked against the pinned fingerprint, and the
 * connection key's certificate presented when paired.
 */
class PinnedTransport(
    private val address: NasAddress,
    private val pin: Fingerprint,
    identity: () -> ClientIdentity?,
) : Transport {
    private val client: OkHttpClient

    init {
        val trust = PinnedTrustManager(pin)
        val tls = SSLContext.getInstance("TLSv1.3")
        tls.init(arrayOf(IdentityKeyManager(identity)), arrayOf(trust), null)
        client = OkHttpClient.Builder()
            .sslSocketFactory(tls.socketFactory, trust)
            // The certificate names no address, because the NAS's address can change. The pinned
            // key is the identity, so check it again here instead of the host name.
            .hostnameVerifier { _, session -> isPinned(session) }
            .connectionSpecs(listOf(TLS13_ONLY))
            .proxy(Proxy.NO_PROXY)
            .followRedirects(false)
            .followSslRedirects(false)
            .connectTimeout(10, TimeUnit.SECONDS)
            .readTimeout(60, TimeUnit.SECONDS)
            .writeTimeout(60, TimeUnit.SECONDS)
            .build()
    }

    /** The NAS hashes the whole file before it answers, which takes minutes for a very big video. */
    private val patientClient = client.newBuilder().readTimeout(15, TimeUnit.MINUTES).build()

    internal fun isPinned(session: SSLSession): Boolean = try {
        session.peerCertificates.firstOrNull()?.let(pin::pins) == true
    } catch (e: SSLPeerUnverifiedException) {
        false
    }

    override suspend fun send(request: HttpRequest): HttpResponse = withContext(Dispatchers.IO) {
        val url = if (request.path.startsWith("/")) "https://$address${request.path}".toHttpUrlOrNull() else null
        if (url == null) return@withContext HttpResponse.failed("bad request path")
        val needsBody = request.method in setOf("POST", "PUT", "PATCH")
        val call = Request.Builder()
            .url(url)
            // No transparent compression: ranges and offsets are about the original bytes.
            .header("Accept-Encoding", "identity")
            .apply { request.headers.forEach { (name, value) -> header(name, value) } }
            .method(request.method, (request.body ?: ByteArray(0).takeIf { needsBody })?.toRequestBody())
            .build()
        try {
            val http = if (request.path.endsWith("/complete")) patientClient else client
            http.newCall(call).execute().use { r ->
                HttpResponse(r.code, r.headers.associate { (name, value) -> name.lowercase() to value }, r.body.bytes())
            }
        } catch (e: IOException) {
            // The class name only: messages can hold addresses.
            HttpResponse.failed(e.javaClass.simpleName)
        }
    }

    private companion object {
        val TLS13_ONLY = ConnectionSpec.Builder(ConnectionSpec.RESTRICTED_TLS)
            .tlsVersions(TlsVersion.TLS_1_3)
            .cipherSuites(
                CipherSuite.TLS_AES_128_GCM_SHA256,
                CipherSuite.TLS_AES_256_GCM_SHA384,
                CipherSuite.TLS_CHACHA20_POLY1305_SHA256,
            )
            .build()
    }
}
