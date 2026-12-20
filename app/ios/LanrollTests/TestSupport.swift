import Foundation
import LanrollShared
import Security
import XCTest

@testable import Lanroll

/// Fixtures made with OpenSSL: a P-256 key and a self-signed certificate for it, and an RSA certificate.
enum Fixtures {
    static let ecCert = Data(base64Encoded: "MIIBhjCCASugAwIBAgIUIIbXxjiDbuXKLwXMcUGPlRNW9CwwCgYIKoZIzj0EAwIwFzEVMBMGA1UEAwwMbGFucm9sbC10ZXN0MCAXDTI2MTIyMDIwMzY1OVoYDzIxMjYxMTI2MjAzNjU5WjAXMRUwEwYDVQQDDAxsYW5yb2xsLXRlc3QwWTATBgcqhkjOPQIBBggqhkjOPQMBBwNCAAQ7tDD2GaQecnvUkdUSyWMf9rvafsAyHyYBoRDD0eZXdQ7QEQoiHCJ3Hp0rO+8aLbXdfm3ihC3yMwa5HPTNBjJmo1MwUTAdBgNVHQ4EFgQUHeST3RZxvWHuDB1isGHrh2ij7B0wHwYDVR0jBBgwFoAUHeST3RZxvWHuDB1isGHrh2ij7B0wDwYDVR0TAQH/BAUwAwEB/zAKBggqhkjOPQQDAgNJADBGAiEA7lm83meSk34TNal+KrTtJOiEC7Ucfz1vClU1SYE6z7MCIQClH4xMGYND7gIPWZA4r94rW8hdC8QHYZ378+w6BkjVbw==")!
    static let ecPrivateX963 = Data(base64Encoded: "BDu0MPYZpB5ye9SR1RLJYx/2u9p+wDIfJgGhEMPR5ld1DtARCiIcIncenSs77xottd1+beKELfIzBrkc9M0GMmYn9VQeP6aRJO3u9AnwSOUIPUOQa3m3tNlcI4XDqZy4xQ==")!
    static let ecSpki = Data(base64Encoded: "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEO7Qw9hmkHnJ71JHVEsljH/a72n7AMh8mAaEQw9HmV3UO0BEKIhwidx6dKzvvGi213X5t4oQt8jMGuRz0zQYyZg==")!
    static let ecFingerprint = "7dcbf8c3e3651eab91f1ae93fc0ab1b278a4003aa202dab5dc11f1aa2a951aa3"
    static let rsaCert = Data(base64Encoded: "MIIC/zCCAeegAwIBAgIUNeFcA4XEP0/V4Vug1fyXo4NNEv0wDQYJKoZIhvcNAQELBQAwDjEMMAoGA1UEAwwDcnNhMCAXDTI2MTIyMDIwMzY1OVoYDzIxMjYxMTI2MjAzNjU5WjAOMQwwCgYDVQQDDANyc2EwggEiMA0GCSqGSIb3DQEBAQUAA4IBDwAwggEKAoIBAQCgRWaxA3FRzEBkPdVQHM77ZsikXrikkcJk2CYHyeO/BySSxYGSU4airi1s2GHBX5hdbek/BTkyOJ+qhbX46ArE7o4vGo8Bp4WdvUY1djDu1XkXte+Eb1J3asdif6Sax9qIdDYXHgNdImtgqrdPp9eKRphF3xExvxx8vELw0ni6IsBFxKsK6UMMd53gpgOiPCe+i65Dfl3fLB3Eq/yz3aobabq4peKO2ifFdHlqe9BSfJDHkad0a9yUSqelrIWACEKqY0zxzuvKfhROzdprminhR8A+tVm+acpGsZlK1pxqrohNzIQ8epWX0AAv8jkvgs22ehnA1ak9MRdahxtbSgOrAgMBAAGjUzBRMB0GA1UdDgQWBBSEQsHcCj0XOVFJWJcOolAlXUp/+jAfBgNVHSMEGDAWgBSEQsHcCj0XOVFJWJcOolAlXUp/+jAPBgNVHRMBAf8EBTADAQH/MA0GCSqGSIb3DQEBCwUAA4IBAQAMboByVeizSKFcxa/Ls6RFNRCMHehFesSnmZDOFZMbPeTOfiADHviPL0rAOIcFBRjQuiKUAfo3x/gs7I/UPmkav9P4PjjVO2YtGoHg05DqHZFHe/g3+Z+Y1MQ3ExUHrusZCqr7eR5Oez3hTROKldfmKlNGjdNPOZse5k1M3ZKkJVbRjvgx9GKC8nrC8g+KlV+Ko4sV/OJf8HZjsLTvmj1jHbxJ3HnOviRxKPdThjD7BDkqdE8QBUbc2sFMwgz0CAoVxHjk0GDIm5+ApbfxSp2fj8dNMVv9aTp4Jz8ARytTXHE1FjIjHahSVYC/sR2fHVmW24iGvmDhjHXMtCiFaDGI")!

