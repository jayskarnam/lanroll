package io.github.jayskarnam.lanroll.kit

import io.github.jayskarnam.lanroll.shared.Fingerprint
import io.github.jayskarnam.lanroll.shared.HttpRequest
import io.github.jayskarnam.lanroll.shared.NasAddress
import kotlinx.coroutines.runBlocking
import mockwebserver3.MockResponse
import mockwebserver3.MockWebServer
import okhttp3.tls.HandshakeCertificates
import okhttp3.tls.HeldCertificate
import org.junit.After
import java.lang.reflect.Proxy
import java.security.cert.CertificateException
import java.util.concurrent.TimeUnit
import javax.net.ssl.SSLContext
import javax.net.ssl.SSLPeerUnverifiedException
import javax.net.ssl.SSLSession
import javax.net.ssl.SSLSocket
import javax.net.ssl.SSLSocketFactory
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertNull

class PinnedTransportTest {
    private val server = MockWebServer()
    private val identity = ClientIdentity(phoneCertificate.certificate, phoneCertificate.keyPair.private)

    @After fun close() = server.close()

    private fun start(tls: SSLSocketFactory? = null) {
        val certificates = HandshakeCertificates.Builder().heldCertificate(nasCertificate).addTrustedCertificate(phoneCertificate.certificate).build()
        server.useHttps(tls ?: certificates.sslSocketFactory())
        server.requestClientAuth()
        server.start()
    }

    private fun send(request: HttpRequest, pin: Fingerprint = pinOf(nasCertificate), id: ClientIdentity? = null) =
        runBlocking { PinnedTransport(NasAddress("127.0.0.1", server.port), pin) { id }.send(request) }

    @Test fun sendsTheRequestAndReadsTheAnswer() {
        start()
        server.enqueue(MockResponse.Builder().code(201).addHeader("Upload-Offset", "5").body("yes").build())
        val r = send(HttpRequest("PATCH", "/v1/uploads/p_1?x=1", mapOf("Upload-Offset" to "0"), "hello".toByteArray()), id = identity)
        assertNull(r.networkError)
        assertEquals(201, r.status)
        assertEquals("5", r.headers["upload-offset"])
        assertEquals("yes", r.text())
        val seen = server.takeRequest()
        assertEquals("PATCH /v1/uploads/p_1?x=1 HTTP/1.1".substringBefore(" HTTP"), "${seen.method} ${seen.target}")
        assertEquals("0", seen.headers["Upload-Offset"])
        assertEquals("hello", seen.body?.utf8())
        assertEquals("TLSv1.3", seen.handshake?.tlsVersion?.javaName)
        assertEquals(phoneCertificate.certificate, seen.handshake?.peerCertificates?.single())
    }

    @Test fun beforePairingNoCertificateIsSent() {
        start()
        server.enqueue(MockResponse(code = 204))
        assertEquals(204, send(HttpRequest("POST", "/v1/uploads/p/complete")).status)
        assertEquals(emptyList(), server.takeRequest().handshake?.peerCertificates)
    }

    @Test fun aNasWithAnotherKeyIsRefusedAndGetsNothing() {
        start()
        server.enqueue(MockResponse())
        val other = HeldCertificate.Builder().ecdsa256().build()
        val r = send(HttpRequest("GET", "/v1/devices"), pin = pinOf(other), id = identity)
        assertNotNull(r.networkError)
        assertNull(server.takeRequest(300, TimeUnit.MILLISECONDS))
    }

    @Test fun tls12IsRefused() {
        val certificates = HandshakeCertificates.Builder().heldCertificate(nasCertificate).build()
        val context = SSLContext.getInstance("TLS").apply { init(arrayOf(certificates.keyManager), arrayOf(certificates.trustManager), null) }
        start(OldTls(context.socketFactory))
        server.enqueue(MockResponse())
        assertNotNull(send(HttpRequest("GET", "/v1/devices")).networkError)
        assertNull(server.takeRequest(300, TimeUnit.MILLISECONDS))
    }

