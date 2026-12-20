package io.github.jayskarnam.lanroll.shared

/** Thrown when a code, QR payload or server response isn't in the expected format. */
class FormatException(message: String) : IllegalArgumentException(message)

private const val BASE32 = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567"

/** Uppercases and drops spaces and dashes, as users type codes in many ways. */
internal fun normaliseBase32(text: String): String =
    text.filterNot { it == ' ' || it == '-' || it == '\n' || it == '\t' }.uppercase()

private fun requireBase32(code: String, length: Int, what: String): String {
    val n = normaliseBase32(code)
    if (n.length != length || n.any { it !in BASE32 }) {
        throw FormatException("$what must be $length characters A–Z and 2–7")
    }
    return n
}

/** The 26-character first-pairing code from the admin page (128 bits). */
class PairingCode private constructor(val value: String) {
    override fun equals(other: Any?) = other is PairingCode && other.value == value
    override fun hashCode() = value.hashCode()

    /** Never printed in full, so it can't end up in logs. */
    override fun toString() = "PairingCode(…)"

    companion object {
        const val LENGTH = 26

        /** Accepts any case, spaces and dashes. */
        @Throws(FormatException::class)
        fun parse(text: String) = PairingCode(requireBase32(text, LENGTH, "Pairing code"))
    }
}

/** The 32-character recovery code from a recovery sheet (160 bits). */
class RecoveryCode private constructor(val value: String) {
    /** As printed: 8 groups of 4, `ABCD-EFGH-…`. */
    fun grouped(): String = value.chunked(4).joinToString("-")

    override fun equals(other: Any?) = other is RecoveryCode && other.value == value
    override fun hashCode() = value.hashCode()

    /** Never printed, so it can't end up in logs. */
    override fun toString() = "RecoveryCode(…)"

    companion object {
        const val LENGTH = 32

        /** Accepts any case, spaces and dashes. */
        @Throws(FormatException::class)
        fun parse(text: String) = RecoveryCode(requireBase32(text, LENGTH, "Recovery code"))
    }
}

/** SHA-256 of the NAS key, 64 lowercase hex characters. The phone pins this. */
class Fingerprint private constructor(val hex: String) {
    /** For showing to people: 16 groups of 4. */
    fun grouped(): String = hex.chunked(4).joinToString(" ")

    /** The raw 32 bytes. */
    fun bytes(): ByteArray = ByteArray(32) { hex.substring(it * 2, it * 2 + 2).toInt(16).toByte() }

    /** Compares with a hash the platform computed of the server's public key. */
    fun matches(spkiSha256: ByteArray): Boolean {
        if (spkiSha256.size != 32) return false
        val mine = bytes()
        var diff = 0
        for (i in 0 until 32) diff = diff or (mine[i].toInt() xor spkiSha256[i].toInt())
        return diff == 0
    }

    override fun equals(other: Any?) = other is Fingerprint && other.hex == hex
    override fun hashCode() = hex.hashCode()
    override fun toString() = "Fingerprint($hex)"

    companion object {
        /** Accepts upper or lower case, with spaces or colons between groups. */
        @Throws(FormatException::class)
        fun parse(text: String): Fingerprint {
            val h = text.filterNot { it == ' ' || it == ':' }.lowercase()
            if (h.length != 64 || h.any { it !in "0123456789abcdef" }) {
                throw FormatException("NAS fingerprint must be 64 hex characters")
            }
            return Fingerprint(h)
        }
    }
}

/** The 6-digit code a new phone shows while waiting for approval. */
fun isApprovalCode(text: String): Boolean = text.length == 6 && text.all { it in '0'..'9' }

/** `host:port` of the NAS. IPv6 hosts are written in brackets: `[fd00::1]:8443`. */
data class NasAddress(val host: String, val port: Int) {
    override fun toString() = if (':' in host) "[$host]:$port" else "$host:$port"

    companion object {
        @Throws(FormatException::class)
        fun parse(text: String): NasAddress {
            val t = text.trim()
            val (host, portText) = if (t.startsWith("[")) {
                val end = t.indexOf("]:")
                if (end < 0) throw FormatException("Address must be host:port")
                t.substring(1, end) to t.substring(end + 2)
            } else {
                val i = t.lastIndexOf(':')
                if (i <= 0 || t.indexOf(':') != i) throw FormatException("Address must be host:port")
                t.substring(0, i) to t.substring(i + 1)
            }
            val port = portText.toIntOrNull()
            if (host.isEmpty() || port == null || port !in 1..65535) throw FormatException("Address must be host:port")
            if (host.any { it.isWhitespace() || it == '/' || it == '@' }) throw FormatException("Address has a bad host")
            return NasAddress(host, port)
        }
    }
}
