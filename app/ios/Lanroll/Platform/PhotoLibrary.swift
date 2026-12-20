import Foundation
import LanrollShared
import Photos

/// Reads the iPhone's photo library with PhotoKit. Originals only; Live Photos
/// are backed up as their photo and their video.
final class PhotoLibrary: PhotoProvider {
    static func requestAccess() async -> Bool {
        let status = await PHPhotoLibrary.requestAuthorization(for: .readWrite)
        return status == .authorized || status == .limited
    }

    func items() -> [LibraryItem] {
        let options = PHFetchOptions()
        options.sortDescriptors = [NSSortDescriptor(key: "creationDate", ascending: true)]
        let assets = PHAsset.fetchAssets(with: options)
        var out: [LibraryItem] = []
        assets.enumerateObjects { asset, _, _ in
            for resource in PHAssetResource.assetResources(for: asset) {
                guard let kind = Self.kind(of: resource.type) else { continue }
                out.append(
                    LibraryItem(
                        localId: "\(asset.localIdentifier)#\(resource.type.rawValue)", filename: resource.originalFilename,
                        takenAt: asset.creationDate, kind: kind))
            }
        }
        return out
    }

    func export(_ item: LibraryItem, to file: URL) async throws {
        let parts = item.localId.split(separator: "#")
        guard parts.count == 2, let type = Int(parts[1]),
              let asset = PHAsset.fetchAssets(withLocalIdentifiers: [String(parts[0])], options: nil).firstObject,
              let resource = PHAssetResource.assetResources(for: asset).first(where: { $0.type.rawValue == type })
        else { throw CocoaError(.fileNoSuchFile) }
        let options = PHAssetResourceRequestOptions()
        options.isNetworkAccessAllowed = true  // originals kept in iCloud are downloaded first
        try await PHAssetResourceManager.default().writeData(for: resource, toFile: file, options: options)
    }

    /// Which resources are originals worth backing up.
    static func kind(of type: PHAssetResourceType) -> Kind? {
        switch type {
        case .photo: return .photo
        case .video, .pairedVideo: return .video
        default: return nil
        }
    }
}
