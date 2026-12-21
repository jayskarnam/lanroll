package io.github.jayskarnam.lanroll.shared

/** What a QR code scanned by the app turned out to be. */
sealed class ScannedCode {
    /** The first-pairing QR from the admin page. */
    data class Pairing(
        val address: NasAddress,
        val fingerprint: Fingerprint,
        val code: PairingCode,
        /** Unix seconds after which the code no longer works. */
        val expiresAt: Long,
    ) : ScannedCode() {
        fun isExpired(nowSeconds: Long) = nowSeconds >= expiresAt
    }

    /** The QR on a printed recovery sheet. */
    data class Recovery(val sheet: RecoverySheetQr) : ScannedCode()

    /** Shown by a paired phone so a new phone can find and pin the NAS, then ask to join. */
    data class Nas(val qr: NasQr) : ScannedCode()

    companion object {
        /** Parses a scanned QR. Anything that isn't a Lanroll code is a [FormatException]. */
        @Throws(FormatException::class)
        fun parse(text: String): ScannedCode {
            val o = Js.obj(text)
            if (o.longOrNull("v") != 1L) throw FormatException("not a Lanroll code (or a newer version)")
            return when (o.stringOrNull("kind")) {
                null -> Pairing(
                    address = NasAddress.parse(o.string("addr")),
                    fingerprint = Fingerprint.parse(o.string("fpr")),
                    code = PairingCode.parse(o.string("code")),
                    expiresAt = o.long("exp"),
                )
                RecoverySheetQr.KIND -> Recovery(
                    RecoverySheetQr(
                        address = NasAddress.parse(o.string("addr")),
                        fingerprint = Fingerprint.parse(o.string("fpr")),
                        code = RecoveryCode.parse(o.string("code")),
                    ),
                )
                NasQr.KIND -> Nas(NasQr(NasAddress.parse(o.string("addr")), Fingerprint.parse(o.string("fpr"))))
                else -> throw FormatException("unknown Lanroll code")
            }
        }
    }
}

/**
 * What the app prints on a recovery sheet, as QR text:
 * `{"v":1,"kind":"recovery","addr":"<host:port>","fpr":"<64 hex>","code":"ABCD-…"}`.
 * The address is a hint (it can change); the fingerprint is what the new phone pins.
 */
data class RecoverySheetQr(val address: NasAddress, val fingerprint: Fingerprint, val code: RecoveryCode) {
    fun encode(): String = Js.encode(
        mapOf("v" to 1, "kind" to KIND, "addr" to address.toString(), "fpr" to fingerprint.hex, "code" to code.grouped()),
    )

    /** Same as `toString`; never includes the code. */
    override fun toString() = "RecoverySheetQr($address, $fingerprint)"

    companion object {
        const val KIND = "recovery"
    }
}

/**
 * Shown on a paired phone ("Add a phone"): `{"v":1,"kind":"nas","addr":"<host:port>","fpr":"<64 hex>"}`.
 * Holds no secret; the new phone still needs a paired phone to approve it.
 */
data class NasQr(val address: NasAddress, val fingerprint: Fingerprint) {
    fun encode(): String = Js.encode(mapOf("v" to 1, "kind" to KIND, "addr" to address.toString(), "fpr" to fingerprint.hex))

    companion object {
        const val KIND = "nas"
    }
}
