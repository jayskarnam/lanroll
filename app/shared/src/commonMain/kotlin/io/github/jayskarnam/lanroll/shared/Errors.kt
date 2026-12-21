package io.github.jayskarnam.lanroll.shared

/** The NAS refused a request: `{ "error": "<code>", "message": "…" }`. */
class LanrollException(val status: Int, val code: String, message: String) : Exception(message) {
    /** This phone was revoked or isn't paired any more; the app must stop and re-pair. */
    val phoneRemoved: Boolean get() = code == "revoked" || code == "not_paired"

    /** Trying again later may work. */
    val retryLater: Boolean get() = code in setOf("rate_limited", "upload_busy", "internal") || status == 503

    companion object {
        /** Error codes the server sends (see PROTOCOL.md). */
        val KNOWN = setOf(
            "bad_request", "bad_range", "not_paired", "offset_mismatch", "upload_busy", "incomplete", "revoked",
            "already_paired", "rate_limited", "admin_login_required", "approval_required", "approval_invalid",
            "nonce_expired", "secret_invalid", "locked_out", "not_found", "hash_mismatch", "too_large",
            "bad_thumbnail", "internal",
        )

        /** Reads an error response; anything unreadable becomes `internal`. */
        fun from(response: HttpResponse): LanrollException {
            val (code, message) = try {
                val o = Js.obj(response.text())
                o.string("error") to (o.stringOrNull("message") ?: "")
            } catch (e: FormatException) {
                "internal" to "unexpected response (HTTP ${response.status})"
            }
            return LanrollException(response.status, code, message)
        }
    }
}
