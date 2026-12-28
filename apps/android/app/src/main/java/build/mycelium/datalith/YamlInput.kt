package build.mycelium.datalith

import build.mycelium.datalith.core.EditorChange

private val listFields = setOf("order", "sort", "views", "and", "or")
private val keyPattern = Regex("""^([^\s:'"#][^:'"#]*):(?=\s|$)\s*(.*)$""")

private class YamlLine(val raw: String) {
    val indent = raw.takeWhile { it == ' ' }
    private val content = raw.drop(indent.length)
    val dash = content.startsWith("- ") || content == "-"
    val text = content.removePrefix("- ").takeUnless { it == "-" }.orEmpty()
    val depth = indent.length + if (dash) 2 else 0
    private val pair = keyPattern.matchEntire(text)?.groupValues
    val key = pair?.get(1)?.trimEnd()
    val value = pair?.get(2).orEmpty()
}

fun yamlEnter(source: String, cursor: Int, end: Int): EditorChange {
    val start = source.lastIndexOf('\n', cursor - 1) + 1
    val line = YamlLine(source.substring(start, cursor))
    val outdent = line.dash && line.text.isBlank()
    val insert = when {
        outdent -> line.indent.drop(2)
        line.key != null && line.value.isBlank() ->
            "\n" + " ".repeat(line.depth + 2) + if (line.key in listFields) "- " else ""
        line.dash && line.key == null -> "\n" + line.indent + "- "
        else -> "\n" + " ".repeat(line.depth)
    }
    val from = if (outdent) start else cursor
    val at = (from + insert.length).toUInt()
    return EditorChange(source.replaceRange(from, end, insert), at, at)
}

fun yamlLineEnd(source: String, line: Int): Int {
    var start = 0
    repeat(line.coerceAtLeast(0)) {
        val next = source.indexOf('\n', start)
        if (next < 0) return source.length
        start = next + 1
    }
    return source.indexOf('\n', start).takeIf { it >= 0 } ?: source.length
}

fun yamlViewEnd(source: String, index: Int): Int {
    val lines = source.lines()
    val root = lines.indexOfFirst { it.substringBefore('#').trimEnd() == "views:" }
    if (root < 0) return 0
    var count = 0
    var depth: Int? = null
    for (i in root + 1 until lines.size) {
        val line = YamlLine(lines[i])
        if (line.text.isBlank() || line.text.startsWith('#')) continue
        if (!line.dash && line.indent.isEmpty()) break
        if (!line.dash) continue
        if (depth == null) depth = line.depth
        if (depth == line.depth && count++ == index) return yamlLineEnd(source, i)
    }
    return 0
}

private val keys = mapOf(
    "root" to "filters formulas summaries properties views",
    "views" to "type name filters limit order sort groupBy summaries markers indentProperties separators rowHeight image imageFit imageAspectRatio cardSize bodyHeight columnWidth display physics classes",
    "sort" to "property direction",
    "groupBy" to "property direction",
    "properties" to "displayName",
    "filters" to "and or not",
)

private val fileProperties = "file.name file.tags file.links file.backlinks file.mtime file.ctime file.size".split(" ")
private val choices = mapOf(
    "type" to listOf("table", "list", "cards", "kanban", "graph"),
    "direction" to listOf("ASC", "DESC"),
    "markers" to listOf("bullets", "numbers", "none"),
    "rowHeight" to listOf("short", "medium", "tall", "extra tall"),
    "imageFit" to listOf("cover", "contain"),
    "indentProperties" to listOf("true", "false"),
)

private fun block(lines: List<YamlLine>, index: Int): String? {
    var depth = lines[index].depth
    if (depth == 0) return "root"
    for (i in index - 1 downTo 0) {
        val line = lines[i]
        if (line.text.isBlank() || line.text.startsWith('#')) continue
        if (line.key != null && line.depth < depth && line.value.substringBefore('#').isBlank()) {
            if (line.key in keys || line.key == "order") return line.key
            depth = line.depth
        }
    }
    return null
}

private fun usedKeys(lines: List<YamlLine>, index: Int): Set<String> = buildSet {
    val here = lines[index]
    for (step in listOf(-1, 1)) {
        if (step < 0 && here.dash) continue
        var i = index + step
        while (i in lines.indices) {
            val line = lines[i]
            i += step
            if (line.text.isBlank() || line.text.startsWith('#')) continue
            if (line.depth < here.depth || step > 0 && line.dash && line.depth == here.depth) break
            if (line.depth != here.depth) continue
            line.key?.let(::add)
            if (line.dash) break
        }
    }
}

data class YamlWord(val start: Int, val value: String)

fun yamlWords(source: String, cursor: Int, columns: List<String>): List<YamlWord> {
    if (cursor !in 0..source.length || cursor < source.length && source[cursor] != '\n') return emptyList()
    val lines = source.lines().map(::YamlLine)
    val index = source.take(cursor).count { it == '\n' }
    val line = lines[index]
    if (line.text.startsWith('#')) return emptyList()
    val block = block(lines, index)
    val prefix = if (line.key != null) line.value else line.text
    val propertyNames = (columns + fileProperties).distinct()
    val candidates = when {
        line.key != null -> when {
            block == "properties" || ": " !in line.text -> emptyList()
            line.key in listOf("property", "image") -> propertyNames
            else -> choices[line.key].orEmpty()
        }
        block == "order" && line.dash -> propertyNames
        else -> {
            val used = usedKeys(lines, index)
            keys[block]?.split(" ").orEmpty().filterNot { it in used }.map { "$it: " }
        }
    }
    return candidates.filter { it.startsWith(prefix, true) && it != prefix }
        .take(12).map { YamlWord(cursor - prefix.length, it) }
}
