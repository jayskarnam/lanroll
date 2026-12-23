import LanrollShared
import XCTest

@testable import Lanroll

/// Enough of the NAS's upload rules to run real syncs.
final class FakeNas {
    var uploads: [String: (size: Int, data: Data)] = [:]
    var assets: [String: String] = [:]  // sha -> asset id
    var thumbnails: Set<String> = []
    var next = 1

    func handle(_ r: HttpRequest) -> HttpResponse? {
        let parts = r.path.split(separator: "/").map(String.init)
        switch (r.method, r.path) {
        case ("POST", "/v1/uploads"):
            let o = try! JSONSerialization.jsonObject(with: Data(r.bodyText.utf8)) as! [String: Any]
            let sha = o["sha256"] as! String
            if let id = assets[sha] { return response(200, #"{"asset_id":"\#(id)","duplicate":true}"#) }
            let id = "p_\(next)"
            next += 1
            uploads[id] = (o["size"] as! Int, Data())
            return response(201, #"{"upload_id":"\#(id)","offset":0}"#)
        case ("PATCH", _):
            var up = uploads[parts[2]]!
            up.data.append(Data(kotlin: r.body!))
            uploads[parts[2]] = up
            return response(200, #"{"offset":\#(up.data.count)}"#)
        case ("POST", _) where r.path.hasSuffix("/complete"):
            let up = uploads.removeValue(forKey: parts[2])!
            let id = "a_\(next)"
            next += 1
            assets[SPKI.sha256(up.data).hex] = id
            return response(200, #"{"asset_id":"\#(id)"}"#)
        case ("PUT", _):
            thumbnails.insert(parts[2] + "-" + parts[4])
            return response(204)
        default:
            return nil
        }
    }
}

final class FakePhotos: PhotoProvider {
    var library: [String: Data] = [:]
    var order: [PhotoItem] = []
    var failing: Set<String> = []

    func add(_ id: String, _ bytes: Data, kind: Kind = .photo) {
        let item = PhotoItem(localId: id, filename: "\(id).jpg", takenAt: Date(timeIntervalSince1970: 1_700_000_000), kind: kind)
        library[id] = bytes
        order.append(item)
    }

    func items() -> [PhotoItem] { order }

    func export(_ item: PhotoItem, to file: URL) async throws {
        if failing.contains(item.localId) { throw CocoaError(.fileReadUnknown) }
        try library[item.localId]!.write(to: file)
    }
}

@MainActor
final class AppModelTests: XCTestCase {
    private var keys: KeychainKeyStore!
    private var ids: MemoryIdentityStore!
    private var nas: FakeNas!
    private var photos: FakePhotos!
    private var transport: FakeTransport!
    private var extra: (HttpRequest) -> HttpResponse? = { _ in nil }
    private var dir: URL!
    private let photoAccess = Flag()

    private let cert = Data("CERT".utf8).base64EncodedString()
    private var pairingQr: String {
        #"{"v":1,"addr":"192.168.1.10:8443","fpr":"\#(Fixtures.ecFingerprint)","code":"ABCDEFGHIJKLMNOPQRSTUVWXYZ","exp":4000000000}"#
    }
    private var sheetJson: String { #"{"nas_fingerprint":"\#(Fixtures.ecFingerprint)","code":"\#(Fixtures.recoveryCode)"}"# }

    override func setUp() async throws {
        keys = KeychainKeyStore(tagPrefix: "test.model.\(UUID().uuidString)", hardware: false)
        ids = MemoryIdentityStore()
        nas = FakeNas()
        photos = FakePhotos()
        dir = tempDir()
        photoAccess.set(true)
        extra = { _ in nil }
        transport = FakeTransport { [unowned self] r in
            if let x = self.extra(r) { return x }
            if r.path == "/v1/approval/nonce" { return response(200, #"{"nonce":"bm9uY2U=","expires_in":60}"#) }
            return self.nas.handle(r) ?? errorResponse(404, "not_found")
        }
    }

    override func tearDown() async throws { keys.deleteKeys() }

    private func model() -> AppModel {
        let t = transport!
        return AppModel(
            AppDependencies(
                config: ConfigStore(url: dir.appendingPathComponent("nas.json")), keys: keys, identities: ids,
                syncStore: FileSyncStore(url: dir.appendingPathComponent("sync.json")), photos: photos,
                tempDir: dir.appendingPathComponent("tmp"), requestPhotoAccess: { [photoAccess] in photoAccess.value },
                makeTransport: { _, _, _ in t }))
    }

    private func paired() async -> AppModel {
        extra = { [cert, sheetJson] r in
            r.path == "/v1/pair" ? response(201, #"{"device_id":"d_1","user_id":"u_1","client_cert":"\#(cert)","recovery_sheet":\#(sheetJson)}"#) : nil
        }
        let m = model()
        await m.pair(m.scan(pairingQr) as! ScannedCode.Pairing, deviceName: "  Ana's iPhone  ")
        extra = { _ in nil }
        return m
    }

    func testPairingSavesTheNasAndShowsTheSheetOnce() async throws {
        let m = await paired()
        XCTAssertTrue(m.isPaired)
        XCTAssertEqual(m.config?.deviceId, "d_1")
        XCTAssertEqual(m.config?.deviceName, "Ana's iPhone")
        XCTAssertEqual(ids.stored, Data("CERT".utf8))
        let sheet = try XCTUnwrap(m.sheet)
        XCTAssertEqual(sheet.code, "ABCD-EFGH-IJKL-MNOP-QRST-UVWX-YZ23-4567")
        XCTAssertTrue(sheet.qrText.contains(#""kind":"recovery""#))
        XCTAssertEqual(sheet.address, "192.168.1.10:8443")
        let body = try JSONSerialization.jsonObject(with: Data(transport.requests.last!.bodyText.utf8)) as! [String: String]
        XCTAssertEqual(body["device_name"], "Ana's iPhone")
        XCTAssertEqual(body["pairing_secret"], "ABCDEFGHIJKLMNOPQRSTUVWXYZ")
        XCTAssertEqual(Data(base64Encoded: body["connection_pubkey"]!)?.count, 91)
        // A new launch remembers the NAS.
        XCTAssertTrue(model().isPaired)
        XCTAssertNotNil(model().nasQrText())
    }

    func testScanningJunkShowsAnError() {
        let m = model()
        XCTAssertNil(m.scan("hello"))
        XCTAssertNotNil(m.error)
        XCTAssertNil(m.nasQrText())
    }

    func testWrongPairingCodeIsExplained() async {
        extra = { _ in errorResponse(403, "secret_invalid") }
        let m = model()
        await m.pair(m.scan(pairingQr) as! ScannedCode.Pairing, deviceName: "")
        XCTAssertFalse(m.isPaired)
        XCTAssertEqual(m.error, ErrorText.message(code: "secret_invalid"))
    }

    func testABadCertificateFromTheNasIsNotSaved() async {
        extra = { [cert] _ in response(201, #"{"device_id":"d_1","user_id":"u_1","client_cert":"\#(cert)"}"#) }
        ids.fail = true
        let m = model()
        await m.pair(m.scan(pairingQr) as! ScannedCode.Pairing, deviceName: "x")
        XCTAssertFalse(m.isPaired)
        XCTAssertNotNil(m.error)
    }

    func testJoiningWithApproval() async throws {
        var state = #"{"state":"waiting"}"#
        extra = { r in
            switch r.path {
            case "/v1/pair/request": return response(201, #"{"request_id":"r_1","code":"123456"}"#)
            case let p where p.hasPrefix("/v1/pair/status"): return response(200, state)
            default: return nil
            }
        }
        let m = model()
        let nas = (m.scan(#"{"v":1,"kind":"nas","addr":"192.168.1.10:8443","fpr":"\#(Fixtures.ecFingerprint)"}"#) as! ScannedCode.Nas).qr
        await m.requestJoin(nas, deviceName: "iPad")
        XCTAssertEqual(m.joinRequest?.code, "123456")
        let waiting = await m.checkJoin(deviceName: "iPad")
        XCTAssertFalse(waiting)
        state = #"{"state":"approved","device_id":"d_2","user_id":"u_1","client_cert":"\#(cert)"}"#
        let approved = await m.checkJoin(deviceName: "iPad")
        XCTAssertTrue(approved)
        XCTAssertTrue(m.isPaired)
        XCTAssertNil(m.joinRequest)
        XCTAssertNil(m.sheet, "only the first phone gets a sheet")
        let nothing = await m.checkJoin(deviceName: "iPad")
        XCTAssertTrue(nothing)
    }

    func testDeniedOrExpiredJoins() async {
        for (state, message) in [("denied", "The request was declined."), ("expired", "The request expired. Try again.")] {
            extra = { r in
                r.path == "/v1/pair/request" ? response(201, #"{"request_id":"r_1","code":"123456"}"#) : response(200, #"{"state":"\#(state)"}"#)
            }
            let m = model()
            await m.requestJoin(NasQr(address: Fixtures.address, fingerprint: Fixtures.fingerprint), deviceName: "x")
            let settled = await m.checkJoin(deviceName: "x")
            XCTAssertTrue(settled)
            XCTAssertEqual(m.error, message)
            XCTAssertFalse(m.isPaired)
        }
        let m = model()
        await m.requestJoin(NasQr(address: Fixtures.address, fingerprint: Fixtures.fingerprint), deviceName: "x")
        m.cancelJoin()
        XCTAssertNil(m.joinRequest)
    }

    func testRecoveryKeepsOnlyChosenPhonesAndShowsANewSheet() async throws {
        extra = { [cert, sheetJson] r in
            switch r.path {
            case "/v1/recover/check": return response(200, #"{"user_name":"Ana","devices":[{"id":"d_1","name":"Old","last_seen":5}]}"#)
            case "/v1/recover": return response(200, #"{"device_id":"d_9","user_id":"u_1","client_cert":"\#(cert)","new_recovery_sheet":\#(sheetJson),"revoked":1}"#)
            default: return nil
            }
        }
        let m = model()
        let sheet = RecoverySheetQr(address: Fixtures.address, fingerprint: Fixtures.fingerprint, code: try RecoveryCode.companion.parse(text: Fixtures.recoveryCode))
        let check = await m.checkRecovery(sheet)
        XCTAssertEqual(check?.userName, "Ana")
        await m.recover(sheet, keep: ["d_5"], deviceName: "New")
        XCTAssertEqual(m.config?.deviceId, "d_9")
        XCTAssertNotNil(m.sheet)
        XCTAssertTrue(transport.requests.last!.bodyText.contains(#""keep_device_ids":["d_5"]"#))
    }

    func testLockedOutRecoveryIsExplained() async throws {
        extra = { _ in errorResponse(403, "locked_out") }
        let m = model()
        let sheet = RecoverySheetQr(address: Fixtures.address, fingerprint: Fixtures.fingerprint, code: try RecoveryCode.companion.parse(text: Fixtures.recoveryCode))
        let check = await m.checkRecovery(sheet)
        XCTAssertNil(check)
        XCTAssertTrue(m.error!.contains("admin page"))
    }

    func testSyncBacksUpTheLibraryAndSkipsWhatIsDone() async {
        let m = await paired()
        photos.add("one", Data(repeating: 1, count: 1000))
        photos.add("two", Data(repeating: 2, count: 10))
        photos.add("bad", Data())
        photos.failing = ["bad"]
        await m.sync()
        XCTAssertEqual(m.lastSync?.uploaded, 2)
        XCTAssertEqual(m.lastSync?.failed, 1)
        XCTAssertEqual(m.lastSync?.remaining, 1)
        XCTAssertNotNil(m.lastSyncAt)
        XCTAssertFalse(m.syncing)
        XCTAssertEqual(nas.assets.count, 2)
        XCTAssertEqual(m.backedUpCount, 2, "no thumbnail possible still counts as done")
        photos.failing = []
        await m.sync()
        XCTAssertEqual(m.lastSync?.uploaded, 1, "only the one that failed is tried again")
        XCTAssertEqual(m.lastSync?.remaining, 0)
    }

    func testBackUpNowNeedsPhotoAccess() async {
        let m = await paired()
        photos.add("one", Data(repeating: 1, count: 10))
        photoAccess.set(false)
        await m.backUpNow()
        XCTAssertNil(m.lastSync)
        XCTAssertTrue(m.error!.contains("Settings"))
        photoAccess.set(true)
        m.error = nil
        await m.backUpNow()
        XCTAssertEqual(m.lastSync?.uploaded, 1)
    }

    func testSyncWithAJpegFinishesItems() async throws {
        let m = await paired()
        let ctx = CGContext(data: nil, width: 300, height: 200, bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
        photos.add("pic", Thumbnails.jpeg(ctx.makeImage()!)!)
        await m.sync()
        XCTAssertEqual(m.backedUpCount, 1)
        XCTAssertEqual(nas.thumbnails.count, 2)
        // Nothing left: a second run talks to no upload endpoint.
        let before = transport.requests.count
        await m.sync()
        XCTAssertEqual(transport.requests.count, before)
    }

    func testSyncStopsWhenTheNasIsUnreachableOrAsked() async {
        let m = await paired()
        photos.add("one", Data(repeating: 1, count: 100))
        extra = { _ in HttpResponse.companion.failed(reason: "offline") }
        await m.sync()
        XCTAssertEqual(m.lastSync?.stopped, StopReason.connectionLost)
        XCTAssertTrue(m.isPaired)
        extra = { _ in nil }
        m.stopSync()
        let coordinator = SyncCoordinator(
            engine: SyncEngine(client: LanrollClient(transport: transport, signer: KeySigner(key: { nil }), sha256: CryptoSha256()), source: FileMediaSource(), store: FileSyncStore(url: dir.appendingPathComponent("s2.json")), chunkSize: 4),
            source: FileMediaSource(), store: FileSyncStore(url: dir.appendingPathComponent("s2.json")), provider: photos, tempDir: dir)
        let summary = await coordinator.run(shouldStop: { true })
        XCTAssertEqual(summary.stopped, StopReason.cancelled)
        XCTAssertEqual(coordinator.pending().count, 1)
    }

    func testSaysWhatToUpdateInsteadOfBackingUp() async {
        let unpaired = await model().checkNas()
        XCTAssertTrue(unpaired)
        let m = await paired()
        photos.add("one", Data(repeating: 1, count: 100))
        extra = { r in r.path == "/v1/info" ? response(200, #"{"server_version":"9.0.0","api_versions":[2],"features":[]}"#) : nil }
        await m.sync()
        XCTAssertNil(m.lastSync)
        XCTAssertFalse(m.syncing)
        XCTAssertEqual(transport.routes.last, "GET /v1/info", "nothing is sent")
        XCTAssertTrue(m.updateNeeded!.contains("Update Lanroll on this iPhone"))
        extra = { _ in HttpResponse.companion.failed(reason: "offline") }
        let offline = await m.checkNas()
        XCTAssertFalse(offline, "no answer changes nothing")
        extra = { r in r.path == "/v1/info" ? response(200, #"{"server_version":"9.0.1","api_versions":[1,2],"features":[]}"#) : nil }
        await m.sync()
        XCTAssertNil(m.updateNeeded)
        XCTAssertEqual(m.lastSync?.uploaded, 1)
        XCTAssertTrue(ErrorText.message(compatibility: NasCompatibility.nasTooOld)!.contains("on your NAS is too old"))
        XCTAssertNil(ErrorText.message(compatibility: NasCompatibility.ok))
    }

    func testARevokedPhoneForgetsTheNas() async {
        let m = await paired()
        photos.add("one", Data(repeating: 1, count: 100))
        extra = { _ in errorResponse(403, "revoked") }
        await m.sync()
        XCTAssertEqual(m.lastSync?.stopped, StopReason.phoneRemoved)
        XCTAssertNotNil(m.error)
        _ = await m.devices()
        XCTAssertFalse(m.isPaired, "a revoked phone stops and offers to pair again")
        XCTAssertNil(keys.connectionKey())
        XCTAssertNil(ids.stored)
    }

    func testLibraryTrashAndApprovals() async throws {
        let m = await paired()
        let asset = #"{"id":"a_1","sha256":"ab","size":10,"kind":"photo","filename":"x.jpg","taken_at":5,"created_at":7,"trashed_at":8,"purge_at":9}"#
        extra = { r in
            switch r.route {
            case "GET /v1/assets?limit=60": return response(200, #"{"assets":[\#(asset)],"next_cursor":null}"#)
            case "GET /v1/trash": return response(200, "[\(asset)]")
            case "GET /v1/assets/a_1/thumbnail/s": return response(200, "JPEG")
            case "GET /v1/assets/a_1/original": return response(200, "ORIGINAL")
            case "DELETE /v1/assets/a_1", "POST /v1/trash/a_1/restore": return response(204)
            case "POST /v1/trash/purge": return response(200, #"{"purged":1}"#)
            default: return nil
            }
        }
        let page = await m.assets(cursor: nil)
        XCTAssertEqual(page?.assets.first?.id, "a_1")
        let thumb = await m.thumbnail("a_1")
        XCTAssertEqual(thumb, Data("JPEG".utf8))
        let original = await m.original("a_1")
        XCTAssertEqual(original, Data("ORIGINAL".utf8))
        let missing = await m.thumbnail("a_1", size: .medium)
        XCTAssertNil(missing)
        let item = try XCTUnwrap(page?.assets.first)
        let deleted = await m.delete(item)
        XCTAssertTrue(deleted)
        let signed = transport.requests.last!
        XCTAssertEqual(signed.route, "DELETE /v1/assets/a_1")
        XCTAssertNotNil(signed.headers["Lanroll-Approval"], "deletes are signed with the approval key")
        let trash = await m.trash()
        XCTAssertEqual(trash.count, 1)
        let restored = await m.restore(item)
        XCTAssertTrue(restored)
        let purged = await m.purge(["a_1"])
        XCTAssertTrue(purged)
        let emptied = await m.purge(nil)
        XCTAssertTrue(emptied)
        XCTAssertEqual(transport.requests.last!.bodyText, #"{"all":true}"#)
    }

    func testPhonesApprovalsAndRevokingThisPhone() async throws {
        let m = await paired()
        extra = { r in
            switch r.route {
            case "GET /v1/devices": return response(200, #"[{"id":"d_1","name":"iPhone","created_at":1,"last_seen":2,"this_device":true}]"#)
            case "GET /v1/pair/requests": return response(200, #"[{"request_id":"r_1","device_name":"iPad","code":"123456","created_at":3}]"#)
            case "GET /v1/activity": return response(200, #"[{"at":5,"event":"device_paired","detail":"d_2"}]"#)
            case "POST /v1/pair/approve": return response(200, #"{"device_id":"d_2"}"#)
            case "POST /v1/pair/deny", "DELETE /v1/devices/d_1": return response(204)
            default: return nil
            }
        }
        let devices = await m.devices()
        XCTAssertEqual(devices.map(\.id), ["d_1"])
        let requests = await m.pendingRequests()
        XCTAssertEqual(requests.first?.code, "123456")
        let activity = await m.activity()
        XCTAssertEqual(activity.first?.event, "device_paired")
        let approved = await m.approve(requests[0])
        XCTAssertTrue(approved)
        XCTAssertNotNil(transport.requests.last!.headers["Lanroll-Approval"])
        let denied = await m.deny(requests[0])
        XCTAssertTrue(denied)
        let revoked = await m.revoke(devices[0])
        XCTAssertTrue(revoked)
        XCTAssertFalse(m.isPaired, "revoking this phone forgets the NAS here")
    }

    func testNotPairedActionsDoNothing() async throws {
        let m = model()
        let page = await m.assets(cursor: nil)
        XCTAssertNil(page)
        let thumb = await m.thumbnail("a")
        XCTAssertNil(thumb)
        let original = await m.original("a")
        XCTAssertNil(original)
        await m.sync()
        XCTAssertNil(m.lastSync)
        XCTAssertTrue(transport.requests.isEmpty)
    }

    func testCancelledFaceIdIsQuiet() async throws {
        let m = await paired()
        keys.deleteKeys()  // no approval key: the signer reports a cancel
        let item = Asset(id: "a_1", sha256: "s", size: 1, kind: .photo, filename: "f", takenAt: nil, createdAt: 1, trashedAt: nil, purgeAt: nil)
        let deleted = await m.delete(item)
        XCTAssertFalse(deleted)
        XCTAssertNil(m.error)
        XCTAssertFalse(transport.routes.contains("DELETE /v1/assets/a_1"))
    }
}

final class ErrorTextTests: XCTestCase {
    func testMessagesForEveryKindOfFailure() {
        XCTAssertEqual(ErrorText.message(kotlinError(LanrollException(status: 403, code: "rate_limited", message: "m"))), ErrorText.message(code: "rate_limited"))
        XCTAssertTrue(ErrorText.message(kotlinError(TransportException(message: "x"))).contains("home Wi-Fi"))
        XCTAssertEqual(ErrorText.message(kotlinError(ApprovalCancelled())), "Cancelled.")
        XCTAssertEqual(ErrorText.message(kotlinError(FormatException(message: "bad"))), "bad")
        XCTAssertTrue(ErrorText.message(KeyError.noSecureEnclave).contains("Secure Enclave"))
        XCTAssertTrue(ErrorText.message(URLError(.badURL)).contains("try again"))
        for code in ["secret_invalid", "locked_out", "revoked", "not_paired", "approval_invalid", "nonce_expired", "not_found", "upload_busy", "weird"] {
            XCTAssertFalse(ErrorText.message(code: code).isEmpty)
        }
        XCTAssertTrue(ErrorText.message(code: "weird").contains("weird"))
        XCTAssertNotNil(ErrorText.message(stop: .connectionLost))
        XCTAssertNotNil(ErrorText.message(stop: .phoneRemoved))
        XCTAssertNotNil(ErrorText.message(stop: .cancelled))
        XCTAssertNil(ErrorText.message(stop: nil))
        XCTAssertNil(ErrorText.kotlin(URLError(.badURL)))
    }

    func testFlag() {
        let f = Flag()
        XCTAssertFalse(f.value)
        f.set(true)
        XCTAssertTrue(f.value)
    }
}
