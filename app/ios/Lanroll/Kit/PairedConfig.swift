import Foundation

/// What the phone remembers about its NAS. Not secret: keys are in the keychain.
struct PairedConfig: Codable, Equatable {
    var address: String
    var fingerprint: String
    var deviceId: String
    var userId: String
    var deviceName: String
}

final class ConfigStore {
    private let url: URL

    init(url: URL) { self.url = url }

    func load() -> PairedConfig? { try? JSONDecoder().decode(PairedConfig.self, from: Data(contentsOf: url)) }

    func save(_ config: PairedConfig) throws {
        try JSONEncoder().encode(config).write(to: url, options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
    }

    func clear() { try? FileManager.default.removeItem(at: url) }
}
