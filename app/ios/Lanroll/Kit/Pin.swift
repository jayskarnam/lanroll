import Foundation
import LanrollShared
import Security

/// Checks the NAS's certificate against the fingerprint the phone pinned when it
/// paired. Never consults the system's trusted CAs (AGENTS.md rule 3).
enum Pin {
    static func matches(certificate: SecCertificate, _ fingerprint: Fingerprint) -> Bool {
        guard let key = SecCertificateCopyKey(certificate), let spki = SPKI.der(of: key) else { return false }
        return fingerprint.matches(spkiSha256: SPKI.sha256(spki).kotlin)
    }

    /// The server's leaf certificate must match; nothing else about the chain matters.
    static func matches(trust: SecTrust, _ fingerprint: Fingerprint) -> Bool {
        guard let chain = SecTrustCopyCertificateChain(trust) as? [SecCertificate], let leaf = chain.first else {
            return false
        }
        return matches(certificate: leaf, fingerprint)
    }
}
