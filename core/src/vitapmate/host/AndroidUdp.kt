package vitapmate.host

import android.content.Context
import android.net.ConnectivityManager
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.Inet4Address
import java.net.InetAddress
import java.net.SocketTimeoutException
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicLong
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import vitapmate.core.TransportException
import vitapmate.domain.Datagram

/**
 * UDP sockets and DNS on the active Android network, backing [AndroidNetPort] (Rust's vtop-wire
 * client runs on them; blocking calls run on [Dispatchers.IO]). Sockets are tracked by opaque
 * [ULong] handle IDs so no callback socket objects cross FFI.
 */
class AndroidUdp(context: Context) {
    private val connectivity = context.getSystemService(ConnectivityManager::class.java)
    private val lookups = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val nextId = AtomicLong(0L)
    private val sockets = ConcurrentHashMap<ULong, UdpHandle>()

    fun open(): ULong {
        val id = nextId.incrementAndGet().toULong()
        val handle = try {
            val socket = DatagramSocket()
            runCatching { connectivity?.activeNetwork?.bindSocket(socket) }
            Socket(socket)
        } catch (e: Exception) {
            FailedSocket(e::class.simpleName ?: "Exception")
        }
        sockets[id] = handle
        return id
    }

    suspend fun send(id: ULong, ip: String, port: UShort, data: ByteArray) {
        val handle = sockets[id] ?: throw TransportException.Other("udp closed")
        handle.send(ip, port, data)
    }

    suspend fun receive(id: ULong, timeoutMs: UInt): Datagram? {
        val handle = sockets[id] ?: throw TransportException.Other("udp closed")
        return handle.receive(timeoutMs)
    }

    fun shutdown(id: ULong) {
        sockets.remove(id)?.shutdown()
    }

    suspend fun resolve(host: String, timeoutMs: UInt): List<String> {
        val network = connectivity?.activeNetwork
        // DNS can't be interrupted: give up on it without waiting.
        val lookup = lookups.async { runCatching { network?.getAllByName(host) ?: InetAddress.getAllByName(host) }.getOrNull() }
        val found = withTimeoutOrNull(timeoutMs.toLong()) { lookup.await() } ?: return emptyList()
        return found.sortedBy { it !is Inet4Address }.map { address(it) }
    }

    private interface UdpHandle {
        suspend fun send(ip: String, port: UShort, data: ByteArray)
        suspend fun receive(timeoutMs: UInt): Datagram?
        fun shutdown()
    }

    private class Socket(private val socket: DatagramSocket) : UdpHandle {
        override suspend fun send(ip: String, port: UShort, data: ByteArray) = withContext(Dispatchers.IO) {
            try {
                socket.send(DatagramPacket(data, data.size, InetAddress.getByName(ip), port.toInt()))
            } catch (e: Exception) {
                throw TransportException.Other("udp send: ${e::class.simpleName}")
            }
        }

        override suspend fun receive(timeoutMs: UInt): Datagram? = withContext(Dispatchers.IO) {
            val packet = DatagramPacket(ByteArray(2048), 2048)
            try {
                socket.soTimeout = timeoutMs.coerceIn(1u, Int.MAX_VALUE.toUInt()).toInt()
                socket.receive(packet)
                Datagram(address(packet.address), packet.port.toUShort(), packet.data.copyOf(packet.length))
            } catch (_: SocketTimeoutException) {
                null
            } catch (e: Exception) {
                throw TransportException.Other("udp receive: ${e::class.simpleName}")
            }
        }

        override fun shutdown() = socket.close()
    }

    /** Stored if [DatagramSocket] fails to bind so [open] never throws across FFI. */
    private class FailedSocket(private val reason: String) : UdpHandle {
        override suspend fun send(ip: String, port: UShort, data: ByteArray) =
            throw TransportException.Other("udp open: $reason")

        override suspend fun receive(timeoutMs: UInt): Datagram? =
            throw TransportException.Other("udp open: $reason")

        override fun shutdown() = Unit
    }
}

/** Without an IPv6 scope (`%wlan0`), as Rust parses it. */
private fun address(address: InetAddress): String = address.hostAddress.orEmpty().substringBefore('%')
