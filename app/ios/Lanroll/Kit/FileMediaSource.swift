import AVFoundation
import CryptoKit
import Foundation
import ImageIO
import LanrollShared
import UniformTypeIdentifiers

/// Gives the sync engine photos and videos that were exported to files.
final class FileMediaSource: NSObject, MediaSource {
    private let lock = NSLock()
    private var files: [String: URL] = [:]

    func add(localId: String, file: URL) { locked { files[localId] = file } }
    func remove(localId: String) { locked { files[localId] = nil } }
    private func file(_ localId: String) -> URL? { locked { files[localId] } }

    func sha256(item: LocalItem, completionHandler: @escaping (String?, (any Error)?) -> Void) {
        DispatchQueue.global(qos: .utility).async { [self] in
            completionHandler(file(item.localId).flatMap(Self.sha256(of:)), nil)
        }
    }

    func read(item: LocalItem, offset: Int64, length: Int32, completionHandler: @escaping (KotlinByteArray?, (any Error)?) -> Void) {
        DispatchQueue.global(qos: .utility).async { [self] in
            let data = file(item.localId).flatMap { Self.read($0, offset: UInt64(offset), length: Int(length)) }
            completionHandler(data?.kotlin, nil)
        }
    }

    func thumbnail(item: LocalItem, size: ThumbSize, completionHandler: @escaping (KotlinByteArray?, (any Error)?) -> Void) {
        DispatchQueue.global(qos: .utility).async { [self] in
            let px = size == ThumbSize.small ? 256 : 1024
            let jpeg = file(item.localId).flatMap { url in
                item.kind == Kind.video ? Thumbnails.fromVideo(url, maxPixels: px) : Thumbnails.fromImage(url, maxPixels: px)
            }
            completionHandler(jpeg?.kotlin, nil)
        }
    }

    /// Streams the file through SHA-256 so big videos don't fill memory.
    static func sha256(of url: URL) -> String? {
        guard let handle = try? FileHandle(forReadingFrom: url) else { return nil }
        defer { try? handle.close() }
        var hasher = SHA256()
        while let chunk = try? handle.read(upToCount: 4 * 1024 * 1024), !chunk.isEmpty { hasher.update(data: chunk) }
        return Data(hasher.finalize()).hex
    }

    static func read(_ url: URL, offset: UInt64, length: Int) -> Data? {
        guard let handle = try? FileHandle(forReadingFrom: url) else { return nil }
        defer { try? handle.close() }
        guard (try? handle.seek(toOffset: offset)) != nil else { return nil }
        return (try? handle.read(upToCount: length)) ?? Data()
    }

    private func locked<T>(_ body: () -> T) -> T {
        lock.lock()
        defer { lock.unlock() }
        return body()
    }
}

/// JPEG thumbnails made on the phone (ADR-0008), at most 512 KiB.
enum Thumbnails {
    static func fromImage(_ url: URL, maxPixels: Int) -> Data? {
        guard let source = CGImageSourceCreateWithURL(url as CFURL, nil) else { return nil }
        let options: [CFString: Any] = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceThumbnailMaxPixelSize: maxPixels,
        ]
        guard let image = CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary) else { return nil }
        return jpeg(image)
    }

    static func fromVideo(_ url: URL, maxPixels: Int) -> Data? {
        let generator = AVAssetImageGenerator(asset: AVURLAsset(url: url))
        generator.appliesPreferredTrackTransform = true
        generator.maximumSize = CGSize(width: maxPixels, height: maxPixels)
        guard let image = try? generator.copyCGImage(at: .zero, actualTime: nil) else { return nil }
        return jpeg(image)
    }

    /// Lowers JPEG quality until it fits the server's limit.
    static func jpeg(_ image: CGImage, limit: Int = Int(ModelsKt.MAX_THUMBNAIL_BYTES)) -> Data? {
        for quality in [0.8, 0.6, 0.4, 0.2] {
            let out = NSMutableData()
            guard let dest = CGImageDestinationCreateWithData(out, UTType.jpeg.identifier as CFString, 1, nil) else {
                return nil
            }
            CGImageDestinationAddImage(dest, image, [kCGImageDestinationLossyCompressionQuality: quality] as CFDictionary)
            guard CGImageDestinationFinalize(dest) else { return nil }
            if out.length <= limit { return out as Data }
        }
        return nil
    }
}
