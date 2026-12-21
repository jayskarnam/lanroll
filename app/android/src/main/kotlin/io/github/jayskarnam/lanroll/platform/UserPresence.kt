package io.github.jayskarnam.lanroll.platform

import android.app.Activity
import android.hardware.biometrics.BiometricManager.Authenticators.BIOMETRIC_STRONG
import android.hardware.biometrics.BiometricManager.Authenticators.DEVICE_CREDENTIAL
import android.hardware.biometrics.BiometricPrompt
import android.os.Build
import android.os.CancellationSignal
import io.github.jayskarnam.lanroll.shared.ApprovalSigner
import kotlinx.coroutines.CancellableContinuation
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import java.lang.ref.WeakReference
import java.security.GeneralSecurityException
import java.security.Signature
import kotlin.coroutines.resume

/** Asks for fingerprint, face or the phone's PIN: to sign with the approval key, and to open the library. */
class UserPresence(private val keys: HardwareKeys) : ApprovalSigner {
    private var activity = WeakReference<Activity>(null)

    /** The activity that shows the prompts. */
    fun attach(activity: Activity) {
        this.activity = WeakReference(activity)
    }

    override suspend fun sign(message: ByteArray): ByteArray? = withContext(Dispatchers.Main) {
        try {
            val signature = Signature.getInstance("SHA256withECDSA").apply { initSign(keys.approvalKey() ?: return@withContext null) }
            val unlocked = prompt("Approve this change on your NAS", forKey = true, BiometricPrompt.CryptoObject(signature))
            unlocked?.cryptoObject?.signature?.run {
                update(message)
                sign()
            }
        } catch (e: GeneralSecurityException) {
            // For example, the key was invalidated because the screen lock was removed.
            null
        }
    }

    /** The app lock in front of the library (MOBILE.md, "Keys"). */
    suspend fun unlock(): Boolean = withContext(Dispatchers.Main) { prompt("See the photos on your NAS", forKey = false, null) != null }

    private suspend fun prompt(title: String, forKey: Boolean, crypto: BiometricPrompt.CryptoObject?): BiometricPrompt.AuthenticationResult? {
        val activity = activity.get()?.takeUnless { it.isFinishing || it.isDestroyed } ?: return null
        return suspendCancellableCoroutine { continuation ->
            val cancel = CancellationSignal()
            continuation.invokeOnCancellation { cancel.cancel() }
            val builder = BiometricPrompt.Builder(activity).setTitle(title)
            when {
                Build.VERSION.SDK_INT >= 30 -> builder.setAllowedAuthenticators(BIOMETRIC_STRONG or DEVICE_CREDENTIAL)
                forKey -> builder.setNegativeButton("Cancel", activity.mainExecutor) { _, _ -> continuation.finish(null) }
                else -> @Suppress("DEPRECATION") builder.setDeviceCredentialAllowed(true)
            }
            val callback = object : BiometricPrompt.AuthenticationCallback() {
                override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) = continuation.finish(result)
                override fun onAuthenticationError(code: Int, message: CharSequence?) = continuation.finish(null)
            }
            val prompt = builder.build()
            if (crypto == null) {
                prompt.authenticate(cancel, activity.mainExecutor, callback)
            } else {
                prompt.authenticate(crypto, cancel, activity.mainExecutor, callback)
            }
        }
    }

    private fun <T> CancellableContinuation<T>.finish(value: T) {
        if (isActive) resume(value)
    }
}
