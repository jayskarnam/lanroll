import Foundation
import LanrollShared
import Security

/// Signs approvals with the approval key; each use shows Face ID / passcode.
final class KeySigner: NSObject, ApprovalSigner {
    private let key: () -> SecKey?

    init(key: @escaping () -> SecKey?) { self.key = key }

    func sign(message: KotlinByteArray, completionHandler: @escaping (KotlinByteArray?, (any Error)?) -> Void) {
        let data = Data(kotlin: message)
        // The Face ID prompt blocks, so never on the main thread.
        DispatchQueue.global(qos: .userInitiated).async { [key] in
            completionHandler(Self.sign(data, with: key()).map(\.kotlin), nil)
        }
    }

    /// DER ECDSA P-256 SHA-256, or nil if the key is missing or the user cancelled.
    static func sign(_ data: Data, with key: SecKey?) -> Data? {
        guard let key else { return nil }
        return SecKeyCreateSignature(key, .ecdsaSignatureMessageX962SHA256, data as CFData, nil) as Data?
    }
}

/// SHA-256 from CryptoKit, for the shared code.
final class CryptoSha256: NSObject, Sha256 {
    func digest(data: KotlinByteArray) -> KotlinByteArray { SPKI.sha256(Data(kotlin: data)).kotlin }
}
