package app.lanroll.android.kit

import app.lanroll.shared.FormatException
import app.lanroll.shared.LanrollException
import app.lanroll.shared.NasCompatibility
import app.lanroll.shared.StopReason
import app.lanroll.shared.TransportException

/** Turns errors into short messages for people. */
object ErrorText {
    fun message(e: Throwable): String = when (e) {
        is LanrollException -> message(e.code)
        is TransportException -> "Can't reach your NAS. Are you on your home Wi-Fi?"
        is FormatException -> "That isn't a Lanroll code this app can read."
        is KeyException -> when (e.reason) {
            KeyException.Reason.NO_SCREEN_LOCK ->
                "Set a screen lock (PIN, pattern, password or fingerprint) in Settings first. Lanroll uses it to protect your NAS."
            KeyException.Reason.NO_BIOMETRIC ->
                "On Android 10, Lanroll needs a fingerprint or secure face unlock. Add one in Settings, then try again."
            KeyException.Reason.NO_SECURE_HARDWARE -> "This phone can't keep keys in secure hardware, so Lanroll can't protect your NAS from it."
            KeyException.Reason.FAILED -> "This phone couldn't make its keys. Restart it and try again."
        }
        is DamagedDownload -> "The download didn't match the original, so it wasn't saved. Please try again."
        else -> "Something went wrong. Please try again."
    }

    fun message(code: String): String = when (code) {
        "secret_invalid" -> "That code isn't right, or it was already used."
        "rate_limited" -> "Too many tries. Wait a few minutes and try again."
        "locked_out" -> "Too many wrong recovery codes. Ask whoever runs the NAS to clear the lock on its admin page."
        "revoked", "not_paired" -> "This phone was removed from your NAS. Pair it again to keep backing up."
        "approval_invalid", "nonce_expired" -> "The approval didn't go through. Please try again."
        "not_found" -> "It's no longer on the NAS."
        "upload_busy" -> "Another upload of this file is running. It'll continue later."
        else -> "Your NAS couldn't do that ($code)."
    }

    /** What to update when the app and the NAS can't work together. */
    fun message(compatibility: NasCompatibility): String? = when (compatibility) {
        NasCompatibility.OK -> null
        NasCompatibility.NAS_TOO_OLD -> "Backups are paused: Lanroll on your NAS is too old for this app. Ask whoever runs the NAS to update it."
        NasCompatibility.APP_TOO_OLD -> "Backups are paused: this app is too old for your NAS. Update Lanroll on this phone."
    }

    /** Why a backup stopped, for the home screen. */
    fun message(stop: StopReason?): String? = when (stop) {
        StopReason.CONNECTION_LOST -> "Paused: can't reach your NAS. It'll continue when you're home."
        StopReason.PHONE_REMOVED -> message("revoked")
        StopReason.CANCELLED -> "Paused. It'll continue later."
        null -> null
    }
}
