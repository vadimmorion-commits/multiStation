package com.dpp.multistation

import android.net.Uri
import java.net.IDN
import java.net.Inet4Address
import java.net.Inet6Address
import java.net.InetAddress
import java.net.NetworkInterface
import java.util.Collections
import java.util.Locale

/** Проверенная внешняя ссылка: открывать и показывать в диалоге нужно именно [uri] и [host]. */
internal data class ValidatedExternalLink(val uri: Uri, val host: String)

/**
 * Строгая проверка ссылки для моста `__dppMedia.openExternal`:
 * только http/https, только ASCII-хост (IDN переводится в punycode), без userinfo,
 * пробелов, управляющих/bidi-символов и обратных слэшей; отклоняются loopback,
 * 0.0.0.0 и адреса собственных сетевых интерфейсов во всех формах записи IP.
 */
internal object ExternalLinkPolicy {
    const val MAX_URL_LENGTH = 4096
    private const val MAX_HOST_LENGTH = 253
    private const val MAX_LABEL_LENGTH = 63

    fun parse(raw: String?, nodeToken: String?): ValidatedExternalLink? {
        if (raw.isNullOrEmpty() || raw.length > MAX_URL_LENGTH) return null
        if (hasForbiddenChars(raw)) return null
        val schemeEnd = raw.indexOf("://")
        if (schemeEnd <= 0) return null
        val scheme = raw.substring(0, schemeEnd).lowercase(Locale.ROOT)
        if (scheme != "http" && scheme != "https") return null
        val after = raw.substring(schemeEnd + 3)
        var authEnd = after.length
        for (i in after.indices) {
            val c = after[i]
            if (c == '/' || c == '?' || c == '#') {
                authEnd = i
                break
            }
        }
        val authority = after.substring(0, authEnd)
        val rest = after.substring(authEnd)
        if (authority.isEmpty() || authority.contains('@')) return null
        val parsed = parseAuthority(authority) ?: return null
        val assembled = buildString {
            append(scheme).append("://").append(parsed.canonicalHost)
            if (parsed.port != null) append(':').append(parsed.port)
            append(rest)
        }
        val uri = try {
            Uri.parse(assembled)
        } catch (_: Throwable) {
            return null
        }
        if (carriesNodeToken(uri, assembled, nodeToken)) return null
        return ValidatedExternalLink(uri, parsed.canonicalHost)
    }

    private fun hasForbiddenChars(s: String): Boolean {
        var i = 0
        while (i < s.length) {
            val ch = s[i]
            if (ch == '\\') return true
            if (Character.isWhitespace(ch) || Character.isSpaceChar(ch)) return true
            if (Character.isISOControl(ch)) return true
            val type = Character.getType(ch)
            if (type == Character.CONTROL.toInt() || type == Character.FORMAT.toInt() ||
                type == Character.LINE_SEPARATOR.toInt() || type == Character.PARAGRAPH_SEPARATOR.toInt()
            ) return true
            if (Character.isHighSurrogate(ch)) {
                if (i + 1 >= s.length || !Character.isLowSurrogate(s[i + 1])) return true
                i += 2
                continue
            }
            if (Character.isLowSurrogate(ch)) return true
            i++
        }
        return false
    }

    private data class Authority(val canonicalHost: String, val port: Int?)

    private fun parseAuthority(authority: String): Authority? {
        if (authority.startsWith("[")) {
            val close = authority.indexOf(']')
            if (close <= 1) return null
            val inside = authority.substring(1, close)
            val tail = authority.substring(close + 1)
            val port = if (tail.isEmpty()) {
                null
            } else {
                if (!tail.startsWith(":")) return null
                parsePort(tail.substring(1)) ?: return null
            }
            val canonical = canonicalIpv6(inside) ?: return null
            return Authority(canonical, port)
        }
        if (authority.contains('[') || authority.contains(']')) return null
        val colon = authority.indexOf(':')
        val hostPart: String
        val port: Int?
        if (colon >= 0) {
            if (authority.indexOf(':', colon + 1) >= 0) return null
            hostPart = authority.substring(0, colon)
            port = parsePort(authority.substring(colon + 1)) ?: return null
        } else {
            hostPart = authority
            port = null
        }
        if (hostPart.isEmpty()) return null
        return parseHost(hostPart, port)
    }

    private fun parsePort(s: String): Int? {
        if (s.isEmpty() || s.length > 5 || s.any { it !in '0'..'9' }) return null
        val p = s.toIntOrNull() ?: return null
        return if (p in 1..65535) p else null
    }

