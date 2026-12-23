import Foundation
import LanrollShared
import Security

/// Everything the app needs from the outside world, so tests can swap it.
struct AppDependencies {
    var config: ConfigStore
    var keys: KeyStore
    var identities: IdentityStore
    var syncStore: FileSyncStore
    var photos: PhotoProvider
    var tempDir: URL
    /// Asks for permission to read the photo library.
    var requestPhotoAccess: () async -> Bool
    var makeTransport: (NasAddress, Fingerprint, @escaping () -> SecIdentity?) -> Transport
}

/// A recovery sheet to show (and print or save) once.
struct ShownSheet: Identifiable, Equatable {
    let id = UUID()
    let qrText: String
    let code: String
    let fingerprint: String
    let address: String

    init(address: NasAddress, sheet: RecoverySheet) {
        qrText = RecoverySheetQr(address: address, fingerprint: sheet.nasFingerprint, code: sheet.code).encode()
        code = sheet.code.grouped()
        fingerprint = sheet.nasFingerprint.grouped()
        self.address = address.description()
    }
}

/// The app's state and actions. Views only read this and call its methods.
@MainActor
final class AppModel: ObservableObject {
    @Published private(set) var config: PairedConfig?
    @Published var sheet: ShownSheet?
    @Published var error: String?
    @Published private(set) var busy = false
    @Published private(set) var syncing = false
    @Published private(set) var syncStatus: SyncStatus?
    @Published private(set) var lastSync: SyncSummary?
    @Published private(set) var lastSyncAt: Date?
    @Published private(set) var joinRequest: PairRequestCreated?
    /// What to update if this app and the NAS can't work together, for the home screen.
    @Published private(set) var updateNeeded: String?

    private let deps: AppDependencies
    private var joinTarget: (NasAddress, Fingerprint)?
    private let stop = Flag()

    init(_ deps: AppDependencies) {
        self.deps = deps
        config = deps.config.load()
    }

    var isPaired: Bool { config != nil }
    var backedUpCount: Int { deps.syncStore.finishedCount }

    // MARK: Pairing

    /// Reads a scanned QR or pasted text.
    func scan(_ text: String) -> ScannedCode? {
        do {
            return try ScannedCode.companion.parse(text: text)
        } catch {
            self.error = ErrorText.message(error)
            return nil
        }
    }

    /// First pairing with the admin page's QR. Shows the recovery sheet for a person's first phone.
    func pair(_ code: ScannedCode.Pairing, deviceName: String) async {
        await run {
            let phone = try self.newPhone(named: deviceName)
            let client = self.client(code.address, code.fingerprint, paired: false)
            let paired = try await client.pair(code: code.code, phone: phone)
            try self.finishPairing(
                address: code.address, fingerprint: code.fingerprint, deviceId: paired.deviceId, userId: paired.userId,
                name: deviceName, certificate: paired.clientCert)
            if let sheet = paired.recoverySheet { self.sheet = ShownSheet(address: code.address, sheet: sheet) }
        }
    }

    /// A new phone asks to join; a paired phone of the same person approves.
    func requestJoin(_ nas: NasQr, deviceName: String) async {
        await run {
            let phone = try self.newPhone(named: deviceName)
            self.joinTarget = (nas.address, nas.fingerprint)
            self.joinRequest = try await self.client(nas.address, nas.fingerprint, paired: false).requestPairing(phone: phone)
        }
    }

    /// Checks once whether the join request was answered. Returns true when it's settled.
    func checkJoin(deviceName: String) async -> Bool {
        guard let request = joinRequest, let target = joinTarget else { return true }
        let (address, fingerprint) = target
        var settled = false
        await run {
            let status = try await self.client(address, fingerprint, paired: false).pairStatus(requestId: request.requestId)
            switch status {
            case let approved as PairStatus.Approved:
                try self.finishPairing(
                    address: address, fingerprint: fingerprint, deviceId: approved.deviceId, userId: approved.userId,
                    name: deviceName, certificate: approved.clientCert)
                settled = true
            case is PairStatus.Denied:
                self.error = "The request was declined."
                settled = true
            case is PairStatus.Expired:
                self.error = "The request expired. Try again."
                settled = true
            default:
                break
            }
            if settled { self.joinRequest = nil }
        }
        return settled || error != nil
    }

    func cancelJoin() {
        joinRequest = nil
        joinTarget = nil
    }

    // MARK: Recovery

