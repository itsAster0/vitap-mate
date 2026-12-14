package vitapmate.host

import vitapmate.core.CookiePort

/**
 * In-memory per-host [CookiePort] for web. There is no native WebView sharing cookies on web, and
 * Rust manages session lifecycle and persistence; values are never logged.
 */
object WebCookiePort : CookiePort {
    private val byHost = LinkedHashMap<String, LinkedHashMap<String, String>>()

    override fun cookie(url: String): String? {
        val host = hostOf(url) ?: return null
        val matched = LinkedHashMap<String, String>()
        for ((domain, cookies) in byHost) {
            if (host == domain || host.endsWith(".$domain")) {
                matched.putAll(cookies)
            }
        }
        if (matched.isEmpty()) return null
        return matched.entries.joinToString("; ") { (name, value) -> "$name=$value" }
    }

    override fun setCookies(url: String, cookies: List<String>) {
        val defaultHost = hostOf(url) ?: return
        for (raw in cookies) {
            val parts = raw.split(';')
            val pair = parts.firstOrNull()?.trim().orEmpty()
            val eq = pair.indexOf('=')
            if (eq <= 0) continue
            val name = pair.substring(0, eq).trim()
            val value = pair.substring(eq + 1).trim()
            if (name.isEmpty()) continue

            var targetHost = defaultHost
            var expired = false
            for (i in 1 until parts.size) {
                val attr = parts[i].trim()
                val attrEq = attr.indexOf('=')
                if (attrEq <= 0) continue
                val attrName = attr.substring(0, attrEq).trim().lowercase()
                val attrVal = attr.substring(attrEq + 1).trim()
                when (attrName) {
                    "domain" -> {
                        val cleaned = attrVal.removePrefix(".").lowercase()
                        if (cleaned.isNotEmpty() && (defaultHost == cleaned || defaultHost.endsWith(".$cleaned"))) {
                            targetHost = cleaned
                        }
                    }
                    "max-age" -> {
                        val seconds = attrVal.toLongOrNull()
                        if (seconds != null && seconds <= 0L) expired = true
                    }
                }
            }

            if (expired) {
                byHost[targetHost]?.remove(name)
                if (byHost[targetHost]?.isEmpty() == true) byHost.remove(targetHost)
            } else {
                byHost.getOrPut(targetHost) { LinkedHashMap() }[name] = value
            }
        }
    }

    override fun clear() {
        byHost.clear()
    }

    override fun flush() {
        // In-memory only on web; Rust manages session state persistence.
    }

    private fun hostOf(url: String): String? {
        val afterScheme = url.substringAfter("://", missingDelimiterValue = "")
        if (afterScheme.isEmpty()) return null
        val authority = afterScheme.substringBefore('/').substringBefore('?').substringBefore('#')
        val hostPort = authority.substringAfterLast('@')
        val host = if (hostPort.startsWith("[")) {
            hostPort.substringBefore(']') + "]"
        } else {
            hostPort.substringBefore(':')
        }
        return host.lowercase().ifEmpty { null }
    }
}
