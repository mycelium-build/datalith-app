package build.mycelium.datalith.native.ui.note

import build.mycelium.datalith.core.EditorStyle
import build.mycelium.datalith.core.EditorStyleRole
import org.junit.Assert.assertEquals
import org.junit.Test

/** The core's runs, moved onto the text the widget shows until the runs for it arrive. */
class TintTest {
    private fun run(start: Int, end: Int, role: EditorStyleRole = EditorStyleRole.MARKUP) =
        EditorStyle(start.toUInt(), end.toUInt(), role, bold = false, italic = false, code = false, heading = 0u)

    private fun List<EditorStyle>.ranges() = map { it.start.toInt() to it.end.toInt() }

    // "# Title **x**": "# " 0..2, "**" 8..10, "**" 11..13.
    private val tint = Tint("# Title **x**", listOf(run(0, 2), run(8, 10), run(11, 13)))

    @Test
    fun theSameTextKeepsItsRuns() {
        assertEquals(tint.runs, tint.on(StringBuilder("# Title **x**")))
    }

    @Test
    fun runsAfterAnInsertionShift() {
        // "!!" typed after "Title".
        assertEquals(
            listOf(0 to 2, 10 to 12, 13 to 15),
            tint.on("# Title!! **x**").ranges(),
        )
    }

    @Test
    fun aRunCutByAnEditKeepsWhatIsLeft() {
        // The first "**" and the "x" replaced by "y".
        assertEquals(listOf(0 to 2, 9 to 11), tint.on("# Title y**").ranges())
        // Everything deleted: nothing to draw.
        assertEquals(emptyList<Pair<Int, Int>>(), tint.on("").ranges())
    }
}