    func checkRecovery(_ sheet: RecoverySheetQr) async -> RecoveryCheck? {
        var check: RecoveryCheck?
        await run {
            check = try await self.client(sheet.address, sheet.fingerprint, paired: false).checkRecovery(code: sheet.code)
        }
        return check
    }

    /// Recovers with a sheet; the person's other phones are revoked unless kept.
    func recover(_ sheet: RecoverySheetQr, keep: [String], deviceName: String) async {
        await run {
            let phone = try self.newPhone(named: deviceName)
            let client = self.client(sheet.address, sheet.fingerprint, paired: false)
            let done = try await client.recover(code: sheet.code, phone: phone, keepDeviceIds: keep)
            try self.finishPairing(
                address: sheet.address, fingerprint: sheet.fingerprint, deviceId: done.deviceId, userId: done.userId,
                name: deviceName, certificate: done.clientCert)
            self.deps.syncStore.clear()
            self.sheet = ShownSheet(address: sheet.address, sheet: done.newSheet)
        }
    }

    /// What a paired phone shows so a new phone can find this NAS.
    func nasQrText() -> String? {
        guard let nas = pairedNas() else { return nil }
        return NasQr(address: nas.0, fingerprint: nas.1).encode()
    }

    /// Forgets the NAS on this phone (keys, certificate, sync records). Nothing on the NAS changes.
    func forget() {
        deps.keys.deleteKeys()
        deps.identities.clear()
        deps.syncStore.clear()
        deps.config.clear()
        config = nil
        updateNeeded = nil
    }

    // MARK: Sync

    /// Asks the NAS for its version and shows whether something needs updating. Returns false only if
    /// the NAS says they can't work together; no answer means nothing is known, so nothing changes.
    @discardableResult
    func checkNas() async -> Bool {
        guard let client = pairedClient() else { return true }
        guard let info = try? await client.nasInfo() else { return updateNeeded == nil }
        let problem = ErrorText.message(compatibility: info.compatibility)
        // Not if the phone was unpaired while waiting for the answer.
        if isPaired { updateNeeded = problem }
        return problem == nil
    }

    func sync() async {
        guard let client = pairedClient(), !syncing else { return }
        syncing = true
        stop.set(false)
        defer {
            syncing = false
            syncStatus = nil
        }
        let source = FileMediaSource()
        let coordinator = SyncCoordinator(
            engine: SyncEngine(client: client, source: source, store: deps.syncStore, chunkSize: 8 * 1024 * 1024),
            source: source, store: deps.syncStore, provider: deps.photos, tempDir: deps.tempDir)
        // Only when there is something to send, so an idle check never wakes the network.
        if !coordinator.pending().isEmpty {
            guard await checkNas() else { return }
        }
        let stop = self.stop
        let summary = await coordinator.run(
            progress: { status in Task { @MainActor [weak self] in self?.syncStatus = status } },
            shouldStop: { stop.value })
        lastSync = summary
        lastSyncAt = Date()
        if summary.stopped == StopReason.phoneRemoved { error = ErrorText.message(stop: summary.stopped) }
    }

    /// Asks a running sync to pause after the current chunk.
    func stopSync() { stop.set(true) }

    /// The "Back up now" button: asks for photo access first.
    func backUpNow() async {
        guard await deps.requestPhotoAccess() else {
            error = "Allow Lanroll to read your photos in Settings to back them up."
            return
        }
        await sync()
    }

    // MARK: Library and Trash

    func assets(cursor: String?) async -> AssetPage? {
        var page: AssetPage?
        await run(showBusy: false) { page = try await self.pairedClientOrThrow().assets(cursor: cursor, limit: 60) }
        return page
    }

    func thumbnail(_ assetId: String, size: ThumbSize = .small) async -> Data? {
        guard let client = pairedClient() else { return nil }
        return (try? await client.thumbnail(assetId: assetId, size: size)).map { Data(kotlin: $0) }
    }

    func original(_ assetId: String) async -> Data? {
        guard let client = pairedClient() else { return nil }
        return (try? await client.original(id: assetId, from: 0, toInclusive: nil)).map { Data(kotlin: $0) }
    }

    /// Moves to the NAS Trash. Asks for Face ID. Returns true on success.
    func delete(_ asset: Asset) async -> Bool {
        await run { try await self.pairedClientOrThrow().delete(id: asset.id) }
    }

    func trash() async -> [Asset] {
        var items: [Asset] = []
        await run(showBusy: false) { items = try await self.pairedClientOrThrow().trash() }
        return items
    }

