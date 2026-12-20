import LanrollShared
import XCTest

@testable import Lanroll

final class FileSyncStoreTests: XCTestCase {
    func testRemembersEveryStateAcrossLaunches() {
        let url = tempDir().appendingPathComponent("sync.json")
        let store = FileSyncStore(url: url)
        XCTAssertNil(store.get(localId: "a"))
        store.put(localId: "a", state: ItemState.Hashed(sha256: "h1"))
        store.put(localId: "b", state: ItemState.Uploading(sha256: "h2", uploadId: "p_1"))
        store.put(localId: "c", state: ItemState.Uploaded(sha256: "h3", assetId: "a_1", thumbnailsDone: true))
        store.put(localId: "d", state: ItemState.DeletedOnNas(sha256: "h4"))
        store.put(localId: "e", state: ItemState.Uploaded(sha256: "h5", assetId: "a_2", thumbnailsDone: false))

        let again = FileSyncStore(url: url)
        XCTAssertEqual(again.get(localId: "a"), ItemState.Hashed(sha256: "h1"))
        XCTAssertEqual(again.get(localId: "b"), ItemState.Uploading(sha256: "h2", uploadId: "p_1"))
        XCTAssertEqual(again.get(localId: "c"), ItemState.Uploaded(sha256: "h3", assetId: "a_1", thumbnailsDone: true))
        XCTAssertEqual(again.get(localId: "d"), ItemState.DeletedOnNas(sha256: "h4"))
        XCTAssertEqual(again.finishedCount, 2)
        XCTAssertTrue(again.isFinished("c"))
        XCTAssertFalse(again.isFinished("e"))
        XCTAssertFalse(again.isFinished("zzz"))

        again.remove(localId: "a")
        XCTAssertNil(FileSyncStore(url: url).get(localId: "a"))
        again.clear()
        XCTAssertNil(FileSyncStore(url: url).get(localId: "c"))
    }

    func testNoFilenamesAreStored() throws {
        let url = tempDir().appendingPathComponent("sync.json")
        FileSyncStore(url: url).put(localId: "x", state: ItemState.Hashed(sha256: "h"))
        let text = try String(contentsOf: url, encoding: .utf8)
        XCTAssertFalse(text.contains(".jpg") || text.contains(".HEIC"))
    }

    func testDamagedOrUnknownDataIsIgnored() throws {
        let url = tempDir().appendingPathComponent("sync.json")
        try Data("not json".utf8).write(to: url)
        XCTAssertNil(FileSyncStore(url: url).get(localId: "a"))
        try Data(#"{"a":{"state":"weird","sha256":"h"}}"#.utf8).write(to: url)
        XCTAssertNil(FileSyncStore(url: url).get(localId: "a"))
    }
}

final class ConfigStoreTests: XCTestCase {
    func testSavesLoadsAndClears() throws {
        let store = ConfigStore(url: tempDir().appendingPathComponent("nas.json"))
        XCTAssertNil(store.load())
        let config = PairedConfig(address: "192.168.1.10:8443", fingerprint: Fixtures.ecFingerprint, deviceId: "d_1", userId: "u_1", deviceName: "iPhone")
        try store.save(config)
        XCTAssertEqual(store.load(), config)
        store.clear()
        XCTAssertNil(store.load())
    }
}

final class MediaTests: XCTestCase {
    /// A real JPEG to read and thumbnail.
    private func photo(width: Int = 1500, height: Int = 1000) -> URL {
        let ctx = CGContext(data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
        for i in 0..<50 {
            ctx.setFillColor(red: CGFloat(i % 7) / 7, green: CGFloat(i % 5) / 5, blue: CGFloat(i % 3) / 3, alpha: 1)
            ctx.fill(CGRect(x: i * 30, y: i * 20, width: 200, height: 150))
        }
        let url = tempDir().appendingPathComponent("photo.jpg")
        try! Thumbnails.jpeg(ctx.makeImage()!, limit: .max)!.write(to: url)
        return url
    }

    private func item(_ id: String, kind: Kind = .photo) -> LocalItem {
        LocalItem(localId: id, filename: "x.jpg", size: 0, takenAt: nil, kind: kind)
    }

    private func call<T>(_ body: (@escaping (T?, (any Error)?) -> Void) -> Void) -> T? {
        let done = expectation(description: "done")
        var out: T?
        body { value, _ in
            out = value
            done.fulfill()
        }
        wait(for: [done], timeout: 20)
        return out
    }

    func testHashesReadsAndThumbnails() throws {
        let url = photo()
        let bytes = try Data(contentsOf: url)
        let source = FileMediaSource()
        source.add(localId: "p", file: url)
        XCTAssertEqual(call { source.sha256(item: item("p"), completionHandler: $0) }, SPKI.sha256(bytes).hex)
        let chunk = call { source.read(item: item("p"), offset: 10, length: 20, completionHandler: $0) }.map { Data(kotlin: $0) }
        XCTAssertEqual(chunk, bytes.subdata(in: 10..<30))
        let end = call { source.read(item: item("p"), offset: Int64(bytes.count - 3), length: 100, completionHandler: $0) }
        XCTAssertEqual(end?.size, 3)

        for size in [ThumbSize.small, ThumbSize.medium] {
            let thumb = try XCTUnwrap(call { source.thumbnail(item: item("p"), size: size, completionHandler: $0) }.map { Data(kotlin: $0) })
            XCTAssertEqual(Array(thumb.prefix(3)), [0xFF, 0xD8, 0xFF], "must be a JPEG")
            XCTAssertLessThanOrEqual(thumb.count, Int(ModelsKt.MAX_THUMBNAIL_BYTES))
        }
        XCTAssertNil(call { source.thumbnail(item: item("p", kind: .video), size: .small, completionHandler: $0) }, "not a video")
    }

    func testMissingFilesGiveNil() {
        let source = FileMediaSource()
        source.add(localId: "gone", file: URL(fileURLWithPath: "/nonexistent/file"))
        XCTAssertNil(call { source.sha256(item: item("gone"), completionHandler: $0) })
        XCTAssertNil(call { source.read(item: item("gone"), offset: 0, length: 1, completionHandler: $0) })
        XCTAssertNil(call { source.thumbnail(item: item("gone"), size: .small, completionHandler: $0) })
        source.remove(localId: "gone")
        XCTAssertNil(call { source.sha256(item: item("gone"), completionHandler: $0) })
        XCTAssertNil(FileMediaSource.read(URL(fileURLWithPath: "/nonexistent"), offset: 0, length: 1))
        XCTAssertNil(Thumbnails.fromImage(URL(fileURLWithPath: "/nonexistent"), maxPixels: 10))
    }

    func testThumbnailsThatCannotFitAreDropped() {
        let ctx = CGContext(data: nil, width: 64, height: 64, bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
        XCTAssertNil(Thumbnails.jpeg(ctx.makeImage()!, limit: 10))
    }

    func testQrCodes() {
        let image = QRCode.image("hello", size: 300)
        XCTAssertNotNil(image)
        XCTAssertGreaterThanOrEqual(image!.size.width, 290)
    }
}