    private fun parseHost(rawHost: String, port: Int?): Authority? {
        var host = rawHost
        if (host.endsWith(".")) host = host.dropLast(1)
        if (host.isEmpty() || host.endsWith(".")) return null
        if (host.length > 1000) return null
        // Числовые формы IPv4 (2130706433, 0x7f000001, 0177.0.0.1, 127.1, 0) разбираем до IDN.
        when (val v4 = parseLegacyIpv4(host)) {
            is LegacyIpv4.Address -> {
                val own = ownInterfaceAddresses()
                if (isBlockedIpv4(v4.bytes, own)) return null
                val dotted = dotted(v4.bytes)
                return Authority(dotted, port)
            }
            LegacyIpv4.Invalid -> return null
            LegacyIpv4.NotNumeric -> {}
        }
        val asciiRaw = try {
            IDN.toASCII(host)
        } catch (_: Throwable) {
            return null
        }
        val ascii = asciiRaw.lowercase(Locale.ROOT)
        if (ascii.isEmpty() || ascii.length > MAX_HOST_LENGTH) return null
        if (!validAsciiHostname(ascii)) return null
        // Полноширинные цифры и буквы после IDN.toASCII тоже могут дать IP или localhost.
        when (val v4 = parseLegacyIpv4(ascii)) {
            is LegacyIpv4.Address -> {
                val own = ownInterfaceAddresses()
                if (isBlockedIpv4(v4.bytes, own)) return null
                val dotted = dotted(v4.bytes)
                return Authority(dotted, port)
            }
            LegacyIpv4.Invalid -> return null
            LegacyIpv4.NotNumeric -> {}
        }
        if (isBlockedHostName(ascii)) return null
        return Authority(ascii, port)
    }

    /**
     * Адрес этого телефона или домашней сети: буквально (любая запись IPv4, IPv6) и, при `resolve`, по DNS.
     * `resolve` — только вне UI-потока. Для стороннего портала, которому своя сеть не нужна.
     */
    fun isLocalHost(rawHost: String, resolve: Boolean): Boolean {
        val host = rawHost.trim('[', ']').trimEnd('.')
        if (host.isEmpty() || host.contains(':')) return true
        val ascii = try {
            IDN.toASCII(host).lowercase(Locale.ROOT).trimEnd('.')
        } catch (_: Throwable) {
            return true
        }
        when (val v4 = parseLegacyIpv4(ascii)) {
            is LegacyIpv4.Address -> return isLocalAddress(v4.bytes)
            LegacyIpv4.Invalid -> return true
            LegacyIpv4.NotNumeric -> {}
        }
        if (isBlockedHostName(ascii) || !ascii.contains('.') || ascii.endsWith(".local") ||
            ascii.endsWith(".lan") || ascii.endsWith(".home.arpa") || ascii.endsWith(".internal")
        ) return true
        if (!resolve) return false
        return try {
            InetAddress.getAllByName(ascii).any { isLocalAddress(it.address) }
        } catch (_: Throwable) {
            false
        }
    }

    private fun isLocalAddress(bytes: ByteArray): Boolean {
        val b0 = bytes[0].toInt() and 0xff
        val b1 = bytes[1].toInt() and 0xff
        if (bytes.size == 4) {
            return b0 == 0 || b0 == 10 || b0 == 127 || b0 >= 224 || (b0 == 100 && b1 in 64..127) ||
                (b0 == 169 && b1 == 254) || (b0 == 172 && b1 in 16..31) || (b0 == 192 && b1 == 168) ||
                ownInterfaceAddresses().any { it.contentEquals(bytes) }
        }
        if (bytes.size != 16) return true
        // ::, ::1 и IPv4 внутри IPv6; fc00::/7, fe80::/10, ff00::/8.
        if (bytes.copyOfRange(0, 10).all { it.toInt() == 0 }) {
            return startsWithPrefix(bytes, V4_COMPAT_PREFIX) || isLocalAddress(bytes.copyOfRange(12, 16))
        }
        return (b0 and 0xfe) == 0xfc || (b0 == 0xfe && (b1 and 0xc0) == 0x80) || b0 == 0xff ||
            ownInterfaceAddresses().any { it.contentEquals(bytes) }
    }

    private fun validAsciiHostname(host: String): Boolean {
        if (host.isEmpty() || host.length > MAX_HOST_LENGTH) return false
        for (ch in host) {
            if (!(ch in 'a'..'z' || ch in '0'..'9' || ch == '.' || ch == '-')) return false
        }
        val labels = host.split('.')
        for (label in labels) {
            if (label.isEmpty() || label.length > MAX_LABEL_LENGTH) return false
            if (label.first() == '-' || label.last() == '-') return false
        }
        return true
    }

    private fun isBlockedHostName(host: String): Boolean {
        return host == "localhost" || host.endsWith(".localhost") ||
            host == "ip6-localhost" || host == "ip6-loopback" ||
            host == "localhost.localdomain" || host == "localhost4" ||
            host == "localhost6" || host == "localhost6.localdomain6"
    }

