import LanrollShared
import SwiftUI

struct RootView: View {
    @EnvironmentObject var model: AppModel

    var body: some View {
        Group {
            if model.isPaired {
                MainTabs()
            } else {
                WelcomeView()
            }
        }
        .lanrollErrors()
        .sheet(item: $model.sheet) { RecoverySheetView(sheet: $0) }
    }
}

struct MainTabs: View {
    var body: some View {
        TabView {
            HomeView().tabItem { Label("Backup", systemImage: "arrow.up.circle") }
            LibraryView().tabItem { Label("Library", systemImage: "photo.on.rectangle") }
            TrashView().tabItem { Label("Trash", systemImage: "trash") }
            PhonesView().tabItem { Label("Phones", systemImage: "iphone") }
        }
    }
}

/// First screen: pair with the admin page's QR, join from another phone, or recover.
struct WelcomeView: View {
    @EnvironmentObject var model: AppModel
    @State private var scanning = false
    @State private var scanned: ScannedCode?
    @State private var pasted = ""

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 18) {
                    Text("Back up to your NAS, at home.")
                        .font(.largeTitle.bold())
                        .foregroundStyle(Palette.ink)
                    Text("Your photos go only to your own NAS, over your home network. Nothing goes to the internet.")
                        .foregroundStyle(.secondary)
                    Card {
                        Label("Scan a Lanroll code", systemImage: "qrcode.viewfinder").font(.headline)
                        Text("The pairing code on your NAS admin page, the code on another of your phones, or your recovery sheet.")
                            .font(.subheadline).foregroundStyle(.secondary)
                        Button("Scan") { scanning = true }.buttonStyle(PrimaryButton())
                    }
                    #if DEBUG
                        if DemoMode.isOn {
                            Card {
                                Label("Demo NAS", systemImage: "testtube.2").font(.headline)
                                Text("Pretend to scan a code from the built-in mock NAS.").font(.subheadline).foregroundStyle(.secondary)
                                Button("Admin page pairing code") { use(MockNas.pairingQr) }.accessibilityIdentifier("demo-pair")
                                Button("Another phone's code") { use(MockNas.nasQr) }.accessibilityIdentifier("demo-join")
                                Button("Recovery sheet") { use(MockNas.recoveryQr) }.accessibilityIdentifier("demo-recover")
                            }
                        }
                    #endif
                    Card {
                        Text("Or paste a code").font(.headline)
                        TextField("Pasted code", text: $pasted, axis: .vertical)
                            .textInputAutocapitalization(.never)
                            .autocorrectionDisabled()
                            .lineLimit(3)
                        Button("Continue") { use(pasted) }.disabled(pasted.isEmpty)
                    }
                }
                .padding(20)
            }
            .background(Palette.ground)
            .sheet(isPresented: $scanning) {
                QRScannerView { text in
                    scanning = false
                    use(text)
                }
            }
            .navigationDestination(item: $scanned) { code in
                switch code {
                case let p as ScannedCode.Pairing: PairView(code: p)
                case let n as ScannedCode.Nas: JoinView(nas: n.qr)
                case let r as ScannedCode.Recovery: RecoverView(sheet: r.sheet)
                default: EmptyView()
                }
            }
        }
    }

    private func use(_ text: String) {
        if let code = model.scan(text) { scanned = code }
    }
}
