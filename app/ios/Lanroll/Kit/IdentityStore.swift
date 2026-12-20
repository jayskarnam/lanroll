import Foundation
import Security

/// The client certificate the NAS issued for the connection key. Stored in the
/// keychain next to the key, so the system pairs them into a `SecIdentity`.
protocol IdentityStore {
    func store(certificate der: Data) throws
    func identity() -> SecIdentity?
    func clear()
}

enum IdentityError: Error, Equatable {
    case badCertificate
    case keychain(OSStatus)
}

final class KeychainIdentityStore: IdentityStore {
    private let label: String

    init(label: String = "io.github.jayskarnam.lanroll.client-certificate") { self.label = label }

    func store(certificate der: Data) throws {
        guard let cert = SecCertificateCreateWithData(nil, der as CFData) else { throw IdentityError.badCertificate }
        clear()
        let status = SecItemAdd(
            [
                kSecClass: kSecClassCertificate,
                kSecValueRef: cert,
                kSecAttrLabel: label,
                kSecAttrAccessible: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly,
            ] as CFDictionary, nil)
        guard status == errSecSuccess else { throw IdentityError.keychain(status) }
    }

    func identity() -> SecIdentity? {
        var item: CFTypeRef?
        let query: [CFString: Any] = [kSecClass: kSecClassIdentity, kSecAttrLabel: label, kSecReturnRef: true]
        guard SecItemCopyMatching(query as CFDictionary, &item) == errSecSuccess, let item else { return nil }
        return (item as! SecIdentity)  // swiftlint:disable:this force_cast  (kSecClassIdentity returns a SecIdentity)
    }

    func clear() {
        SecItemDelete([kSecClass: kSecClassCertificate, kSecAttrLabel: label] as CFDictionary)
    }
}
