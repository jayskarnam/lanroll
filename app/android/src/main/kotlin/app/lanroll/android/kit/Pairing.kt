package app.lanroll.android.kit

import java.io.ByteArrayInputStream
import java.io.File
import java.io.IOException
import java.nio.file.Files
import java.nio.file.StandardCopyOption
import java.security.PrivateKey
import java.security.cert.CertificateFactory
import java.security.cert.X509Certificate
import java.util.Base64
import java.util.Properties

/** What the phone remembers about its NAS. Not secret: the keys are in the Android Keystore. */
class PairedConfig(
    val address: String,
    val fingerprint: String,
    val deviceId: String,
    val userId: String,
    val deviceName: String,
    /** DER certificate for the connection key. */
    val certificate: ByteArray,
)

/** Keeps [PairedConfig] in a small file. */
class ConfigStore(private val file: File) {
    fun load(): PairedConfig? = try {
        val p = Properties()
        file.inputStream().use(p::load)
        fun get(key: String) = p.getProperty(key) ?: throw IOException("missing $key")
        PairedConfig(
            get("address"), get("fingerprint"), get("device_id"), get("user_id"), get("device_name"),
            Base64.getDecoder().decode(get("certificate")),
        )
    } catch (e: IOException) {
        null
    } catch (e: IllegalArgumentException) {
        null
    }

    fun save(config: PairedConfig) {
        val p = Properties()
        p["address"] = config.address
        p["fingerprint"] = config.fingerprint
        p["device_id"] = config.deviceId
        p["user_id"] = config.userId
        p["device_name"] = config.deviceName
        p["certificate"] = Base64.getEncoder().encodeToString(config.certificate)
        replaceFile(file) { out -> p.store(out, null) }
    }

    fun clear() {
        file.delete()
    }
}

/** Writes to a temporary file and moves it into place, so a crash never leaves half a file. */
internal fun replaceFile(file: File, write: (java.io.OutputStream) -> Unit) {
    val temp = File(file.path + ".tmp")
    temp.outputStream().use(write)
    Files.move(temp.toPath(), file.toPath(), StandardCopyOption.REPLACE_EXISTING, StandardCopyOption.ATOMIC_MOVE)
}

/** The phone's two public keys, as DER SubjectPublicKeyInfo. */
class PublicKeys(val connection: ByteArray, val approval: ByteArray)

/** Why the phone's keys couldn't be made. */
class KeyException(val reason: Reason, cause: Throwable? = null) : Exception(reason.name, cause) {
    enum class Reason { NO_SCREEN_LOCK, NO_BIOMETRIC, NO_SECURE_HARDWARE, FAILED }
}

/** The phone's two keys (ADR-0005). Private keys never leave the security hardware. */
interface PhoneKeys {
    /** Makes both keys, replacing any old ones. Both or neither. Throws [KeyException]. */
    fun create(): PublicKeys

    /** The connection key: usable after the first unlock, for background backup. */
    fun connectionKey(): PrivateKey?

    fun delete()
}

/** The client certificate and the key it belongs to, presented in every connection. */
class ClientIdentity(val certificate: X509Certificate, val key: PrivateKey)

internal fun parseCertificate(der: ByteArray): X509Certificate =
    CertificateFactory.getInstance("X.509").generateCertificate(ByteArrayInputStream(der)) as X509Certificate
