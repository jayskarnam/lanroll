import CryptoKit
import Foundation
import Security

/// DER SubjectPublicKeyInfo for P-256 keys: the format the NAS expects for phone
/// keys and the input to the NAS fingerprint. Only encoding, no cryptography.
enum SPKI {
    /// The fixed DER header of a P-256 SubjectPublicKeyInfo (RFC 5480), before the 65-byte point.
    static let p256Header = Data([
        0x30, 0x59, 0x30, 0x13, 0x06, 0x07, 0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x02, 0x01,
        0x06, 0x08, 0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x03, 0x01, 0x07, 0x03, 0x42, 0x00,
    ])

    /// The SPKI of a P-256 key (private or public), or nil for any other kind of key.
    static func der(of key: SecKey) -> Data? {
        let pub = SecKeyCopyPublicKey(key) ?? key
        guard let attrs = SecKeyCopyAttributes(pub) as? [CFString: Any],
              (attrs[kSecAttrKeyType] as? String) == (kSecAttrKeyTypeECSECPrimeRandom as String),
              (attrs[kSecAttrKeySizeInBits] as? Int) == 256,
              let raw = SecKeyCopyExternalRepresentation(pub, nil) as Data?,
              raw.count == 65, raw.first == 0x04
        else { return nil }
        return p256Header + raw
    }

    static func sha256(_ data: Data) -> Data { Data(SHA256.hash(data: data)) }
}
