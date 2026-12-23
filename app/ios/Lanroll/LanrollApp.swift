import LanrollShared
import SwiftUI

@main
struct LanrollApp: App {
    @StateObject private var model: AppModel
    @Environment(\.scenePhase) private var phase

    init() {
        let support = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
            .appendingPathComponent("Lanroll", isDirectory: true)
        try? FileManager.default.createDirectory(at: support, withIntermediateDirectories: true)
        #if DEBUG
            if DemoMode.isOn {
                _model = StateObject(wrappedValue: AppModel(DemoMode.dependencies()))
                return
            }
        #endif
        let model = AppModel(
            AppDependencies(
                config: ConfigStore(url: support.appendingPathComponent("nas.json")),
                keys: KeychainKeyStore(),
                identities: KeychainIdentityStore(),
                syncStore: FileSyncStore(url: support.appendingPathComponent("sync.json")),
                photos: PhotoLibrary(),
                tempDir: FileManager.default.temporaryDirectory.appendingPathComponent("lanroll-upload", isDirectory: true),
                requestPhotoAccess: { await PhotoLibrary.requestAccess() },
                makeTransport: { PinnedTransport(address: $0, fingerprint: $1, identity: $2) }))
        _model = StateObject(wrappedValue: model)
        BackgroundSync.register(model)
    }

    var body: some Scene {
        WindowGroup {
            RootView()
                .environmentObject(model)
                .tint(Palette.teal)
        }
        .onChange(of: phase) { _, now in
            if now == .background { BackgroundSync.schedule() }
            if now == .active, model.isPaired {
                Task {
                    await model.checkNas()
                    await model.sync()
                }
            }
        }
    }
}
