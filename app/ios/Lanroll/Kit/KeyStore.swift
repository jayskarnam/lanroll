import CryptoKit
import Foundation
import LocalAuthentication
import Security

enum KeyError: Error, Equatable {
    case noSecureEnclave
    case create(String)
}

/// The phone's two keys (ADR-0005). Private keys never leave the Secure Enclave.
protocol KeyStore {
    /// True when keys live in the Secure Enclave (always, on a real iPhone).
    var isHardwareBacked: Bool { get }
    /// Makes both keys, replacing any old ones. Returns their public keys as SPKI.
    func createKeys() throws -> (connection: Data, approval: Data)
    /// The connection key: usable after first unlock, for background sync.
    func connectionKey() -> SecKey?
    /// The approval key. Using it shows Face ID / passcode with [reason].
    func approvalKey(reason: String) -> SecKey?
    func deleteKeys()
}

final class KeychainKeyStore: KeyStore {
    private let connectionTag: Data
    private let approvalTag: Data
    let isHardwareBacked: Bool

    /// - Parameter hardware: Secure Enclave keys. Only the simulator (which has no
    ///   Secure Enclave) may pass false; there the keys are software keychain keys
    ///   and the approval key doesn't ask for Face ID. For development only.
    init(tagPrefix: String = "io.github.jayskarnam.lanroll", hardware: Bool = KeychainKeyStore.onRealDevice) {
        connectionTag = Data("\(tagPrefix).connection".utf8)
        approvalTag = Data("\(tagPrefix).approval".utf8)
        isHardwareBacked = hardware
    }

    static var onRealDevice: Bool {
        #if targetEnvironment(simulator)
            return false
        #else
            return true
        #endif
    }

    func createKeys() throws -> (connection: Data, approval: Data) {
        if isHardwareBacked && !SecureEnclave.isAvailable { throw KeyError.noSecureEnclave }
        deleteKeys()
        do {
            let connection = try makeKey(
                tag: connectionTag, accessible: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly, userPresence: false)
            let approval = try makeKey(
                tag: approvalTag, accessible: kSecAttrAccessibleWhenUnlockedThisDeviceOnly, userPresence: isHardwareBacked)
            guard let c = SPKI.der(of: connection), let a = SPKI.der(of: approval) else {
                throw KeyError.create("unexpected key type")
            }
            return (c, a)
        } catch {
            // Both keys or neither: never leave half a pair behind.
            deleteKeys()
            throw error
        }
    }

    func connectionKey() -> SecKey? { load(connectionTag, context: nil) }

    func approvalKey(reason: String) -> SecKey? {
        let context = LAContext()
        context.localizedReason = reason
        return load(approvalTag, context: context)
    }

    func deleteKeys() {
        for tag in [connectionTag, approvalTag] {
            SecItemDelete([kSecClass: kSecClassKey, kSecAttrApplicationTag: tag] as CFDictionary)
        }
    }

    private func makeKey(tag: Data, accessible: CFString, userPresence: Bool) throws -> SecKey {
        var flags: SecAccessControlCreateFlags = []
        if isHardwareBacked { flags.insert(.privateKeyUsage) }
        if userPresence { flags.insert(.userPresence) }
        var error: Unmanaged<CFError>?
        guard let access = SecAccessControlCreateWithFlags(nil, accessible, flags, &error) else {
            throw KeyError.create(String(describing: error?.takeRetainedValue()))
        }
        var attributes: [CFString: Any] = [
            kSecAttrKeyType: kSecAttrKeyTypeECSECPrimeRandom,
            kSecAttrKeySizeInBits: 256,
            kSecPrivateKeyAttrs: [
                kSecAttrIsPermanent: true,
                kSecAttrApplicationTag: tag,
                kSecAttrAccessControl: access,
            ] as [CFString: Any],
        ]
        if isHardwareBacked { attributes[kSecAttrTokenID] = kSecAttrTokenIDSecureEnclave }
        guard let key = SecKeyCreateRandomKey(attributes as CFDictionary, &error) else {
            throw KeyError.create(String(describing: error?.takeRetainedValue()))
        }
        return key
    }

    private func load(_ tag: Data, context: LAContext?) -> SecKey? {
        var query: [CFString: Any] = [
            kSecClass: kSecClassKey,
            kSecAttrApplicationTag: tag,
            kSecAttrKeyType: kSecAttrKeyTypeECSECPrimeRandom,
            kSecReturnRef: true,
        ]
        if let context { query[kSecUseAuthenticationContext] = context }
        var item: CFTypeRef?
        guard SecItemCopyMatching(query as CFDictionary, &item) == errSecSuccess, let item else { return nil }
        return (item as! SecKey)  // swiftlint:disable:this force_cast  (kSecReturnRef on kSecClassKey is a SecKey)
    }
}
