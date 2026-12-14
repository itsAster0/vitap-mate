@file:OptIn(ExperimentalWasmJsInterop::class)

package vitapmate.host

import kotlin.js.ExperimentalWasmJsInterop
import kotlin.js.JsAny
import vitapmate.core.SecretError
import vitapmate.core.SecretOpen
import vitapmate.core.SecretPort
import vitapmate.observability.Log

/**
 * Web [SecretPort] backed by Web Crypto (`SubtleCrypto` AES-256-GCM) + IndexedDB (`vitapmate-keys`,
 * store `keys`).
 *
 * Key protection architecture:
 * - A non-extractable 256-bit AES-GCM `CryptoKey` (`extractable = false`) is generated via
 *   `crypto.subtle.generateKey` and stored directly in IndexedDB `"vitapmate-keys"`. Because it is
 *   non-extractable, JS code can never export its raw bytes.
 * - That `CryptoKey` wraps a randomly generated 32-byte master key (`AES-GCM` with random 12-byte
 *   IV) persisted alongside it in IndexedDB.
 * - Because Rust's [SecretPort.seal] and [SecretPort.open] are synchronous while `SubtleCrypto` is
 *   async, [init] runs once asynchronously during `AppCore.startWeb()` (before `Core` is created)
 *   to unwrap the 32-byte master key into session memory.
 * - Synchronous [seal] and [open] then authenticate and encrypt secrets using RFC 8439
 *   ChaCha20-Poly1305 with a fresh 12-byte `crypto.getRandomValues` nonce and `"vitapmate.<alias>"`
 *   as Additional Authenticated Data (AAD), isolating each alias just like Android Keystore / iOS
 *   Keychain per-alias keys.
 *
 * Output wire format: `[0x01 version][12-byte nonce][ciphertext][16-byte Poly1305 tag]`.
 * Never logs secrets, keys, or ciphertext.
 */
object WebSecretPort : SecretPort {
    private const val DB_NAME = "vitapmate-keys"
    private const val STORE_NAME = "keys"
    private const val FORMAT_VERSION: Byte = 1
    private const val KEY_BYTES = 32
    private const val NONCE_BYTES = 12
    private const val TAG_BYTES = 16
    private const val MIN_SEALED_BYTES = 1 + NONCE_BYTES + TAG_BYTES

    private var masterKey: ByteArray? = null
    private var initError: String? = null
    private var initialized = false

    /**
     * Unwraps (or creates and wraps) the 32-byte master key using the non-extractable IndexedDB
     * AES-GCM `CryptoKey`. Must be awaited during web boot before `Core` is constructed.
     */
    suspend fun init() {
        if (initialized) return
        initialized = true
        try {
            val rawKey = awaitJsPromise(jsInitMasterKey(DB_NAME, STORE_NAME))
                ?: error("empty master key")
            val bytes = jsUint8ArrayToByteArray(rawKey)
            check(bytes.size == KEY_BYTES) { "unexpected master key size" }
            masterKey = bytes
            initError = null
        } catch (e: Throwable) {
            masterKey = null
            val reason = e::class.simpleName ?: "WebCryptoError"
            initError = reason
            Log.warn("secrets", "web secret key unavailable: $reason")
        }
    }

    override fun seal(alias: String, plain: ByteArray): ByteArray {
        val key = masterKey ?: throw SecretError.Unavailable(initError ?: "uninitialized")
        val nonce = try {
            jsUint8ArrayToByteArray(jsRandomBytes(NONCE_BYTES))
        } catch (e: Throwable) {
            val reason = e::class.simpleName ?: "RandomError"
            Log.warn("secrets", "secret not sealed: $reason")
            throw SecretError.Unavailable(reason)
        }
        val aad = "vitapmate.$alias".encodeToByteArray()
        val (ciphertext, tag) = ChaCha20Poly1305.encrypt(key, nonce, plain, aad)
        val out = ByteArray(1 + NONCE_BYTES + ciphertext.size + TAG_BYTES)
        out[0] = FORMAT_VERSION
        nonce.copyInto(out, destinationOffset = 1)
        ciphertext.copyInto(out, destinationOffset = 1 + NONCE_BYTES)
        tag.copyInto(out, destinationOffset = 1 + NONCE_BYTES + ciphertext.size)
        return out
    }

