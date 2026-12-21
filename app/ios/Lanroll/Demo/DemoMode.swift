#if DEBUG
    import Foundation
    import LanrollShared
    import Security
    import UIKit

    /// Demo mode: launch with `-demo` (Xcode: Product → Scheme → Arguments) to run
    /// the whole app against `MockNas`, with a fresh state and generated photos.
    enum DemoMode {
        static let isOn = ProcessInfo.processInfo.arguments.contains("-demo")

        static func dependencies() -> AppDependencies {
            let dir = FileManager.default.temporaryDirectory.appendingPathComponent("lanroll-demo", isDirectory: true)
            try? FileManager.default.removeItem(at: dir)
            try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
            let nas = MockNas()
            return AppDependencies(
                config: ConfigStore(url: dir.appendingPathComponent("nas.json")),
                keys: KeychainKeyStore(tagPrefix: "io.github.jayskarnam.lanroll.demo", hardware: false),
                identities: DemoIdentities(),
                syncStore: FileSyncStore(url: dir.appendingPathComponent("sync.json")),
                photos: DemoPhotos(),
                tempDir: dir.appendingPathComponent("upload", isDirectory: true),
                requestPhotoAccess: { true },
                makeTransport: { _, _, _ in nas })
        }
    }

    /// The mock NAS hands out a placeholder certificate, so keep it in memory.
    final class DemoIdentities: IdentityStore {
        private var der: Data?
        func store(certificate der: Data) throws { self.der = der }
        func identity() -> SecIdentity? { nil }
        func clear() { der = nil }
    }

    /// A pretend camera roll of generated pictures.
    final class DemoPhotos: PhotoProvider {
        private let count: Int

        init(count: Int = 12) { self.count = count }

        func items() -> [PhotoItem] {
            (0..<count).map { i in
                PhotoItem(localId: "demo-\(i)", filename: "IMG_\(7000 + i).JPG", takenAt: Date(timeIntervalSinceNow: Double(-i * 3600)), kind: .photo)
            }
        }

        func export(_ item: PhotoItem, to file: URL) async throws {
            let n = Int(item.localId.split(separator: "-").last ?? "0") ?? 0
            let fake = MockNas.Item(id: item.localId, sha: "", size: 0, kind: "photo", filename: item.filename, takenAt: 0, createdAt: 0, trashedAt: nil, hue: Double(n % 12) / 12)
            try MockNas.tile(fake, size: 1200).write(to: file)
        }
    }
#endif
