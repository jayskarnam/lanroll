package io.github.jayskarnam.lanroll.shared

import kotlinx.cinterop.BetaInteropApi
import kotlinx.cinterop.ExperimentalForeignApi
import kotlinx.cinterop.addressOf
import kotlinx.cinterop.usePinned
import platform.Foundation.NSData
import platform.Foundation.create
import platform.posix.memcpy

/** For Swift: copy Kotlin bytes into `Data` in one go (`IosInteropKt.dataFromBytes(bytes:)`). */
@OptIn(ExperimentalForeignApi::class, BetaInteropApi::class)
fun dataFromBytes(bytes: ByteArray): NSData =
    if (bytes.isEmpty()) NSData() else bytes.usePinned { NSData.create(bytes = it.addressOf(0), length = bytes.size.toULong()) }

/** For Swift: copy `Data` into Kotlin bytes in one go (`IosInteropKt.bytesFromData(data:)`). */
@OptIn(ExperimentalForeignApi::class)
fun bytesFromData(data: NSData): ByteArray {
    val out = ByteArray(data.length.toInt())
    if (out.isNotEmpty()) out.usePinned { memcpy(it.addressOf(0), data.bytes, data.length) }
    return out
}