    private sealed class LegacyIpv4 {
        object NotNumeric : LegacyIpv4()
        object Invalid : LegacyIpv4()
        class Address(val bytes: ByteArray) : LegacyIpv4()
    }

    private sealed class NumericPart {
        object NotNumeric : NumericPart()
        object Invalid : NumericPart()
        class Value(val value: Long) : NumericPart()
    }

    /** Разбор IPv4 в формах inet_aton/WHATWG: 1–4 части, десятичные, восьмеричные (0…) и hex (0x…). */
    private fun parseLegacyIpv4(host: String): LegacyIpv4 {
        if (host.isEmpty()) return LegacyIpv4.NotNumeric
        val parts = host.split('.')
        if (parts.size > 4) {
            return if (parts.all { isNumericish(it) }) LegacyIpv4.Invalid else LegacyIpv4.NotNumeric
        }
        val values = LongArray(parts.size)
        var sawInvalid = false
        for (i in parts.indices) {
            when (val p = parseNumericPart(parts[i])) {
                is NumericPart.Value -> values[i] = p.value
                NumericPart.Invalid -> sawInvalid = true
                NumericPart.NotNumeric -> return LegacyIpv4.NotNumeric
            }
        }
        if (sawInvalid) return LegacyIpv4.Invalid
        val n = parts.size
        for (i in 0 until n - 1) {
            if (values[i] > 255L) return LegacyIpv4.Invalid
        }
        val lastMax = if (n == 1) 0xFFFFFFFFL else (1L shl (8 * (5 - n))) - 1L
        if (values[n - 1] > lastMax) return LegacyIpv4.Invalid
        var addr = 0L
        for (i in 0 until n - 1) {
            addr = addr or (values[i] shl (8 * (3 - i)))
        }
        addr = addr or values[n - 1]
        return LegacyIpv4.Address(
            byteArrayOf(
                ((addr ushr 24) and 0xFF).toByte(),
                ((addr ushr 16) and 0xFF).toByte(),
                ((addr ushr 8) and 0xFF).toByte(),
                (addr and 0xFF).toByte()
            )
        )
    }

    private fun isNumericish(label: String): Boolean {
        if (label.isEmpty()) return false
        if (label.startsWith("0x") || label.startsWith("0X")) {
            val rest = label.substring(2)
            return rest.isNotEmpty() && rest.all { isHex(it) }
        }
        return label.all { it in '0'..'9' }
    }

    private fun parseNumericPart(part: String): NumericPart {
        if (part.isEmpty()) return NumericPart.NotNumeric
        if (part.startsWith("0x") || part.startsWith("0X")) {
            val rest = part.substring(2)
            if (rest.isEmpty() || !rest.all { isHex(it) }) return NumericPart.NotNumeric
            val v = parseRadix(rest, 16) ?: return NumericPart.Invalid
            return NumericPart.Value(v)
        }
        if (!part.all { it in '0'..'9' }) return NumericPart.NotNumeric
        if (part.length > 1 && part[0] == '0') {
            if (!part.all { it in '0'..'7' }) return NumericPart.Invalid
            val v = parseRadix(part, 8) ?: return NumericPart.Invalid
            return NumericPart.Value(v)
        }
        val v = parseRadix(part, 10) ?: return NumericPart.Invalid
        return NumericPart.Value(v)
    }

    private fun parseRadix(s: String, radix: Int): Long? {
        var v = 0L
        for (ch in s) {
            val d = Character.digit(ch, radix)
            if (d < 0) return null
            v = v * radix + d
            if (v > 0xFFFFFFFFL) return null
        }
        return v
    }

    private fun isHex(ch: Char): Boolean = ch in '0'..'9' || ch in 'a'..'f' || ch in 'A'..'F'

    private fun dotted(bytes: ByteArray): String =
        "${bytes[0].toInt() and 0xff}.${bytes[1].toInt() and 0xff}.${bytes[2].toInt() and 0xff}.${bytes[3].toInt() and 0xff}"

    private fun isBlockedIpv4(bytes: ByteArray, own: List<ByteArray>): Boolean {
        val b0 = bytes[0].toInt() and 0xff
        if (b0 == 0 || b0 == 127) return true
        return own.any { it.size == 4 && it.contentEquals(bytes) }
    }

