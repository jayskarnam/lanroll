import Foundation
import LanrollShared

/// Remembers how far each photo got, in a small JSON file, so sync resumes after
/// the app is stopped. Holds hashes and NAS ids only: no filenames.
final class FileSyncStore: NSObject, SyncStore {
    private struct Entry: Codable, Equatable {
        var state: String
        var sha256: String
        var uploadId: String?
        var assetId: String?
        var thumbnailsDone: Bool?
    }

    private let url: URL
    private let lock = NSLock()
    private var entries: [String: Entry]

    init(url: URL) {
        self.url = url
        entries = (try? JSONDecoder().decode([String: Entry].self, from: Data(contentsOf: url))) ?? [:]
    }

    func get(localId: String) -> ItemState? {
        lock.lock()
        defer { lock.unlock() }
        guard let e = entries[localId] else { return nil }
        switch e.state {
        case "hashed": return ItemState.Hashed(sha256: e.sha256)
        case "uploading": return ItemState.Uploading(sha256: e.sha256, uploadId: e.uploadId ?? "")
        case "uploaded":
            return ItemState.Uploaded(sha256: e.sha256, assetId: e.assetId ?? "", thumbnailsDone: e.thumbnailsDone ?? false)
        case "deleted": return ItemState.DeletedOnNas(sha256: e.sha256)
        default: return nil
        }
    }

    func put(localId: String, state: ItemState) {
        let entry: Entry
        switch state {
        case let s as ItemState.Uploading: entry = Entry(state: "uploading", sha256: s.sha256, uploadId: s.uploadId)
        case let s as ItemState.Uploaded:
            entry = Entry(state: "uploaded", sha256: s.sha256, assetId: s.assetId, thumbnailsDone: s.thumbnailsDone)
        case let s as ItemState.DeletedOnNas: entry = Entry(state: "deleted", sha256: s.sha256)
        default: entry = Entry(state: "hashed", sha256: state.sha256)
        }
        update { $0[localId] = entry }
    }

    func remove(localId: String) { update { $0[localId] = nil } }

    /// Removes everything (after unpairing).
    func clear() { update { $0.removeAll() } }

    /// How many items are fully backed up (or deleted for good on the NAS).
    var finishedCount: Int {
        lock.lock()
        defer { lock.unlock() }
        return entries.values.filter { $0.state == "deleted" || ($0.state == "uploaded" && $0.thumbnailsDone == true) }.count
    }

    func isFinished(_ localId: String) -> Bool { get(localId: localId)?.finished ?? false }

    private func update(_ change: (inout [String: Entry]) -> Void) {
        lock.lock()
        defer { lock.unlock() }
        change(&entries)
        if let data = try? JSONEncoder().encode(entries) {
            try? data.write(to: url, options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
        }
    }
}
