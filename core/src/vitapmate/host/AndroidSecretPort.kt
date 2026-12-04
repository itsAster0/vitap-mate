package vitapmate.host

import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyPermanentlyInvalidatedException
import android.security.keystore.KeyProperties
import java.security.KeyStore
import javax.crypto.BadPaddingException
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import vitapmate.core.SecretError
import vitapmate.core.SecretPort
import vitapmate.core.SecretOpen
import vitapmate.observability.Log

/**
 * Pure Android Keystore AES-GCM sealing and opening for Rust (`SecretPort`). Keys are stored under
 * `"vitapmate.<alias>"` (preserving existing keys such as `"vitapmate.account.password"` and
 * `"vitapmate.gmail"`). Output format is the 12-byte IV followed by the GCM ciphertext + tag.
 * Performs zero file I/O and zero Base64 encoding; Rust owns persistence and wire formatting.
 * Failures log only exception class names, never secrets or ciphertext.
 */
object AndroidSecretPort : SecretPort {
    private const val STORE = "AndroidKeyStore"
    private const val CIPHER = "AES/GCM/NoPadding"
    private const val IV = 12
    private const val MAX_CAUSE_DEPTH = 16
    private val keyLock = Any()
    private var cachedStore: KeyStore? = null

    override fun seal(alias: String, plain: ByteArray): ByteArray = try {
        val cipher = Cipher.getInstance(CIPHER).apply { init(Cipher.ENCRYPT_MODE, key(alias)) }
        cipher.iv + cipher.doFinal(plain)
    } catch (e: Exception) {
        Log.warn("secrets", "secret not sealed: ${e::class.simpleName}")
        throw SecretError.Unavailable(e::class.simpleName ?: "Exception")
    }

    override fun open(alias: String, sealed: ByteArray): SecretOpen {
        if (sealed.size <= IV) return SecretOpen.WrongKey
        return try {
            val plain = Cipher.getInstance(CIPHER).run {
                init(Cipher.DECRYPT_MODE, key(alias), GCMParameterSpec(128, sealed, 0, IV))
                doFinal(sealed, IV, sealed.size - IV)
            }
            SecretOpen.Opened(plain)
        } catch (e: Exception) {
            // Another key's ciphertext (restore or reinstall) never opens; some Keystores wrap
            // BadPaddingException / KeyPermanentlyInvalidatedException inside ProviderException.
            if (generateSequence<Throwable>(e) { it.cause }.take(MAX_CAUSE_DEPTH).any { it is BadPaddingException || it is KeyPermanentlyInvalidatedException }) {
                SecretOpen.WrongKey
            } else {
                val reason = e::class.simpleName ?: "Exception"
                Log.warn("secrets", "secret not opened: $reason")
                SecretOpen.Unavailable(reason)
            }
        }
    }

    private fun key(alias: String): SecretKey = synchronized(keyLock) {
        val keyAlias = "vitapmate.$alias"
        val store = cachedStore ?: KeyStore.getInstance(STORE).apply { load(null) }.also { cachedStore = it }
        (store.getKey(keyAlias, null) as? SecretKey)?.let { return it }
        val spec = KeyGenParameterSpec.Builder(keyAlias, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .build()
        KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, STORE).apply { init(spec) }.generateKey()
    }
}
