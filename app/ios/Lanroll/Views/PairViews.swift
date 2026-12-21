import LanrollShared
import SwiftUI

/// Shows the NAS fingerprint so people can compare it with the admin page.
struct FingerprintCard: View {
    let address: NasAddress
    let fingerprint: Fingerprint
    var body: some View {
        Card {
            Text("Your NAS").font(.headline)
            Text(address.description()).font(.subheadline.monospaced())
            Text("Check this matches the fingerprint on the NAS page:").font(.footnote).foregroundStyle(.secondary)
            Text(fingerprint.grouped()).font(.footnote.monospaced())
        }
    }
}

struct DeviceNameField: View {
    @Binding var name: String
    var body: some View {
        Card {
            Text("Name this iPhone").font(.headline)
            TextField("Name", text: $name)
        }
    }
}

/// First pairing with the admin page's code.
struct PairView: View {
    @EnvironmentObject var model: AppModel
    let code: ScannedCode.Pairing
    @State private var name = "My iPhone"

    var body: some View {
        ScrollView {
            VStack(spacing: 16) {
                FingerprintCard(address: code.address, fingerprint: code.fingerprint)
                DeviceNameField(name: $name)
                if code.isExpired(nowSeconds: Int64(Date().timeIntervalSince1970)) {
                    Text("This code has expired. Make a new one on the NAS admin page.").foregroundStyle(Palette.red)
                }
                Button {
                    Task { await model.pair(code, deviceName: name) }
                } label: {
                    if model.busy { ProgressView().tint(.white) } else { Text("Pair this iPhone") }
                }
                .buttonStyle(PrimaryButton())
                .disabled(model.busy)
                .accessibilityIdentifier("pair-button")
            }
            .padding(20)
        }
        .background(Palette.ground)
        .navigationTitle("Pair")
    }
}

/// Joining with approval from another of the person's phones.
struct JoinView: View {
    @EnvironmentObject var model: AppModel
    let nas: NasQr
    @State private var name = "My iPhone"

    var body: some View {
        ScrollView {
            VStack(spacing: 16) {
                FingerprintCard(address: nas.address, fingerprint: nas.fingerprint)
                if let request = model.joinRequest {
                    Card {
                        Text("Approve on your other phone").font(.headline)
                        Text("Open Lanroll there → Phones. Check it shows this code, then approve.")
                            .font(.subheadline).foregroundStyle(.secondary)
                        Text(request.code).font(.system(size: 44, weight: .bold, design: .monospaced))
                            .frame(maxWidth: .infinity)
                        ProgressView("Waiting…").frame(maxWidth: .infinity)
                    }
                    Button("Cancel", role: .cancel) { model.cancelJoin() }
                } else {
                    DeviceNameField(name: $name)
                    Button("Ask to join") { Task { await model.requestJoin(nas, deviceName: name) } }
                        .buttonStyle(PrimaryButton())
                        .accessibilityIdentifier("join-button")
                        .disabled(model.busy)
                }
            }
            .padding(20)
        }
        .background(Palette.ground)
        .navigationTitle("Join")
        .task(id: model.joinRequest?.requestId) {
            while model.joinRequest != nil, !Task.isCancelled {
                try? await Task.sleep(for: .seconds(3))
                if await model.checkJoin(deviceName: name) { break }
            }
        }
    }
}

/// Recovery with a printed sheet: see whose it is, choose phones to keep, recover.
struct RecoverView: View {
    @EnvironmentObject var model: AppModel
    let sheet: RecoverySheetQr
    @State private var check: RecoveryCheck?
    @State private var keep: Set<String> = []
    @State private var name = "My iPhone"

    var body: some View {
        ScrollView {
            VStack(spacing: 16) {
                FingerprintCard(address: sheet.address, fingerprint: sheet.fingerprint)
                if let check {
                    Card {
                        Text("Recover \(check.userName)'s backups").font(.headline)
                        Text("Your other phones will be removed, so a lost phone can't reach your NAS. Keep any you still have:")
                            .font(.subheadline).foregroundStyle(.secondary)
                        ForEach(check.devices, id: \.id) { d in
                            Toggle(isOn: Binding(get: { keep.contains(d.id) }, set: { on in if on { keep.insert(d.id) } else { keep.remove(d.id) } })) {
                                VStack(alignment: .leading) {
                                    Text(d.name)
                                    if let seen = d.lastSeen { Text("Last seen \(date(seen.int64Value).short)").font(.caption).foregroundStyle(.secondary) }
                                }
                            }
                        }
                    }
                    DeviceNameField(name: $name)
                    Button("Recover to this iPhone") {
                        Task { await model.recover(sheet, keep: Array(keep), deviceName: name) }
                    }
                    .buttonStyle(PrimaryButton())
                    .disabled(model.busy)
                    .accessibilityIdentifier("recover-button")
                } else {
                    Card {
                        Text("Recovery sheet").font(.headline)
                        Text("Each sheet works once. After recovering you'll get a new one to print.")
                            .font(.subheadline).foregroundStyle(.secondary)
                    }
                    Button("Check this sheet") { Task { check = await model.checkRecovery(sheet) } }
                        .buttonStyle(PrimaryButton())
                        .accessibilityIdentifier("check-sheet")
                        .disabled(model.busy)
                }
            }
            .padding(20)
        }
        .background(Palette.ground)
        .navigationTitle("Recover")
    }
}

/// The recovery sheet, shown once. People print it or save it somewhere safe.
struct RecoverySheetView: View {
    @Environment(\.dismiss) private var dismiss
    let sheet: ShownSheet
    @State private var confirmed = false

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(spacing: 16) {
                    Text("Your recovery sheet").font(.title.bold())
                    Text("If you lose this iPhone, this sheet gets your backups onto a new one and cuts the lost phone off. Print it or save it somewhere safe that isn't this phone. It's shown only now.")
                        .foregroundStyle(.secondary)
                    sheetBody
                    ShareLink(item: render(), preview: SharePreview("Lanroll recovery sheet", image: render())) {
                        Label("Print or save", systemImage: "square.and.arrow.up")
                    }
                    .buttonStyle(PrimaryButton())
                    Toggle("I've printed or saved it", isOn: $confirmed).accessibilityIdentifier("sheet-saved")
                    Button("Done") { dismiss() }.disabled(!confirmed).accessibilityIdentifier("sheet-done")
                }
                .padding(20)
            }
            .background(Palette.ground)
        }
        .interactiveDismissDisabled(!confirmed)
    }

    private var sheetBody: some View {
        VStack(spacing: 12) {
            if let image = QRCode.image(sheet.qrText) {
                Image(uiImage: image).interpolation(.none).resizable().scaledToFit().frame(width: 220, height: 220)
            }
            Text(sheet.code).font(.title3.monospaced().bold()).multilineTextAlignment(.center)
            Text("NAS \(sheet.address)").font(.footnote.monospaced())
            Text(sheet.fingerprint).font(.caption2.monospaced()).multilineTextAlignment(.center)
        }
        .padding(16)
        .background(.white, in: RoundedRectangle(cornerRadius: 12))
    }

    @MainActor
    private func render() -> Image {
        let renderer = ImageRenderer(content: sheetBody.frame(width: 400).padding(20).background(.white))
        renderer.scale = 3
        return renderer.uiImage.map { Image(uiImage: $0) } ?? Image(systemName: "doc")
    }
}