    override fun open(alias: String, sealed: ByteArray): SecretOpen {
        val key = masterKey ?: return SecretOpen.Unavailable(initError ?: "uninitialized")
        if (sealed.size < MIN_SEALED_BYTES || sealed[0] != FORMAT_VERSION) {
            return SecretOpen.WrongKey
        }
        val nonce = sealed.copyOfRange(1, 1 + NONCE_BYTES)
        val cipherEnd = sealed.size - TAG_BYTES
        val ciphertext = sealed.copyOfRange(1 + NONCE_BYTES, cipherEnd)
        val tag = sealed.copyOfRange(cipherEnd, sealed.size)
        val aad = "vitapmate.$alias".encodeToByteArray()
        val plain = ChaCha20Poly1305.decrypt(key, nonce, ciphertext, tag, aad)
            ?: return SecretOpen.WrongKey
        return SecretOpen.Opened(plain)
    }
}

/** Pure-Kotlin RFC 8439 ChaCha20-Poly1305 AEAD (constant-time tag check, zero lookup tables). */
private object ChaCha20Poly1305 {
    private val SIGMA = intArrayOf(0x61707865, 0x3320646e, 0x79622d32, 0x6b206574)

    fun encrypt(key: ByteArray, nonce: ByteArray, plain: ByteArray, aad: ByteArray): Pair<ByteArray, ByteArray> {
        val polyKey = chachaBlock(key, 0, nonce).copyOf(32)
        val ciphertext = xorStream(key, 1, nonce, plain)
        val tag = computeTag(polyKey, aad, ciphertext)
        return ciphertext to tag
    }

    fun decrypt(key: ByteArray, nonce: ByteArray, ciphertext: ByteArray, tag: ByteArray, aad: ByteArray): ByteArray? {
        val polyKey = chachaBlock(key, 0, nonce).copyOf(32)
        val expected = computeTag(polyKey, aad, ciphertext)
        if (!constantTimeEquals(expected, tag)) return null
        return xorStream(key, 1, nonce, ciphertext)
    }

    private fun constantTimeEquals(a: ByteArray, b: ByteArray): Boolean {
        if (a.size != b.size) return false
        var diff = 0
        for (i in a.indices) {
            diff = diff or (a[i].toInt() xor b[i].toInt())
        }
        return diff == 0
    }

    private fun xorStream(key: ByteArray, initialCounter: Int, nonce: ByteArray, input: ByteArray): ByteArray {
        val out = ByteArray(input.size)
        var counter = initialCounter
        var offset = 0
        while (offset < input.size) {
            val block = chachaBlock(key, counter++, nonce)
            val chunk = minOf(64, input.size - offset)
            for (i in 0 until chunk) {
                out[offset + i] = (input[offset + i].toInt() xor block[i].toInt()).toByte()
            }
            offset += chunk
        }
        return out
    }

    private fun chachaBlock(key: ByteArray, counter: Int, nonce: ByteArray): ByteArray {
        val state = IntArray(16)
        state[0] = SIGMA[0]
        state[1] = SIGMA[1]
        state[2] = SIGMA[2]
        state[3] = SIGMA[3]
        for (i in 0 until 8) {
            state[4 + i] = le32(key, i * 4)
        }
        state[12] = counter
        state[13] = le32(nonce, 0)
        state[14] = le32(nonce, 4)
        state[15] = le32(nonce, 8)

        val work = state.copyOf()
        repeat(10) {
            quarterRound(work, 0, 4, 8, 12)
            quarterRound(work, 1, 5, 9, 13)
            quarterRound(work, 2, 6, 10, 14)
            quarterRound(work, 3, 7, 11, 15)
            quarterRound(work, 0, 5, 10, 15)
            quarterRound(work, 1, 6, 11, 12)
            quarterRound(work, 2, 7, 8, 13)
            quarterRound(work, 3, 4, 9, 14)
        }

        val out = ByteArray(64)
        for (i in 0 until 16) {
            putLe32(out, i * 4, (work[i] + state[i]).toLong())
        }
        return out
    }

    private fun quarterRound(s: IntArray, a: Int, b: Int, c: Int, d: Int) {
        s[a] += s[b]
        s[d] = (s[d] xor s[a]).rotateLeft(16)
        s[c] += s[d]
        s[b] = (s[b] xor s[c]).rotateLeft(12)
        s[a] += s[b]
        s[d] = (s[d] xor s[a]).rotateLeft(8)
        s[c] += s[d]
        s[b] = (s[b] xor s[c]).rotateLeft(7)
    }

    /** RFC 8439 section 2.8 Poly1305 MAC over `aad || pad16 || ct || pad16 || le64(aadLen) || le64(ctLen)`. */
    private fun computeTag(polyKey: ByteArray, aad: ByteArray, ciphertext: ByteArray): ByteArray {
        val aadPad = (16 - (aad.size and 15)) and 15
        val ctPad = (16 - (ciphertext.size and 15)) and 15
        val macData = ByteArray(aad.size + aadPad + ciphertext.size + ctPad + 16)
        var pos = 0
        aad.copyInto(macData, destinationOffset = pos)
        pos += aad.size + aadPad
        ciphertext.copyInto(macData, destinationOffset = pos)
        pos += ciphertext.size + ctPad
        putLe64(macData, pos, aad.size.toLong())
        putLe64(macData, pos + 8, ciphertext.size.toLong())
        return poly1305(polyKey, macData)
    }

