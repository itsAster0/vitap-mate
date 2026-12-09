@file:OptIn(ExperimentalForeignApi::class)
@file:Suppress("UNCHECKED_CAST") // Toll-free bridging: an NSData is a CFData, and back.

package vitapmate.host

import kotlinx.cinterop.ExperimentalForeignApi
import kotlinx.cinterop.MemScope
import kotlinx.cinterop.alloc
import kotlinx.cinterop.memScoped
import kotlinx.cinterop.ptr
import kotlinx.cinterop.value
import platform.CoreFoundation.CFDataRef
import platform.CoreFoundation.CFDictionaryCreateMutable
import platform.CoreFoundation.CFDictionaryRef
import platform.CoreFoundation.CFDictionarySetValue
import platform.CoreFoundation.CFErrorRefVar
import platform.CoreFoundation.CFRelease
import platform.CoreFoundation.CFStringRef
import platform.CoreFoundation.CFTypeRef
import platform.CoreFoundation.CFTypeRefVar
import platform.CoreFoundation.kCFBooleanTrue
import platform.CoreFoundation.kCFTypeDictionaryKeyCallBacks
import platform.CoreFoundation.kCFTypeDictionaryValueCallBacks
import platform.Foundation.CFBridgingRelease
import platform.Foundation.CFBridgingRetain
import platform.Foundation.NSData
import platform.Foundation.NSError
import platform.Foundation.NSLock
import platform.Foundation.NSProcessInfo
import platform.Foundation.dataWithContentsOfFile
import platform.Foundation.writeToFile
import platform.Security.SecAccessControlCreateWithFlags
import platform.Security.SecItemCopyMatching
import platform.Security.SecKeyCopyExternalRepresentation
import platform.Security.SecKeyCopyPublicKey
import platform.Security.SecKeyCreateDecryptedData
import platform.Security.SecKeyCreateEncryptedData
import platform.Security.SecKeyCreateRandomKey
import platform.Security.SecKeyCreateWithData
import platform.Security.SecKeyRef
import platform.Security.errSecItemNotFound
import platform.Security.errSecMissingEntitlement
import platform.Security.errSecSuccess
import platform.Security.kSecAccessControlPrivateKeyUsage
import platform.Security.kSecAttrAccessControl
import platform.Security.kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
import platform.Security.kSecAttrApplicationTag
import platform.Security.kSecAttrIsPermanent
import platform.Security.kSecAttrKeyClass
import platform.Security.kSecAttrKeyClassPrivate
import platform.Security.kSecAttrKeySizeInBits
import platform.Security.kSecAttrKeyType
import platform.Security.kSecAttrKeyTypeECSECPrimeRandom
import platform.Security.kSecAttrTokenID
import platform.Security.kSecAttrTokenIDSecureEnclave
import platform.Security.kSecClass
import platform.Security.kSecClassKey
import platform.Security.kSecKeyAlgorithmECIESEncryptionCofactorVariableIVX963SHA256AESGCM
import platform.Security.kSecPrivateKeyAttrs
import platform.Security.kSecReturnRef
import vitapmate.core.SecretError
import vitapmate.core.SecretOpen
import vitapmate.core.SecretPort

/**
 * Seals with a Secure Enclave P-256 key per alias (ECIES, AES-GCM), kept in the Keychain under the
 * tag `"vitapmate.<alias>"`. The key never leaves this phone or its backups, and works once the
 * phone has been unlocked after a restart, so background sync can sign in. No file I/O on a phone;
 * Rust stores the result and logs failures, whose reasons carry only status codes.
 */
object IosSecretPort : SecretPort {
    private val algorithm = kSecKeyAlgorithmECIESEncryptionCofactorVariableIVX963SHA256AESGCM
    private val keyLock = NSLock()

    private class KeyError(val reason: String) : Exception(reason)

    @Suppress("SwallowedException") // SecretError takes only the reason.
    override fun seal(alias: String, plain: ByteArray): ByteArray = try {
        val key = key(alias, create = true) ?: throw KeyError("no key")
        try {
            encrypt(key, plain)
        } finally {
            CFRelease(key)
        }
    } catch (e: KeyError) {
        throw SecretError.Unavailable(e.reason)
    }

    override fun open(alias: String, sealed: ByteArray): SecretOpen = try {
        // No key: sealed on another phone, or by an install whose key is gone.
        key(alias, create = false)?.let { key ->
            try {
                decrypt(key, sealed)
            } finally {
                CFRelease(key)
            }
        } ?: SecretOpen.WrongKey
    } catch (e: KeyError) {
        SecretOpen.Unavailable(e.reason)
    }

    private fun decrypt(key: SecKeyRef, sealed: ByteArray): SecretOpen = try {
        SecretOpen.Opened(decrypted(key, sealed))
    } catch (_: KeyError) {
        // Bad data and a key that can't be used now fail alike. If the key still opens something
        // fresh, the data is at fault; else this throws, and the sealed password is kept.
        decrypted(key, encrypt(key, byteArrayOf(1)))
        SecretOpen.WrongKey
    }

