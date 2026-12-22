package app.lanroll.android.platform

import android.app.KeyguardManager
import android.content.Context
import android.hardware.biometrics.BiometricManager
import android.os.Build
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyInfo
import android.security.keystore.KeyProperties
import android.security.keystore.StrongBoxUnavailableException
import app.lanroll.android.BuildConfig
import app.lanroll.android.kit.KeyException
import app.lanroll.android.kit.PhoneKeys
import app.lanroll.android.kit.PublicKeys
import java.security.GeneralSecurityException
import java.security.KeyFactory
import java.security.KeyPair
import java.security.KeyPairGenerator
import java.security.KeyStore
import java.security.PrivateKey
import java.security.ProviderException
import java.security.spec.ECGenParameterSpec

/** The phone's two keys in the Android Keystore: StrongBox if the phone has it, otherwise the TEE (ADR-0005). */
class HardwareKeys(private val context: Context) : PhoneKeys {
    private val store = KeyStore.getInstance(PROVIDER).apply { load(null) }

    override fun create(): PublicKeys {
        // The approval key can't exist without a screen lock to unlock it.
        if (!context.getSystemService(KeyguardManager::class.java).isDeviceSecure) {
            throw KeyException(KeyException.Reason.NO_SCREEN_LOCK)
        }
        // Android 10 can't protect the approval key with the PIN, only with a fingerprint or face.
        @Suppress("DEPRECATION")
        if (Build.VERSION.SDK_INT < 30 &&
            context.getSystemService(BiometricManager::class.java).canAuthenticate() != BiometricManager.BIOMETRIC_SUCCESS
        ) {
            throw KeyException(KeyException.Reason.NO_BIOMETRIC)
        }
        delete()
        try {
            return PublicKeys(make(CONNECTION).public.encoded, make(APPROVAL).public.encoded)
        } catch (e: Exception) {
            // Both keys or neither: never leave half a pair behind.
            delete()
            if (e is KeyException) throw e
            throw KeyException(KeyException.Reason.FAILED, e)
        }
    }

    override fun connectionKey(): PrivateKey? = key(CONNECTION)

    fun approvalKey(): PrivateKey? = key(APPROVAL)

    override fun delete() = listOf(CONNECTION, APPROVAL).forEach(store::deleteEntry)

    private fun key(alias: String): PrivateKey? = try {
        store.getKey(alias, null) as? PrivateKey
    } catch (e: GeneralSecurityException) {
        null
    }

    private fun make(alias: String): KeyPair {
        val pair = try {
            generate(alias, strongBox = true)
        } catch (e: StrongBoxUnavailableException) {
            generate(alias, strongBox = false)
        } catch (e: ProviderException) {
            // Some phones report a missing or busy StrongBox this way.
            generate(alias, strongBox = false)
        }
        if (!inHardware(pair.private) && !isDevelopmentEmulator) throw KeyException(KeyException.Reason.NO_SECURE_HARDWARE)
        return pair
    }

    private fun generate(alias: String, strongBox: Boolean): KeyPair {
        val spec = KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_SIGN)
            .setAlgorithmParameterSpec(ECGenParameterSpec("secp256r1"))
            .setIsStrongBoxBacked(strongBox)
        if (alias == APPROVAL) {
            spec.setDigests(KeyProperties.DIGEST_SHA256)
            // Every single use needs a person.
            spec.setUserAuthenticationRequired(true)
            if (Build.VERSION.SDK_INT >= 30) {
                spec.setUserAuthenticationParameters(0, KeyProperties.AUTH_BIOMETRIC_STRONG or KeyProperties.AUTH_DEVICE_CREDENTIAL)
            } // On Android 10 the default is every use, with a fingerprint or face only.
        } else {
            // Android's TLS code hashes the handshake itself and asks the key for a plain signature.
            spec.setDigests(KeyProperties.DIGEST_NONE, KeyProperties.DIGEST_SHA256)
        }
        return KeyPairGenerator.getInstance(KeyProperties.KEY_ALGORITHM_EC, PROVIDER).run {
            initialize(spec.build())
            generateKeyPair()
        }
    }

    private fun inHardware(key: PrivateKey): Boolean {
        val info = KeyFactory.getInstance(key.algorithm, PROVIDER).getKeySpec(key, KeyInfo::class.java)
        if (Build.VERSION.SDK_INT >= 31) {
            return info.securityLevel in setOf(
                KeyProperties.SECURITY_LEVEL_STRONGBOX,
                KeyProperties.SECURITY_LEVEL_TRUSTED_ENVIRONMENT,
                KeyProperties.SECURITY_LEVEL_UNKNOWN_SECURE,
            )
        }
        @Suppress("DEPRECATION")
        return info.isInsideSecureHardware
    }

    private companion object {
        const val PROVIDER = "AndroidKeyStore"
        const val CONNECTION = "lanroll.connection"
        const val APPROVAL = "lanroll.approval"

        /** Emulators have no secure hardware. Debug builds only; a release build always refuses. */
        val isDevelopmentEmulator = BuildConfig.DEBUG && (Build.HARDWARE == "ranchu" || Build.HARDWARE == "goldfish")
    }
}