    /** Возвращает каноническую запись IPv6 в скобках или IPv4 (для IPv4-mapped) или null, если адрес запрещён. */
    private fun canonicalIpv6(inside: String): String? {
        if (inside.isEmpty() || inside.length > 45 || !inside.contains(':')) return null
        for (ch in inside) {
            if (!(ch in '0'..'9' || ch in 'a'..'f' || ch in 'A'..'F' || ch == ':' || ch == '.')) return null
        }
        val addr = try {
            InetAddress.getByName(ipv6Literal(inside) ?: return null)
        } catch (_: Throwable) {
            return null
        }
        val bytes = addr.address ?: return null
        val own = ownInterfaceAddresses()
        if (addr is Inet4Address) {
            if (isBlockedIpv4(bytes, own)) return null
            return dotted(bytes)
        }
        if (addr !is Inet6Address || bytes.size != 16) return null
        // :: (unspecified) и ::1 (loopback).
        if (bytes.copyOfRange(0, 15).all { it.toInt() == 0 } && (bytes[15].toInt() and 0xff) <= 1) return null
        val last4 = bytes.copyOfRange(bytes.size - 4, bytes.size)
        if (startsWithPrefix(bytes, V4_COMPAT_PREFIX)) {
            // IPv4-compatible (::a.b.c.d): Linux ведёт такие адреса в IPv4-стек, поэтому проверяем встроенный IPv4.
            if (isBlockedIpv4(last4, own)) return null
        } else if (startsWithPrefix(bytes, V4_MAPPED_PREFIX)) {
            if (isBlockedIpv4(last4, own)) return null
            return dotted(last4)
        }
        if (own.any { it.size == 16 && it.contentEquals(bytes) }) return null
        return "[${formatIpv6(bytes)}]"
    }

    /**
     * Приводит IPv6-литерал к виду, который однозначно разбирает InetAddress: встроенный IPv4
     * (включая восьмеричный/hex, как в браузере: `::ffff:0177.0.0.1` → `::ffff:7f00:1`)
     * заменяется двумя hex-группами. null — если хвост после последнего ':' не IPv4 из 4 частей.
     */
    private fun ipv6Literal(inside: String): String? {
        if (!inside.contains('.')) return inside
        val lastColon = inside.lastIndexOf(':')
        if (lastColon < 0) return null
        val tail = inside.substring(lastColon + 1)
        if (tail.count { it == '.' } != 3) return null
        val v4 = (parseLegacyIpv4(tail) as? LegacyIpv4.Address)?.bytes ?: return null
        val hi = ((v4[0].toInt() and 0xff) shl 8) or (v4[1].toInt() and 0xff)
        val lo = ((v4[2].toInt() and 0xff) shl 8) or (v4[3].toInt() and 0xff)
        return inside.substring(0, lastColon + 1) + Integer.toHexString(hi) + ":" + Integer.toHexString(lo)
    }

    private val V4_COMPAT_PREFIX = ByteArray(12)

    private val V4_MAPPED_PREFIX = ByteArray(12).also {
        it[it.size - 4] = 0xff.toByte()
        it[it.size - 3] = 0xff.toByte()
    }

    private fun startsWithPrefix(bytes: ByteArray, prefix: ByteArray): Boolean {
        if (bytes.size < prefix.size) return false
        for (i in prefix.indices) if (bytes[i] != prefix[i]) return false
        return true
    }

    private fun formatIpv6(bytes: ByteArray): String {
        val parts = IntArray(8) {
            ((bytes[it * 2].toInt() and 0xff) shl 8) or (bytes[it * 2 + 1].toInt() and 0xff)
        }
        var bestStart = -1
        var bestLen = 0
        var i = 0
        while (i < 8) {
            if (parts[i] == 0) {
                var j = i
                while (j < 8 && parts[j] == 0) j++
                val len = j - i
                if (len >= 2 && len > bestLen) {
                    bestStart = i
                    bestLen = len
                }
                i = j
            } else {
                i++
            }
        }
        val sb = StringBuilder()
        i = 0
        while (i < 8) {
            if (i == bestStart) {
                sb.append("::")
                i += bestLen
                continue
            }
            if (sb.isNotEmpty() && !sb.endsWith(":")) sb.append(':')
            sb.append(Integer.toHexString(parts[i]))
            i++
        }
        return sb.toString()
    }

    private fun ownInterfaceAddresses(): List<ByteArray> {
        val out = ArrayList<ByteArray>()
        try {
            val interfaces = NetworkInterface.getNetworkInterfaces() ?: return out
            for (ni in Collections.list(interfaces)) {
                try {
                    for (ia in Collections.list(ni.inetAddresses)) {
                        val b = ia.address
                        if (b != null) out.add(b)
                    }
                } catch (_: Throwable) {
                }
            }
        } catch (_: Throwable) {
        }
        return out
    }

    private fun carriesNodeToken(uri: Uri, raw: String, token: String?): Boolean {
        if (!token.isNullOrBlank()) {
            val decoded = try {
                Uri.decode(raw)
            } catch (_: Throwable) {
                raw
            }
            if (raw.contains(token) || decoded.contains(token)) return true
        }
        val names = uri.queryParameterNames ?: emptySet()
        return names.any { it.equals("x-dpp-token", ignoreCase = true) }
    }
}
