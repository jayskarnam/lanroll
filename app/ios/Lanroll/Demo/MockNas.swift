#if DEBUG
    import Foundation
    import LanrollShared
    import UIKit

    /// A pretend NAS that lives inside the app, for trying every screen without a
    /// real server. Speaks the same API as `lanroll-server` (docs/PROTOCOL.md) but
    /// keeps everything in memory, skips TLS and accepts any approval signature.
    /// Debug builds only.
    final class MockNas: NSObject, Transport {
        static let address = "192.168.1.20:8443"
        static let fingerprint = "7dcbf8c3e3651eab91f1ae93fc0ab1b278a4003aa202dab5dc11f1aa2a951aa3"
        static let pairingCode = "DEMOPAIRINGCODEABCDEFGHIJK"
        static let recoveryCode = "DEMORECOVERYCODEABCDEFGHIJKLMNOP"

        static var pairingQr: String {
            #"{"v":1,"addr":"\#(address)","fpr":"\#(fingerprint)","code":"\#(pairingCode)","exp":4102444800}"#
        }
        static var recoveryQr: String {
            #"{"v":1,"kind":"recovery","addr":"\#(address)","fpr":"\#(fingerprint)","code":"\#(recoveryCode)"}"#
        }
        static var nasQr: String { #"{"v":1,"kind":"nas","addr":"\#(address)","fpr":"\#(fingerprint)"}"# }

        struct Item {
            var id: String
            var sha: String
            var size: Int
            var kind: String
            var filename: String
            var takenAt: Int
            var createdAt: Int
            var trashedAt: Int?
            var hue: Double
        }

        struct Phone {
            var id: String
            var name: String
            var createdAt: Int
            var lastSeen: Int?
        }

        private let lock = NSLock()
        private let latency: TimeInterval
        private var items: [Item] = []
        private var phones: [Phone] = []
        private var requests: [(id: String, name: String, code: String, at: Int)] = []
        private var activity: [(at: Int, event: String, detail: String)] = []
        private var uploads: [String: (sha: String, size: Int, name: String, kind: String, takenAt: Int?, data: Data)] = [:]
        private var thumbnails: [String: Data] = [:]
        private var myDevice = "d_demo"
        private var joinPolls = 0
        private var next = 100

        init(latency: TimeInterval = 0.25) {
            self.latency = latency
            super.init()
            seed()
        }

        private var now: Int { Int(Date().timeIntervalSince1970) }

        private func seed() {
            let day = 86_400
            for i in 0..<42 {
                let video = i % 9 == 4
                items.append(
                    Item(
                        id: "a_\(i)", sha: String(format: "%064x", i), size: video ? 48_000_000 : 3_200_000,
                        kind: video ? "video" : "photo", filename: video ? "IMG_\(4000 + i).MOV" : "IMG_\(4000 + i).HEIC",
                        takenAt: now - i * day / 2, createdAt: now - i * day / 2, trashedAt: i >= 39 ? now - (i - 38) * day : nil,
                        hue: Double(i % 12) / 12))
            }
            phones = [Phone(id: "d_ipad", name: "Ana's iPad", createdAt: now - 90 * day, lastSeen: now - 2 * day)]
            activity = [(now - 90 * day, "device_paired", "d_ipad")]
        }

        // MARK: Transport

        func send(request: HttpRequest, completionHandler: @escaping (HttpResponse?, (any Error)?) -> Void) {
            let reply = handle(request)
            DispatchQueue.global().asyncAfter(deadline: .now() + latency) { completionHandler(reply, nil) }
        }

        func handle(_ r: HttpRequest) -> HttpResponse {
            lock.lock()
            defer { lock.unlock() }
            let path = r.path.split(separator: "?").first.map(String.init) ?? r.path
            let query = Self.query(r.path)
            let parts = path.split(separator: "/").map(String.init)  // ["v1", ...]
            let body = r.body.flatMap { try? JSONSerialization.jsonObject(with: Data(kotlin: $0)) as? [String: Any] } ?? [:]

            switch (r.method, parts.dropFirst().first ?? "", parts.count) {
            case ("GET", "info", 2):
                return json(["server_version": "demo", "api_versions": [1], "features": [String]()])

            case ("POST", "approval", _):
                return json(["nonce": UUID().uuidString, "expires_in": 60])

            case ("POST", "pair", 2):
                guard body["pairing_secret"] as? String == Self.pairingCode else { return error(403, "secret_invalid") }
                return paired(name: body["device_name"] as? String, sheet: true)
            case ("POST", "pair", 3) where parts[2] == "request":
                joinPolls = 0
                return json(["request_id": "r_join", "code": "731905"], status: 201)
            case ("GET", "pair", 3) where parts[2] == "status":
                joinPolls += 1
                if joinPolls < 3 { return json(["state": "waiting"]) }
                return json(["state": "approved", "device_id": "d_demo", "user_id": "u_demo", "client_cert": Data("demo".utf8).base64EncodedString()])
            case ("GET", "pair", 3) where parts[2] == "requests":
                return json(requests.map { ["request_id": $0.id, "device_name": $0.name, "code": $0.code, "created_at": $0.at] })
            case ("POST", "pair", 3) where parts[2] == "approve":
                guard let i = requests.firstIndex(where: { $0.id == body["request_id"] as? String }) else { return error(404, "not_found") }
                let req = requests.remove(at: i)
                phones.append(Phone(id: "d_\(next)", name: req.name, createdAt: now, lastSeen: nil))
                activity.insert((now, "device_approved", "d_\(next)"), at: 0)
                next += 1
                return json(["device_id": "d_\(next - 1)"])
            case ("POST", "pair", 3) where parts[2] == "deny":
                requests.removeAll { $0.id == body["request_id"] as? String }
                return HttpResponse(status: 204, headers: [:], body: Data().kotlin, networkError: nil)

            case ("POST", "recover", 3):
                guard body["recovery_secret"] as? String == Self.recoveryCode else { return error(403, "secret_invalid") }
                return json(["user_name": "Ana", "devices": phones.map(device(summary:))])
            case ("POST", "recover", 2):
                guard body["recovery_secret"] as? String == Self.recoveryCode else { return error(403, "secret_invalid") }
                let keep = Set(body["keep_device_ids"] as? [String] ?? [])
                let before = phones.count
                phones.removeAll { !keep.contains($0.id) }
                activity.insert((now, "recovered", "d_demo"), at: 0)
                var out = paired(name: body["device_name"] as? String, sheet: false, sheetKey: "new_recovery_sheet")
                out = merge(out, ["revoked": before - phones.count])
                return out

            case ("GET", "devices", 2):
                return json(allPhones().map(device(full:)))
            case ("DELETE", "devices", 3):
                if parts[2] == myDevice { phones.removeAll { $0.id == "__me" } }
                phones.removeAll { $0.id == parts[2] }
                activity.insert((now, "device_revoked", parts[2]), at: 0)
                return noContent()
            case ("GET", "activity", _):
                return json(activity.map { ["at": $0.at, "event": $0.event, "detail": $0.detail] })

            case ("GET", "assets", 2):
                let live = items.filter { $0.trashedAt == nil }.sorted { $0.createdAt > $1.createdAt }
                let limit = Int(query["limit"] ?? "") ?? 100
                let start = Int(query["cursor"]?.replacingOccurrences(of: "o:", with: "") ?? "") ?? 0
                let page = Array(live.dropFirst(start).prefix(limit))
                let nextCursor: Any = start + limit < live.count ? "o:\(start + limit)" : NSNull()
                return json(["assets": page.map(asset), "next_cursor": nextCursor])
            case ("GET", "assets", 3):
                return items.first { $0.id == parts[2] }.map { json(asset($0)) } ?? error(404, "not_found")
            case ("GET", "assets", 5) where parts[3] == "thumbnail":
                guard let item = items.first(where: { $0.id == parts[2] }) else { return error(404, "not_found") }
                let data = thumbnails["\(item.id)-\(parts[4])"] ?? Self.tile(item, size: parts[4] == "s" ? 256 : 1024)
                return HttpResponse(status: 200, headers: ["content-type": "image/jpeg"], body: data.kotlin, networkError: nil)
            case ("GET", "assets", 4) where parts[3] == "original":
                guard let item = items.first(where: { $0.id == parts[2] }) else { return error(404, "not_found") }
                return HttpResponse(status: 200, headers: [:], body: Self.tile(item, size: 1600).kotlin, networkError: nil)
            case ("PUT", "assets", 5):
                thumbnails["\(parts[2])-\(parts[4])"] = r.body.map { Data(kotlin: $0) }
                return noContent()
            case ("DELETE", "assets", 3):
                guard let i = items.firstIndex(where: { $0.id == parts[2] && $0.trashedAt == nil }) else { return error(404, "not_found") }
                items[i].trashedAt = now
                return noContent()

            case ("GET", "trash", 2):
                return json(items.filter { $0.trashedAt != nil }.sorted { $0.trashedAt! > $1.trashedAt! }.map(asset))
            case ("POST", "trash", 4) where parts[3] == "restore":
                guard let i = items.firstIndex(where: { $0.id == parts[2] && $0.trashedAt != nil }) else { return error(404, "not_found") }
                items[i].trashedAt = nil
                return noContent()
            case ("POST", "trash", 3) where parts[2] == "purge":
                let ids = Set(body["ids"] as? [String] ?? [])
                let all = body["all"] as? Bool == true
                let before = items.count
                items.removeAll { $0.trashedAt != nil && (all || ids.contains($0.id)) }
                return json(["purged": before - items.count])

            case ("POST", "uploads", 2):
                let sha = body["sha256"] as? String ?? ""
                if let found = items.first(where: { $0.sha == sha }) { return json(["asset_id": found.id, "duplicate": true]) }
                let id = "p_\(next)"
                next += 1
                uploads[id] = (sha, body["size"] as? Int ?? 0, body["filename"] as? String ?? "photo.jpg", body["kind"] as? String ?? "photo", body["taken_at"] as? Int, Data())
                return json(["upload_id": id, "offset": 0], status: 201)
            case ("PATCH", "uploads", 3):
                guard var up = uploads[parts[2]] else { return error(404, "not_found") }
                guard Int(r.headers["Upload-Offset"] ?? "") == up.data.count else { return error(409, "offset_mismatch") }
                up.data.append(r.body.map { Data(kotlin: $0) } ?? Data())
                uploads[parts[2]] = up
                return json(["offset": up.data.count])
            case ("HEAD", "uploads", 3):
                guard let up = uploads[parts[2]] else { return error(404, "not_found") }
                return HttpResponse(status: 204, headers: ["upload-offset": "\(up.data.count)", "upload-length": "\(up.size)"], body: Data().kotlin, networkError: nil)
            case ("POST", "uploads", 4) where parts[3] == "complete":
                guard let up = uploads.removeValue(forKey: parts[2]) else { return error(404, "not_found") }
                let id = "a_\(next)"
                next += 1
                items.append(Item(id: id, sha: up.sha, size: up.size, kind: up.kind, filename: up.name, takenAt: up.takenAt ?? now, createdAt: now, trashedAt: nil, hue: Double(next % 12) / 12))
                return json(["asset_id": id])

            default:
                return error(404, "not_found")
            }
        }

        // MARK: Helpers

        private func paired(name: String?, sheet: Bool, sheetKey: String = "recovery_sheet") -> HttpResponse {
            myDevice = "d_demo"
            phones.removeAll { $0.id == "__me" }
            phones.insert(Phone(id: "__me", name: name ?? "iPhone", createdAt: now, lastSeen: now), at: 0)
            activity.insert((now, "device_paired", "d_demo"), at: 0)
            // Someone is already waiting to join, so the approval screen has something to show.
            if requests.isEmpty { requests = [("r_new", "New iPhone", "482913", now - 30)] }
            var out: [String: Any] = ["device_id": "d_demo", "user_id": "u_demo", "client_cert": Data("demo".utf8).base64EncodedString()]
            let newSheet: [String: Any] = ["nas_fingerprint": Self.fingerprint, "code": Self.recoveryCode]
            if sheet || sheetKey != "recovery_sheet" { out[sheetKey] = newSheet }
            return json(out, status: 201)
        }

        private func allPhones() -> [Phone] { phones }

        private func device(full p: Phone) -> [String: Any] {
            let me = p.id == "__me"
            return ["id": me ? "d_demo" : p.id, "name": p.name, "created_at": p.createdAt, "last_seen": p.lastSeen.map { $0 as Any } ?? NSNull(), "this_device": me]
        }

        private func device(summary p: Phone) -> [String: Any] {
            ["id": p.id, "name": p.name, "last_seen": p.lastSeen.map { $0 as Any } ?? NSNull()]
        }

        private func asset(_ i: Item) -> [String: Any] {
            var out: [String: Any] = ["id": i.id, "sha256": i.sha, "size": i.size, "kind": i.kind, "filename": i.filename, "taken_at": i.takenAt, "created_at": i.createdAt]
            if let t = i.trashedAt {
                out["trashed_at"] = t
                out["purge_at"] = t + 30 * 86_400
            }
            return out
        }

        private func json(_ value: Any, status: Int32 = 200) -> HttpResponse {
            let data = (try? JSONSerialization.data(withJSONObject: value)) ?? Data("{}".utf8)
            return HttpResponse(status: status, headers: ["content-type": "application/json"], body: data.kotlin, networkError: nil)
        }

        private func merge(_ r: HttpResponse, _ extra: [String: Any]) -> HttpResponse {
            var o = (try? JSONSerialization.jsonObject(with: Data(kotlin: r.body)) as? [String: Any]) ?? [:]
            extra.forEach { o[$0] = $1 }
            return json(o, status: 200)
        }

        private func error(_ status: Int32, _ code: String) -> HttpResponse {
            json(["error": code, "message": code.replacingOccurrences(of: "_", with: " ")], status: status)
        }

        private func noContent() -> HttpResponse { HttpResponse(status: 204, headers: [:], body: Data().kotlin, networkError: nil) }

        static func query(_ path: String) -> [String: String] {
            guard let q = path.split(separator: "?", maxSplits: 1).dropFirst().first else { return [:] }
            var out: [String: String] = [:]
            for pair in q.split(separator: "&") {
                let kv = pair.split(separator: "=", maxSplits: 1).map { String($0).removingPercentEncoding ?? String($0) }
                if kv.count == 2 { out[kv[0]] = kv[1] }
            }
            return out
        }

        /// A coloured placeholder photo.
        static func tile(_ item: Item, size: CGFloat) -> Data {
            let renderer = UIGraphicsImageRenderer(size: CGSize(width: size, height: size), format: { let f = UIGraphicsImageRendererFormat(); f.scale = 1; return f }())
            let image = renderer.image { ctx in
                let top = UIColor(hue: item.hue, saturation: 0.45, brightness: 0.85, alpha: 1)
                let bottom = UIColor(hue: item.hue, saturation: 0.65, brightness: 0.55, alpha: 1)
                let gradient = CGGradient(colorsSpace: CGColorSpaceCreateDeviceRGB(), colors: [top.cgColor, bottom.cgColor] as CFArray, locations: [0, 1])!
                ctx.cgContext.drawLinearGradient(gradient, start: .zero, end: CGPoint(x: 0, y: size), options: [])
                UIColor.white.withAlphaComponent(0.35).setFill()
                UIBezierPath(ovalIn: CGRect(x: size * 0.62, y: size * 0.14, width: size * 0.2, height: size * 0.2)).fill()
                UIColor.black.withAlphaComponent(0.18).setFill()
                let hill = UIBezierPath()
                hill.move(to: CGPoint(x: 0, y: size))
                hill.addCurve(to: CGPoint(x: size, y: size * 0.8), controlPoint1: CGPoint(x: size * 0.3, y: size * 0.45), controlPoint2: CGPoint(x: size * 0.6, y: size * 0.95))
                hill.addLine(to: CGPoint(x: size, y: size))
                hill.close()
                hill.fill()
            }
            return image.jpegData(compressionQuality: 0.7) ?? Data()
        }
    }
#endif
