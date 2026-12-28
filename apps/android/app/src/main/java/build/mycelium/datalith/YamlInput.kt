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