    /** 5x26-bit limb Poly1305 (Donna-32). */
    private fun poly1305(key: ByteArray, msg: ByteArray): ByteArray {
        val r0 = le32Unsigned(key, 0) and 0x3ffffffL
        val r1 = (le32Unsigned(key, 3) ushr 2) and 0x3ffff03L
        val r2 = (le32Unsigned(key, 6) ushr 4) and 0x3ffc0ffL
        val r3 = (le32Unsigned(key, 9) ushr 6) and 0x3f03fffL
        val r4 = (le32Unsigned(key, 12) ushr 8) and 0x00fffffL

        val s1 = r1 * 5L
        val s2 = r2 * 5L
        val s3 = r3 * 5L
        val s4 = r4 * 5L

        var h0 = 0L
        var h1 = 0L
        var h2 = 0L
        var h3 = 0L
        var h4 = 0L

        var offset = 0
        while (offset < msg.size) {
            val remaining = msg.size - offset
            val block: ByteArray
            val blockOffset: Int
            val hibit: Long
            if (remaining >= 16) {
                block = msg
                blockOffset = offset
                hibit = 1L shl 24
                offset += 16
            } else {
                block = ByteArray(16)
                msg.copyInto(block, destinationOffset = 0, startIndex = offset, endIndex = msg.size)
                block[remaining] = 1
                blockOffset = 0
                hibit = 0L
                offset = msg.size
            }

            h0 += le32Unsigned(block, blockOffset) and 0x3ffffffL
            h1 += (le32Unsigned(block, blockOffset + 3) ushr 2) and 0x3ffffffL
            h2 += (le32Unsigned(block, blockOffset + 6) ushr 4) and 0x3ffffffL
            h3 += (le32Unsigned(block, blockOffset + 9) ushr 6) and 0x3ffffffL
            h4 += (le32Unsigned(block, blockOffset + 12) ushr 8) or hibit

            val d0 = h0 * r0 + h1 * s4 + h2 * s3 + h3 * s2 + h4 * s1
            var d1 = h0 * r1 + h1 * r0 + h2 * s4 + h3 * s3 + h4 * s2
            var d2 = h0 * r2 + h1 * r1 + h2 * r0 + h3 * s4 + h4 * s3
            var d3 = h0 * r3 + h1 * r2 + h2 * r1 + h3 * r0 + h4 * s4
            var d4 = h0 * r4 + h1 * r3 + h2 * r2 + h3 * r1 + h4 * r0

            var c = d0 ushr 26
            h0 = d0 and 0x3ffffffL
            d1 += c
            c = d1 ushr 26
            h1 = d1 and 0x3ffffffL
            d2 += c
            c = d2 ushr 26
            h2 = d2 and 0x3ffffffL
            d3 += c
            c = d3 ushr 26
            h3 = d3 and 0x3ffffffL
            d4 += c
            c = d4 ushr 26
            h4 = d4 and 0x3ffffffL
            h0 += c * 5L
            c = h0 ushr 26
            h0 = h0 and 0x3ffffffL
            h1 += c
        }

        var c = h1 ushr 26
        h1 = h1 and 0x3ffffffL
        h2 += c
        c = h2 ushr 26
        h2 = h2 and 0x3ffffffL
        h3 += c
        c = h3 ushr 26
        h3 = h3 and 0x3ffffffL
        h4 += c
        c = h4 ushr 26
        h4 = h4 and 0x3ffffffL
        h0 += c * 5L
        c = h0 ushr 26
        h0 = h0 and 0x3ffffffL
        h1 += c

        var g0 = h0 + 5L
        c = g0 ushr 26
        g0 = g0 and 0x3ffffffL
        var g1 = h1 + c
        c = g1 ushr 26
        g1 = g1 and 0x3ffffffL
        var g2 = h2 + c
        c = g2 ushr 26
        g2 = g2 and 0x3ffffffL
        var g3 = h3 + c
        c = g3 ushr 26
        g3 = g3 and 0x3ffffffL
        val g4 = h4 + c - (1L shl 26)

        val selectH = g4 shr 63
        val selectG = selectH.inv()
        h0 = (h0 and selectH) or (g0 and selectG)
        h1 = (h1 and selectH) or (g1 and selectG)
        h2 = (h2 and selectH) or (g2 and selectG)
        h3 = (h3 and selectH) or (g3 and selectG)
        h4 = (h4 and selectH) or (g4 and selectG)

        val acc0 = h0 + ((h1 and 0x3fL) shl 26)
        val acc1 = (h1 ushr 6) + ((h2 and 0xfffL) shl 20)
        val acc2 = (acc1 ushr 32) + (h2 ushr 12) + ((h3 and 0x3ffffL) shl 14)
        val acc3 = (acc2 ushr 32) + (h3 ushr 18) + (h4 shl 8)

        val f0 = (acc0 and 0xffffffffL) + le32Unsigned(key, 16)
        val f1 = (acc1 and 0xffffffffL) + le32Unsigned(key, 20) + (f0 ushr 32)
        val f2 = (acc2 and 0xffffffffL) + le32Unsigned(key, 24) + (f1 ushr 32)
        val f3 = (acc3 and 0xffffffffL) + le32Unsigned(key, 28) + (f2 ushr 32)

        val tag = ByteArray(16)
        putLe32(tag, 0, f0)
        putLe32(tag, 4, f1)
        putLe32(tag, 8, f2)
        putLe32(tag, 12, f3)
        return tag
    }

