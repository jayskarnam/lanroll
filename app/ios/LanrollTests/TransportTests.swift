import LanrollShared
import Security
import XCTest

@testable import Lanroll

/// Answers every request without a network.
final class StubProtocol: URLProtocol {
    static var reply: (URLRequest) -> (Int, [String: String], Data, Error?) = { _ in (200, [:], Data(), nil) }
    static var seen: [URLRequest] = []

    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }

    override func startLoading() {
        var r = request
        if r.httpBody == nil, let stream = r.httpBodyStream {
            stream.open()
            var data = Data()
            var buf = [UInt8](repeating: 0, count: 4096)
            while stream.hasBytesAvailable {
                let n = stream.read(&buf, maxLength: buf.count)
                if n <= 0 { break }
                data.append(buf, count: n)
            }
            r.httpBody = data
        }
        Self.seen.append(r)
        let (status, headers, body, error) = Self.reply(r)
        if let error {
            client?.urlProtocol(self, didFailWithError: error)
            return
        }
        let resp = HTTPURLResponse(url: r.url!, statusCode: status, httpVersion: "HTTP/1.1", headerFields: headers)!
        client?.urlProtocol(self, didReceive: resp, cacheStoragePolicy: .notAllowed)
        client?.urlProtocol(self, didLoad: body)
        client?.urlProtocolDidFinishLoading(self)
    }

    override func stopLoading() {}
}

final class TransportTests: XCTestCase {
    private func transport(identity: SecIdentity? = nil) -> PinnedTransport {
        PinnedTransport(address: Fixtures.address, fingerprint: Fixtures.fingerprint, identity: { identity }, protocolClasses: [StubProtocol.self])
    }

    private func send(_ t: PinnedTransport, _ req: HttpRequest) -> HttpResponse {
        let done = expectation(description: "sent")
        var out: HttpResponse?
        t.send(request: req) { r, _ in
            out = r
            done.fulfill()
        }
        wait(for: [done], timeout: 10)
        return out!
    }

    override func setUp() { StubProtocol.seen = [] }

    func testSendsTheRequestAndReadsTheAnswer() {
        StubProtocol.reply = { _ in (201, ["Upload-Offset": "5"], Data(#"{"ok":true}"#.utf8), nil) }
        let req = HttpRequest(method: "PATCH", path: "/v1/uploads/p_1?x=1", headers: ["Upload-Offset": "0"], body: Data("hello".utf8).kotlin)
        let r = send(transport(), req)
        XCTAssertEqual(r.status, 201)
        XCTAssertNil(r.networkError)
        XCTAssertEqual(r.headers["upload-offset"], "5")
        XCTAssertEqual(r.text(), #"{"ok":true}"#)
        let seen = StubProtocol.seen.last!
        XCTAssertEqual(seen.url?.absoluteString, "https://192.168.1.10:8443/v1/uploads/p_1?x=1")
        XCTAssertEqual(seen.httpMethod, "PATCH")
        XCTAssertEqual(seen.value(forHTTPHeaderField: "Upload-Offset"), "0")
        XCTAssertEqual(seen.httpBody, Data("hello".utf8))
    }

    func testIPv6Addresses() {
        StubProtocol.reply = { _ in (200, [:], Data(), nil) }
        let t = PinnedTransport(address: NasAddress(host: "fd00::1", port: 8443), fingerprint: Fixtures.fingerprint, identity: { nil }, protocolClasses: [StubProtocol.self])
        _ = send(t, HttpRequest(method: "GET", path: "/v1/devices", headers: [:], body: nil))
        XCTAssertEqual(StubProtocol.seen.last?.url?.host(), "fd00::1")
    }

    func testNetworkFailuresBecomeValuesNotCrashes() {
        StubProtocol.reply = { _ in (0, [:], Data(), URLError(.notConnectedToInternet)) }
        let r = send(transport(), HttpRequest(method: "GET", path: "/v1/devices", headers: [:], body: nil))
        XCTAssertNotNil(r.networkError)
        XCTAssertEqual(send(transport(), HttpRequest(method: "GET", path: "v1/devices", headers: [:], body: nil)).networkError, "bad request path")
        XCTAssertEqual(PinnedTransport.convert(data: nil, response: nil, error: nil).networkError, "no response")
    }

    func testServerTrustIsPinned() {
        var trust: SecTrust?
        SecTrustCreateWithCertificates(Fixtures.ecCertificate, SecPolicyCreateBasicX509(), &trust)
        let t = transport()
        XCTAssertEqual(t.answer(method: NSURLAuthenticationMethodServerTrust, trust: trust).0, .useCredential)
        XCTAssertEqual(t.answer(method: NSURLAuthenticationMethodServerTrust, trust: nil).0, .cancelAuthenticationChallenge)
        let wrong = PinnedTransport(address: Fixtures.address, fingerprint: Fixtures.otherFingerprint, identity: { nil })
        XCTAssertEqual(wrong.answer(method: NSURLAuthenticationMethodServerTrust, trust: trust).0, .cancelAuthenticationChallenge, "a different NAS key must be refused")
        XCTAssertEqual(t.answer(method: NSURLAuthenticationMethodHTTPBasic, trust: nil).0, .cancelAuthenticationChallenge)
    }

    func testClientCertificateOnlyWhenPaired() throws {
        XCTAssertEqual(transport().answer(method: NSURLAuthenticationMethodClientCertificate, trust: nil).0, .performDefaultHandling)
        let tag = Data("test.tls.\(UUID().uuidString)".utf8)
        SecItemAdd([kSecClass: kSecClassKey, kSecValueRef: Fixtures.ecPrivateKey(), kSecAttrApplicationTag: tag] as CFDictionary, nil)
        defer { SecItemDelete([kSecClass: kSecClassKey, kSecAttrApplicationTag: tag] as CFDictionary) }
        let ids = KeychainIdentityStore(label: "test.tls.\(UUID().uuidString)")
        try ids.store(certificate: Fixtures.ecCert)
        defer { ids.clear() }
        let (disposition, credential) = transport(identity: ids.identity()).answer(method: NSURLAuthenticationMethodClientCertificate, trust: nil)
        XCTAssertEqual(disposition, .useCredential)
        XCTAssertNotNil(credential?.identity)
    }

    func testDelegateRefusesAChallengeWithoutTrust() {
        let space = URLProtectionSpace(host: "192.168.1.10", port: 8443, protocol: "https", realm: nil, authenticationMethod: NSURLAuthenticationMethodServerTrust)
        let challenge = URLAuthenticationChallenge(protectionSpace: space, proposedCredential: nil, previousFailureCount: 0, failureResponse: nil, error: nil, sender: Sender())
        let t = transport()
        var got: URLSession.AuthChallengeDisposition?
        t.urlSession(URLSession.shared, didReceive: challenge) { d, _ in got = d }
        XCTAssertEqual(got, .cancelAuthenticationChallenge)
    }

    private final class Sender: NSObject, URLAuthenticationChallengeSender {
        func use(_ credential: URLCredential, for challenge: URLAuthenticationChallenge) {}
        func continueWithoutCredential(for challenge: URLAuthenticationChallenge) {}
        func cancel(_ challenge: URLAuthenticationChallenge) {}
    }
}
