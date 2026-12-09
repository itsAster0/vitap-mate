package vitapmate.ui.system

import androidx.compose.runtime.Immutable

const val EXPRESSIVE_ID = "expressive"
const val ATMOSPHERE_NONE = "none"
const val FONT_SANS = "sans"
const val FONT_MONO = "mono"
const val FONT_SERIF = "serif"
const val MOTION_EXPRESSIVE = "expressive"
const val MOTION_FLUID = "fluid"
const val MOTION_SNAPPY = "snappy"
const val MOTION_GENTLE = "gentle"
const val MOTION_REDUCED = "reduced"

@Immutable
data class SavedPreset(
    val id: String,
    val name: String,
    val config: DesignConfig,
)

/**
 * Full mix-and-match visual configuration persisted as versioned JSON in Rust `Settings.designConfig`.
 * Every visual axis references plugin IDs registered in [ThemeRegistry], so adding new theme
 * modules never requires schema or FFI changes.
 */
@Immutable
data class DesignConfig(
    val presetId: String = EXPRESSIVE_ID,
    val surfaceId: String = EXPRESSIVE_ID,
    val controlsId: String = EXPRESSIVE_ID,
    val navBarId: String = EXPRESSIVE_ID,
    val atmosphereId: String = ATMOSPHERE_NONE,
    val paletteId: String? = null,
    val customSeedArgb: Long? = null,
    val fontId: String = FONT_SANS,
    val motionId: String = MOTION_EXPRESSIVE,
    val cornerScale: Float = 1f,
    val borderScale: Float = 1f,
    val shadowScale: Float = 1f,
    val densityScale: Float = 1f,
    val atmosphereIntensity: Float = 0.7f,
    val params: Map<String, Float> = emptyMap(),
    val savedPresets: List<SavedPreset> = emptyList(),
) {
    fun param(key: String, default: Float, min: Float = 0f, max: Float = 1f): Float =
        (params[key] ?: default).coerceIn(min, max)

    fun withParam(key: String, value: Float): DesignConfig =
        copy(params = params + (key to value))

    fun withoutSaved(): DesignConfig = copy(savedPresets = emptyList())

    fun normalized(): DesignConfig = copy(
        presetId = presetId.ifBlank { EXPRESSIVE_ID },
        surfaceId = surfaceId.ifBlank { EXPRESSIVE_ID },
        controlsId = controlsId.ifBlank { EXPRESSIVE_ID },
        navBarId = navBarId.ifBlank { EXPRESSIVE_ID },
        atmosphereId = atmosphereId.ifBlank { ATMOSPHERE_NONE },
        paletteId = paletteId?.takeIf { it.isNotBlank() },
        customSeedArgb = customSeedArgb?.let { it or 0xFF000000L },
        fontId = fontId.ifBlank { FONT_SANS },
        motionId = motionId.ifBlank { MOTION_EXPRESSIVE },
        cornerScale = cornerScale.coerceIn(0f, 1.5f),
        borderScale = borderScale.coerceIn(0f, 2f),
        shadowScale = shadowScale.coerceIn(0f, 2f),
        densityScale = densityScale.coerceIn(0.85f, 1.15f),
        atmosphereIntensity = atmosphereIntensity.coerceIn(0f, 1f),
        params = params.filterValues { it.isFinite() },
        savedPresets = savedPresets.take(12).map { it.copy(config = it.config.withoutSaved()) },
    )

    fun encode(): String = encodeConfig(this.normalized(), includeSaved = true)

    fun encodeShareable(): String = encodeConfig(this.normalized(), includeSaved = false)

    companion object {
        const val SCHEMA_VERSION = 1
        val Default = DesignConfig()

        fun decode(raw: String?): DesignConfig {
            if (raw.isNullOrBlank()) return Default
            return runCatching {
                val parsed = JsonParser(raw).parseValue() as? Map<*, *> ?: return Default
                decodeMap(parsed, includeSaved = true).normalized()
            }.getOrDefault(Default)
        }

        fun decodeShareable(raw: String?): DesignConfig? {
            if (raw.isNullOrBlank()) return null
            return runCatching {
                val parsed = JsonParser(raw).parseValue() as? Map<*, *> ?: return null
                decodeMap(parsed, includeSaved = false).normalized()
            }.getOrNull()
        }
    }
}

