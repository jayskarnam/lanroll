package app.lanroll.shared

/** What the NAS says about itself (`GET /v1/info`, ADR-0010). For choosing what to show, never for security. */
data class NasInfo(
    /** For example `1.2.0`; null for a NAS from before `/v1/info`. */
    val serverVersion: String?,
    val apiVersions: List<Int>,
    /** Optional features added since the first release. */
    val features: Set<String>,
) {
    /** Whether to offer an optional feature. Names are in PROTOCOL.md. */
    fun supports(feature: String): Boolean = feature in features

    /** Whether this app and this NAS can work together. */
    val compatibility: NasCompatibility get() = compatibilityWith(APP_API_VERSIONS)

    internal fun compatibilityWith(app: Set<Int>): NasCompatibility = when {
        apiVersions.any { it in app } -> NasCompatibility.OK
        apiVersions.all { it < app.min() } -> NasCompatibility.NAS_TOO_OLD
        else -> NasCompatibility.APP_TOO_OLD
    }

    companion object {
        /** Versions of the phone API this code speaks. */
        internal val APP_API_VERSIONS = setOf(1)

        /** A NAS that doesn't know `/v1/info` has exactly the first release's features. */
        val BEFORE_INFO = NasInfo(null, listOf(1), emptySet())
    }
}

enum class NasCompatibility {
    OK,

    /** Someone has to update Lanroll on the NAS. */
    NAS_TOO_OLD,

    /** The person has to update this app. */
    APP_TOO_OLD,
}
