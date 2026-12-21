import LanrollShared
import SwiftUI

/// Thumbnail made on the phone and kept on the NAS.
struct Thumb: View {
    @EnvironmentObject var model: AppModel
    let asset: Asset
    @State private var image: UIImage?

    var body: some View {
        Rectangle().fill(Palette.tealTint)
            .overlay { if let image { Image(uiImage: image).resizable().scaledToFill() } }
            .overlay(alignment: .bottomTrailing) {
                if asset.kind == Kind.video { Image(systemName: "video.fill").font(.caption).foregroundStyle(.white).padding(4) }
            }
            .clipped()
            .task(id: asset.id) { image = await model.thumbnail(asset.id).flatMap(UIImage.init(data:)) }
    }
}

struct LibraryView: View {
    @EnvironmentObject var model: AppModel
    @State private var assets: [Asset] = []
    @State private var cursor: String?
    @State private var loaded = false

    private let columns = [GridItem(.adaptive(minimum: 100), spacing: 2)]

    var body: some View {
        NavigationStack {
            ScrollView {
                LazyVGrid(columns: columns, spacing: 2) {
                    ForEach(assets, id: \.id) { asset in
                        NavigationLink(value: asset) { Thumb(asset: asset).aspectRatio(1, contentMode: .fit) }
                            .accessibilityIdentifier("asset-\(asset.id)")
                            .onAppear { if asset == assets.last { Task { await more() } } }
                    }
                }
                if loaded && assets.isEmpty {
                    Text("Nothing on your NAS yet.").foregroundStyle(.secondary).padding(40)
                }
            }
            .navigationTitle("On your NAS")
            .navigationDestination(for: Asset.self) { AssetView(asset: $0) }
            .refreshable { await reload() }
            .task { if !loaded { await reload() } }
        }
    }

    private func reload() async {
        cursor = nil
        assets = []
        await more()
    }

    private func more() async {
        if loaded && cursor == nil && !assets.isEmpty { return }
        guard let page = await model.assets(cursor: cursor) else { return }
        assets += page.assets
        cursor = page.nextCursor
        loaded = true
    }
}

struct AssetView: View {
    @EnvironmentObject var model: AppModel
    @Environment(\.dismiss) private var dismiss
    let asset: Asset
    @State private var image: UIImage?
    @State private var confirm = false

    var body: some View {
        VStack(spacing: 16) {
            Group {
                if let image { Image(uiImage: image).resizable().scaledToFit() } else { ProgressView() }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            Text(asset.takenAt.map { date($0.int64Value).short } ?? "").font(.footnote).foregroundStyle(.secondary)
            Button("Delete from NAS", role: .destructive) { confirm = true }
                .buttonStyle(PrimaryButton(color: Palette.red))
                .accessibilityIdentifier("delete-button")
        }
        .padding(20)
        .navigationTitle(asset.filename)
        .navigationBarTitleDisplayMode(.inline)
        .task { image = await model.thumbnail(asset.id, size: .medium).flatMap(UIImage.init(data:)) }
        .confirmationDialog("Move to the NAS Trash?", isPresented: $confirm, titleVisibility: .visible) {
            Button("Move to Trash (Face ID)", role: .destructive) {
                Task { if await model.delete(asset) { dismiss() } }
            }
        } message: {
            Text("It stays in the Trash for 30 days, then is deleted for good.")
        }
    }
}

struct TrashView: View {
    @EnvironmentObject var model: AppModel
    @State private var items: [Asset] = []
    @State private var confirmEmpty = false

    var body: some View {
        NavigationStack {
            List {
                if items.isEmpty { Text("The Trash is empty.").foregroundStyle(.secondary) }
                ForEach(items, id: \.id) { a in
                    HStack(spacing: 12) {
                        Thumb(asset: a).frame(width: 56, height: 56).clipShape(RoundedRectangle(cornerRadius: 8))
                        VStack(alignment: .leading) {
                            Text(a.filename).lineLimit(1)
                            if let purge = a.purgeAt {
                                Text("Deleted for good \(date(purge.int64Value).formatted(date: .abbreviated, time: .omitted))")
                                    .font(.caption).foregroundStyle(.secondary)
                            }
                        }
                    }
                    .swipeActions {
                        Button("Restore") { Task { if await model.restore(a) { await reload() } } }.tint(Palette.teal)
                        Button("Delete", role: .destructive) { Task { if await model.purge([a.id]) { await reload() } } }
                    }
                }
            }
            .navigationTitle("Trash")
            .toolbar {
                if !items.isEmpty { Button("Empty") { confirmEmpty = true }.foregroundStyle(Palette.red) }
            }
            .confirmationDialog("Delete everything in the Trash for good?", isPresented: $confirmEmpty, titleVisibility: .visible) {
                Button("Empty Trash (Face ID)", role: .destructive) { Task { if await model.purge(nil) { await reload() } } }
            }
            .refreshable { await reload() }
            .task { await reload() }
        }
    }

    private func reload() async { items = await model.trash() }
}
