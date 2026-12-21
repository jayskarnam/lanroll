package io.github.jayskarnam.lanroll.shared

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertIs
import kotlin.test.assertTrue

class ScannedCodeTest {
    @Test
    fun readsThePairingQrFromTheAdminPage() {
        val qr = """{"v":1,"addr":"192.168.1.10:8443","fpr":"$FPR","code":"ABCDEFGHIJKLMNOPQRSTUVWXYZ","exp":1800000000}"""
        val p = assertIs<ScannedCode.Pairing>(ScannedCode.parse(qr))
        assertEquals(NasAddress("192.168.1.10", 8443), p.address)
        assertEquals(FPR, p.fingerprint.hex)
        assertEquals("ABCDEFGHIJKLMNOPQRSTUVWXYZ", p.code.value)
        assertFalse(p.isExpired(1_799_999_999))
        assertTrue(p.isExpired(1_800_000_000))
    }

    @Test
    fun recoverySheetQrRoundTrips() {
        val sheet = RecoverySheetQr(NasAddress("fd00::5", 8443), Fingerprint.parse(FPR), RecoveryCode.parse(RCODE))
        val text = sheet.encode()
        assertTrue("\"kind\":\"recovery\"" in text)
        assertEquals(ScannedCode.Recovery(sheet), ScannedCode.parse(text))
        assertFalse(RCODE.take(8) in sheet.toString())
    }

    @Test
    fun nasQrRoundTrips() {
        val qr = NasQr(NasAddress("192.168.1.10", 8443), Fingerprint.parse(FPR))
        assertEquals(ScannedCode.Nas(qr), ScannedCode.parse(qr.encode()))
        assertFailsWith<FormatException> { ScannedCode.parse("""{"v":1,"kind":"nas","addr":"x"}""") }
    }

    @Test
    fun rejectsAnythingElse() {
        for (bad in listOf(
            "https://example.com",
            "[1,2]",
            """{"v":2,"addr":"a:1"}""",
            """{"addr":"a:1"}""",
            """{"v":1,"kind":"other"}""",
            """{"v":1,"addr":"a:1","fpr":"$FPR","code":"ABCDEFGHIJKLMNOPQRSTUVWXYZ"}""",
            """{"v":1,"addr":"a:1","fpr":"$FPR","code":"ABCDEFGHIJKLMNOPQRSTUVWXYZ","exp":"soon"}""",
            """{"v":1,"addr":"a:1","fpr":"$FPR","code":"ABCDEFGHIJKLMNOPQRSTUVWXYZ","exp":1.5}""",
            """{"v":1,"addr":5,"fpr":"$FPR","code":"ABCDEFGHIJKLMNOPQRSTUVWXYZ","exp":1}""",
            """{"v":1,"addr":{},"fpr":"$FPR","code":"ABCDEFGHIJKLMNOPQRSTUVWXYZ","exp":1}""",
        )) {
            assertFailsWith<FormatException>(bad) { ScannedCode.parse(bad) }
        }
    }
}
