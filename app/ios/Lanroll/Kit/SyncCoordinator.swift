import Foundation
import LanrollShared

/// A photo or video in the phone's library, before it's exported to a file.
struct LibraryItem: Equatable {
    let localId: String
    let filename: String
    let takenAt: Date?
    let kind: Kind
}

/// The phone's photo library. `PhotoLibrary` reads PhotoKit; tests use a fake.
protocol PhotoProvider {
    func items() -> [LibraryItem]
    /// Writes the original bytes to `file`.
    func export(_ item: LibraryItem, to file: URL) async throws
}

/// What a sync did, for the home screen.
struct SyncSummary: Equatable {
    var uploaded = 0
    var alreadyThere = 0
    var skipped = 0
    var failed = 0
    var bytes: Int64 = 0
    var remaining = 0
    var stopped: StopReason?
}

/// Live progress for the home screen.
struct SyncStatus: Equatable {
    var done: Int
    var total: Int
    var currentBytes: Int64
    var currentSize: Int64
}

/// Runs the shared `SyncEngine` over the photo library in small batches: export a
/// few originals to temporary files, upload them, delete the files, repeat. So the
/// phone never needs much spare space.
final class SyncCoordinator {
    private let engine: SyncEngine
    private let source: FileMediaSource
    private let store: FileSyncStore
    private let provider: PhotoProvider
    private let tempDir: URL
    private let batchSize: Int

    init(engine: SyncEngine, source: FileMediaSource, store: FileSyncStore, provider: PhotoProvider, tempDir: URL, batchSize: Int = 10) {
        self.engine = engine
        self.source = source
        self.store = store
        self.provider = provider
        self.tempDir = tempDir
        self.batchSize = max(1, batchSize)
    }

    /// Items not yet fully backed up.
    func pending() -> [LibraryItem] { provider.items().filter { !store.isFinished($0.localId) } }

    func run(progress: @escaping (SyncStatus) -> Void = { _ in }, shouldStop: @escaping () -> Bool = { false }) async -> SyncSummary {
        let todo = pending()
        var summary = SyncSummary(remaining: todo.count)
        try? FileManager.default.createDirectory(at: tempDir, withIntermediateDirectories: true)

        for start in stride(from: 0, to: todo.count, by: batchSize) {
            if shouldStop() {
                summary.stopped = .cancelled
                break
            }
            let batch = Array(todo[start..<min(start + batchSize, todo.count)])
            var items: [LocalItem] = []
            var files: [URL] = []
            for item in batch {
                let file = tempDir.appendingPathComponent(UUID().uuidString)
                do {
                    try await provider.export(item, to: file)
                    let size = (try FileManager.default.attributesOfItem(atPath: file.path)[.size] as? NSNumber)?.int64Value ?? 0
                    source.add(localId: item.localId, file: file)
                    files.append(file)
                    items.append(
                        LocalItem(
                            localId: item.localId, filename: item.filename, size: size,
                            takenAt: item.takenAt.map { KotlinLong(value: Int64($0.timeIntervalSince1970)) }, kind: item.kind))
                } catch {
                    summary.failed += 1
                }
            }
            let offset = start
            let report: SyncReport
            do {
                report = try await engine.sync(
                    items: items,
                    progress: Progress { index, _, sent, size in
                        progress(SyncStatus(done: offset + Int(index), total: todo.count, currentBytes: sent, currentSize: size))
                    },
                    shouldStop: { KotlinBoolean(bool: shouldStop()) })
            } catch {
                summary.failed += items.count
                cleanUp(batch, files)
                continue
            }
            cleanUp(batch, files)
            summary.uploaded += Int(report.uploaded)
            summary.alreadyThere += Int(report.alreadyThere)
            summary.skipped += Int(report.skippedDeletedOnNas)
            summary.failed += Int(report.failed)
            summary.bytes += report.bytesSent
            if let stop = report.stoppedBecause {
                summary.stopped = stop
                break
            }
        }
        summary.remaining = pending().count
        progress(SyncStatus(done: todo.count - summary.remaining, total: todo.count, currentBytes: 0, currentSize: 0))
        return summary
    }

    private func cleanUp(_ batch: [LibraryItem], _ files: [URL]) {
        batch.forEach { source.remove(localId: $0.localId) }
        files.forEach { try? FileManager.default.removeItem(at: $0) }
    }

    private final class Progress: NSObject, SyncProgress {
        let report: (Int32, Int32, Int64, Int64) -> Void
        init(_ report: @escaping (Int32, Int32, Int64, Int64) -> Void) { self.report = report }
        func update(index: Int32, total: Int32, sent: Int64, size: Int64) { report(index, total, sent, size) }
    }
}