    func restore(_ asset: Asset) async -> Bool {
        await run { try await self.pairedClientOrThrow().restore(id: asset.id) }
    }

    /// Deletes for good (asks for Face ID). `nil` empties the Trash.
    func purge(_ ids: [String]?) async -> Bool {
        await run { _ = try await self.pairedClientOrThrow().purge(ids: ids) }
    }

    // MARK: Phones

    func devices() async -> [Device] {
        var list: [Device] = []
        await run(showBusy: false) { list = try await self.pairedClientOrThrow().devices() }
        return list
    }

    func pendingRequests() async -> [PendingRequest] {
        var list: [PendingRequest] = []
        await run(showBusy: false) { list = try await self.pairedClientOrThrow().pendingRequests() }
        return list
    }

    func approve(_ request: PendingRequest) async -> Bool {
        await run { _ = try await self.pairedClientOrThrow().approve(requestId: request.requestId, code: request.code) }
    }

    func deny(_ request: PendingRequest) async -> Bool {
        await run { try await self.pairedClientOrThrow().deny(requestId: request.requestId) }
    }

    /// Revokes a phone (asks for Face ID). Revoking this phone also forgets the NAS here.
    func revoke(_ device: Device) async -> Bool {
        let ok = await run { try await self.pairedClientOrThrow().revoke(deviceId: device.id) }
        if ok && device.id == config?.deviceId { forget() }
        return ok
    }

    func activity() async -> [ActivityEvent] {
        var list: [ActivityEvent] = []
        await run(showBusy: false) { list = try await self.pairedClientOrThrow().activity(since: nil) }
        return list
    }

    // MARK: Plumbing

    private static func clean(_ name: String) -> String {
        let trimmed = name.trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed.isEmpty ? "iPhone" : String(trimmed.prefix(64))
    }

    private func newPhone(named name: String) throws -> NewPhone {
        let keys = try deps.keys.createKeys()
        return NewPhone(deviceName: Self.clean(name), connectionSpki: keys.connection.kotlin, approvalSpki: keys.approval.kotlin)
    }

    private func finishPairing(
        address: NasAddress, fingerprint: Fingerprint, deviceId: String, userId: String, name: String, certificate: KotlinByteArray
    ) throws {
        try deps.identities.store(certificate: Data(kotlin: certificate))
        let saved = PairedConfig(address: address.description(), fingerprint: fingerprint.hex, deviceId: deviceId, userId: userId, deviceName: Self.clean(name))
        try deps.config.save(saved)
        config = saved
        joinTarget = nil
    }

    private func client(_ address: NasAddress, _ fingerprint: Fingerprint, paired: Bool) -> LanrollClient {
        let identities = deps.identities
        let transport = deps.makeTransport(address, fingerprint, { paired ? identities.identity() : nil })
        let keys = deps.keys
        let signer = KeySigner(key: { keys.approvalKey(reason: "Approve this change on your NAS") })
        return LanrollClient(transport: transport, signer: signer, sha256: CryptoSha256())
    }

    private func pairedNas() -> (NasAddress, Fingerprint)? {
        guard let config, let address = try? NasAddress.companion.parse(text: config.address),
              let fingerprint = try? Fingerprint.companion.parse(text: config.fingerprint)
        else { return nil }
        return (address, fingerprint)
    }

    private func pairedClient() -> LanrollClient? {
        pairedNas().map { client($0.0, $0.1, paired: true) }
    }

    private func pairedClientOrThrow() throws -> LanrollClient {
        guard let client = pairedClient() else { throw NotPaired() }
        return client
    }

    private struct NotPaired: Error {}

    /// Runs an action, showing a spinner and turning failures into `error`. Returns true on success.
    @discardableResult
    private func run(showBusy: Bool = true, _ action: () async throws -> Void) async -> Bool {
        if showBusy { busy = true }
        defer { if showBusy { busy = false } }
        do {
            try await action()
            return true
        } catch {
            if ErrorText.kotlin(error) is ApprovalCancelled { return false }
            self.error = ErrorText.message(error)
            if (ErrorText.kotlin(error) as? LanrollException)?.phoneRemoved == true { forget() }
            return false
        }
    }
}

/// A flag read from the sync's background threads.
final class Flag: @unchecked Sendable {
    private let lock = NSLock()
    private var current = false

    var value: Bool {
        lock.lock()
        defer { lock.unlock() }
        return current
    }

    func set(_ new: Bool) {
        lock.lock()
        current = new
        lock.unlock()
    }
}