private fun encodeConfig(c: DesignConfig, includeSaved: Boolean): String = buildString {
    append('{')
    append("\"v\":").append(DesignConfig.SCHEMA_VERSION)
    append(",\"preset\":").append(jsonStr(c.presetId))
    append(",\"surface\":").append(jsonStr(c.surfaceId))
    append(",\"controls\":").append(jsonStr(c.controlsId))
    append(",\"navBar\":").append(jsonStr(c.navBarId))
    append(",\"atmosphere\":").append(jsonStr(c.atmosphereId))
    c.paletteId?.let { append(",\"palette\":").append(jsonStr(it)) }
    c.customSeedArgb?.let { append(",\"seed\":").append(it) }
    append(",\"font\":").append(jsonStr(c.fontId))
    append(",\"motion\":").append(jsonStr(c.motionId))
    append(",\"corner\":").append(fmtFloat(c.cornerScale))
    append(",\"border\":").append(fmtFloat(c.borderScale))
    append(",\"shadow\":").append(fmtFloat(c.shadowScale))
    append(",\"density\":").append(fmtFloat(c.densityScale))
    append(",\"atmoInt\":").append(fmtFloat(c.atmosphereIntensity))
    if (c.params.isNotEmpty()) {
        append(",\"params\":{")
        c.params.entries.sortedBy { it.key }.forEachIndexed { idx, (k, v) ->
            if (idx > 0) append(',')
            append(jsonStr(k)).append(':').append(fmtFloat(v))
        }
        append('}')
    }
    if (includeSaved && c.savedPresets.isNotEmpty()) {
        append(",\"saved\":[")
        c.savedPresets.forEachIndexed { idx, p ->
            if (idx > 0) append(',')
            append("{\"id\":").append(jsonStr(p.id))
            append(",\"name\":").append(jsonStr(p.name))
            append(",\"cfg\":").append(encodeConfig(p.config, includeSaved = false))
            append('}')
        }
        append(']')
    }
    append('}')
}

private fun decodeMap(map: Map<*, *>, includeSaved: Boolean): DesignConfig {
    fun str(key: String, fallback: String): String = (map[key] as? String)?.takeIf { it.isNotBlank() } ?: fallback
    fun optStr(key: String): String? = (map[key] as? String)?.takeIf { it.isNotBlank() }
    fun flt(key: String, fallback: Float): Float = (map[key] as? Number)?.toFloat()?.takeIf { it.isFinite() } ?: fallback
    fun optLong(key: String): Long? = (map[key] as? Number)?.toLong()

    val rawParams = map["params"] as? Map<*, *>
    val params = buildMap {
        rawParams?.forEach { (k, v) ->
            val key = k as? String ?: return@forEach
            val num = (v as? Number)?.toFloat()?.takeIf { it.isFinite() } ?: return@forEach
            put(key, num)
        }
    }
    val saved = if (!includeSaved) emptyList() else {
        (map["saved"] as? List<*>)?.mapNotNull { entry ->
            val obj = entry as? Map<*, *> ?: return@mapNotNull null
            val id = obj["id"] as? String ?: return@mapNotNull null
            val name = obj["name"] as? String ?: return@mapNotNull null
            val cfgMap = obj["cfg"] as? Map<*, *> ?: return@mapNotNull null
            SavedPreset(id, name, decodeMap(cfgMap, includeSaved = false))
        }.orEmpty()
    }
    return DesignConfig(
        presetId = str("preset", EXPRESSIVE_ID),
        surfaceId = str("surface", EXPRESSIVE_ID),
        controlsId = str("controls", EXPRESSIVE_ID),
        navBarId = str("navBar", EXPRESSIVE_ID),
        atmosphereId = str("atmosphere", ATMOSPHERE_NONE),
        paletteId = optStr("palette"),
        customSeedArgb = optLong("seed"),
        fontId = str("font", FONT_SANS),
        motionId = str("motion", MOTION_EXPRESSIVE),
        cornerScale = flt("corner", 1f),
        borderScale = flt("border", 1f),
        shadowScale = flt("shadow", 1f),
        densityScale = flt("density", 1f),
        atmosphereIntensity = flt("atmoInt", 0.7f),
        params = params,
        savedPresets = saved,
    )
}

