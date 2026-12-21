import Foundation
import LanrollShared

extension Data {
    /// Copies into a Kotlin `ByteArray` in one step.
    var kotlin: KotlinByteArray { IosInteropKt.bytesFromData(data: self) }

    /// Copies a Kotlin `ByteArray` into `Data` in one step.
    init(kotlin bytes: KotlinByteArray) { self = IosInteropKt.dataFromBytes(bytes: bytes) }

    /// Lowercase hex.
    var hex: String { map { String(format: "%02x", $0) }.joined() }
}
