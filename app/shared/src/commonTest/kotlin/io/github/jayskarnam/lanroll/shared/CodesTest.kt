package io.github.jayskarnam.lanroll.shared

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertNotEquals
import kotlin.test.assertTrue

class CodesTest {
    @Test
    fun pairingCodesIgnoreCaseSpacesAndDashes() {
        val c = PairingCode.parse("abcd efgh-ijkl mnop qrst uvwx yz")
        assertEquals("ABCDEFGHIJKLMNOPQRSTUVWXYZ", c.value)
        assertEquals(c, PairingCode.parse("ABCDEFGHIJKLMNOPQRSTUVWXYZ"))
        assertEquals(c.hashCode(), PairingCode.parse("ABCDEFGHIJKLMNOPQRSTUVWXYZ").hashCode())
        assertNotEquals<Any>(c, "ABCDEFGHIJKLMNOPQRSTUVWXYZ")
        assertFalse("ABCD" in c.toString(), "codes must not be printable")
        for (bad in listOf("", "ABC", "ABCDEFGHIJKLMNOPQRSTUVWXY1", "ABCDEFGHIJKLMNOPQRSTUVWXYZA")) {
            assertFailsWith<FormatException>(bad) { PairingCode.parse(bad) }
        }
    }

    @Test
    fun recoveryCodesAreGroupedForPrinting() {
        val c = RecoveryCode.parse("abcd-efgh-ijkl-mnop-qrst-uvwx-yz23-4567")
        assertEquals(RCODE, c.value)
        assertEquals("ABCD-EFGH-IJKL-MNOP-QRST-UVWX-YZ23-4567", c.grouped())
        assertEquals(c, RecoveryCode.parse(c.grouped()))
        assertEquals(c.hashCode(), RecoveryCode.parse(RCODE).hashCode())
        assertNotEquals<Any>(c, RCODE)
        assertFalse("ABCD" in c.toString())
        assertFailsWith<FormatException> { RecoveryCode.parse("ABCD-EFGH") }
        assertFailsWith<FormatException> { RecoveryCode.parse("ABCDEFGHIJKLMNOPQRSTUVWXYZ234561") }
    }

    @Test
    fun fingerprintsParseCompareAndGroup() {
        val f = Fingerprint.parse(FPR.uppercase().chunked(2).joinToString(":"))
        assertEquals(FPR, f.hex)
        assertEquals("0011 2233", f.grouped().take(9))
        assertEquals(f, Fingerprint.parse(FPR.chunked(4).joinToString(" ")))
        assertEquals(f.hashCode(), Fingerprint.parse(FPR).hashCode())
        assertNotEquals<Any>(f, FPR)
        assertTrue(FPR in f.toString())
        val bytes = f.bytes()
        assertEquals(32, bytes.size)
        assertEquals(0x11, bytes[1].toInt())
        assertTrue(f.matches(bytes))
        assertFalse(f.matches(bytes.copyOf().also { it[31] = 0 }))
        assertFalse(f.matches(ByteArray(31)))
        assertFailsWith<FormatException> { Fingerprint.parse("abc") }
        assertFailsWith<FormatException> { Fingerprint.parse("g" + FPR.drop(1)) }
    }

    @Test
    fun addressesParse() {
        assertEquals(NasAddress("192.168.1.10", 8443), NasAddress.parse(" 192.168.1.10:8443 "))
        assertEquals("192.168.1.10:8443", NasAddress("192.168.1.10", 8443).toString())
        val v6 = NasAddress.parse("[fd00::1]:8443")
        assertEquals(NasAddress("fd00::1", 8443), v6)
        assertEquals("[fd00::1]:8443", v6.toString())
        assertEquals(NasAddress("nas.local", 1), NasAddress.parse("nas.local:1"))
        for (bad in listOf("nas", ":8443", "nas:0", "nas:65536", "nas:x", "fd00::1:8443", "[fd00::1]8443", "a b:1", "x@y:1", "a/b:1")) {
            assertFailsWith<FormatException>(bad) { NasAddress.parse(bad) }
        }
    }

    @Test
    fun approvalCodesAreSixDigits() {
        assertTrue(isApprovalCode("012345"))
        assertFalse(isApprovalCode("12345"))
        assertFalse(isApprovalCode("12345a"))
    }
}
