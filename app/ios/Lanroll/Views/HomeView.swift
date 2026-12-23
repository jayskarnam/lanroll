import LanrollShared
import SwiftUI

struct HomeView: View {
    @EnvironmentObject var model: AppModel

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(spacing: 16) {
                    Card {
                        HStack {
                            Image(systemName: model.syncing ? "arrow.triangle.2.circlepath" : "checkmark.circle.fill")
                                .font(.title).foregroundStyle(Palette.teal)
                            VStack(alignment: .leading) {
                                Text(model.syncing ? "Backing up…" : "Backed up to your NAS").font(.headline)
                                Text("\(model.backedUpCount) items on your NAS").font(.subheadline).foregroundStyle(.secondary)
                            }
                        }
                        if let s = model.syncStatus, s.total > 0 {
                            ProgressView(value: Double(s.done), total: Double(s.total))
                            Text("\(s.done) of \(s.total)").font(.caption).foregroundStyle(.secondary)
                        }
                        if let update = model.updateNeeded { notice(update) }
                        if let last = model.lastSync {
                            if let note = ErrorText.message(stop: last.stopped) { notice(note) }
                            Text(summary(last)).font(.footnote).foregroundStyle(.secondary)
                        }
                        if let at = model.lastSyncAt { Text("Last checked \(at.short)").font(.caption).foregroundStyle(.secondary) }
                    }
                    if model.syncing {
                        Button("Pause") { model.stopSync() }.buttonStyle(PrimaryButton(color: Palette.ink))
                    } else {
                        Button("Back up now") { Task { await model.backUpNow() } }
                            .buttonStyle(PrimaryButton())
                            .accessibilityIdentifier("backup-now")
                    }
                    Card {
                        Label("Deleting a photo on this iPhone never deletes it from your NAS.", systemImage: "lock.shield")
                            .font(.footnote)
                    }
                }
                .padding(20)
            }
            .background(Palette.ground)
            .navigationTitle("Backup")
        }
    }

    private func notice(_ text: String) -> some View {
        Text(text).font(.subheadline).padding(10).frame(maxWidth: .infinity, alignment: .leading)
            .background(Palette.amberTint, in: RoundedRectangle(cornerRadius: 10)).foregroundStyle(Palette.amber)
    }

    private func summary(_ s: SyncSummary) -> String {
        var parts = ["\(s.uploaded) uploaded"]
        if s.alreadyThere > 0 { parts.append("\(s.alreadyThere) already there") }
        if s.failed > 0 { parts.append("\(s.failed) to retry") }
        if s.remaining > 0 { parts.append("\(s.remaining) left") }
        return parts.joined(separator: " · ")
    }
}
