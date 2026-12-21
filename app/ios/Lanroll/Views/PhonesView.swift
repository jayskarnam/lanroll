import LanrollShared
import SwiftUI

struct PhonesView: View {
    @EnvironmentObject var model: AppModel
    @State private var devices: [Device] = []
    @State private var requests: [PendingRequest] = []
    @State private var activity: [ActivityEvent] = []
    @State private var showQr = false
    @State private var revoking: Device?

    var body: some View {
        NavigationStack {
            List {
                if !requests.isEmpty {
                    Section("Waiting for approval") {
                        ForEach(requests, id: \.requestId) { r in
                            VStack(alignment: .leading, spacing: 8) {
                                Text(r.deviceName).font(.headline)
                                Text("Check the new phone shows \(r.code)").font(.subheadline)
                                HStack {
                                    Button("Approve (Face ID)") { Task { if await model.approve(r) { await reload() } } }
                                        .buttonStyle(.borderedProminent)
                                        .accessibilityIdentifier("approve-button")
                                    Button("Deny", role: .destructive) { Task { if await model.deny(r) { await reload() } } }
                                        .buttonStyle(.bordered)
                                }
                            }
                        }
                    }
                }
                Section("Your phones") {
                    ForEach(devices, id: \.id) { d in
                        HStack {
                            VStack(alignment: .leading) {
                                Text(d.name + (d.thisDevice ? " (this iPhone)" : ""))
                                Text(d.lastSeen.map { "Last seen \(date($0.int64Value).short)" } ?? "Never connected")
                                    .font(.caption).foregroundStyle(.secondary)
                            }
                            Spacer()
                            Button("Remove", role: .destructive) { revoking = d }.font(.subheadline)
                        }
                    }
                    Button { showQr = true } label: { Label("Add a phone", systemImage: "plus") }
                        .accessibilityIdentifier("add-phone")
                }
                if !activity.isEmpty {
                    Section("Recent activity") {
                        ForEach(Array(activity.prefix(20).enumerated()), id: \.offset) { _, e in
                            Text("\(date(e.at).short) · \(e.event.replacingOccurrences(of: "_", with: " "))").font(.footnote)
                        }
                    }
                }
            }
            .navigationTitle("Phones")
            .refreshable { await reload() }
            .task { await reload() }
            .sheet(isPresented: $showQr) { AddPhoneSheet() }
            .confirmationDialog(
                "Remove \(revoking?.name ?? "")?", isPresented: Binding(get: { revoking != nil }, set: { if !$0 { revoking = nil } }),
                titleVisibility: .visible
            ) {
                Button("Remove (Face ID)", role: .destructive) {
                    if let d = revoking { Task { if await model.revoke(d) { await reload() } } }
                }
            } message: {
                Text("It can't reach your NAS any more. Its backups stay on the NAS.")
            }
        }
    }

    private func reload() async {
        devices = await model.devices()
        requests = await model.pendingRequests()
        activity = await model.activity()
    }
}

/// Shows the NAS's address and fingerprint as a QR for a new phone to scan.
struct AddPhoneSheet: View {
    @EnvironmentObject var model: AppModel
    var body: some View {
        VStack(spacing: 16) {
            Text("Add a phone").font(.title2.bold())
            Text("On the new phone, open Lanroll and scan this. Then approve it here with Face ID.")
                .multilineTextAlignment(.center).foregroundStyle(.secondary)
            if let text = model.nasQrText(), let image = QRCode.image(text) {
                Image(uiImage: image).interpolation(.none).resizable().scaledToFit().frame(width: 240, height: 240)
            }
        }
        .padding(24)
        .presentationDetents([.medium])
    }
}
