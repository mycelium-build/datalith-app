package build.mycelium.datalith

import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Test

class LayoutTest {
    @Test fun baseSummariesDistinguishMathFromNamedOperations() {
        assertEquals("Σ", summaryOperation("Sum"))
        assertEquals("x̄", summaryOperation("roundedAverage"))
        assertEquals("x̃", summaryOperation("Median"))
        assertEquals("σ", summaryOperation("Stddev"))
        assertEquals("Δ", summaryOperation("Range"))
        assertEquals("Filled", summaryOperation("Filled"))
        assertEquals("Latest", summaryOperation("Latest"))
        assertEquals("customScore", summaryOperation("customScore"))
    }

    @Test fun onlyShortSearchWindowsWithTheKeyboardOpenNeedCompactRows() {
        assertEquals(true, compactSearch(126.dp, keyboardVisible = true))
        assertEquals(false, compactSearch(126.dp, keyboardVisible = false))
        assertEquals(false, compactSearch(168.dp, keyboardVisible = true))
    }

    @Test fun fiveRowsFitTheShortKeyboardWithoutShrinkingTouchTargets() {
        val pad = PadMetrics(286.dp)
        assertEquals(50.dp, pad.row)
        assertEquals(286.dp, pad.padding * 2 + pad.gap * 4 + pad.row * 5)
        assertEquals(48.dp, PadMetrics(200.dp).row)
        assertEquals(56.dp, PadMetrics(338.dp).row)
    }

    @Test fun phoneWidthsStayProportionalAndWideGridsGainColumns() {
        assertEquals(320.58f, boardColumnWidth(411.dp).value, .01f)
        assertEquals(281.dp, boardColumnWidth(600.dp))
        assertEquals(281.dp, boardColumnWidth(842.dp))
        assertEquals(2, gridColumns(360.dp - 26.dp))
        assertEquals(3, gridColumns(640.dp - 26.dp))
        assertEquals(4, gridColumns(842.dp - 26.dp))
    }
}