    static var ecCertificate: SecCertificate { SecCertificateCreateWithData(nil, ecCert as CFData)! }

    static func ecPrivateKey() -> SecKey {
        let attrs: [CFString: Any] = [kSecAttrKeyType: kSecAttrKeyTypeECSECPrimeRandom, kSecAttrKeyClass: kSecAttrKeyClassPrivate, kSecAttrKeySizeInBits: 256]
        return SecKeyCreateWithData(ecPrivateX963 as CFData, attrs as CFDictionary, nil)!
    }

    static var fingerprint: Fingerprint { try! Fingerprint.companion.parse(text: ecFingerprint) }
    static var otherFingerprint: Fingerprint { try! Fingerprint.companion.parse(text: String(repeating: "ab", count: 32)) }
    static var address: NasAddress { NasAddress(host: "192.168.1.10", port: 8443) }

    static let sheetFpr = String(repeating: "0a", count: 32)
    static let recoveryCode = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567"
}

func tempDir() -> URL {
    let url = FileManager.default.temporaryDirectory.appendingPathComponent("lanroll-tests-\(UUID().uuidString)", isDirectory: true)
    try! FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
    return url
}

func response(_ status: Int32 = 200, _ json: String = "{}", headers: [String: String] = [:]) -> HttpResponse {
    HttpResponse(status: status, headers: headers, body: Data(json.utf8).kotlin, networkError: nil)
}

func errorResponse(_ status: Int32, _ code: String) -> HttpResponse {
    response(status, #"{"error":"\#(code)","message":"m"}"#)
}

extension HttpRequest {
    var bodyText: String { body.map { String(decoding: Data(kotlin: $0), as: UTF8.self) } ?? "" }
    var route: String { "\(method) \(path)" }
}

/// A Transport that answers from a closure and records requests.
final class FakeTransport: NSObject, Transport {
    private let lock = NSLock()
    private(set) var requests: [HttpRequest] = []
    var handler: (HttpRequest) -> HttpResponse

    init(_ handler: @escaping (HttpRequest) -> HttpResponse) { self.handler = handler }

    func send(request: HttpRequest, completionHandler: @escaping (HttpResponse?, (any Error)?) -> Void) {
        lock.lock()
        requests.append(request)
        let h = handler
        lock.unlock()
        completionHandler(h(request), nil)
    }

    var routes: [String] {
        lock.lock()
        defer { lock.unlock() }
        return requests.map(\.route)
    }
}

/// Keeps the "certificate" in memory, for tests that don't need a real identity.
final class MemoryIdentityStore: IdentityStore {
    var stored: Data?
    var fail = false
    func store(certificate der: Data) throws {
        if fail { throw IdentityError.badCertificate }
        stored = der
    }
    func identity() -> SecIdentity? { nil }
    func clear() { stored = nil }
}

/// Wraps a Kotlin exception the way Kotlin/Native hands it to Swift.
func kotlinError(_ e: KotlinThrowable) -> NSError {
    NSError(domain: "KotlinException", code: 0, userInfo: ["KotlinException": e])
}