    @Test fun redirectsAreNotFollowed() {
        start()
        server.enqueue(MockResponse.Builder().code(302).addHeader("Location", "https://example.com/").build())
        assertEquals(302, send(HttpRequest("GET", "/v1/devices")).status)
    }

    @Test fun badPathsAreNotSent() {
        start()
        assertEquals("bad request path", send(HttpRequest("GET", "v1/devices")).networkError)
        assertEquals("bad request path", runBlocking { PinnedTransport(NasAddress("bad host", 1), pinOf(nasCertificate)) { null }.send(HttpRequest("GET", "/")) }.networkError)
    }

    @Test fun theTrustManagerAcceptsOnlyThePinnedKey() {
        val trust = PinnedTrustManager(pinOf(nasCertificate))
        trust.checkServerTrusted(arrayOf(nasCertificate.certificate), "EC")
        for (chain in listOf(null, emptyArray(), arrayOf(phoneCertificate.certificate), arrayOf(phoneCertificate.certificate, nasCertificate.certificate))) {
            assertFailsWith<CertificateException> { trust.checkServerTrusted(chain, "EC") }
        }
        assertFailsWith<CertificateException> { trust.checkClientTrusted(arrayOf(nasCertificate.certificate), "EC") }
        assertEquals(0, trust.acceptedIssuers.size)
    }

    @Test fun theKeyManagerOnlyEverActsAsAClient() {
        val keys = IdentityKeyManager { identity }
        val alias = keys.chooseClientAlias(arrayOf("EC"), null, null)
        assertEquals(alias, keys.chooseEngineClientAlias(arrayOf("EC"), null, null))
        assertEquals(listOf<String?>(alias), keys.getClientAliases("EC", null)!!.toList())
        assertEquals(listOf(identity.certificate), keys.getCertificateChain(alias)!!.toList())
        assertEquals(identity.key, keys.getPrivateKey(alias))
        assertNull(keys.chooseServerAlias("EC", null, null))
        assertNull(keys.getServerAliases("EC", null))
        val none = IdentityKeyManager { null }
        assertNull(none.getClientAliases("EC", null))
        assertNull(none.getCertificateChain("x"))
        assertNull(none.getPrivateKey("x"))
    }

    @Test fun aSessionWithoutACertificateIsNotPinned() {
        val session = Proxy.newProxyInstance(javaClass.classLoader, arrayOf(SSLSession::class.java)) { _, _, _ ->
            throw SSLPeerUnverifiedException("none")
        } as SSLSession
        assertFalse(PinnedTransport(NasAddress("127.0.0.1", 1), pinOf(nasCertificate)) { null }.isPinned(session))
    }

    /** A server that only speaks TLS 1.2. */
    private class OldTls(private val real: SSLSocketFactory) : SSLSocketFactory() {
        override fun getDefaultCipherSuites(): Array<String> = real.defaultCipherSuites
        override fun getSupportedCipherSuites(): Array<String> = real.supportedCipherSuites
        private fun old(s: java.net.Socket) = (s as SSLSocket).apply { enabledProtocols = arrayOf("TLSv1.2") }
        override fun createSocket(s: java.net.Socket, host: String, port: Int, close: Boolean) = old(real.createSocket(s, host, port, close))
        override fun createSocket(host: String, port: Int) = old(real.createSocket(host, port))
        override fun createSocket(host: String, port: Int, local: java.net.InetAddress, localPort: Int) = old(real.createSocket(host, port, local, localPort))
        override fun createSocket(host: java.net.InetAddress, port: Int) = old(real.createSocket(host, port))
        override fun createSocket(host: java.net.InetAddress, port: Int, local: java.net.InetAddress, localPort: Int) = old(real.createSocket(host, port, local, localPort))
    }
}