private fun fmtFloat(v: Float): String {
    val rounded = kotlin.math.round(v * 1000.0) / 1000.0
    return if (rounded % 1.0 == 0.0) rounded.toLong().toString() else rounded.toString()
}

private fun jsonStr(s: String): String = buildString(s.length + 2) {
    append('"')
    for (ch in s) {
        when (ch) {
            '\\' -> append("\\\\")
            '"' -> append("\\\"")
            '\n' -> append("\\n")
            '\r' -> append("\\r")
            '\t' -> append("\\t")
            else -> if (ch.code < 0x20) append("\\u${ch.code.toString(16).padStart(4, '0')}") else append(ch)
        }
    }
    append('"')
}

/** Minimal pure-Kotlin RFC 8259 JSON parser so `DesignConfig` unit tests run without Android stubs. */
private class JsonParser(private val src: String) {
    private var i = 0

    fun parseValue(): Any? {
        skipWs()
        if (i >= src.length) return null
        return when (src[i]) {
            '{' -> parseObject()
            '[' -> parseArray()
            '"' -> parseString()
            't' -> expect("true", true)
            'f' -> expect("false", false)
            'n' -> expect("null", null)
            else -> parseNumber()
        }
    }

    private fun parseObject(): Map<String, Any?> {
        i++
        val map = LinkedHashMap<String, Any?>()
        skipWs()
        if (i < src.length && src[i] == '}') {
            i++
            return map
        }
        while (i < src.length) {
            skipWs()
            val key = parseString()
            skipWs()
            if (i >= src.length || src[i] != ':') error("expected :")
            i++
            map[key] = parseValue()
            skipWs()
            when {
                i < src.length && src[i] == ',' -> i++
                i < src.length && src[i] == '}' -> {
                    i++
                    return map
                }
                else -> error("expected , or }")
            }
        }
        error("unterminated object")
    }

    private fun parseArray(): List<Any?> {
        i++
        val list = ArrayList<Any?>()
        skipWs()
        if (i < src.length && src[i] == ']') {
            i++
            return list
        }
        while (i < src.length) {
            list.add(parseValue())
            skipWs()
            when {
                i < src.length && src[i] == ',' -> i++
                i < src.length && src[i] == ']' -> {
                    i++
                    return list
                }
                else -> error("expected , or ]")
            }
        }
        error("unterminated array")
    }

    private fun parseString(): String {
        if (i >= src.length || src[i] != '"') error("expected string")
        i++
        val sb = StringBuilder()
        while (i < src.length) {
            val ch = src[i++]
            when (ch) {
                '"' -> return sb.toString()
                '\\' -> {
                    if (i >= src.length) error("bad escape")
                    when (val esc = src[i++]) {
                        '"', '\\', '/' -> sb.append(esc)
                        'b' -> sb.append('\b')
                        'f' -> sb.append('\u000C')
                        'n' -> sb.append('\n')
                        'r' -> sb.append('\r')
                        't' -> sb.append('\t')
                        'u' -> {
                            val hex = src.substring(i, i + 4)
                            i += 4
                            sb.append(hex.toInt(16).toChar())
                        }
                        else -> error("bad escape $esc")
                    }
                }
                else -> sb.append(ch)
            }
        }
        error("unterminated string")
    }

    private fun parseNumber(): Number {
        val start = i
        if (i < src.length && src[i] == '-') i++
        while (i < src.length && src[i].isDigit()) i++
        var isFloat = false
        if (i < src.length && src[i] == '.') {
            isFloat = true
            i++
            while (i < src.length && src[i].isDigit()) i++
        }
        if (i < src.length && (src[i] == 'e' || src[i] == 'E')) {
            isFloat = true
            i++
            if (i < src.length && (src[i] == '+' || src[i] == '-')) i++
            while (i < src.length && src[i].isDigit()) i++
        }
        val token = src.substring(start, i)
        return if (isFloat) token.toDouble() else token.toLong()
    }

    private fun <T> expect(lit: String, value: T): T {
        if (!src.startsWith(lit, i)) error("expected $lit")
        i += lit.length
        return value
    }

    private fun skipWs() {
        while (i < src.length && src[i].isWhitespace()) i++
    }
}
