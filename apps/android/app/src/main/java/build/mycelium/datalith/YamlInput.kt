package build.mycelium.datalith

import build.mycelium.datalith.core.EditorChange
import build.mycelium.datalith.core.baseYamlContinuation
import build.mycelium.datalith.core.baseYamlViewLine

fun yamlEnter(source: String, cursor: Int, end: Int): EditorChange {
    val start = source.lastIndexOf('\n', cursor - 1) + 1
    val line = source.substring(start, cursor)
    val prefix = baseYamlContinuation(line)
    val from = if (prefix == null) start else cursor
    val insert = if (prefix == null) line.takeWhile { it == ' ' }.drop(2)
        else (if ("\r\n" in source) "\r\n" else "\n") + prefix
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

fun yamlViewEnd(source: String, index: UInt) = yamlLineEnd(source, baseYamlViewLine(source, index).toInt())

data class YamlWord(val start: Int, val value: String)
