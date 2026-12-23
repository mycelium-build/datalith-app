package build.mycelium.datalith

import androidx.compose.ui.text.TextRange
import org.junit.Assert.assertEquals
import org.junit.Test

class YamlTest {
    @Test fun onlyIndentSelectedLinesAndPreserveCrLfAndUtf16() {
        val yaml = "🌿\r\nfirst\r\nsecond\r\nthird"
        val first = yaml.indexOf("first")
        val end = yaml.indexOf("third")
        val result = indentYaml(yaml, TextRange(first, end), false)
        assertEquals("🌿\r\n  first\r\n  second\r\nthird", result.source)
        assertEquals((first + 2).toUInt(), result.start)
        assertEquals((end + 4).toUInt(), result.end)
        val restored = indentYaml(result.source, TextRange(result.start.toInt(), result.end.toInt()), true)
        assertEquals(yaml, restored.source)
        assertEquals(first.toUInt(), restored.start)
        assertEquals(end.toUInt(), restored.end)
        assertEquals(0u, indentYaml("  key:", TextRange(1), true).start)
    }
}
