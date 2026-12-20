import CryptoKit
import LanrollShared
import Security
import XCTest

@testable import Lanroll

final class SPKIAndPinTests: XCTestCase {
    func testSpkiOfAP256KeyMatchesOpenSSL() {
        XCTAssertEqual(SPKI.der(of: Fixtures.ecPrivateKey()), Fixtures.ecSpki)
        XCTAssertEqual(SPKI.der(of: SecKeyCopyPublicKey(Fixtures.ecPrivateKey())!), Fixtures.ecSpki)
        XCTAssertEqual(SPKI.sha256(Fixtures.ecSpki).hex, Fixtures.ecFingerprint)
    }

    func testOtherKeysHaveNoSpki() {
        let rsa = SecCertificateCopyKey(SecCertificateCreateWithData(nil, Fixtures.rsaCert as CFData)!)!
        XCTAssertNil(SPKI.der(of: rsa))
    }

    func testPinAcceptsOnlyTheRightNasKey() {
        XCTAssertTrue(Pin.matches(certificate: Fixtures.ecCertificate, Fixtures.fingerprint))
        XCTAssertFalse(Pin.matches(certificate: Fixtures.ecCertificate, Fixtures.otherFingerprint), "wrong NAS key must fail")
        let rsa = SecCertificateCreateWithData(nil, Fixtures.rsaCert as CFData)!
        XCTAssertFalse(Pin.matches(certificate: rsa, Fixtures.fingerprint))
    }

    func testPinChecksTheLeafOfATrust() {
        var trust: SecTrust?
        SecTrustCreateWithCertificates(Fixtures.ecCertificate, SecPolicyCreateBasicX509(), &trust)
        XCTAssertTrue(Pin.matches(trust: trust!, Fixtures.fingerprint))
        XCTAssertFalse(Pin.matches(trust: trust!, Fixtures.otherFingerprint))
    }
}

final class KeyStoreTests: XCTestCase {
    private var store: KeychainKeyStore!

    override func setUp() { store = KeychainKeyStore(tagPrefix: "test.\(UUID().uuidString)", hardware: false) }
    override func tearDown() { store.deleteKeys() }

    func testMakesTwoDifferentP256Keys() throws {
        XCTAssertFalse(store.isHardwareBacked)
        XCTAssertFalse(KeychainKeyStore.onRealDevice)
        XCTAssertNil(store.connectionKey())
        let keys = try store.createKeys()
        XCTAssertEqual(keys.connection.count, 91)
        XCTAssertEqual(keys.approval.count, 91)
        XCTAssertNotEqual(keys.connection, keys.approval)
        XCTAssertEqual(SPKI.der(of: store.connectionKey()!), keys.connection)
        XCTAssertEqual(SPKI.der(of: store.approvalKey(reason: "test")!), keys.approval)
    }

    func testCreatingAgainReplacesTheKeys() throws {
        let first = try store.createKeys()
        let second = try store.createKeys()
        XCTAssertNotEqual(first.connection, second.connection)
        XCTAssertEqual(SPKI.der(of: store.connectionKey()!), second.connection)
    }

    func testDeleteRemovesBothKeys() throws {
        _ = try store.createKeys()
        store.deleteKeys()
        XCTAssertNil(store.connectionKey())
        XCTAssertNil(store.approvalKey(reason: "test"))
    }

    func testHardwareKeysNeverFallBackToSoftware() {
        // The simulator can't make Secure Enclave keys, so asking for hardware keys
        // must fail rather than quietly make software keys.
        let hw = KeychainKeyStore(tagPrefix: "test.hw.\(UUID().uuidString)", hardware: true)
        XCTAssertTrue(hw.isHardwareBacked)
        XCTAssertThrowsError(try hw.createKeys())
        XCTAssertNil(hw.connectionKey())
        XCTAssertNil(hw.approvalKey(reason: "t"))
    }

    func testApprovalSignaturesVerify() throws {
        let keys = try store.createKeys()
        let message = Data("lanroll-approval-v1\nDELETE\n/v1/assets/a_1\nhash\nnonce".utf8)
        let sig = try XCTUnwrap(KeySigner.sign(message, with: store.approvalKey(reason: "t")))
        let pub = try XCTUnwrap(P256.Signing.PublicKey(derRepresentation: keys.approval))
        XCTAssertTrue(pub.isValidSignature(try P256.Signing.ECDSASignature(derRepresentation: sig), for: message))
        XCTAssertNil(KeySigner.sign(message, with: nil))
    }

    func testSignerReportsAMissingKeyAsCancelled() {
        let done = expectation(description: "signed")
        KeySigner(key: { nil }).sign(message: Data("x".utf8).kotlin) { sig, err in
            XCTAssertNil(sig)
            XCTAssertNil(err)
            done.fulfill()
        }
        wait(for: [done], timeout: 5)
    }

    func testSignerSignsForTheSharedCode() throws {
        _ = try store.createKeys()
        let done = expectation(description: "signed")
        let key = store.approvalKey(reason: "t")
        KeySigner(key: { key }).sign(message: Data("x".utf8).kotlin) { sig, _ in
            XCTAssertGreaterThan(sig.map { Data(kotlin: $0).count } ?? 0, 60)
            done.fulfill()
        }
        wait(for: [done], timeout: 5)
    }

    func testSha256() {
        XCTAssertEqual(
            Data(kotlin: CryptoSha256().digest(data: Data("abc".utf8).kotlin)).hex,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
    }
}

final class IdentityStoreTests: XCTestCase {
    private let tag = Data("test.identity.\(UUID().uuidString)".utf8)

    override func tearDown() {
        SecItemDelete([kSecClass: kSecClassKey, kSecAttrApplicationTag: tag] as CFDictionary)
    }

    func testCertificateAndKeyBecomeAnIdentity() throws {
        // Put the fixture key in the keychain, as the connection key would be.
        let status = SecItemAdd([kSecClass: kSecClassKey, kSecValueRef: Fixtures.ecPrivateKey(), kSecAttrApplicationTag: tag] as CFDictionary, nil)
        XCTAssertTrue(status == errSecSuccess || status == errSecDuplicateItem)
        let store = KeychainIdentityStore(label: "test.\(UUID().uuidString)")
        XCTAssertNil(store.identity())
        try store.store(certificate: Fixtures.ecCert)
        let identity = try XCTUnwrap(store.identity())
        var cert: SecCertificate?
        SecIdentityCopyCertificate(identity, &cert)
        XCTAssertEqual(SecCertificateCopyData(cert!) as Data, Fixtures.ecCert)
        try store.store(certificate: Fixtures.ecCert)  // storing again replaces it
        store.clear()
        XCTAssertNil(store.identity())
    }

    func testRejectsGarbage() {
        XCTAssertThrowsError(try KeychainIdentityStore(label: "x").store(certificate: Data([1, 2, 3]))) {
            XCTAssertEqual($0 as? IdentityError, .badCertificate)
        }
    }
}
