package build.mycelium.datalith.native.data

import java.net.URI
import java.time.LocalDateTime
import java.time.format.DateTimeFormatter

data class Clip(val title: String, val body: String, val source: String?, val created: String)

fun makeClip(text: String, subject: String?, now: LocalDateTime): Clip {
    val label = subject?.lines()?.firstOrNull()?.trim()?.takeIf(String::isNotEmpty)
    val title =
        label
            ?: text
                .lineSequence()
                .first()
                .trim()
                .let { line ->
                    line.take(
                        line.offsetByCodePoints(0, minOf(60, line.codePointCount(0, line.length)))
                    )
                }
                .ifBlank { "Clip " + now.format(DateTimeFormatter.ofPattern("yyyy-MM-dd HH.mm")) }
    val match = Regex("""https?://[^\s<>]+""", RegexOption.IGNORE_CASE).find(text)
    val url = match?.value
    val host = url?.let { runCatching { URI(it).host }.getOrNull() }
    val body =
        if (match == null || host == null) text
        else {
            val linkLabel =
                (label ?: host).replace("\\", "\\\\").replace("[", "\\[").replace("]", "\\]")
            val link = "[$linkLabel](${url!!.replace("(", "%28").replace(")", "%29")})"
            val rest = text.removeRange(match.range).trim()
            if (rest.isEmpty()) link else "$link\n\n$rest"
        }
    return Clip(title, body, url.takeIf { host != null }, now.toLocalDate().toString())
}