    private fun le32(src: ByteArray, offset: Int): Int =
        (src[offset].toInt() and 0xff) or
            ((src[offset + 1].toInt() and 0xff) shl 8) or
            ((src[offset + 2].toInt() and 0xff) shl 16) or
            ((src[offset + 3].toInt() and 0xff) shl 24)

    private fun le32Unsigned(src: ByteArray, offset: Int): Long = le32(src, offset).toLong() and 0xffffffffL

    private fun putLe32(dst: ByteArray, offset: Int, value: Long) {
        dst[offset] = (value and 0xffL).toByte()
        dst[offset + 1] = ((value ushr 8) and 0xffL).toByte()
        dst[offset + 2] = ((value ushr 16) and 0xffL).toByte()
        dst[offset + 3] = ((value ushr 24) and 0xffL).toByte()
    }

    private fun putLe64(dst: ByteArray, offset: Int, value: Long) {
        putLe32(dst, offset, value and 0xffffffffL)
        putLe32(dst, offset + 4, (value ushr 32) and 0xffffffffL)
    }
}

@Suppress("UnusedParameter")
private fun jsRandomBytes(length: Int): JsAny = js("crypto.getRandomValues(new Uint8Array(length))")

@Suppress("UnusedParameter")
private fun jsInitMasterKey(dbName: String, storeName: String): JsAny = js(
    """
    (async () => {
      if (typeof indexedDB === 'undefined' || typeof crypto === 'undefined' || !crypto.subtle) {
        throw new Error('Web Crypto or IndexedDB unavailable');
      }
      const db = await new Promise((resolve, reject) => {
        const req = indexedDB.open(dbName, 1);
        req.onupgradeneeded = () => {
          const d = req.result;
          if (!d.objectStoreNames.contains(storeName)) {
            d.createObjectStore(storeName);
          }
        };
        req.onsuccess = () => resolve(req.result);
        req.onerror = () => reject(req.error || new Error('open failed'));
      });
      const existing = await new Promise((resolve, reject) => {
        const tx = db.transaction(storeName, 'readonly');
        const store = tx.objectStore(storeName);
        const keyReq = store.get('wrapping-key');
        const wrappedReq = store.get('wrapped-master');
        tx.oncomplete = () => resolve({ wrappingKey: keyReq.result, wrapped: wrappedReq.result });
        tx.onerror = () => reject(tx.error || new Error('read failed'));
      });
      if (existing.wrappingKey && existing.wrapped && existing.wrapped.iv && existing.wrapped.ciphertext) {
        const plain = await crypto.subtle.decrypt(
          { name: 'AES-GCM', iv: existing.wrapped.iv },
          existing.wrappingKey,
          existing.wrapped.ciphertext
        );
        return new Uint8Array(plain);
      }
      const wrappingKey = await crypto.subtle.generateKey(
        { name: 'AES-GCM', length: 256 },
        false,
        ['encrypt', 'decrypt']
      );
      const masterKey = new Uint8Array(32);
      crypto.getRandomValues(masterKey);
      const iv = new Uint8Array(12);
      crypto.getRandomValues(iv);
      const ciphertext = new Uint8Array(
        await crypto.subtle.encrypt({ name: 'AES-GCM', iv }, wrappingKey, masterKey)
      );
      await new Promise((resolve, reject) => {
        const tx = db.transaction(storeName, 'readwrite');
        const store = tx.objectStore(storeName);
        store.put(wrappingKey, 'wrapping-key');
        store.put({ iv, ciphertext }, 'wrapped-master');
        tx.oncomplete = () => resolve(null);
        tx.onerror = () => reject(tx.error || new Error('write failed'));
        tx.onabort = () => reject(tx.error || new Error('write aborted'));
      });
      return masterKey;
    })()
    """,
)