    private fun encrypt(key: SecKeyRef, plain: ByteArray): ByteArray = checked { error ->
        val public = SecKeyCopyPublicKey(key) ?: throw KeyError("no public key")
        SecKeyCreateEncryptedData(public, algorithm, cf(plain.toNSData()) as CFDataRef?, error.ptr).also { CFRelease(public) }
    }.toBytes()

    private fun decrypted(key: SecKeyRef, sealed: ByteArray): ByteArray = checked { error ->
        SecKeyCreateDecryptedData(key, algorithm, cf(sealed.toNSData()) as CFDataRef?, error.ptr)
    }.toBytes()

    /** The caller releases it. Null when there is none and [create] is false. */
    private fun key(alias: String, create: Boolean): SecKeyRef? = keyLock.withLock {
        memScoped {
            val tag = cf("vitapmate.$alias".encodeToByteArray().toNSData())
            val found = alloc<CFTypeRefVar>()
            val query = dictionary(
                listOf(
                    kSecClass to kSecClassKey,
                    kSecAttrKeyClass to kSecAttrKeyClassPrivate,
                    kSecAttrApplicationTag to tag,
                    kSecReturnRef to kCFBooleanTrue,
                ),
            )
            when (val status = SecItemCopyMatching(query, found.ptr)) {
                errSecSuccess -> found.value as SecKeyRef?
                errSecItemNotFound -> if (create) enclaveKey(tag) else null
                errSecMissingEntitlement if inSimulator -> simulatorKey(alias, create)
                else -> throw KeyError("OSStatus $status")
            }
        }
    }

    private fun MemScope.enclaveKey(tag: CFTypeRef?): SecKeyRef = checked { error ->
        val access = SecAccessControlCreateWithFlags(null, kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly, kSecAccessControlPrivateKeyUsage, error.ptr)
            ?: return@checked null
        defer { CFRelease(access) }
        val private = dictionary(listOf(kSecAttrIsPermanent to kCFBooleanTrue, kSecAttrApplicationTag to tag, kSecAttrAccessControl to access))
        SecKeyCreateRandomKey(dictionary(p256() + listOf(kSecAttrTokenID to kSecAttrTokenIDSecureEnclave, kSecPrivateKeyAttrs to private)), error.ptr)
    }

    private val inSimulator = "SIMULATOR_UDID" in NSProcessInfo.processInfo.environment

    /**
     * A simulator build without signing entitlements (test binaries, CODE_SIGNING_ALLOWED=NO) has no
     * Keychain, so its key is a plain file. Never on a phone.
     */
    private fun MemScope.simulatorKey(alias: String, create: Boolean): SecKeyRef? {
        val path = supportFile("vitapmate.$alias.simulator-key")
        val saved = NSData.dataWithContentsOfFile(path)
        if (saved != null) {
            return checked { error ->
                SecKeyCreateWithData(cf(saved) as CFDataRef?, dictionary(p256() + (kSecAttrKeyClass to kSecAttrKeyClassPrivate)), error.ptr)
            }
        }
        if (!create) return null
        val key = checked { error -> SecKeyCreateRandomKey(dictionary(p256()), error.ptr) }
        val written = checked { error -> SecKeyCopyExternalRepresentation(key, error.ptr) }.toBytes().toNSData().writeToFile(path, atomically = true)
        if (!written) throw KeyError("simulator key not written")
        return key
    }

    private fun MemScope.p256() = listOf<Pair<CFStringRef?, CFTypeRef?>>(
        kSecAttrKeyType to kSecAttrKeyTypeECSECPrimeRandom,
        kSecAttrKeySizeInBits to cf(256),
    )

    /** [work]'s result, or its CFError as a [KeyError] with the domain and code only. */
    private fun <T : Any> checked(work: MemScope.(CFErrorRefVar) -> T?): T = memScoped {
        val error = alloc<CFErrorRefVar>()
        work(error) ?: run {
            val cause = CFBridgingRelease(error.value) as? NSError
            throw KeyError("${cause?.domain} ${cause?.code}")
        }
    }

    private fun CFDataRef.toBytes(): ByteArray = (CFBridgingRelease(this) as NSData).toByteArray()

    /** [value] as a CF object, released when the scope ends. */
    private fun MemScope.cf(value: Any): CFTypeRef? = CFBridgingRetain(value).also { defer { CFRelease(it) } }

    private fun MemScope.dictionary(entries: List<Pair<CFStringRef?, CFTypeRef?>>): CFDictionaryRef? {
        val dictionary = CFDictionaryCreateMutable(null, 0, kCFTypeDictionaryKeyCallBacks.ptr, kCFTypeDictionaryValueCallBacks.ptr)
        defer { CFRelease(dictionary) }
        entries.forEach { (key, value) -> CFDictionarySetValue(dictionary, key, value) }
        return dictionary
    }
}
