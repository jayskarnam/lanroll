package io.github.jayskarnam.lanroll.shared

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertTrue

class ErrorsTest {
    @Test
    fun readsServerErrors() {
        val e = LanrollException.from(err(429, "rate_limited"))
        assertEquals(429, e.status)
        assertEquals("rate_limited", e.code)
        assertEquals("m", e.message)
        assertTrue(e.retryLater)
        assertFalse(e.phoneRemoved)
        assertTrue(LanrollException.from(err(403, "revoked")).phoneRemoved)
        assertTrue(LanrollException.from(err(401, "not_paired")).phoneRemoved)
        assertTrue(LanrollException.from(HttpResponse(503)).retryLater)
        assertFalse(LanrollException.from(err(404, "not_found")).retryLater)
        assertTrue("hash_mismatch" in LanrollException.KNOWN)
    }

    @Test
    fun networkFailuresBecomeTransportExceptions() = runSuspend {
        val c = LanrollClient(ScriptedTransport { HttpResponse.failed("no route") }, RecordingSigner(), fakeSha)
        assertEquals("no route", assertFailsWith<TransportException> { c.devices() }.message)
    }

    @Test
    fun unreadableErrorsBecomeInternal() {
        val e = LanrollException.from(HttpResponse(502, body = "<html>".encodeToByteArray()))
        assertEquals("internal" to 502, e.code to e.status)
        assertEquals("", LanrollException.from(ok("""{"error":"x"}""", 400)).message)
    }

    @Test
    fun jsonFieldsAreChecked() {
        val o = Js.obj("""{"s":"t","n":5,"b":true,"x":null,"o":{},"a":[],"f":1.5}""")
        assertEquals("t", o.string("s"))
        assertEquals(5L, o.long("n"))
        assertTrue(o.bool("b"))
        assertFalse(o.bool("x"))
        assertEquals(null, o.stringOrNull("x"))
        assertEquals(null, o.objOrNull("x"))
        assertEquals(0, o.array("a").size)
        assertFailsWith<FormatException> { o.string("n") }
        assertFailsWith<FormatException> { o.long("s") }
        assertFailsWith<FormatException> { o.long("f") }
        assertFailsWith<FormatException> { o.long("missing") }
        assertFailsWith<FormatException> { o.bool("s") }
        assertFailsWith<FormatException> { o.bool("n") }
        assertFailsWith<FormatException> { o.objOrNull("s") }
        assertFailsWith<FormatException> { o.array("o") }
        assertFailsWith<FormatException> { o.string("o") }
        assertFailsWith<FormatException> { Js.array("{}") }
        assertFailsWith<FormatException> { Js.obj("[]") }
        assertFailsWith<FormatException> { Js.parse("{") }
        assertFailsWith<IllegalArgumentException> { Js.encode(mapOf("k" to Any())) }
        assertEquals("""{"a":null,"b":[1,"x"],"c":false}""", Js.encode(mapOf("a" to null, "b" to listOf(1, "x"), "c" to false)))
        assertFailsWith<FormatException> { Js.parse("[]").asObject() }
        assertEquals(Kind.VIDEO, Kind.parse("video"))
    }
}
