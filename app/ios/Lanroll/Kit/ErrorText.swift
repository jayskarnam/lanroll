import Foundation
import LanrollShared

/// Turns errors from the shared code into short messages for people.
enum ErrorText {
    /// The Kotlin exception behind an error thrown by a shared-code call.
    static func kotlin(_ error: Error) -> KotlinThrowable? {
        (error as NSError).userInfo["KotlinException"] as? KotlinThrowable
    }

    static func message(_ error: Error) -> String {
        switch kotlin(error) {
        case let e as LanrollException: return message(code: e.code)
        case is TransportException: return "Can't reach your NAS. Are you on your home Wi-Fi?"
        case is ApprovalCancelled: return "Cancelled."
        case let e as FormatException: return e.message ?? "That code isn't valid."
        default:
            if let e = error as? KeyError, e == .noSecureEnclave { return "This iPhone can't keep keys in its Secure Enclave." }
            return "Something went wrong. Please try again."
        }
    }

    static func message(code: String) -> String {
        switch code {
        case "secret_invalid": return "That code isn't right, or it was already used."
        case "rate_limited": return "Too many tries. Wait a few minutes and try again."
        case "locked_out": return "Too many wrong recovery codes. Ask whoever runs the NAS to clear the lock on its admin page."
        case "revoked", "not_paired": return "This iPhone was removed from your NAS. Pair it again to keep backing up."
        case "approval_invalid", "nonce_expired": return "The approval didn't go through. Please try again."
        case "not_found": return "It's no longer on the NAS."
        case "upload_busy": return "Another upload of this file is running. It'll continue later."
        default: return "Your NAS couldn't do that (\(code))."
        }
    }

    /// What to update when the app and the NAS can't work together.
    static func message(compatibility: NasCompatibility) -> String? {
        switch compatibility {
        case NasCompatibility.nasTooOld:
            return "Backups are paused: Lanroll on your NAS is too old for this app. Ask whoever runs the NAS to update it."
        case NasCompatibility.appTooOld:
            return "Backups are paused: this app is too old for your NAS. Update Lanroll on this iPhone."
        default: return nil
        }
    }

    /// Why a sync stopped, for the home screen.
    static func message(stop: StopReason?) -> String? {
        switch stop {
        case StopReason.connectionLost: return "Paused: can't reach your NAS. It'll continue when you're home."
        case StopReason.phoneRemoved: return message(code: "revoked")
        case StopReason.cancelled: return "Paused. It'll continue later."
        default: return nil
        }
    }
}
