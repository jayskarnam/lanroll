package io.github.jayskarnam.lanroll.shared

import kotlin.test.Test
import kotlin.test.assertContentEquals
import kotlin.test.assertEquals

class IosInteropTest {
    @Test
    fun bytesRoundTripThroughData() {
        val bytes = ByteArray(300) { it.toByte() }
        assertContentEquals(bytes, bytesFromData(dataFromBytes(bytes)))
        assertEquals(0UL, dataFromBytes(ByteArray(0)).length)
        assertEquals(0, bytesFromData(dataFromBytes(ByteArray(0))).size)
    }
}
